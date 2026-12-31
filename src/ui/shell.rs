use super::*;
use gpui_kit::component::tooltip::Tooltip;

const SECTIONS: [(&str, Page, I); 6] = [
    ("nav-dashboard", Page::Dashboard, I::LayoutDashboard),
    ("nav-todos", Page::Todos, I::ListTodo),
    ("nav-units", Page::Units, I::Timer),
    ("nav-projects", Page::Projects, I::Folders),
    ("nav-certificates", Page::Certificates, I::ShieldCheck),
    ("nav-notifications", Page::Notifications, I::Bell),
];

impl Workspace {
    pub(super) fn apply_zoom(&self, window: &mut Window, cx: &mut Cx) {
        let base = px(16. * self.zoom as f32 / 100.);
        Theme::update(cx, |theme| theme.font_size = base);
        window.set_rem_size(base);
        window.refresh();
    }

    pub(super) fn zoom_to(&mut self, value: i32, window: &mut Window, cx: &mut Cx) {
        self.zoom = value.clamp(50, 200);
        self.apply_zoom(window, cx);
        self.pref("zoom", &self.zoom.to_string(), cx);
    }

    fn shortcut(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Cx) {
        if self.file_job.is_some() {
            cx.stop_propagation();
            return;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let cmd = mods.secondary(cx) || mods.control;
        match key {
            "=" | "+" if cmd => self.zoom_to(self.zoom + 10, window, cx),
            "-" if cmd => self.zoom_to(self.zoom - 10, window, cx),
            "0" if cmd => self.zoom_to(100, window, cx),
            "escape" if self.dialog.is_some() => self.close_dialog(window, cx),
            "enter" if cmd && self.dialog.is_some() => self.submit(window, cx),
            _ if self.dialog.is_some() => return,
            "left" if mods.alt => self.back(window, cx),
            "home" if mods.alt => self.navigate(Page::Dashboard, window, cx),
            "," if cmd => self.navigate(Page::Settings, window, cx),
            "r" if cmd => self.refresh(cx),
            "n" if cmd && (mods.shift || self.page.section() == Page::Todos) => {
                self.edit_todo(None, window, cx)
            }
            "n" if cmd && self.page == Page::Projects => self.edit_project(None, window, cx),
            "n" if cmd => self.edit_unit(None, Kind::TimeDown, window, cx),
            "f" if cmd => {
                let field = match self.page {
                    Page::Todos | Page::Todo(_) => {
                        if self.page != Page::Todos {
                            self.navigate(Page::Todos, window, cx);
                        }
                        self.todo_search.clone()
                    }
                    Page::Projects => self.project_search.clone(),
                    Page::Certificates => self.cert_search.clone(),
                    _ => {
                        if self.page != Page::Units {
                            self.navigate(Page::Units, window, cx);
                        }
                        self.unit_search.clone()
                    }
                };
                field.update(cx, |f, cx| f.focus(window, cx));
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn on_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Cx) {
        if event.modifiers.control || event.modifiers.secondary(cx) {
            let y = match event.delta {
                gpui::ScrollDelta::Lines(p) => p.y,
                gpui::ScrollDelta::Pixels(p) => f32::from(p.y),
            };
            if y.abs() > 0. {
                self.zoom_to(self.zoom + if y > 0. { 10 } else { -10 }, window, cx);
            }
            cx.stop_propagation();
            window.prevent_default();
        }
    }

    fn nav_row(&self, id: &'static str, page: Page, symbol: I, small: bool, cx: &Cx) -> AnyElement {
        let active = self.page.section() == page;
        let color = if active { WHITE } else { NAV_TEXT };
        let unread = page == Page::Notifications && self.data.unread > 0;
        let pending = if page == Page::Todos && !small {
            self.data.todos.iter().filter(|t| t.completed_at.is_none()).count()
        } else {
            0
        };
        row()
            .id(id)
            .test_support()
            .cursor_pointer()
            .h(dim(42.))
            .rounded(dim(8.))
            .gap_3()
            .flex_shrink_0()
            .px_3()
            .text_color(rgb(color))
            .when(small, |e| {
                e.justify_center().px_0().tooltip(move |w, cx| Tooltip::new(page.name()).build(w, cx))
            })
            .when(active, |e| e.bg(rgb(BLUE)).font_weight(FontWeight::MEDIUM))
            .when(!active, |e| e.hover(|s| s.bg(rgb(0x263853))))
            .child(icon(symbol, color, 18.))
            .when(!small, |e| e.child(page.name()).child(spacer()))
            .when(pending > 0, |e| {
                e.child(
                    label(pending.to_string())
                        .text_xs()
                        .rounded_full()
                        .px_2()
                        .py(dim(2.))
                        .bg(gpui::rgba(0xffffff21)),
                )
            })
            .when(unread, |e| {
                e.child(if small {
                    div()
                        .absolute()
                        .right(dim(4.))
                        .top(dim(5.))
                        .size(dim(7.))
                        .rounded_full()
                        .bg(rgb(0xff7581))
                } else {
                    label(self.data.unread.to_string())
                        .text_xs()
                        .bg(rgb(0xdc5266))
                        .text_color(rgb(WHITE))
                        .rounded_full()
                        .px_2()
                        .py(dim(2.))
                })
            })
            .on_click(cx.listener(move |view, _, window, cx| view.navigate(page, window, cx)))
            .into_any_element()
    }

    fn sidebar(&self, small: bool, cx: &Cx) -> Div {
        let mut nav = col()
            .w(dim(if small { 66. } else { 210. }))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(NAV))
            .text_color(rgb(WHITE))
            .gap_1()
            .px_3()
            .py_4()
            .child(
                row()
                    .gap_3()
                    .mb_5()
                    .h(dim(40.))
                    .flex_shrink_0()
                    .when(!small, |r| r.pl_2())
                    .when(small, |r| r.justify_center())
                    .child(
                        row()
                            .size(dim(33.))
                            .rounded(dim(10.))
                            .bg(rgb(0x4779f0))
                            .justify_center()
                            .child(icon(I::Clock, WHITE, 22.)),
                    )
                    .when(!small, |r| {
                        r.child(label("Taskmgr Lite").text_size(dim(18.)).font_weight(FontWeight::BOLD))
                    }),
            );
        for (id, page, name) in SECTIONS {
            nav = nav.child(self.nav_row(id, page, name, small, cx));
        }
        let active = self.data.projects.iter().filter(|p| p.status == Status::Active);
        if !small && self.height > 585. && active.clone().next().is_some() {
            let n = (((self.height - 521.) / 36.) as usize).min(6);
            nav = nav.child(
                div()
                    .mx_3()
                    .mt_5()
                    .mb_2()
                    .border_t_1()
                    .border_color(rgb(0x324059))
                    .pt_5()
                    .text_xs()
                    .text_color(rgb(0x93a4bf))
                    .child("活跃项目"),
            );
            for project in active.take(n) {
                let id = project.id;
                nav = nav.child(
                    row()
                        .id(format!("quick-{id}"))
                        .px_3()
                        .h(dim(32.))
                        .gap_3()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(0x263853)))
                        .text_color(rgb(NAV_TEXT))
                        .text_size(dim(13.))
                        .child(
                            div()
                                .rounded_full()
                                .size(dim(8.))
                                .flex_shrink_0()
                                .bg(rgb(color_code(&project.color).unwrap_or(0x7da1ff))),
                        )
                        .child(label(project.title.clone()))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.navigate(Page::Project(id), window, cx)
                        })),
                );
            }
        }
        nav.child(spacer()).child(self.nav_row("nav-settings", Page::Settings, I::Settings, small, cx)).when(
            !small && self.height > 480.,
            |nav| {
                nav.child(
                    row()
                        .px_3()
                        .mt_3()
                        .gap_2()
                        .text_xs()
                        .text_color(rgb(0x99acc9))
                        .child(icon(I::HardDrive, 0x99acc9, 15.))
                        .child("本地工作区"),
                )
            },
        )
    }

    fn navigation_menu(&self, cx: &Cx) -> impl IntoElement {
        let view = cx.weak_entity();
        let active = self.page.section();
        let height = px((self.height - 20.) * self.zoom as f32 / 100.);
        tool("navigation-menu", I::Menu, "导航").dropdown_menu(move |mut menu, _, _| {
            for (_, page, icon) in SECTIONS.into_iter().chain([("nav-settings", Page::Settings, I::Settings)])
            {
                let view = view.clone();
                menu =
                    menu.item(PopupMenuItem::new(page.name()).icon(icon).checked(page == active).on_click(
                        move |_, w, cx| {
                            let _ = view.update(cx, |this, cx| this.navigate(page, w, cx));
                        },
                    ));
            }
            menu.max_h(height)
        })
    }

    fn toolbar(&self, compact: bool, tiny: bool, cx: &Cx) -> Div {
        let today = time::date(self.now);
        let weekdays = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
        let day = weekdays[today.weekday().num_days_from_monday() as usize];
        let mut bar = row()
            .h(dim(55.))
            .px_5()
            .flex_shrink_0()
            .bg(rgb(WHITE))
            .border_b_1()
            .border_color(rgb(LINE))
            .gap_2();
        if tiny {
            bar = bar.h(dim(44.)).px_3().gap_1().child(self.navigation_menu(cx));
        } else if !compact {
            bar = bar.child(
                tool(
                    "collapse",
                    if self.collapsed { I::PanelLeftOpen } else { I::PanelLeftClose },
                    "切换侧栏",
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.collapsed = !this.collapsed;
                    this.pref("collapsed", &this.collapsed.to_string(), cx);
                })),
            );
        }
        bar.when(!self.history.is_empty(), |r| {
            r.child(
                tool("back", I::ArrowLeft, "返回 · Alt+←")
                    .on_click(cx.listener(|this, _, window, cx| this.back(window, cx))),
            )
        })
        .when(self.width >= 620., |r| {
            r.child(icon(I::CalendarDays, MUTED, 16.)).child(
                label(format!("{}年{}月{}日  {}", today.year(), today.month(), today.day(), day))
                    .text_size(dim(13.))
                    .text_color(rgb(SUB)),
            )
        })
        .when(self.width < 620., |r| r.child(muted(self.page.name())))
        .child(spacer())
        .when_some(self.file_job, |r, job| {
            r.child(muted(match job {
                FileJob::Choosing => "正在选择文件…",
                FileJob::Processing => "正在处理文件…",
                FileJob::Restoring => "正在导入备份…",
            }))
        })
        .when(self.width >= 420., |r| r.child(self.zoom_controls(cx)))
        .when(self.width < 420. && self.zoom != 100, |r| {
            r.child(
                btn("compact-reset", format!("{}%", self.zoom))
                    .small()
                    .ghost()
                    .tooltip("重置缩放")
                    .on_click(cx.listener(|this, _, w, cx| this.zoom_to(100, w, cx))),
            )
        })
        .child(tool("refresh", I::RefreshCw, "刷新").on_click(cx.listener(|view, _, _, cx| view.refresh(cx))))
        .child(
            row()
                .relative()
                .child(tool("notices", I::Bell, "通知中心").on_click(
                    cx.listener(|this, _, window, cx| this.navigate(Page::Notifications, window, cx)),
                ))
                .when(self.data.unread > 0, |e| {
                    e.child(
                        div()
                            .absolute()
                            .top(dim(3.))
                            .right(dim(4.))
                            .size(dim(7.))
                            .rounded_full()
                            .bg(rgb(RED)),
                    )
                }),
        )
    }

    pub(super) fn zoom_controls(&self, cx: &Cx) -> Div {
        row()
            .gap_1()
            .child(
                tool("zoom-out", I::Minus, "缩小")
                    .disabled(self.zoom <= 50)
                    .on_click(cx.listener(|this, _, w, cx| this.zoom_to(this.zoom - 10, w, cx))),
            )
            .child(
                btn("zoom-reset", format!("{}%", self.zoom))
                    .ghost()
                    .small()
                    .tooltip("重置缩放")
                    .on_click(cx.listener(|this, _, w, cx| this.zoom_to(100, w, cx))),
            )
            .child(
                tool("zoom-in", I::Plus, "放大")
                    .disabled(self.zoom >= 200)
                    .on_click(cx.listener(|this, _, w, cx| this.zoom_to(this.zoom + 10, w, cx))),
            )
    }

    pub(super) fn heading(&self, name: impl Into<SharedString>) -> Div {
        row().flex_shrink_0().gap_3().flex_wrap().child(
            label(name)
                .min_w(dim(94.))
                .text_size(dim(if self.width < 540. { 20. } else { 24. }))
                .font_weight(FontWeight::BOLD)
                .flex_1(),
        )
    }

    pub(super) fn pager(&self, total: usize, files: bool, cx: &Cx) -> Div {
        let pages = total.div_ceil(PAGE_SIZE);
        if pages <= 1 {
            return div();
        }
        let current = self.page_index(total, files);
        let go = |index| {
            cx.listener(move |this, _, _, cx| {
                if files {
                    this.cert_page = index;
                    cx.notify();
                } else {
                    this.page_no = index;
                    this.scroll.set_offset(Default::default());
                    this.load_page(cx);
                }
            })
        };
        let prefix = if files { "files" } else { "items" };
        row()
            .justify_center()
            .py_2()
            .gap_3()
            .child(
                tool(format!("{prefix}-prev"), I::ChevronLeft, "上一页")
                    .disabled(current == 0)
                    .on_click(go(current.saturating_sub(1))),
            )
            .child(muted(format!("第 {} / {pages} 页 · 共 {total} 条", current + 1)))
            .child(
                tool(format!("{prefix}-next"), I::ChevronRight, "下一页")
                    .disabled(current + 1 >= pages)
                    .on_click(go(current + 1)),
            )
    }

    pub(super) fn page_index(&self, total: usize, files: bool) -> usize {
        let page = if files { self.cert_page } else { self.page_no };
        page.min(total.saturating_sub(1) / PAGE_SIZE)
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let viewport = window.viewport_size();
        let scale = self.zoom as f32 / 100.;
        let width = f32::from(viewport.width) / scale;
        self.height = f32::from(viewport.height) / scale;
        let compact = width < 960. || self.height < 440.;
        let small = compact || self.collapsed;
        let tiny = width < 410.;
        let rail_width = if tiny {
            0.
        } else if small {
            66.
        } else {
            210.
        };
        let pad = if tiny {
            10.
        } else if width < 800. {
            16.
        } else {
            28.
        };
        self.width = (width - rail_width - pad * 2.).max(295.);
        let body = match self.page {
            Page::Dashboard => self.dashboard(cx),
            Page::Todos => self.todos(cx),
            Page::Todo(id) => self.todo_detail(id, cx),
            Page::Units => self.units(cx),
            Page::Unit(id) => self.unit_detail(id, cx),
            Page::Projects => self.projects(cx),
            Page::Project(id) => self.project_detail(id, cx),
            Page::Certificates => self.certificates(cx),
            Page::Notifications => self.notifications_view(cx),
            Page::Settings => self.settings(cx),
        };
        let mut root = div()
            .relative()
            .flex()
            .size_full()
            .overflow_hidden()
            .bg(rgb(PAGE))
            .text_color(rgb(INK))
            .text_size(dim(14.))
            .line_height(relative(1.47))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::shortcut))
            .on_scroll(cx.listener(Self::on_scroll))
            .when(!tiny, |v| {
                v.child(
                    div()
                        .w(dim(rail_width))
                        .h_full()
                        .flex_shrink_0()
                        .bg(rgb(NAV))
                        .id("sidebar")
                        .overflow_y_scroll()
                        .child(self.sidebar(small, cx).min_h(dim(425.))),
                )
            })
            .child(
                col().flex_1().h_full().child(self.toolbar(compact, tiny, cx)).child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .id("page")
                        .overflow_scroll()
                        .track_scroll(&self.scroll)
                        .child(body.w_full().min_w(dim(295. + 2. * pad)).px(dim(pad)).py_6().gap_5().pb_10())
                        .vertical_scrollbar(&self.scroll),
                ),
            );
        if let Some((message, error, _)) = &self.toast {
            let color = if *error { RED } else { GREEN };
            root = root.child(
                row()
                    .absolute()
                    .bottom_4()
                    .right_4()
                    .max_w(dim(self.width.min(480.)))
                    .px_4()
                    .py_3()
                    .gap_3()
                    .rounded_lg()
                    .shadow_md()
                    .bg(rgb(WHITE))
                    .border_1()
                    .border_color(rgb(LINE))
                    .child(icon(if *error { I::CircleAlert } else { I::CircleCheck }, color, 18.))
                    .child(div().min_w_0().text_color(rgb(INK)).child(message.clone()))
                    .child(tool("dismiss", I::X, "关闭").on_click(cx.listener(|this, _, _, cx| {
                        this.toast = None;
                        cx.notify();
                    }))),
            );
        }
        if let Some(dialog) = &self.dialog {
            root = root.child(self.modal(dialog, window, cx));
        } else if self.file_job.is_some() {
            root = root.child(div().absolute().inset_0().occlude().bg(gpui::rgba(0x18253d0a)));
        }
        root
    }
}
