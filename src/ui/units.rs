use super::*;
use gpui_kit::component::text::TextView;
use std::cmp::Reverse;

#[derive(Clone, Copy, Default, PartialEq)]
enum Sort {
    #[default]
    Created,
    Updated,
    Priority,
    Target,
}

#[derive(Default)]
pub(super) struct Filters {
    pub status: Option<Status>,
    pub deadline: Option<bool>,
    kind: Option<Kind>,
    priority: Option<Priority>,
    project: Option<Option<Id>>,
    tag: Option<String>,
    sort: Sort,
    ascending: bool,
}

impl Filters {
    fn matches(&self, u: &Unit, query: &str, now: Instant) -> bool {
        self.kind.is_none_or(|v| v == u.kind)
            && self.status.is_none_or(|v| v == u.status)
            && self.priority.is_none_or(|v| v == u.priority)
            && self.project.is_none_or(|id| id == u.project_id)
            && self.tag.as_ref().is_none_or(|t| u.tags.contains(t))
            && self
                .deadline
                .is_none_or(|expired| u.alert(now).is_some_and(|a| (a == Alert::Expired) == expired))
            && (query.is_empty()
                || u.title.to_lowercase().contains(query)
                || u.description.to_lowercase().contains(query)
                || u.tags.iter().any(|t| t.to_lowercase().contains(query)))
    }

    fn list<'a>(&self, data: &'a Catalog, query: &str, now: Instant) -> Vec<&'a Unit> {
        let query = query.trim().to_lowercase();
        let mut results: Vec<_> = data.units.iter().filter(|u| self.matches(u, &query, now)).collect();
        match self.sort {
            Sort::Created => results.sort_by_key(|u| Reverse(u.created_at)),
            Sort::Updated => results.sort_by_key(|u| Reverse(u.updated_at)),
            Sort::Priority => results.sort_by_key(|u| Reverse(u.priority)),
            Sort::Target => results.sort_by_key(|u| (u.target_time.is_none(), Reverse(u.target_time))),
        }
        if self.ascending {
            results.reverse();
            if self.sort == Sort::Target {
                results.sort_by_key(|u| u.target_time.is_none());
            }
        }
        results
    }
}

pub(super) fn options<T: Copy>(
    all: &str,
    items: &[T],
    label: fn(T) -> &'static str,
) -> Vec<(Option<T>, String)> {
    std::iter::once((None, all.to_owned()))
        .chain(items.iter().map(|&item| (Some(item), label(item).to_owned())))
        .collect()
}

pub(super) fn search(id: &'static str, input: &Field, hint: &'static str) -> Input {
    Input::new(input).id(id).aria_label(hint).prefix(I::Search).cleanable(true)
}

pub(super) fn markdown(id: Id, description: &str) -> Div {
    panel().p_5().gap_3().child(title("描述")).child(markdown_body(format!("description-{id}"), description))
}

pub(super) fn markdown_body(id: impl Into<ElementId>, description: &str) -> impl IntoElement {
    TextView::markdown(id, description.to_owned())
        .selectable(true)
        .image_source(|_| gpui::ImageSource::from("icons/image.svg"))
        .on_link_click(|link, _, _, cx| {
            if link.starts_with("https://") || link.starts_with("http://") {
                cx.open_url(link);
            }
        })
}

impl Workspace {
    pub(super) fn reset_filters(&mut self, window: &mut Window, cx: &mut Cx) {
        self.filters = Filters::default();
        self.unit_search.update(cx, |state, cx| state.set_value("", window, cx));
        self.page_no = 0;
        cx.notify();
    }

    pub(super) fn create_unit_button(&self, cx: &Cx) -> Button {
        btn("create-unit", "创建单元")
            .icon(I::Plus)
            .primary()
            .on_click(cx.listener(|this, _, window, cx| this.edit_unit(None, Kind::TimeDown, window, cx)))
    }

