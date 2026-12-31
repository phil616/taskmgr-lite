use super::*;
use files::FileAction;
use gpui_kit::component::{
    FocusTrapElement as _,
    checkbox::Checkbox,
    date_picker::{DatePicker, DatePickerEvent, DatePickerState},
    time_field::TimePrecision,
};
use std::collections::HashSet;

mod edit;
mod todo;
use edit::hint;
use todo::TodoForm;

pub(super) enum Dialog {
    Todo(Box<TodoForm>),
    Unit(Box<UnitForm>),
    Project(Box<ProjectForm>),
    Value { id: Id, change: Change, value: Field, note: Field },
    Choose { target: Target, search: Field, selected: HashSet<Id> },
    Confirm(Confirm),
    Certificate(Id),
    Import { backup: Box<Backup>, name: String, strategy: Strategy },
    Path { action: FileAction, path: Field },
    Replace { action: FileAction, path: PathBuf },
}

#[derive(Clone, Copy)]
pub(super) enum Target {
    Todos(Owner),
    Units(Id),
    Files(Owner),
}

#[derive(Clone, Copy)]
pub(super) enum Confirm {
    Todo(Id),
    Unit(Id),
    Project(Id),
    Detach(Id),
    File(Id),
    Unlink(Id, Owner),
    Notification(Id),
}

pub(super) struct UnitForm {
    original: Option<Unit>,
    kind: Kind,
    title: Field,
    description: Entity<TextareaState>,
    priority: Priority,
    status: Status,
    project: Option<Id>,
    tags: Field,
    color: Field,
    date: Field,
    picker: Entity<DatePickerState>,
    display: DisplayUnit,
    current: Field,
    target: Field,
    step: Field,
    unit_label: Field,
    allow_exceed: bool,
    before: Field,
    after: Field,
    values: Field,
}

pub(super) struct ProjectForm {
    original: Option<Project>,
    title: Field,
    description: Entity<TextareaState>,
    color: Field,
    icon: Field,
    order: Field,
    status: Status,
}

fn read(input: &Field, cx: &App) -> String {
    input.read(cx).value().trim().to_string()
}

fn textarea(text: &str, window: &mut Window, cx: &mut App) -> Entity<TextareaState> {
    cx.new(|cx| {
        TextareaState::new(window, cx)
            .rows(3)
            .placeholder("支持 Markdown 格式")
            .default_value(text.to_owned())
    })
}

fn split_list(input: &str) -> impl Iterator<Item = &str> {
    input.split([',', '，', '、', ';', '；', '\n']).map(str::trim).filter(|s| !s.is_empty())
}

fn numbers<T: std::str::FromStr>(input: &Field, cx: &App) -> Result<Vec<T>> {
    split_list(&read(input, cx))
        .map(|s| s.parse().map_err(|_| anyhow::anyhow!("提醒阈值「{s}」无效")))
        .collect()
}

