use std::{path::PathBuf, time::Duration};

use anyhow::{Context as _, Result, ensure};
use chrono::{Datelike, TimeDelta, Utc};
use gpui::{
    AnyElement, App, Context, Div, ElementId, Entity, FocusHandle, FontWeight, Hsla, KeyDownEvent, Rems,
    ScrollEvent, ScrollHandle, SharedString, SystemNotification, Window, div, prelude::*, px, relative, rems,
    rgb,
};
use gpui_kit::{
    TestSupportExt as _,
    assets::IconName as I,
    component::{
        Disableable as _, Sizable as _, Theme, ThemeMode,
        button::{Button, ButtonVariants as _},
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        menu::{DropdownMenu as _, PopupMenuItem},
        scroll::ScrollableElement as _,
    },
};
use rust_decimal::Decimal;
use taskmgr_lite::{
    db::{
        Catalog, Change, PAGE_SIZE, Store,
        backup::{Backup, Strategy},
    },
    mail,
    model::*,
    reminders::Reminder,
    time::{self, Instant},
};

mod dashboard;
mod files;
mod forms;
mod notifications;
mod projects;
mod settings;
mod shell;
mod style;
mod todos;
mod units;

use files::FileJob;
use forms::{Confirm, Dialog};
pub use style::init;
use style::*;
use units::Filters;

type Cx<'a> = Context<'a, Workspace>;
type Field = Entity<InputState>;

pub struct Screen(Result<Entity<Workspace>, String>);

impl Screen {
    pub fn new(store: Result<Store>, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let workspace = store.and_then(|db| {
            let data = db.catalog()?;
            Ok(cx.new(|cx| Workspace::new(db, data, path, window, cx)))
        });
        Self(workspace.map_err(|e| format!("{e:#}")))
    }
}

