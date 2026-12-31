use super::*;
use units::{markdown, options, search};

pub(super) const STATES: &[Status] = &[Status::Active, Status::Completed, Status::Archived];

pub(super) fn project_icon(name: &str) -> I {
    match name.trim().trim_start_matches("mdi-") {
        "server" | "database" => I::Database,
        "web" | "earth" => I::Globe,
        "book" | "book-open" => I::BookOpen,
        "code" | "code-tags" => I::Code,
        "briefcase" => I::Briefcase,
        "shield" | "lock" => I::ShieldCheck,
        "rocket" => I::Rocket,
        "star" => I::Star,
        "home" => I::House,
        "flag" => I::Flag,
        "heart" => I::Heart,
        "target" => I::Target,
        _ => I::Folder,
    }
}

impl Workspace {
    fn project_stats(&self, p: &Project) -> Summary {
        Summary::of(self.data.units.iter().filter(|u| u.project_id == Some(p.id)), self.now)
    }

    pub(super) fn project_progress(&self, p: &Project, cx: &Cx) -> AnyElement {
        let id = p.id;
        let (done, total) = self.data.todo_progress(Some(Owner::Project(id)));
        let (kind, done, total) = if total > 0 {
            ("待办", done, total)
        } else {
            let stats = self.project_stats(p);
            ("单元", stats.completed, stats.total())
        };
        let color = color_code(&p.color).unwrap_or(BLUE);
        col()
            .id(format!("project-progress-{id}"))
            .gap_2()
            .cursor_pointer()
            .child(
                row()
                    .gap_2()
                    .child(icon(project_icon(&p.icon), color, 16.))
                    .child(label(p.title.clone()).flex_1())
                    .child(muted(format!("{kind} {done} / {total}"))),
            )
            .child(bar(done as f32 / total.max(1) as f32, color))
            .on_click(cx.listener(move |this, _, w, cx| this.navigate(Page::Project(id), w, cx)))
            .into_any_element()
    }

    fn project_tools(&self, id: Id, cx: &Cx) -> Div {
        row()
            .gap_1()
            .child(
                tool(format!("edit-project-{id}"), I::Pencil, "编辑项目")
                    .on_click(cx.listener(move |this, _, w, cx| this.edit_project(Some(id), w, cx))),
            )
            .child(
                tool(format!("delete-project-{id}"), I::Trash, "删除项目")
                    .on_click(cx.listener(move |this, _, w, cx| this.confirm(Confirm::Project(id), w, cx))),
            )
    }