    fn filter_row(&self, cx: &Cx) -> Div {
        let f = &self.filters;
        let mut projects = vec![(None, "所有项目".into()), (Some(None), "未分配".into())];
        projects.extend(
            self.data
                .projects
                .iter()
                .map(|p| (Some(Some(p.id)), p.title.chars().take(20).collect::<String>())),
        );
        let selected = projects
            .iter()
            .find(|(k, _)| *k == f.project)
            .map(|(_, name)| name.as_str())
            .unwrap_or("所有项目")
            .chars()
            .take(9)
            .collect::<String>();
        let tags = self.data.units.iter().flat_map(|u| &u.tags).collect::<std::collections::BTreeSet<_>>();
        let sorts = [
            (Sort::Created, "创建时间"),
            (Sort::Updated, "更新时间"),
            (Sort::Priority, "优先级"),
            (Sort::Target, "截止时间"),
        ];
        let sort_title = sorts.iter().find(|(k, _)| *k == f.sort).unwrap().1;
        let mut controls = row()
            .gap_2()
            .flex_wrap()
            .child(div().flex_1().min_w(dim(196.)).child(search(
                "unit-search",
                &self.unit_search,
                "搜索计时单元",
            )))
            .child(dropdown(
                "filter-kind",
                f.kind.map(Kind::label).unwrap_or("全部类型"),
                f.kind,
                options("全部类型", Kind::ALL, Kind::label),
                |v, k, _| {
                    v.filters.kind = k;
                    v.page_no = 0;
                },
                cx,
            ))
            .child(dropdown(
                "filter-status",
                f.status.map(Status::label).unwrap_or("全部状态"),
                f.status,
                options("全部状态", Status::ALL, Status::label),
                |v, k, _| {
                    v.filters.status = k;
                    v.page_no = 0;
                },
                cx,
            ))
            .child(dropdown(
                "filter-priority",
                f.priority.map(Priority::label).unwrap_or("全部优先级"),
                f.priority,
                options("全部优先级", Priority::ALL, Priority::label),
                |v, k, _| {
                    v.filters.priority = k;
                    v.page_no = 0;
                },
                cx,
            ))
            .child(dropdown(
                "filter-project",
                selected,
                f.project,
                projects,
                |v, k, _| {
                    v.filters.project = k;
                    v.page_no = 0;
                },
                cx,
            ));
        if !tags.is_empty() {
            let mut opts = vec![(None, "全部标签".into())];
            opts.extend(tags.into_iter().map(|t| (Some(t.clone()), t.clone())));
            controls = controls.child(dropdown(
                "filter-tag",
                f.tag.as_deref().unwrap_or("全部标签").chars().take(9).collect::<String>(),
                f.tag.clone(),
                opts,
                |v, k, _| {
                    v.filters.tag = k;
                    v.page_no = 0;
                },
                cx,
            ));
        }
        controls
            .child(dropdown(
                "sort",
                sort_title,
                f.sort,
                sorts.into_iter().map(|(k, l)| (k, l.into())).collect(),
                |v, k, _| {
                    v.filters.sort = k;
                    v.page_no = 0;
                },
                cx,
            ))
            .child(
                tool("order", if f.ascending { I::ArrowUp } else { I::ArrowDown }, "切换排序方向").on_click(
                    cx.listener(|this, _, _, cx| {
                        this.filters.ascending = !this.filters.ascending;
                        this.page_no = 0;
                        cx.notify();
                    }),
                ),
            )
            .when_some(f.deadline, |r, expired| {
                r.child(
                    btn("deadline-filter", if expired { "已超期 ×" } else { "七天内到期 ×" })
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.filters.deadline = None;
                            cx.notify();
                        })),
                )
            })
            .child(
                tool("reset-filter", I::RotateCw, "清空筛选")
                    .on_click(cx.listener(|this, _, w, cx| this.reset_filters(w, cx))),
            )
    }

    pub(super) fn units(&self, cx: &Cx) -> Div {
        let results = self.filters.list(&self.data, &self.unit_search.read(cx).value(), self.now);
        let total = results.len();
        let offset = self.page_index(total, false) * PAGE_SIZE;
        let items = results.into_iter().skip(offset).take(PAGE_SIZE);
        let mut switch = row().gap_1();
        for (name, tip, cards) in [(I::LayoutGrid, "卡片视图", true), (I::List, "列表视图", false)] {
            switch = switch.child(
                tool(if cards { "cards" } else { "list" }, name, tip).toggled(self.cards == cards).on_click(
                    cx.listener(move |view, _, _, cx| {
                        view.cards = cards;
                        view.pref("layout", if cards { "cards" } else { "list" }, cx);
                    }),
                ),
            );
        }
        let list = if total == 0 {
            panel().child(empty(I::Timer, "暂无匹配的计时单元", "创建新单元，或调整筛选条件。"))
        } else if self.cards {
            let columns = ((self.width / 293.) as u16).clamp(1, 5);
            div().grid().grid_cols(columns).gap_4().children(items.map(|unit| self.unit_card(unit, cx)))
        } else {
            panel().children(items.map(|unit| self.unit_row(unit, false, cx)))
        };
        col()
            .child(
                self.heading(format!("计时单元  {total}")).child(switch).child(self.create_unit_button(cx)),
            )
            .child(self.filter_row(cx))
            .child(list)
            .when(total > PAGE_SIZE, |e| e.child(self.pager(total, false, cx)))
    }

    fn tools(&self, u: &Unit, cx: &Cx) -> Div {
        let id = u.id;
        let kind = u.kind;
        row()
            .gap_1()
            .child(
                tool(format!("edit-{id}"), I::Pencil, "编辑单元")
                    .on_click(cx.listener(move |view, _, w, cx| view.edit_unit(Some(id), kind, w, cx))),
            )
            .child(
                tool(format!("delete-{id}"), I::Trash, "删除单元")
                    .on_click(cx.listener(move |view, _, w, cx| view.confirm(Confirm::Unit(id), w, cx))),
            )
    }

    pub(super) fn unit_row(&self, unit: &Unit, compact: bool, cx: &Cx) -> AnyElement {
        let id = unit.id;
        let color = unit_color(unit, self.now);
        let detail = unit.display(self.now);
        let project = matches!(self.page, Page::Project(_));
        let narrow = self.width < if compact { 740. } else { 665. };
        row()
            .id(format!("unit-row-{id}"))
            .test_support()
            .gap_3()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(rgb(LINE))
            .hover(|s| s.bg(rgb(LIGHT)))
            .child(
                row()
                    .id(format!("open-row-{id}"))
                    .cursor_pointer()
                    .gap_3()
                    .flex_1()
                    .child(tile(kind_icon(unit.kind), color_code(&unit.color).unwrap_or(color)))
                    .child(
                        col()
                            .flex_1()
                            .gap_1()
                            .child(label(unit.title.clone()).font_weight(FontWeight::MEDIUM))
                            .child(muted(if narrow {
                                detail.clone()
                            } else {
                                format!("{} · {}", unit.kind.label(), unit.status.label())
                            })),
                    )
                    .when(!compact && !narrow, |e| {
                        e.child(badge(unit.priority.label(), priority_color(unit.priority)))
                    })
                    .when(!narrow, |e| {
                        e.child(label(detail).text_color(rgb(color)).text_right().w(dim(if compact {
                            153.
                        } else {
                            205.
                        })))
                    })
                    .on_click(cx.listener(move |this, _, w, cx| this.navigate(Page::Unit(id), w, cx))),
            )
            .when(project, |r| {
                r.child(
                    tool(format!("remove-{id}"), I::Link2Off, "从项目移除").on_click(
                        cx.listener(move |this, _, w, cx| this.confirm(Confirm::Detach(id), w, cx)),
                    ),
                )
            })
            .when(!project && !compact, |r| r.child(self.tools(unit, cx)))
            .into_any_element()
    }

    fn step_buttons(&self, unit: &Unit, detail: bool, cx: &Cx) -> Div {
        let id = unit.id;
        let mut buttons = row().gap_2().flex_wrap();
        for (icon, op, title, action) in
            [(I::Minus, Change::Down, "减少", "down"), (I::Plus, Change::Up, "增加", "up")]
        {
            buttons = buttons.child(
                Button::new(format!("{action}-{id}"))
                    .icon(icon)
                    .accessibility_label(title)
                    .tooltip(format!("{} {}", title, unit.step))
                    .when(detail, |b| b.label(unit.step.normalize().to_string()))
                    .when(!detail, |b| b.small())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let result = this.db.change(id, op, "");
                        if this.modify(result, cx) {
                            this.scan(false, cx);
                        }
                    })),
            );
        }
        buttons.when(detail, |e| {
            e.child(
                btn("set-value", "设值与备注")
                    .icon(I::Pencil)
                    .on_click(cx.listener(move |this, _, w, cx| this.set_value(id, w, cx))),
            )
        })
    }

    fn unit_card(&self, u: &Unit, cx: &Cx) -> AnyElement {
        let id = u.id;
        let color = unit_color(u, self.now);
        let accent = color_code(&u.color).unwrap_or(color);
        let mut content = col()
            .id(format!("open-card-{id}"))
            .test_support()
            .cursor_pointer()
            .flex_1()
            .gap_2()
            .on_click(cx.listener(move |view, _, window, cx| view.navigate(Page::Unit(id), window, cx)))
            .child(
                row()
                    .gap_2()
                    .child(icon(kind_icon(u.kind), accent, 17.))
                    .child(muted(u.kind.label()))
                    .child(spacer())
                    .child(badge(u.status.label(), status_color(u.status))),
            )
            .child(title(u.title.clone()).mt_1());
        let mut meta = Vec::new();
        if let Some(p) = u.project_id.and_then(|id| self.data.project(id)) {
            meta.push(p.title.clone());
        }
        meta.extend(u.tags.iter().take(3).map(|s| format!("#{s}")));
        let caption = self.caption(u);
        content = content
            .child(muted(if meta.is_empty() { "未分配项目".into() } else { meta.join("  ") }))
            .child(
                label(u.display(self.now))
                    .text_color(rgb(color))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(dim(20.))
                    .mt_2(),
            )
            .when_some(u.progress(self.now), |v, ratio| v.child(bar(ratio, color)))
            .child(muted(caption));
        panel()
            .id(format!("card-{id}"))
            .test_support()
            .border_t(dim(3.))
            .border_color(rgb(LINE))
            .hover(|s| s.border_color(rgb(accent)))
            .p_4()
            .gap_4()
            .child(content)
            .child(
                row()
                    .gap_2()
                    .child(badge(u.priority.label(), priority_color(u.priority)))
                    .child(spacer())
                    .when(u.kind.is_count(), |r| r.child(self.step_buttons(u, false, cx)))
                    .child(self.tools(u, cx)),
            )
            .into_any_element()
    }

    fn caption(&self, u: &Unit) -> String {
        let progress = u.progress(self.now).map(|r| format!("  ·  {:.0}%", 100. * r)).unwrap_or_default();
        match u.kind {
            Kind::TimeDown => {
                u.target_time.map(|t| format!("截止 {}{progress}", time::format(t))).unwrap_or_default()
            }
            Kind::TimeUp => u.start_time.map(|t| format!("开始于 {}", time::format(t))).unwrap_or_default(),
            Kind::CountDown => {
                let Some(left) = u.target_value.and_then(|n| n.checked_sub(u.value())) else {
                    return String::new();
                };
                let text = if left < Decimal::ZERO { "超出" } else { "还剩" };
                format!("{text} {} {}{progress}", left.abs().normalize(), u.unit_label)
            }
            Kind::CountUp => format!("每次变更 {} {}", u.step.normalize(), u.unit_label),
        }
    }

    fn information(&self, u: &Unit, cx: &Cx) -> Div {
        let id = u.id;
        let mut states = row().gap_1().flex_wrap();
        for &state in Status::ALL {
            states = states.child(
                btn(format!("status-{}", state.key()), state.label())
                    .small()
                    .when(state == u.status, |b| b.primary())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let result = v.db.set_status(id, state);
                        if v.modify(result, cx) {
                            v.scan(false, cx);
                        }
                    })),
            );
        }
        let project = u.project_id.and_then(|id| self.data.project(id));
        let mut info = panel().p_5().gap_3().child(title("单元信息")).child(states);
        if let Some(p) = project {
            let pid = p.id;
            info = info.child(
                row()
                    .id("owner-project")
                    .gap_2()
                    .cursor_pointer()
                    .text_color(rgb(BLUE))
                    .child(icon(I::Folder, BLUE, 16.))
                    .child(label(p.title.clone()))
                    .on_click(cx.listener(move |this, _, w, cx| this.navigate(Page::Project(pid), w, cx))),
            );
        } else {
            info = info.child(muted("未分配项目"));
        }
        let thresholds = match u.kind {
            Kind::TimeDown => format_thresholds(&u.remind_before_days, "剩余 ≤", "天"),
            Kind::TimeUp => format_thresholds(&u.remind_after_days, "持续 ≥", "天"),
            _ => format_thresholds(&u.remind_on_values, "达到", &u.unit_label),
        };
        info = info
            .child(div().text_size(dim(13.)).text_color(rgb(SUB)).child(thresholds))
            .child(muted(format!("创建于 {}", time::precise(u.created_at))))
            .child(muted(format!("更新于 {}", time::precise(u.updated_at))));
        if !u.tags.is_empty() {
            info = info.child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .children(u.tags.iter().map(|tag| badge(format!("#{tag}"), BLUE).max_w(dim(230.)))),
            );
        }
        info
    }

    pub(super) fn unit_detail(&self, id: Id, cx: &Cx) -> Div {
        let Some(u) = self.data.unit(id) else {
            return col().child("单元已删除");
        };
        let color = unit_color(u, self.now);
        let mut counter = panel()
            .p_5()
            .gap_4()
            .child(
                row()
                    .gap_2()
                    .child(icon(kind_icon(u.kind), color, 20.))
                    .child(label(u.kind.label()))
                    .child(spacer())
                    .child(badge(u.priority.label(), priority_color(u.priority))),
            )
            .child(
                col()
                    .items_center()
                    .gap_3()
                    .py_3()
                    .child(
                        div()
                            .text_size(dim(if self.width < 580. { 23. } else { 32. }))
                            .text_center()
                            .text_color(rgb(color))
                            .font_weight(FontWeight::BOLD)
                            .child(u.display(self.now)),
                    )
                    .when_some(u.progress(self.now), |v, value| v.child(bar(value, color)))
                    .child(div().text_color(rgb(SUB)).text_size(dim(13.)).child(self.caption(u))),
            );
        if u.kind.is_count() {
            counter = counter.child(self.step_buttons(u, true, cx).justify_center());
        }
        let info = self.information(u, cx);
        let summary = if self.width > 870. {
            div().flex().gap_4().child(counter.flex_1()).child(info.w(dim(335.)))
        } else {
            col().gap_4().child(counter).child(info)
        };
        col()
            .child(self.heading(u.title.clone()).child(self.tools(u, cx)))
            .child(summary)
            .when(!u.description.is_empty(), |v| v.child(markdown(id, &u.description)))
            .when(!u.kind.is_count(), |v| v.child(self.todo_panel(Some(Owner::Unit(id)), cx)))
            .when(u.kind.is_count(), |v| v.child(self.log_table(cx)))
            .child(self.attachment_panel(Some(Owner::Unit(id)), cx))
    }

    fn log_table(&self, cx: &Cx) -> Div {
        let (count, items) = &self.logs;
        let mut list = panel()
            .child(row().px_5().py_4().gap_2().child(title("操作记录")).child(muted(count.to_string())));
        if items.is_empty() {
            return list.child(muted("暂无操作记录").px_5().pb_4());
        }
        for entry in items {
            let positive = entry.delta > Decimal::ZERO;
            let delta = format!("{}{}", if positive { "+" } else { "" }, entry.delta.normalize());
            let flow = format!("{}  →  {}", entry.value_before.normalize(), entry.value_after.normalize());
            list = list.child(
                row()
                    .gap_3()
                    .flex_wrap()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .px_5()
                    .py_3()
                    .child(muted(time::precise(entry.operated_at)).w(dim(155.)))
                    .child(badge(delta, if positive { GREEN } else { RED }))
                    .child(label(flow).min_w(dim(100.)))
                    .child(div().min_w_0().text_color(rgb(SUB)).child(entry.note.clone())),
            );
        }
        list.when(*count > PAGE_SIZE, |v| v.child(self.pager(*count, false, cx)))
    }
}

fn format_thresholds<T: std::fmt::Display>(values: &[T], prefix: &str, unit: &str) -> String {
    if values.is_empty() {
        return "未设置提醒阈值".into();
    }
    let text = values.iter().map(ToString::to_string).collect::<Vec<_>>().join("、");
    format!("{prefix} {text} {unit} 时提醒")
}
