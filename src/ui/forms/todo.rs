use super::*;
use gpui_kit::component::{
    IndexPath,
    select::{SearchableVec, Select, SelectItem, SelectState},
};

#[derive(Clone)]
struct Choice(Id, SharedString);

impl SelectItem for Choice {
    type Value = Id;

    fn title(&self) -> SharedString {
        self.1.clone()
    }

    fn value(&self) -> &Id {
        &self.0
    }
}

type Selector = Entity<SelectState<SearchableVec<Choice>>>;

fn selector(items: Vec<Choice>, current: Option<Id>, window: &mut Window, cx: &mut Cx) -> Selector {
    let initial = items.iter().position(|item| Some(item.0) == current).map(IndexPath::new);
    cx.new(|cx| SelectState::new(SearchableVec::new(items), initial, window, cx).searchable(true))
}

#[derive(PartialEq, Clone, Copy)]
enum Timing {
    None,
    Existing,
    Deadline,
    Duration,
}

struct DateEntry {
    field: Field,
    picker: Entity<DatePickerState>,
}

impl DateEntry {
    fn new(initial: &str, window: &mut Window, cx: &mut Cx) -> Self {
        let field = field(initial.to_owned(), "YYYY-MM-DD HH:MM:SS", window, cx);
        let picker = time_picker(&field, window, cx);
        Self { field, picker }
    }

    fn value(&self, cx: &App) -> Result<Instant> {
        time::parse(&read(&self.field, cx))
    }
}

pub(in crate::ui) struct TodoForm {
    pub(super) original: Option<Todo>,
    pub(super) title: Field,
    description: Entity<TextareaState>,
    preview: bool,
    project: Selector,
    timing: Timing,
    timer: Selector,
    deadline: DateEntry,
    start: DateEntry,
}

impl TodoForm {
    pub(super) fn finish(&self, cx: &App) -> Result<(Todo, Option<(Kind, Instant)>)> {
        let mut t = self.original.clone().unwrap_or_else(|| Todo::new(""));
        t.title = read(&self.title, cx);
        t.description = self.description.read(cx).value().to_string();
        t.project_id = self.project.read(cx).selected_value().copied();
        t.unit_id = None;
        t.validate()?;
        let timer = match self.timing {
            Timing::None => None,
            Timing::Existing => {
                t.unit_id = Some(*self.timer.read(cx).selected_value().context("请选择要关联的计时单元")?);
                None
            }
            Timing::Deadline => Some((Kind::TimeDown, self.deadline.value(cx)?)),
            Timing::Duration => Some((Kind::TimeUp, self.start.value(cx)?)),
        };
        Ok((t, timer))
    }
}

impl Workspace {
    pub(in crate::ui) fn edit_todo(&mut self, id: Option<Id>, window: &mut Window, cx: &mut Cx) {
        let t = if let Some(id) = id {
            let Some(t) = self.data.todo(id) else {
                return self.error(anyhow::anyhow!("待办已被移除"), cx);
            };
            t.clone()
        } else {
            let mut item = Todo::new("");
            (item.project_id, item.unit_id) = self.todo_defaults();
            item
        };
        let projects = self.data.projects.iter().map(|p| Choice(p.id, p.title.clone().into())).collect();
        let timers = self
            .data
            .units
            .iter()
            .filter(|u| !u.kind.is_count())
            .map(|u| {
                let when = u.reference_time().map(time::format).unwrap_or_else(|| "未设置时间".into());
                let kind = if u.kind == Kind::TimeDown { "截止" } else { "开始" };
                Choice(u.id, format!("{}　·　{kind} {when}　·　{}", u.title, u.status.label()).into())
            })
            .collect();
        let form = TodoForm {
            title: identity(&t.title, window, cx),
            description: textarea(&t.description, window, cx),
            preview: false,
            project: selector(projects, t.project_id, window, cx),
            timing: if t.unit_id.is_some() { Timing::Existing } else { Timing::None },
            timer: selector(timers, t.unit_id, window, cx),
            deadline: DateEntry::new("", window, cx),
            start: DateEntry::new(&time::precise(Utc::now()), window, cx),
            original: id.map(|_| t),
        };
        self.open_dialog(Dialog::Todo(Box::new(form)), window, cx);
    }