    pub(super) fn projects(&self, cx: &Cx) -> Div {
        let query = self.project_search.read(cx).value().trim().to_lowercase();
        let projects: Vec<_> = self
            .data
            .projects
            .iter()
            .filter(|p| {
                self.project_status.is_none_or(|s| p.status == s)
                    && (p.title.to_lowercase().contains(&query)
                        || p.description.to_lowercase().contains(&query))
            })
            .collect();
        let count = projects.len();
        let mut grid = div().grid().grid_cols(((self.width / 312.) as u16).clamp(1, 4)).gap_4();
        for p in projects.into_iter().skip(self.page_index(count, false) * PAGE_SIZE).take(PAGE_SIZE) {
            let id = p.id;
            let summary = self.project_stats(p);
            let (done, total) = self.data.todo_progress(Some(Owner::Project(id)));
            let (caption, fraction) = if total > 0 {
                (
                    format!("待办 {done}/{total} · 单元 {}/{}", summary.completed, summary.total()),
                    done as f32 / total as f32,
                )
            } else {
                (
                    format!("活跃 {} · 单元完成 {}/{}", summary.active, summary.completed, summary.total()),
                    summary.completed as f32 / summary.total().max(1) as f32,
                )
            };
            let color = color_code(&p.color).unwrap_or(BLUE);
            let description = p
                .description
                .replace(['#', '*', '`', '>'], "")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let content =
                col()
                    .id(format!("open-project-{id}"))
                    .test_support()
                    .gap_3()
                    .cursor_pointer()
                    .child(
                        row()
                            .gap_3()
                            .child(tile(project_icon(&p.icon), color))
                            .child(title(p.title.clone()).flex_1())
                            .child(badge(p.status.label(), status_color(p.status))),
                    )
                    .child(div().text_size(dim(13.)).text_color(rgb(SUB)).h(dim(40.)).line_clamp(2).child(
                        if description.is_empty() { "暂无项目介绍".into() } else { description },
                    ))
                    .child(bar(fraction, color))
                    .on_click(cx.listener(move |this, _, w, cx| this.navigate(Page::Project(id), w, cx)));
            grid = grid.child(
                panel()
                    .id(format!("project-{id}"))
                    .p_5()
                    .gap_3()
                    .hover(|s| s.border_color(rgb(color)))
                    .child(content)
                    .child(row().gap_2().child(muted(caption).flex_1()).child(self.project_tools(id, cx))),
            );
        }
        col()
            .child(
                self.heading(format!("项目管理  {count}")).child(
                    btn("create-project", "创建项目")
                        .primary()
                        .icon(I::FolderPlus)
                        .on_click(cx.listener(|this, _, w, cx| this.edit_project(None, w, cx))),
                ),
            )
            .child(
                row()
                    .gap_3()
                    .child(div().flex_1().max_w(dim(380.)).child(search(
                        "project-search",
                        &self.project_search,
                        "搜索项目",
                    )))
                    .child(dropdown(
                        "project-status",
                        self.project_status.map(Status::label).unwrap_or("全部状态"),
                        self.project_status,
                        options("全部状态", STATES, Status::label),
                        |v, s, _| {
                            v.project_status = s;
                            v.page_no = 0;
                        },
                        cx,
                    )),
            )
            .child(if count == 0 {
                panel().child(empty(
                    I::FolderOpen,
                    "暂无匹配的项目",
                    "创建项目后，可批量添加已有待办、计时单元和证书。",
                ))
            } else {
                grid
            })
            .when(count > PAGE_SIZE, |v| v.child(self.pager(count, false, cx)))
    }

    pub(super) fn project_detail(&self, id: Id, cx: &Cx) -> Div {
        let Some(p) = self.data.project(id) else {
            return col().child("项目已删除");
        };
        let s = self.project_stats(p);
        let (done, total) = self.data.todo_progress(Some(Owner::Project(id)));
        let values = [
            (total - done, "未完成待办", BLUE),
            (done, "已完成待办", GREEN),
            (s.active, "活跃单元", INK),
            (s.expiring + s.expired, "单元到期告警", ORANGE),
        ];
        let summary = panel().p_5().child(
            div().grid().grid_cols(if self.width > 540. { 4 } else { 2 }).gap_4().children(
                values.into_iter().map(|(n, caption, color)| {
                    col().gap_1().child(muted(caption)).child(
                        label(n.to_string())
                            .text_size(dim(22.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(color)),
                    )
                }),
            ),
        );
        let mut units = panel().child(
            row()
                .flex_wrap()
                .px_5()
                .py_4()
                .gap_2()
                .child(title("关联单元"))
                .child(muted(format!("{} / {} 完成", s.completed, s.total())))
                .child(spacer())
                .child(
                    btn("assign-units", "添加已有单元")
                        .icon(I::Link2)
                        .on_click(cx.listener(move |this, _, w, cx| this.choose_units(id, w, cx))),
                )
                .child(self.create_unit_button(cx)),
        );
        for u in self
            .data
            .units
            .iter()
            .filter(|u| u.project_id == Some(id))
            .skip(self.page_index(s.total(), false) * PAGE_SIZE)
            .take(PAGE_SIZE)
        {
            units = units.child(self.unit_row(u, false, cx));
        }
        col()
            .child(
                self.heading(p.title.clone())
                    .child(badge(p.status.label(), status_color(p.status)))
                    .child(self.project_tools(id, cx)),
            )
            .child(summary)
            .when(!p.description.is_empty(), |e| e.child(markdown(id, &p.description)))
            .child(self.todo_panel(Some(Owner::Project(id)), cx))
            .child(
                units
                    .when(s.total() == 0, |v| {
                        v.child(empty(
                            I::Link2,
                            "还没有关联单元",
                            "可以从其他项目移入，或直接在此项目中新建。",
                        ))
                    })
                    .when(s.total() > PAGE_SIZE, |v| v.child(self.pager(s.total(), false, cx))),
            )
            .child(self.attachment_panel(Some(Owner::Project(id)), cx))
    }
}
