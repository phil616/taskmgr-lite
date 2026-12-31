use super::*;
use forms::Target;
use gpui_kit::component::checkbox::Checkbox;

#[derive(Clone, Copy, Default, PartialEq)]
enum Tab {
    #[default]
    All,
    Open,
    Today,
    Overdue,
    Done,
}

const TABS: [(Tab, &str, &str); 5] = [
    (Tab::All, "todos-all", "全部"),
    (Tab::Open, "todos-open", "未完成"),
    (Tab::Today, "todos-today", "今天截止"),
    (Tab::Overdue, "todos-overdue", "已超期"),
    (Tab::Done, "todos-done", "已完成"),
];

#[derive(Default)]
pub(super) struct TodoFilters {
    tab: Tab,
    // None = all projects, Some(None) = unassigned.
    project: Option<Option<Id>>,
    unit: Option<Id>,
}

impl TodoFilters {
    pub(super) fn retain_existing(&mut self, data: &Catalog) {
        if self.project.flatten().is_some_and(|id| data.project(id).is_none()) {
            self.project = None;
        }
        if self.unit.is_some_and(|id| data.unit(id).is_none()) {
            self.unit = None;
        }
    }

    // The project, timer and text filters scope both the counts and the list.
    fn list<'a>(&self, data: &'a Catalog, query: &str, now: Instant) -> (Vec<&'a Todo>, [usize; 5]) {
        let query = query.trim().to_lowercase();
        let today = time::date(now);
        let mut counts = [0; 5];
        let mut matches = Vec::new();
        for t in &data.todos {
            if self.project.is_some_and(|p| t.project_id != p)
                || self.unit.is_some_and(|id| t.unit_id != Some(id))
                || !t.matches(&query)
            {
                continue;
            }
            let open = t.completed_at.is_none();
            let deadline = t
                .unit_id
                .and_then(|id| data.unit(id))
                .filter(|u| u.kind == Kind::TimeDown && open)
                .and_then(|u| u.target_time);
            for (i, (tab, _, _)) in TABS.iter().enumerate() {
                let include = match tab {
                    Tab::All => true,
                    Tab::Open => open,
                    Tab::Today => deadline.is_some_and(|d| time::date(d) == today),
                    Tab::Overdue => deadline.is_some_and(|d| d <= now),
                    Tab::Done => !open,
                };
                if include {
                    counts[i] += 1;
                    if *tab == self.tab {
                        matches.push(t);
                    }
                }
            }
        }
        (matches, counts)
    }
}

fn timing_text(t: &Todo, u: &Unit, now: Instant) -> (String, u32) {
    let done = t.completed_at.is_some();
    let display = |d: TimeDelta| time::duration(d.num_seconds().abs().max(1), u.display_unit);
    match t.timing(u, now) {
        Some(TodoTiming::Deadline { remaining, .. }) if done => {
            if remaining < TimeDelta::zero() {
                (format!("超期 {} 完成", display(remaining)), MUTED)
            } else {
                ("按时完成".into(), GREEN)
            }
        }
        Some(TodoTiming::Deadline { remaining, .. }) if remaining <= TimeDelta::zero() => {
            if remaining == TimeDelta::zero() {
                ("已到期".into(), RED)
            } else {
                (format!("已超期 {}", display(remaining)), RED)
            }
        }
        Some(TodoTiming::Deadline { remaining, .. }) => (
            format!("还剩 {}", display(remaining)),
            if remaining <= TimeDelta::days(1) { ORANGE } else { BLUE },
        ),
        Some(TodoTiming::Duration { elapsed, .. }) if elapsed < TimeDelta::zero() => {
            if done {
                ("开始前已完成".into(), MUTED)
            } else {
                (format!("距开始 {}", display(elapsed)), VIOLET)
            }
        }
        Some(TodoTiming::Duration { elapsed, .. }) => {
            let label = if done { "用时" } else { "已持续" };
            (
                format!("{label} {}", time::duration(elapsed.num_seconds(), u.display_unit)),
                if done { GREEN } else { VIOLET },
            )
        }
        None => (u.display(now), MUTED),
    }
}

