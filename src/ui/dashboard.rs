use super::*;

impl Workspace {
    pub(super) fn dashboard(&self, cx: &Cx) -> Div {
        let stats = Summary::of(&self.data.units, self.now);
        let mut metrics = div().grid().grid_cols(if self.width >= 730. { 4 } else { 2 }).gap_3();
        for (index, (text, number, name, color)) in [
            ("活跃单元", stats.active, I::Timer, BLUE),
            ("七天内到期", stats.expiring, I::CalendarClock, ORANGE),
            ("已超期", stats.expired, I::CircleAlert, RED),
            ("未读通知", self.data.unread, I::Bell, VIOLET),
        ]
        .into_iter()
        .enumerate()
        {
            metrics = metrics.child(
                panel()
                    .id(("metric", index))
                    .cursor_pointer()
                    .p_4()
                    .hover(|s| s.border_color(rgb(color)))
                    .child(
                        row()
                            .gap_2()
                            .child(
                                col()
                                    .flex_1()
                                    .gap_1()
                                    .child(label(text).text_size(dim(13.)).text_color(rgb(SUB)))
                                    .child(
                                        label(number.to_string())
                                            .font_weight(FontWeight::BOLD)
                                            .text_size(dim(28.)),
                                    ),
                            )
                            .when(self.width > 360., |e| e.child(tile(name, color))),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if index == 3 {
                            this.read_filter = Some(false);
                            this.level_filter = None;
                            this.navigate(Page::Notifications, window, cx);
                        } else {
                            this.reset_filters(window, cx);
                            this.filters.status = Some(Status::Active);
                            this.filters.deadline = match index {
                                1 => Some(false),
                                2 => Some(true),
                                _ => None,
                            };
                            this.navigate(Page::Units, window, cx);
                        }
                    })),
            );
        }
        let mut alerts: Vec<_> = self.data.units.iter().filter(|u| u.alert(self.now).is_some()).collect();
        alerts.sort_by_key(|u| u.target_time);
        let recent_limit = (7_usize.saturating_sub(alerts.len())).clamp(3, 6);
        let mut urgent = panel().child(
            row()
                .px_5()
                .py_4()
                .gap_2()
                .child(icon(I::AlarmClock, ORANGE, 19.))
                .child(title("到期提醒"))
                .when(!alerts.is_empty(), |r| r.child(badge(alerts.len().to_string(), ORANGE)))
                .child(spacer())
                .child(self.link("all-alerts", "全部单元", Page::Units, cx)),
        );
        if alerts.is_empty() {
            urgent = urgent.child(empty(
                I::CalendarCheck,
                "近期没有到期任务",
                "七天内到期和已超期的活跃单元会显示在这里。",
            ));
        }
        for unit in alerts.into_iter().take(6) {
            let id = unit.id;
            let color = unit_color(unit, self.now);
            let deadline = unit.target_time.unwrap();
            let caption = if deadline <= self.now {
                format!("已超期 {}", time::duration((self.now - deadline).num_seconds(), DisplayUnit::Days))
            } else {
                format!("还剩 {}", unit.display(self.now))
            };
            urgent = urgent.child(
                row()
                    .id(format!("alert-{id}"))
                    .gap_3()
                    .px_5()
                    .py_3()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(LIGHT)))
                    .child(div().w(dim(3.)).h(dim(33.)).rounded_full().bg(rgb(color)))
                    .child(
                        col()
                            .flex_1()
                            .gap_1()
                            .child(label(unit.title.clone()).font_weight(FontWeight::MEDIUM))
                            .child(muted(format!("{} · {}", time::format(deadline), caption))),
                    )
                    .child(badge(unit.alert(self.now).unwrap().label(), color))
                    .child(icon(I::ChevronRight, MUTED, 15.))
                    .on_click(cx.listener(move |view, _, w, cx| view.navigate(Page::Unit(id), w, cx))),
            );
        }
        let mut quick = panel().gap_3().p_5().child(title("快速创建"));
        for (kind, hint) in [
            (Kind::TimeDown, "追踪截止日期"),
            (Kind::TimeUp, "记录持续时间"),
            (Kind::CountDown, "跟进目标进度"),
            (Kind::CountUp, "累计次数或用量"),
        ] {
            let color = kind_color(kind);
            quick = quick.child(
                row()
                    .id(format!("quick-{}", kind.key()))
                    .test_support()
                    .gap_3()
                    .p_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(LIGHT)))
                    .child(tile(kind_icon(kind), color))
                    .child(
                        col()
                            .gap(dim(3.))
                            .flex_1()
                            .child(label(kind.label()).font_weight(FontWeight::MEDIUM))
                            .child(muted(hint)),
                    )
                    .child(icon(I::Plus, MUTED, 16.))
                    .on_click(cx.listener(move |this, _, w, cx| this.edit_unit(None, kind, w, cx))),
            );
        }
        let mut recent = panel().child(
            row().px_5().py_4().gap_2().child(icon(I::ListChecks, BLUE, 18.)).child(title("最近更新")),
        );
        let mut updates: Vec<_> = self.data.units.iter().collect();
        updates.sort_by_key(|u| std::cmp::Reverse(u.updated_at));
        if updates.is_empty() {
            recent = recent.child(
                empty(I::ListChecks, "还没有计时单元", "创建第一个单元，或导入已有备份。").child(
                    btn("welcome-import", "导入备份").small().link().on_click(cx.listener(
                        |this, _, w, cx| this.prompt_file(files::FileAction::Import(Strategy::Merge), w, cx),
                    )),
                ),
            );
        }
        for item in updates.into_iter().take(recent_limit) {
            recent = recent.child(self.unit_row(item, true, cx));
        }
        let left = col()
            .gap_5()
            .when(!self.data.todos.is_empty(), |v| v.child(self.todo_panel(None, cx)))
            .child(urgent)
            .child(recent);
        let mut projects =
            panel().p_5().gap_4().child(row().child(title("项目进度")).child(spacer()).child(self.link(
                "all-projects",
                "查看全部",
                Page::Projects,
                cx,
            )));
        let mut count = 0;
        for p in self.data.projects.iter().filter(|p| p.status == Status::Active).take(4) {
            count += 1;
            projects = projects.child(self.project_progress(p, cx));
        }
        if count == 0 {
            projects = projects
                .child(
                    div()
                        .text_size(dim(13.))
                        .text_color(rgb(MUTED))
                        .child("用项目归集相关单元，查看整体完成情况。"),
                )
                .child(
                    btn("quick-project", "创建项目")
                        .icon(I::FolderPlus)
                        .on_click(cx.listener(|this, _, w, cx| this.edit_project(None, w, cx))),
                );
        }
        let right = col().gap_5().child(quick).child(projects);
        let content = if self.width > 810. {
            div()
                .flex()
                .gap_5()
                .items_start()
                .child(left.flex_1())
                .child(right.w(dim((self.width * 0.32).clamp(264., 380.))))
        } else {
            col().gap_5().child(left).child(right)
        };
        col()
            .child(self.heading("仪表盘").child(self.new_todo_button(cx)).child(self.create_unit_button(cx)))
            .child(metrics)
            .child(content)
    }

    fn link(&self, id: &'static str, text: &'static str, page: Page, cx: &Cx) -> Button {
        btn(id, text).small().link().on_click(cx.listener(move |this, _, w, cx| {
            match page {
                Page::Units => this.reset_filters(w, cx),
                Page::Projects => {
                    this.project_status = None;
                    this.project_search.update(cx, |s, cx| s.set_value("", w, cx));
                }
                _ => (),
            }
            this.navigate(page, w, cx);
        }))
    }
}
