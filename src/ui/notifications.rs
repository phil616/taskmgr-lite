use super::*;

impl Workspace {
    pub(super) fn send_mail(&mut self, notifications: Vec<Reminder>, cx: &mut Cx) {
        let test = notifications.is_empty();
        // A second window may have changed or disabled the recipient.
        let to = match self.db.preference("mail") {
            Ok(value) => value.unwrap_or_default(),
            Err(error) => return self.error(error, cx),
        };
        if test && self.mail != to {
            return self.error(anyhow::anyhow!("收件邮箱已更改，请确认并重新保存"), cx);
        }
        if to.is_empty() {
            return;
        }
        cx.spawn(async move |view, cx| {
            let result = cx.background_executor().spawn(async move { mail::send(&to, &notifications) }).await;
            let _ = view.update(cx, |this, cx| match result {
                Ok(()) if test => this.message("测试邮件已发送", cx),
                Err(e) => this.error(e, cx),
                _ => (),
            });
        })
        .detach();
    }

    fn run_scan(&mut self, cx: &mut Cx) {
        self.now = Utc::now();
        self.scan(true, cx);
    }

    pub(super) fn check_button(&self, cx: &Cx) -> Button {
        btn("scan", "立即检查").icon(I::RefreshCw).on_click(cx.listener(|this, _, _, cx| this.run_scan(cx)))
    }

    pub(super) fn notifications_view(&self, cx: &Cx) -> Div {
        let total = self.notification_total;
        let mut list = panel();
        for item in &self.notifications {
            let id = item.id;
            let unit = item.unit_id;
            let level = item.level;
            let color = match level {
                Level::Info => BLUE,
                Level::Warning => ORANGE,
                Level::Critical => RED,
            };
            let unread = !item.is_read;
            list = list.child(
                row()
                    .p_4()
                    .gap_3()
                    .when(id != self.notifications[0].id, |v| v.border_t_1().border_color(rgb(LINE)))
                    .child(div().size(dim(7.)).rounded_full().flex_shrink_0().bg(rgb(if unread {
                        BLUE
                    } else {
                        LINE
                    })))
                    .child(
                        col()
                            .id(format!("notice-{id}"))
                            .test_support()
                            .flex_1()
                            .gap_2()
                            .cursor_pointer()
                            .child(
                                row()
                                    .gap_2()
                                    .flex_wrap()
                                    .child(badge(level.label(), color))
                                    .child(muted(time::precise(item.triggered_at))),
                            )
                            .child(
                                div().when(!unread, |v| v.text_color(rgb(SUB))).child(item.message.clone()),
                            )
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if !unread || this.modify(this.db.mark_read(Some(id)), cx) {
                                    this.navigate(Page::Unit(unit), w, cx);
                                }
                            })),
                    )
                    .when(unread, |r| {
                        r.child(tool(format!("read-{id}"), I::Check, "标为已读").on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.modify(this.db.mark_read(Some(id)), cx);
                            },
                        )))
                    })
                    .child(tool(format!("delete-notice-{id}"), I::Trash, "删除通知").on_click(
                        cx.listener(move |this, _, w, cx| this.confirm(Confirm::Notification(id), w, cx)),
                    )),
            );
        }
        col()
            .child(self.heading("通知中心").child(self.check_button(cx)))
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .children(
                        [
                            (None, "all-notices", format!("全部  {}", self.data.notification_count)),
                            (Some(false), "only-unread", format!("未读  {}", self.data.unread)),
                            (
                                Some(true),
                                "only-read",
                                format!("已读  {}", self.data.notification_count - self.data.unread),
                            ),
                        ]
                        .map(|(active, id, label)| {
                            btn(id, label).when(active == self.read_filter, |v| v.primary()).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.read_filter = active;
                                    this.page_no = 0;
                                    this.load_page(cx);
                                }),
                            )
                        }),
                    )
                    .child(dropdown(
                        "notice-level",
                        self.level_filter.map(Level::label).unwrap_or("全部级别"),
                        self.level_filter,
                        units::options("全部级别", Level::ALL, Level::label),
                        |v, level, cx| {
                            v.level_filter = level;
                            v.page_no = 0;
                            v.load_page(cx);
                        },
                        cx,
                    ))
                    .child(spacer())
                    .child(
                        btn("read-all", "全部已读")
                            .icon(I::CheckCheck)
                            .disabled(self.data.unread == 0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.modify(this.db.mark_read(None), cx) {
                                    this.message("所有通知已标为已读", cx);
                                }
                            })),
                    ),
            )
            .child(list.when(total == 0, |v| {
                v.child(empty(
                    I::Bell,
                    if self.read_filter == Some(false) { "暂无未读通知" } else { "暂无通知" },
                    "单元到期或达到提醒阈值后，提醒会显示在这里。",
                ))
            }))
            .when(total > PAGE_SIZE, |v| v.child(self.pager(total, false, cx)))
    }
}