fn reference_label(u: &Unit) -> String {
    let caption = if u.kind == Kind::TimeDown { "截止" } else { "开始" };
    u.reference_time()
        .map(|t| format!("{caption} {}", time::format(t)))
        .unwrap_or_else(|| format!("未设置{caption}时间"))
}

impl Workspace {
    pub(super) fn todo_defaults(&self) -> (Option<Id>, Option<Id>) {
        match self.page {
            Page::Project(id) => (Some(id), None),
            Page::Unit(id) => self
                .data
                .unit(id)
                .map(|u| (u.project_id, (!u.kind.is_count()).then_some(id)))
                .unwrap_or_default(),
            Page::Todos => (self.todo_filters.project.flatten(), self.todo_filters.unit),
            Page::Todo(id) => (self.data.todo(id).and_then(|t| t.project_id), None),
            _ => (None, None),
        }
    }

    pub(super) fn reset_todo_filters(&mut self, window: &mut Window, cx: &mut Cx) {
        self.todo_filters = TodoFilters::default();
        self.todo_search.update(cx, |s, cx| s.set_value("", window, cx));
        self.page_no = 0;
        cx.notify();
    }

    fn show_todos(&mut self, scope: Option<Owner>, window: &mut Window, cx: &mut Cx) {
        self.reset_todo_filters(window, cx);
        match scope {
            Some(Owner::Project(id)) => self.todo_filters.project = Some(Some(id)),
            Some(Owner::Unit(id)) => self.todo_filters.unit = Some(id),
            None => (),
        }
        self.navigate(Page::Todos, window, cx);
    }

    pub(super) fn new_todo_button(&self, cx: &Cx) -> Button {
        btn("create-todo", "新建待办")
            .icon(I::Plus)
            .on_click(cx.listener(|this, _, w, cx| this.edit_todo(None, w, cx)))
    }