impl Render for Screen {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        match &self.0 {
            Ok(view) => view.clone().into_any_element(),
            Err(error) => col()
                .size_full()
                .bg(rgb(WHITE))
                .p_8()
                .gap_4()
                .child(title("无法打开本地工作区"))
                .child(div().text_color(rgb(RED)).child(error.clone()))
                .child("请检查文件和目录，或使用 --db 指定其他数据库。")
                .into_any_element(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Dashboard,
    Todos,
    Todo(Id),
    Units,
    Unit(Id),
    Projects,
    Project(Id),
    Certificates,
    Notifications,
    Settings,
}

impl Page {
    fn section(self) -> Self {
        match self {
            Self::Todo(_) => Self::Todos,
            Self::Unit(_) => Self::Units,
            Self::Project(_) => Self::Projects,
            other => other,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Dashboard => "仪表盘",
            Self::Todos => "待办事项",
            Self::Todo(_) => "待办详情",
            Self::Units => "计时单元",
            Self::Unit(_) => "单元详情",
            Self::Projects => "项目管理",
            Self::Project(_) => "项目详情",
            Self::Certificates => "证书管理",
            Self::Notifications => "通知中心",
            Self::Settings => "设置",
        }
    }
}

struct Workspace {
    db: Store,
    path: PathBuf,
    data: Catalog,
    focus: FocusHandle,
    dialog_focus: FocusHandle,
    page: Page,
    history: Vec<(Page, usize)>,
    scroll: ScrollHandle,
    page_no: usize,
    now: Instant,
    last_scan: Instant,
    zoom: i32,
    collapsed: bool,
    width: f32,
    height: f32,
    cards: bool,
    filters: Filters,
    todo_filters: todos::TodoFilters,
    todo_search: Field,
    unit_search: Field,
    project_search: Field,
    project_status: Option<Status>,
    cert_search: Field,
    cert_kind: Option<CertKind>,
    cert_page: usize,
    logs: (usize, Vec<UnitLog>),
    read_filter: Option<bool>,
    level_filter: Option<Level>,
    notification_total: usize,
    notifications: Vec<Notification>,
    system_notices: bool,
    mail: String,
    address: Field,
    strategy: Strategy,
    file_job: Option<FileJob>,
    dialog: Option<Dialog>,
    dialog_error: Option<String>,
    toast: Option<(String, bool, Instant)>,
}

fn field(value: impl Into<SharedString>, hint: &'static str, window: &mut Window, cx: &mut App) -> Field {
    cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(value))
}

impl Workspace {
    fn new(db: Store, data: Catalog, path: PathBuf, window: &mut Window, cx: &mut Cx) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let preference = |key| db.preference(key).ok().flatten().unwrap_or_default();
        let zoom = preference("zoom").parse::<i32>().unwrap_or(100).clamp(50, 200);
        let mail = preference("mail");
        let address = field(mail.clone(), "接收提醒的邮箱", window, cx);
        let unit_search = field("", "搜索标题、描述或标签", window, cx);
        let todo_search = field("", "搜索待办标题或描述", window, cx);
        let project_search = field("", "搜索项目", window, cx);
        let cert_search = field("", "搜索文件名、身份或指纹", window, cx);
        for input in [&unit_search, &todo_search, &project_search, &cert_search] {
            let files = input == &cert_search;
            cx.subscribe(input, move |view, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    if files {
                        view.cert_page = 0;
                    } else {
                        view.page_no = 0;
                    }
                    cx.notify();
                }
            })
            .detach();
        }
        let now = Utc::now();
        let mut this = Self {
            collapsed: preference("collapsed") == "true",
            cards: preference("layout") != "list",
            system_notices: preference("system_notices") == "true",
            db,
            path,
            data,
            focus,
            dialog_focus: cx.focus_handle(),
            page: Page::Dashboard,
            history: Vec::new(),
            scroll: ScrollHandle::new(),
            page_no: 0,
            now,
            last_scan: now,
            zoom,
            width: 960.,
            height: 780.,
            filters: Filters::default(),
            todo_filters: todos::TodoFilters::default(),
            todo_search,
            unit_search,
            project_search,
            project_status: None,
            cert_search,
            cert_kind: None,
            cert_page: 0,
            logs: (0, vec![]),
            read_filter: None,
            level_filter: None,
            notification_total: 0,
            notifications: Vec::new(),
            mail,
            address,
            strategy: Strategy::Merge,
            file_job: None,
            dialog: None,
            dialog_error: None,
            toast: None,
        };
        this.apply_zoom(window, cx);
        this.scan(false, cx);
        cx.observe_window_bounds(window, |_, _, cx| cx.notify()).detach();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let bounds = window.window_bounds().get_bounds();
            weak.update(cx, |view, cx| {
                if view.file_job == Some(FileJob::Restoring) {
                    view.message("正在导入备份，请等待完成后再关闭", cx);
                    return false;
                }
                let value = format!("[{},{}]", f32::from(bounds.size.width), f32::from(bounds.size.height));
                let _ = view.db.set_preference("window", &value);
                true
            })
            .unwrap_or(true)
        });
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if view.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    fn tick(&mut self, cx: &mut Cx) {
        let previous = std::mem::replace(&mut self.now, Utc::now());
        if self.file_job == Some(FileJob::Restoring) {
            // The worker owns the write transaction. Run any missed scan afterwards.
            return;
        }
        let seconds = self.now.timestamp();
        if self.dialog.is_none()
            && previous.timestamp().div_euclid(5) != seconds.div_euclid(5)
            && self.db.has_external_changes(&self.data).unwrap_or(false)
        {
            self.refresh(cx);
        }
        if self.now - self.last_scan >= TimeDelta::minutes(1) || self.now < self.last_scan {
            self.scan(false, cx);
        }
        if self.toast.as_ref().is_some_and(|(_, _, end)| *end <= self.now) {
            self.toast = None;
            cx.notify();
        }
        // Keep live clocks responsive without repainting static pages every second.
        if self.dialog.is_none()
            && (previous.timestamp().div_euclid(60) != seconds.div_euclid(60) || self.has_live_clock())
        {
            cx.notify();
        }
    }

    fn has_live_clock(&self) -> bool {
        let is_timer = |u: &Unit| u.reference_time().is_some();
        let is_timed = |t: &Todo| t.completed_at.is_none() && t.unit_id.is_some();
        match self.page {
            Page::Dashboard | Page::Units => self.data.units.iter().any(is_timer),
            Page::Todos => self.data.todos.iter().any(is_timed),
            Page::Todo(id) => self.data.todo(id).is_some_and(is_timed),
            Page::Unit(id) => self.data.unit(id).is_some_and(is_timer),
            Page::Project(id) => {
                self.data.units.iter().any(|u| u.project_id == Some(id) && is_timer(u))
                    || self.data.todos.iter().any(|t| t.project_id == Some(id) && is_timed(t))
            }
            Page::Certificates => self
                .data
                .certificates
                .iter()
                .any(|c| c.expires_at.is_some_and(|t| t > self.now && t - self.now < TimeDelta::hours(1))),
            Page::Projects | Page::Settings | Page::Notifications => false,
        }
    }

    fn scan(&mut self, manual: bool, cx: &mut Cx) {
        self.last_scan = self.now;
        match self.db.scan(self.now) {
            Ok(items) => {
                if !items.is_empty() {
                    self.system_notices =
                        self.db.preference("system_notices").ok().flatten().as_deref() == Some("true");
                    if self.system_notices {
                        for item in &items {
                            let n = &item.notification;
                            cx.show_system_notification(SystemNotification {
                                tag: n.id.to_string().into(),
                                title: format!("Taskmgr Lite · {}", n.level.label()).into(),
                                body: n.message.clone().into(),
                                actions: vec![],
                            });
                        }
                    }
                    self.refresh(cx);
                    self.message(format!("收到 {} 条新提醒", items.len()), cx);
                    if mail::configured() {
                        self.send_mail(items, cx);
                    }
                } else if manual {
                    self.message("检查完成，暂无新提醒", cx);
                }
            }
            Err(error) => self.error(error, cx),
        }
    }

    fn refresh(&mut self, cx: &mut Cx) {
        match self.db.catalog() {
            Ok(data) => {
                self.todo_filters.retain_existing(&data);
                self.data = data;
                if !self.exists(self.page) {
                    self.page = self.page.section();
                    self.page_no = 0;
                }
                self.load_page(cx);
            }
            Err(e) => self.error(e, cx),
        }
    }

    fn exists(&self, page: Page) -> bool {
        match page {
            Page::Todo(id) => self.data.todo(id).is_some(),
            Page::Unit(id) => self.data.unit(id).is_some(),
            Page::Project(id) => self.data.project(id).is_some(),
            _ => true,
        }
    }

    fn load_page(&mut self, cx: &mut Cx) {
        match self.page {
            Page::Unit(id) => match self.db.logs(id, self.page_no) {
                Ok(logs) => self.logs = logs,
                Err(e) => self.error(e, cx),
            },
            Page::Notifications => {
                match self.db.notifications(self.read_filter, self.level_filter, self.page_no) {
                    Ok((total, items)) => {
                        self.notification_total = total;
                        self.page_no = self.page_no.min(total.saturating_sub(1) / PAGE_SIZE);
                        self.notifications = items;
                    }
                    Err(e) => self.error(e, cx),
                }
            }
            _ => (),
        }
        cx.notify();
    }

    fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Cx) {
        if self.page != page {
            if self.history.len() >= 80 {
                self.history.remove(0);
            }
            self.history.push((self.page, self.page_no));
        }
        self.show(page, 0, window, cx);
    }

    fn show(&mut self, page: Page, number: usize, window: &mut Window, cx: &mut Cx) {
        self.close_dialog(window, cx);
        if page != self.page {
            self.reset_file_filters(window, cx);
        }
        self.page = page;
        self.page_no = number;
        self.cert_page = 0;
        self.scroll.set_offset(Default::default());
        self.load_page(cx);
    }

    fn back(&mut self, window: &mut Window, cx: &mut Cx) {
        if self.dialog.is_some() {
            self.close_dialog(window, cx);
            return;
        }
        while let Some((page, n)) = self.history.pop() {
            if self.exists(page) {
                self.show(page, n, window, cx);
                return;
            }
        }
        self.show(Page::Dashboard, 0, window, cx);
    }

    fn message(&mut self, message: impl Into<String>, cx: &mut Cx) {
        self.toast = Some((message.into(), false, Utc::now() + TimeDelta::seconds(4)));
        cx.notify();
    }

    fn error(&mut self, error: anyhow::Error, cx: &mut Cx) {
        let message = format!("{error:#}");
        if self.dialog.is_some() {
            self.dialog_error = Some(message);
        } else {
            self.toast = Some((message, true, Utc::now() + TimeDelta::seconds(10)));
        }
        cx.notify();
    }

    fn modify(&mut self, result: Result<()>, cx: &mut Cx) -> bool {
        match result {
            Ok(()) => {
                self.refresh(cx);
                true
            }
            Err(error) => {
                self.error(error, cx);
                false
            }
        }
    }

    fn pref(&mut self, key: &str, value: &str, cx: &mut Cx) {
        if let Err(e) = self.db.set_preference(key, value) {
            self.error(e, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