    pub(super) fn todo_form(&self, f: &TodoForm, cx: &Cx) -> Div {
        let has_timers = self.data.units.iter().any(|u| !u.kind.is_count());
        let modes = [
            (Timing::None, "todo-none", "不计时"),
            (Timing::Existing, "todo-existing", "关联已有"),
            (Timing::Deadline, "todo-deadline", "设置截止"),
            (Timing::Duration, "todo-duration", "记录时长"),
        ];
        let choices = div().grid().grid_cols(if self.width < 440. { 2 } else { 4 }).gap_2().children(
            modes.map(|(mode, id, text)| {
                btn(id, text)
                    .when(mode == f.timing, |b| b.primary())
                    .disabled(mode == Timing::Existing && !has_timers)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Dialog::Todo(f)) = &mut this.dialog {
                            f.timing = mode;
                            this.dialog_error = None;
                            cx.notify();
                        }
                    }))
            }),
        );
        let mut form = col()
            .gap_4()
            // Select binds Ctrl/Cmd+Enter to its own Confirm action before
            // the workspace's key-down handler can see it.
            .capture_action(cx.listener(|this, action: &gpui_kit::base::actions::Confirm, w, cx| {
                if action.secondary {
                    this.submit(w, cx);
                    cx.stop_propagation();
                } else {
                    cx.propagate();
                }
            }))
            .child(input("todo-title", "待办标题", &f.title))
            .child(named(
                "所属项目 · 可选",
                Select::new(&f.project)
                    .id("todo-project")
                    .accessibility_label("所属项目")
                    .placeholder("未分配项目")
                    .search_placeholder("搜索项目")
                    .highlight_matches(true)
                    .cleanable(true)
                    .disabled(self.data.projects.is_empty())
                    .menu_max_h(dim(210.)),
            ))
            .child(named("计时方式", choices));
        form = match f.timing {
            Timing::None => form,
            Timing::Existing => form
                .child(
                    Select::new(&f.timer)
                        .id("todo-timer")
                        .accessibility_label("关联计时单元")
                        .placeholder("选择时间倒计时或时间正计时")
                        .search_placeholder("搜索计时单元或日期")
                        .highlight_matches(true)
                        .menu_max_h(dim(225.)),
                )
                .child(hint("时间跟随所选单元。完成待办不会停止计时或关闭单元提醒。")),
            Timing::Deadline | Timing::Duration => {
                let down = f.timing == Timing::Deadline;
                let date = if down { &f.deadline } else { &f.start };
                form.child(named(
                    if down { "截止时间 · 北京时间" } else { "开始时间 · 北京时间" },
                    edit::date_controls("todo-date", &date.field, &date.picker, down, cx),
                ))
                .child(hint("保存时会新建同名计时单元，可到单元详情调整时间和提醒。"))
            }
        };
        let mut editor = col().gap_2().child(
            row()
                .gap_2()
                .child(label("描述 · Markdown").text_size(dim(13.)).text_color(rgb(SUB)))
                .child(spacer())
                .child(
                    btn("todo-preview", if f.preview { "继续编辑" } else { "预览" })
                        .small()
                        .ghost()
                        .icon(if f.preview { I::Pencil } else { I::Eye })
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(Dialog::Todo(f)) = &mut this.dialog {
                                f.preview = !f.preview;
                                cx.notify();
                            }
                        })),
                ),
        );
        if f.preview {
            let content = f.description.read(cx).value();
            editor = editor.child(panel().min_h(dim(144.)).p_3().when_else(
                content.trim().is_empty(),
                |v| v.child(muted("尚未填写描述")),
                |v| v.child(units::markdown_body("todo-preview-body", &content)),
            ));
        } else {
            editor = editor.child(
                div()
                    .id("todo-description")
                    .test_support()
                    .child(Textarea::new(&f.description).aria_label("待办描述").h(dim(144.))),
            );
        }
        form.child(editor)
    }
}