    fn todo_controls(&self, counts: [usize; 5], cx: &Cx) -> Div {
        let current = self.todo_filters.project;
        let mut projects = vec![(None, "所有项目".into()), (Some(None), "未分配项目".into())];
        projects.extend(
            self.data
                .projects
                .iter()
                .map(|p| (Some(Some(p.id)), p.title.chars().take(24).collect::<String>())),
        );
        let selected = projects
            .iter()
            .find(|(p, _)| *p == current)
            .map(|(_, name)| name.chars().take(10).collect::<String>())
            .unwrap_or_default();
        let timer = self.todo_filters.unit.and_then(|id| self.data.unit(id));
        col()
            .gap_3()
            .child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .child(div().flex_1().min_w(dim(190.)).max_w(dim(460.)).child(units::search(
                        "todo-search",
                        &self.todo_search,
                        "搜索待办标题或描述",
                    )))
                    .child(dropdown(
                        "todo-filter-project",
                        selected,
                        current,
                        projects,
                        |this, value, _| {
                            this.todo_filters.project = value;
                            this.page_no = 0;
                        },
                        cx,
                    ))
                    .when_some(timer, |r, u| {
                        let name = u.title.chars().take(12).collect::<String>();
                        r.child(
                            btn("todo-clear-unit", format!("{name} ×"))
                                .icon(kind_icon(u.kind))
                                .tooltip("取消计时单元筛选")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.todo_filters.unit = None;
                                    this.page_no = 0;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        tool("reset-todos", I::RotateCw, "清空筛选")
                            .on_click(cx.listener(|this, _, w, cx| this.reset_todo_filters(w, cx))),
                    ),
            )
            .child(row().gap_2().flex_wrap().children(TABS.into_iter().enumerate().map(
                |(i, (tab, id, name))| {
                    btn(id, format!("{name}  {}", counts[i]))
                        .small()
                        .when(self.todo_filters.tab == tab, |b| b.primary())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.todo_filters.tab = tab;
                            this.page_no = 0;
                            cx.notify();
                        }))
                },
            )))
    }

    pub(super) fn todos(&self, cx: &Cx) -> Div {
        let (items, counts) =
            self.todo_filters.list(&self.data, &self.todo_search.read(cx).value(), self.now);
        let n = items.len();
        let offset = self.page_index(n, false) * PAGE_SIZE;
        let mut list = panel();
        if n == 0 {
            list = list.child(if self.data.todos.is_empty() {
                empty(
                    I::ListTodo,
                    "还没有待办",
                    "填写标题即可新建。项目、计时单元和 Markdown 描述都可以稍后添加。",
                )
            } else {
                empty(I::Search, "暂无匹配的待办", "请选择其他状态或调整搜索条件。").child(
                    btn("clear-empty-todos", "清空筛选")
                        .small()
                        .link()
                        .on_click(cx.listener(|this, _, w, cx| this.reset_todo_filters(w, cx))),
                )
            });
        } else {
            list = list.child(
                row()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .child(icon(I::ListChecks, GREEN, 18.))
                    .child(
                        label(format!("已完成 {} / {} 项", counts[4], counts[0]))
                            .text_size(dim(13.))
                            .text_color(rgb(SUB)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .max_w(dim(180.))
                            .child(bar(counts[4] as f32 / counts[0] as f32, GREEN)),
                    )
                    .child(spacer())
                    .when(self.width >= 560., |r| {
                        r.child(muted(match self.todo_filters.tab {
                            Tab::All => "未完成优先 · 按截止时间排列",
                            Tab::Done => "最近完成的排在前面",
                            _ => "按截止时间排列",
                        }))
                    }),
            );
            list =
                list.children(items.into_iter().skip(offset).take(PAGE_SIZE).map(|t| self.todo_row(t, cx)));
        }
        col()
            .child(self.heading("待办事项").child(self.new_todo_button(cx).primary()))
            .child(self.todo_controls(counts, cx))
            .child(list)
            .when(n > PAGE_SIZE, |v| v.child(self.pager(n, false, cx)))
    }

    fn toggle_todo(&mut self, id: Id, completed: bool, cx: &mut Cx) {
        let Some(original) = self.data.todo(id) else { return };
        let mut next = original.clone();
        next.completed_at = completed.then(Utc::now);
        let result = self.db.save_todo(&next, Some(original), None);
        self.modify(result, cx);
    }

    fn todo_tools(&self, id: Id, cx: &Cx) -> Div {
        row()
            .gap_1()
            .flex_shrink_0()
            .child(
                tool(format!("edit-todo-{id}"), I::Pencil, "编辑待办")
                    .on_click(cx.listener(move |this, _, w, cx| this.edit_todo(Some(id), w, cx))),
            )
            .child(
                tool(format!("delete-todo-{id}"), I::Trash, "删除待办")
                    .on_click(cx.listener(move |this, _, w, cx| this.confirm(Confirm::Todo(id), w, cx))),
            )
    }

    fn todo_row(&self, t: &Todo, cx: &Cx) -> AnyElement {
        let id = t.id;
        let done = t.completed_at.is_some();
        let narrow = self.width < if self.page == Page::Dashboard { 980. } else { 630. };
        let unit = t.unit_id.and_then(|id| self.data.unit(id));
        let mut details = Vec::new();
        if !matches!(self.page, Page::Project(_)) {
            details.push(
                t.project_id
                    .and_then(|id| self.data.project(id))
                    .map(|p| p.title.clone())
                    .unwrap_or_else(|| "未分配项目".into()),
            );
        }
        if let Some(u) = unit {
            details.push(reference_label(u));
        } else if let Some(stamp) = t.completed_at {
            details.push(format!("完成于 {}", time::format(stamp)));
        }
        let clock = unit.map(|u| timing_text(t, u, self.now));
        let mut line = col()
            .gap_1()
            .flex_1()
            .child(
                row()
                    .gap_2()
                    .child(
                        label(t.title.clone())
                            .font_weight(FontWeight::MEDIUM)
                            .when(done, |v| v.line_through().text_color(rgb(MUTED))),
                    )
                    .when(!t.description.is_empty(), |r| r.child(icon(I::TextAlignStart, MUTED, 14.))),
            )
            .when(!details.is_empty(), |c| c.child(muted(details.join("　·　"))));
        if narrow && let Some((text, color)) = &clock {
            line = line.child(muted(text.clone()).text_color(rgb(*color)));
        }
        row()
            .id(format!("todo-row-{id}"))
            .test_support()
            .px_4()
            .py_3()
            .gap_3()
            .border_t_1()
            .border_color(rgb(LINE))
            .hover(|s| s.bg(rgb(LIGHT)))
            .child(
                Checkbox::new(format!("toggle-todo-{id}"))
                    .checked(done)
                    .tooltip(if done { "重新打开" } else { "标为完成" })
                    .accessibility_label(format!("{} {}", if done { "重新打开" } else { "完成" }, t.title))
                    .on_click(cx.listener(move |this, &value, _, cx| this.toggle_todo(id, value, cx))),
            )
            .child(
                row()
                    .id(format!("open-todo-{id}"))
                    .test_support()
                    .gap_2()
                    .flex_1()
                    .cursor_pointer()
                    .child(line)
                    .on_click(cx.listener(move |this, _, w, cx| this.navigate(Page::Todo(id), w, cx))),
            )
            .when_some(unit.filter(|_| self.page == Page::Todos && self.width >= 820.), |r, u| {
                let uid = u.id;
                r.child(
                    row()
                        .id(format!("todo-clock-{id}"))
                        .test_support()
                        .w(dim(182.))
                        .gap_2()
                        .cursor_pointer()
                        .text_size(dim(13.))
                        .text_color(rgb(SUB))
                        .hover(|s| s.text_color(rgb(BLUE)))
                        .child(icon(kind_icon(u.kind), kind_color(u.kind), 15.))
                        .child(label(u.title.clone()))
                        .on_click(cx.listener(move |this, _, w, cx| this.navigate(Page::Unit(uid), w, cx))),
                )
            })
            .when_some(clock.filter(|_| !narrow), |r, (text, color)| {
                r.child(
                    row().justify_end().when(self.page == Page::Todos, |v| v.w(dim(185.))).child(
                        badge(text, color).max_w(dim(if self.page == Page::Todos { 185. } else { 218. })),
                    ),
                )
            })
            .when(self.page == Page::Todos, |r| r.child(self.todo_tools(id, cx)))
            .into_any_element()
    }

    /// Projects and timers show a short checklist. "查看全部" opens the full
    /// filtered list so its pagination never competes with logs or files.
    pub(super) fn todo_panel(&self, owner: Option<Owner>, cx: &Cx) -> Div {
        let scoped = self.data.todos.iter().filter(|t| owner.is_none_or(|target| t.belongs_to(target)));
        let (done, total) = self.data.todo_progress(owner);
        let dashboard = owner.is_none();
        let mut result = panel().child(
            row()
                .px_4()
                .py_3()
                .gap_2()
                .flex_wrap()
                .child(icon(I::ListTodo, BLUE, 18.))
                .child(title(if dashboard { "待办清单" } else { "待办事项" }))
                .child(muted(if dashboard {
                    format!("{} 项未完成", total - done)
                } else {
                    format!("{done} / {total} 完成")
                }))
                .child(spacer())
                .when(total > 0, |r| {
                    r.child(
                        btn("show-todos", "查看全部")
                            .small()
                            .link()
                            .on_click(cx.listener(move |this, _, w, cx| this.show_todos(owner, w, cx))),
                    )
                })
                .when_some(owner, |r, target| {
                    r.child(btn("assign-todos", "添加已有待办").small().icon(I::Link2).on_click(
                        cx.listener(move |this, _, w, cx| this.choose(Target::Todos(target), w, cx)),
                    ))
                    .child(self.new_todo_button(cx).small().primary())
                }),
        );
        if total == 0 {
            return result.child(muted("还没有关联待办").px_4().pb_4());
        }
        if dashboard && done == total {
            return result.child(
                row()
                    .px_4()
                    .pb_4()
                    .gap_2()
                    .child(icon(I::CircleCheck, GREEN, 16.))
                    .child(muted("所有待办都已完成")),
            );
        }
        for item in scoped.filter(|t| !dashboard || t.completed_at.is_none()).take(4) {
            result = result.child(self.todo_row(item, cx));
        }
        result
    }

    pub(super) fn todo_detail(&self, id: Id, cx: &Cx) -> Div {
        let Some(t) = self.data.todo(id) else {
            return col().child("待办已删除");
        };
        let done = t.completed_at.is_some();
        let (status, color) = if done { ("已完成", GREEN) } else { ("未完成", BLUE) };
        let project = t.project_id.and_then(|id| self.data.project(id));
        let mut info = panel()
            .p_5()
            .gap_4()
            .child(
                row().flex_wrap().gap_3().child(badge(status, color)).child(spacer()).child(
                    btn("complete-todo", if done { "重新打开" } else { "标为完成" })
                        .icon(if done { I::RotateCcw } else { I::CircleCheck })
                        .when(!done, |b| b.primary())
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_todo(id, !done, cx))),
                ),
            )
            .child(
                div()
                    .text_size(dim(21.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_normal()
                    .child(t.title.clone()),
            );
        info = info.child(if let Some(p) = project {
            let pid = p.id;
            row()
                .id("todo-owner")
                .test_support()
                .gap_2()
                .cursor_pointer()
                .text_color(rgb(BLUE))
                .child(icon(projects::project_icon(&p.icon), color_code(&p.color).unwrap_or(BLUE), 17.))
                .child(label(p.title.clone()))
                .on_click(cx.listener(move |this, _, w, cx| this.navigate(Page::Project(pid), w, cx)))
                .into_any_element()
        } else {
            row().gap_2().child(icon(I::Folder, MUTED, 17.)).child(muted("未分配项目")).into_any_element()
        });
        info = info.child(
            row()
                .flex_wrap()
                .gap_3()
                .child(muted(format!("创建于 {}", time::precise(t.created_at))))
                .child(muted(format!("更新于 {}", time::precise(t.updated_at))))
                .when_some(t.completed_at, |r, stamp| {
                    r.child(muted(format!("完成于 {}", time::precise(stamp))).text_color(rgb(GREEN)))
                }),
        );
        let timer = if let Some(u) = t.unit_id.and_then(|id| self.data.unit(id)) {
            let unit_id = u.id;
            let (value, color) = timing_text(t, u, self.now);
            panel()
                .p_5()
                .gap_3()
                .child(
                    row()
                        .gap_2()
                        .flex_wrap()
                        .child(icon(kind_icon(u.kind), color, 18.))
                        .child(title(u.kind.label()))
                        .child(badge(u.status.label(), status_color(u.status)))
                        .child(spacer())
                        .child(
                            btn("todo-open-unit", "查看计时单元")
                                .link()
                                .small()
                                .icon(I::ArrowRight)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.navigate(Page::Unit(unit_id), w, cx)
                                })),
                        ),
                )
                .child(
                    div()
                        .text_size(dim(21.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(color))
                        .child(value),
                )
                .child(
                    row()
                        .gap_2()
                        .flex_wrap()
                        .child(label(reference_label(u)).text_color(rgb(SUB)))
                        .child(muted(format!("·  {}", u.title))),
                )
        } else {
            panel().px_5().py_3().child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(icon(I::Timer, MUTED, 18.))
                    .child(muted("未关联计时单元"))
                    .child(spacer())
                    .child(
                        btn("todo-set-timer", "设置计时")
                            .small()
                            .icon(I::Link2)
                            .on_click(cx.listener(move |this, _, w, cx| this.edit_todo(Some(id), w, cx))),
                    ),
            )
        };
        col()
            .child(self.heading("待办详情").child(self.todo_tools(id, cx)))
            .child(info)
            .child(timer)
            .when(!t.description.trim().is_empty(), |v| v.child(units::markdown(id, &t.description)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadlines_follow_beijing_midnight_and_ignore_completed_items() -> Result<()> {
        let mut db = Store::in_memory()?;
        let now = time::parse("2026-12-31T15:59:59Z")?;
        let midnight = now + TimeDelta::seconds(1);
        let p = Project::new("跨年");
        db.save_project(&p, None)?;
        let mut next = Todo::new("跨年发布");
        next.project_id = Some(p.id);
        next.description = "**Release**".into();
        db.save_todo(&next, None, Some((Kind::TimeDown, midnight)))?;
        let old = Todo::new("本日到期");
        db.save_todo(&old, None, Some((Kind::TimeDown, now)))?;
        let mut done = Todo::new("完成");
        done.completed_at = Some(now);
        db.save_todo(&done, None, Some((Kind::TimeDown, now)))?;
        db.save_todo(&Todo::new("正计时"), None, Some((Kind::TimeUp, now)))?;
        let data = db.catalog()?;
        let mut filters = TodoFilters { tab: Tab::Today, ..Default::default() };
        let (items, counts) = filters.list(&data, "", now);
        assert_eq!(counts, [4, 3, 1, 1, 1]);
        assert_eq!(items, [data.todo(old.id).unwrap()]);
        let (items, counts) = filters.list(&data, "", midnight);
        assert_eq!(counts, [4, 3, 1, 2, 1]);
        assert_eq!(items, [data.todo(next.id).unwrap()]);
        filters.project = Some(None);
        filters.tab = Tab::Overdue;
        assert_eq!(filters.list(&data, "", midnight).0, [data.todo(old.id).unwrap()]);
        filters.project = Some(Some(p.id));
        assert_eq!(filters.list(&data, "  release  ", midnight).0, [data.todo(next.id).unwrap()]);
        let unit = data.todo(next.id).unwrap().unit_id.unwrap();
        filters.unit = Some(unit);
        db.delete_unit(unit)?;
        db.delete_project(p.id)?;
        let changed = db.catalog()?;
        filters.retain_existing(&changed);
        assert!(filters.unit.is_none() && filters.project.is_none());
        assert_eq!(filters.list(&changed, "", midnight).1, [4, 3, 0, 1, 1]);
        Ok(())
    }

    #[test]
    fn time_labels_handle_missing_dates_future_starts_and_completed_deadlines() -> Result<()> {
        let now = time::parse("2027-01-02 09:00")?;
        let mut clock = Unit::new("发布", Kind::TimeUp);
        let mut task = Todo::new("检查");
        task.unit_id = Some(clock.id);
        assert_eq!(timing_text(&task, &clock, now).0, "未设开始时间");
        clock.start_time = Some(now + TimeDelta::hours(1));
        assert_eq!(timing_text(&task, &clock, now).0, "距开始 1 小时");
        task.completed_at = Some(now);
        assert_eq!(timing_text(&task, &clock, now).0, "开始前已完成");
        clock.start_time = Some(now - TimeDelta::minutes(45));
        assert_eq!(timing_text(&task, &clock, now + TimeDelta::hours(1)).0, "用时 45 分钟");
        let mut deadline = Unit::new("截止", Kind::TimeDown);
        task.unit_id = Some(deadline.id);
        deadline.target_time = Some(now);
        assert_eq!(timing_text(&task, &deadline, now + TimeDelta::days(1)).0, "按时完成");
        deadline.target_time = Some(now - TimeDelta::seconds(15));
        assert_eq!(timing_text(&task, &deadline, now).0, "超期 15 秒 完成");
        Ok(())
    }
}