fn join<T: ToString>(items: &[T]) -> String {
    items.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

fn color(input: &Field, cx: &App) -> Result<String> {
    let color = read(input, cx);
    if color.is_empty() {
        return Ok(color);
    }
    let code = color_code(&color).context("请填写六位十六进制颜色，如 #305FDB")?;
    Ok(format!("#{code:06X}"))
}

fn amount(input: &Field, label: &str, cx: &App) -> Result<Decimal> {
    Decimal::from_str_exact(&read(input, cx)).with_context(|| format!("{label}必须是有效的数值"))
}

fn named(name: &'static str, element: impl IntoElement) -> Div {
    col()
        .gap(dim(6.))
        .flex_1()
        .min_w_0()
        .child(label(name).text_size(dim(13.)).font_weight(FontWeight::MEDIUM).text_color(rgb(SUB)))
        .child(element)
}

fn input(id: &'static str, name: &'static str, field: &Field) -> Div {
    named(name, Input::new(field).id(id).aria_label(name))
}

fn identity(text: &str, window: &mut Window, cx: &mut Cx) -> Field {
    field(text.to_string(), "请输入标题", window, cx)
}

fn description(value: &Entity<TextareaState>) -> Div {
    named("描述", Textarea::new(value).aria_label("描述").h(dim(88.)))
}

fn time_picker(date: &Field, window: &mut Window, cx: &mut Cx) -> Entity<DatePickerState> {
    let initial = read(date, cx).parse::<jiff::civil::DateTime>().ok();
    let picker = cx.new(|cx| {
        let mut state = DatePickerState::new(window, cx)
            .time_precision(TimePrecision::Second)
            .time_zone(jiff::tz::TimeZone::fixed(jiff::tz::offset(8)))
            .date_formatter(|_| "打开日历");
        if let Some(initial) = initial {
            state.set_date_time(initial, window, cx);
        }
        state
    });
    let text = date.clone();
    cx.subscribe_in(&picker, window, move |_, _, ev: &DatePickerEvent, window, cx| {
        let DatePickerEvent::Change(value) = ev;
        if let Some(value) = value.start() {
            let formatted = value.strftime("%Y-%m-%d %H:%M:%S").to_string();
            text.update(cx, |state, cx| state.set_value(formatted, window, cx));
        }
    })
    .detach();
    let calendar = picker.clone();
    cx.subscribe_in(date, window, move |_, text, ev: &InputEvent, window, cx| {
        if matches!(ev, InputEvent::Blur)
            && let Ok(t) = time::parse(&text.read(cx).value())
            && let Ok(civil) = time::precise(t).parse::<jiff::civil::DateTime>()
        {
            calendar.update(cx, |state, cx| state.set_date_time(civil, window, cx));
        }
    })
    .detach();
    picker
}

impl Workspace {
    pub(super) fn open_dialog(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Cx) {
        self.dialog_error = None;
        self.toast = None;
        let initial = match &dialog {
            Dialog::Todo(f) => Some(&f.title),
            Dialog::Unit(f) => Some(&f.title),
            Dialog::Project(f) => Some(&f.title),
            Dialog::Value { value, .. } => Some(value),
            Dialog::Choose { search, .. } => Some(search),
            Dialog::Path { path, .. } => Some(path),
            _ => None,
        };
        if let Some(initial) = initial {
            initial.update(cx, |s, cx| s.focus(window, cx));
        } else {
            self.dialog_focus.focus(window, cx);
        }
        self.dialog = Some(dialog);
        cx.notify();
    }

    pub(super) fn close_dialog(&mut self, window: &mut Window, cx: &mut Cx) {
        self.dialog = None;
        self.dialog_error = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn confirm(&mut self, confirm: Confirm, window: &mut Window, cx: &mut Cx) {
        self.open_dialog(Dialog::Confirm(confirm), window, cx);
    }

    pub(super) fn edit_unit(&mut self, original: Option<Id>, kind: Kind, window: &mut Window, cx: &mut Cx) {
        let unit = if let Some(id) = original {
            let Some(unit) = self.data.unit(id) else {
                return self.error(anyhow::anyhow!("单元已被移除"), cx);
            };
            unit.clone()
        } else {
            let mut unit = Unit::new("", kind);
            if let Page::Project(id) = self.page {
                unit.project_id = Some(id);
            }
            unit
        };
        let date = unit.reference_time().map(time::precise).unwrap_or_default();
        let date = field(date, "YYYY-MM-DD HH:MM:SS", window, cx);
        let picker = time_picker(&date, window, cx);
        let form = UnitForm {
            original: original.map(|_| unit.clone()),
            kind,
            title: identity(&unit.title, window, cx),
            description: textarea(&unit.description, window, cx),
            priority: unit.priority,
            status: unit.status,
            project: unit.project_id,
            tags: field(join(&unit.tags), "用逗号分隔多个标签", window, cx),
            color: field(unit.color.clone(), "#305FDB", window, cx),
            date,
            picker,
            display: unit.display_unit,
            current: field(unit.value().to_string(), "0", window, cx),
            target: field(
                unit.target_value.map(|v| v.to_string()).unwrap_or_default(),
                "例如 100",
                window,
                cx,
            ),
            step: field(unit.step.to_string(), "1", window, cx),
            unit_label: field(unit.unit_label, "次、台、GB", window, cx),
            allow_exceed: unit.allow_exceed,
            before: field(join(&unit.remind_before_days), "例如 30, 7, 1", window, cx),
            after: field(join(&unit.remind_after_days), "例如 30, 90, 180", window, cx),
            values: field(join(&unit.remind_on_values), "例如 25, 50, 100", window, cx),
        };
        self.open_dialog(Dialog::Unit(Box::new(form)), window, cx);
    }

    pub(super) fn edit_project(&mut self, original: Option<Id>, window: &mut Window, cx: &mut Cx) {
        let project = if let Some(id) = original {
            let Some(project) = self.data.project(id) else {
                return self.error(anyhow::anyhow!("项目已被移除"), cx);
            };
            project.clone()
        } else {
            Project::new("")
        };
        let form = ProjectForm {
            original: original.map(|_| project.clone()),
            title: identity(&project.title, window, cx),
            description: textarea(&project.description, window, cx),
            color: field(project.color, "#305FDB", window, cx),
            icon: field(project.icon, "mdi-folder", window, cx),
            order: field(project.sort_order.to_string(), "0", window, cx),
            status: project.status,
        };
        self.open_dialog(Dialog::Project(Box::new(form)), window, cx);
    }

    pub(super) fn set_value(&mut self, id: Id, window: &mut Window, cx: &mut Cx) {
        let Some(unit) = self.data.unit(id) else {
            return;
        };
        let value = field(unit.value().to_string(), "请输入数值", window, cx);
        let note = field("", "本次操作的备注，可选", window, cx);
        self.open_dialog(Dialog::Value { id, change: Change::Set(unit.value()), value, note }, window, cx);
    }

    pub(super) fn choose_units(&mut self, id: Id, window: &mut Window, cx: &mut Cx) {
        self.choose(Target::Units(id), window, cx);
    }

    pub(super) fn choose(&mut self, target: Target, window: &mut Window, cx: &mut Cx) {
        let search = field("", "搜索要添加的内容", window, cx);
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        self.open_dialog(Dialog::Choose { target, search, selected: HashSet::new() }, window, cx);
    }
}

impl Workspace {
    fn chooser(&self, target: Target, search: &Field, selected: &HashSet<Id>, cx: &Cx) -> Div {
        let q = read(search, cx).to_lowercase();
        let mut list = col().gap_3().child(units::search("choose-search", search, "搜索可关联的内容")).child(
            hint(match target {
                Target::Todos(Owner::Project(_)) => "选中的待办会移入此项目，原有计时关联保持不变。",
                Target::Todos(Owner::Unit(_)) => "选中的待办会改用此计时单元，所属项目保持不变。",
                Target::Units(_) => "已归属其他项目的单元会移入当前项目。",
                Target::Files(_) => "同一份证书可以关联到多个项目和单元。",
            }),
        );
        let items: Vec<_> = match target {
            Target::Todos(owner) => self
                .data
                .todos
                .iter()
                .filter(|t| !t.belongs_to(owner) && t.matches(&q))
                .map(|t| {
                    let detail = match owner {
                        Owner::Project(_) => t
                            .project_id
                            .and_then(|id| self.data.project(id))
                            .map(|p| p.title.as_str())
                            .unwrap_or("未分配项目"),
                        Owner::Unit(_) => t
                            .unit_id
                            .and_then(|id| self.data.unit(id))
                            .map(|u| u.title.as_str())
                            .unwrap_or("未关联计时单元"),
                    };
                    (t.id, t.title.as_str(), detail)
                })
                .collect(),
            Target::Units(project) => self
                .data
                .units
                .iter()
                .filter(|u| {
                    u.project_id != Some(project)
                        && (u.title.to_lowercase().contains(&q)
                            || u.tags.iter().any(|tag| tag.to_lowercase().contains(&q)))
                })
                .map(|u| {
                    (
                        u.id,
                        u.title.as_str(),
                        u.project_id
                            .and_then(|id| self.data.project(id))
                            .map(|p| p.title.as_str())
                            .unwrap_or("未分配"),
                    )
                })
                .collect(),
            Target::Files(owner) => self
                .data
                .attachments
                .iter()
                .filter(|a| !self.data.linked(a.id, owner) && self.file_matches(a, None, &q))
                .map(|a| {
                    (
                        a.id,
                        a.filename.as_str(),
                        self.data
                            .certificates
                            .iter()
                            .find(|c| c.attachment_id == a.id)
                            .map(Certificate::name)
                            .unwrap_or(""),
                    )
                })
                .collect(),
        };
        list = list.child(muted(format!("已选 {} 项 · 找到 {} 项", selected.len(), items.len())));
        if items.is_empty() {
            return list.child(empty(I::Search, "没有可选内容", "请调整搜索条件，或先创建要关联的内容。"));
        }
        list.children(items.into_iter().map(|(id, name, detail)| {
            col()
                .p_3()
                .gap_1()
                .border_1()
                .border_color(rgb(LINE))
                .rounded_md()
                .child(
                    Checkbox::new(format!("select-{id}"))
                        .checked(selected.contains(&id))
                        .label(name.to_owned())
                        .on_click(cx.listener(move |this, &checked, _, cx| {
                            if let Some(Dialog::Choose { selected, .. }) = &mut this.dialog {
                                if checked {
                                    selected.insert(id);
                                } else {
                                    selected.remove(&id);
                                }
                                cx.notify();
                            }
                        })),
                )
                .child(muted(detail.to_owned()).ml_6())
        }))
    }

    fn confirmation(&self, confirm: Confirm) -> (&'static str, &'static str, Div) {
        let unit = |id| self.data.unit(id).map(|u| u.title.clone()).unwrap_or_default();
        let file = |id| {
            self.data.attachments.iter().find(|a| a.id == id).map(|a| a.filename.clone()).unwrap_or_default()
        };
        let (heading, action, name, detail) = match confirm {
            Confirm::Todo(id) => (
                "删除待办",
                "删除",
                self.data.todo(id).map(|t| t.title.clone()).unwrap_or_default(),
                "将永久删除此待办及其描述。关联的项目和计时单元会保留。",
            ),
            Confirm::Unit(id) => (
                "删除单元",
                "删除",
                unit(id),
                "将同时删除该单元的数值记录和通知。待办会解除计时关联，证书文件会保留。",
            ),
            Confirm::Project(id) => (
                "删除项目",
                "删除",
                self.data.project(id).map(|p| p.title.clone()).unwrap_or_default(),
                "项目里的待办和单元将变为未分配，待办的计时关联和证书文件会保留。",
            ),
            Confirm::Detach(id) => ("移出项目", "移出", unit(id), "该单元会保留在计时单元列表中。"),
            Confirm::File(id) => (
                "删除证书文件",
                "删除",
                file(id),
                "将删除原始文件、文件内的全部证书及其所有关联。已创建的倒计时会保留。",
            ),
            Confirm::Unlink(id, _) => {
                ("解除证书关联", "解除关联", file(id), "原始文件和其他关联仍可在证书管理中查看。")
            }
            Confirm::Notification(id) => (
                "删除通知",
                "删除",
                self.notifications.iter().find(|n| n.id == id).map(|n| n.message.clone()).unwrap_or_default(),
                "此操作无法撤销。",
            ),
        };
        (
            heading,
            action,
            col().gap_3().child(div().font_weight(FontWeight::MEDIUM).child(name)).child(hint(detail)),
        )
    }

    pub(super) fn modal(&self, dialog: &Dialog, window: &Window, cx: &Cx) -> Div {
        let (name, action, body) = match dialog {
            Dialog::Todo(f) => {
                (if f.original.is_some() { "编辑待办" } else { "新建待办" }, "保存", self.todo_form(f, cx))
            }
            Dialog::Unit(f) => {
                (if f.original.is_some() { "编辑单元" } else { "创建单元" }, "保存", self.unit_form(f, cx))
            }
            Dialog::Project(f) => {
                (if f.original.is_some() { "编辑项目" } else { "创建项目" }, "保存", self.project_form(f, cx))
            }
            Dialog::Value { id, change, value, note } => {
                ("调整数值", "保存", self.value_form(*id, *change, value, note, cx))
            }
            Dialog::Choose { target, search, selected } => (
                match target {
                    Target::Todos(_) => "添加已有待办",
                    Target::Units(_) => "添加已有单元",
                    Target::Files(_) => "关联已有证书",
                },
                "添加",
                self.chooser(*target, search, selected, cx),
            ),
            Dialog::Certificate(id) => ("证书详情", "", self.certificate_details(*id, cx)),
            Dialog::Confirm(c) => self.confirmation(*c),
            Dialog::Import { backup, name, strategy } => (
                "导入备份",
                strategy.label(),
                col().gap_4().child(title(name.clone())).child(backup.summary()).child(match strategy {
                    Strategy::Merge => hint("同一 ID 的记录将使用备份中的数据，本地其他记录会保留。"),
                    Strategy::Overwrite => {
                        hint("本地所有项目、待办、单元、记录、通知和证书将被备份内容替换。此操作无法撤销。")
                            .text_color(rgb(RED))
                    }
                }),
            ),
            Dialog::Path { action, path } => (
                action.title(),
                "确定",
                col()
                    .gap_4()
                    .child(hint("系统文件选择器不可用，请直接填写完整的本地文件路径。"))
                    .child(input("file-path", "文件路径", path)),
            ),
            Dialog::Replace { path, .. } => (
                "覆盖已有文件",
                "替换文件",
                col()
                    .gap_3()
                    .child(path.display().to_string())
                    .child(hint("该文件已存在，替换后原有内容将丢失。")),
            ),
        };
        let danger = matches!(
            dialog,
            Dialog::Confirm(
                Confirm::Todo(_)
                    | Confirm::Unit(_)
                    | Confirm::Project(_)
                    | Confirm::File(_)
                    | Confirm::Notification(_)
            ) | Dialog::Import { strategy: Strategy::Overwrite, .. }
                | Dialog::Replace { .. }
        );
        let width: f32 = if matches!(dialog, Dialog::Unit(_) | Dialog::Todo(_) | Dialog::Certificate(_)) {
            640.
        } else {
            510.
        };
        let available = f32::from(window.viewport_size().width) * 100. / self.zoom as f32;
        let dialog = panel()
            .w(dim(width.min(available - 24.)))
            .max_h(dim(self.height - 24.))
            .shadow_xl()
            .child(
                row()
                    .px_5()
                    .py_3()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .flex_shrink_0()
                    .child(title(name))
                    .child(spacer())
                    .child(
                        tool("close-dialog", I::X, "关闭")
                            .on_click(cx.listener(|this, _, w, cx| this.close_dialog(w, cx))),
                    ),
            )
            .child(div().min_h_0().id("dialog-body").overflow_y_scrollbar().child(body.p_5()))
            .when_some(self.dialog_error.as_ref(), |v, err| {
                v.child(
                    div()
                        .mx_5()
                        .mb_2()
                        .text_size(dim(13.))
                        .text_color(rgb(RED))
                        .line_clamp(3)
                        .child(err.clone()),
                )
            })
            .child(
                row()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .px_5()
                    .py_3()
                    .flex_shrink_0()
                    .gap_2()
                    .justify_end()
                    .child(
                        btn("cancel-dialog", if action.is_empty() { "关闭" } else { "取消" })
                            .on_click(cx.listener(|this, _, w, cx| this.close_dialog(w, cx))),
                    )
                    .when(!action.is_empty(), |r| {
                        r.child(
                            btn("submit-dialog", action)
                                .map(|b| if danger { b.danger() } else { b.primary() })
                                .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
                        )
                    }),
            )
            .focus_trap("dialog", &self.dialog_focus);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui::rgba(0x10182c66))
            .flex()
            .justify_center()
            .items_center()
            .child(dialog)
    }

    pub(super) fn submit(&mut self, window: &mut Window, cx: &mut Cx) {
        if let Err(error) = self.commit_dialog(window, cx) {
            self.error(error, cx);
        }
    }

    fn commit_dialog(&mut self, window: &mut Window, cx: &mut Cx) -> Result<()> {
        let Some(dialog) = self.dialog.as_ref() else {
            return Ok(());
        };
        let mut scan = false;
        let mut open = None;
        let success = match dialog {
            Dialog::Todo(f) => {
                let (item, timer) = f.finish(cx)?;
                self.db.save_todo(&item, f.original.as_ref(), timer)?;
                scan = timer.is_some();
                if f.original.is_none() {
                    self.page_no = 0;
                    if !matches!(self.page, Page::Project(id) if item.project_id == Some(id))
                        && !matches!(self.page, Page::Unit(id) if item.unit_id == Some(id))
                    {
                        open = Some(Page::Todo(item.id));
                    }
                }
                "待办已保存".into()
            }
            Dialog::Unit(f) => {
                let u = f.finish(cx)?;
                self.db.save_unit(&u, f.original.as_ref())?;
                if f.original.is_none() && !matches!(self.page, Page::Project(id) if Some(id)==u.project_id) {
                    open = Some(Page::Unit(u.id));
                }
                scan = true;
                "单元已保存".into()
            }
            Dialog::Project(f) => {
                let p = f.finish(cx)?;
                self.db.save_project(&p, f.original.as_ref())?;
                if f.original.is_none() {
                    open = Some(Page::Project(p.id));
                }
                "项目已保存".into()
            }
            Dialog::Value { id, change, value, note } => {
                let change = match change {
                    Change::Set(_) => Change::Set(amount(value, "新数值", cx)?),
                    other => *other,
                };
                self.db.change(*id, change, &read(note, cx))?;
                self.page_no = 0;
                scan = true;
                "数值已更新".into()
            }
            Dialog::Confirm(confirm) => {
                match *confirm {
                    Confirm::Todo(id) => self.db.delete_todo(id)?,
                    Confirm::Unit(id) => self.db.delete_unit(id)?,
                    Confirm::Project(id) => self.db.delete_project(id)?,
                    Confirm::Detach(id) => self.db.assign(&[id], None)?,
                    Confirm::File(id) => self.db.delete_file(id)?,
                    Confirm::Unlink(id, owner) => self.db.unlink(id, owner)?,
                    Confirm::Notification(id) => self.db.delete_notification(id)?,
                }
                if matches!(confirm, Confirm::Detach(_) | Confirm::Unlink(..)) {
                    "已解除关联".into()
                } else {
                    "已删除".into()
                }
            }
            Dialog::Choose { target, selected, .. } => {
                ensure!(!selected.is_empty(), "请至少选择一项");
                let ids: Vec<_> = selected.iter().copied().collect();
                match target {
                    Target::Todos(owner) => self.db.assign_todos(&ids, *owner)?,
                    Target::Units(project) => {
                        self.db.assign(&ids, Some(*project))?;
                        self.page_no = 0;
                    }
                    Target::Files(owner) => {
                        self.db.link_files(&ids, *owner)?;
                        self.reset_file_filters(window, cx);
                    }
                }
                format!("已添加 {} 项", ids.len())
            }
            Dialog::Certificate(_) => {
                self.close_dialog(window, cx);
                return Ok(());
            }
            Dialog::Import { .. } => {
                self.restore_backup(window, cx);
                return Ok(());
            }
            Dialog::Path { action, path } => {
                let action = *action;
                let path = read(path, cx);
                ensure!(!path.is_empty(), "请填写文件路径");
                self.select_file(action, path.into(), window, cx);
                return Ok(());
            }
            Dialog::Replace { action, path } => {
                self.process_file(*action, path.clone(), window, cx);
                return Ok(());
            }
        };
        self.close_dialog(window, cx);
        self.refresh(cx);
        if let Some(page) = open {
            self.navigate(page, window, cx);
        }
        self.message(success, cx);
        if scan {
            self.scan(false, cx);
        }
        Ok(())
    }
}
