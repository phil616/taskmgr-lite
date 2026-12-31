use super::*;
use files::FileAction;
use gpui_kit::component::checkbox::Checkbox;

fn explain(message: impl Into<SharedString>) -> Div {
    div().text_size(dim(13.)).text_color(rgb(SUB)).child(message.into())
}

fn section(name: &'static str, symbol: I) -> Div {
    panel().p_5().gap_3().child(row().gap_2().child(icon(symbol, BLUE, 19.)).child(title(name)))
}

impl Workspace {
    fn save_mail(&mut self, cx: &mut Cx) -> Result<()> {
        let value = self.address.read(cx).value().trim().to_owned();
        if !value.is_empty() {
            mail::validate_address(&value)?;
        }
        self.db.set_preference("mail", &value)?;
        self.mail = value;
        self.message(if self.mail.is_empty() { "邮件提醒已关闭" } else { "收件邮箱已保存" }, cx);
        Ok(())
    }

    fn data_settings(&self, cx: &Cx) -> Div {
        let path = self.path.display().to_string();
        section("本地数据", I::Database)
            .child(explain("项目、待办、单元、通知、证书原件和界面偏好均保存在此 SQLite 文件中。"))
            .child(
                row()
                    .rounded_md()
                    .bg(rgb(LIGHT))
                    .py_2()
                    .px_3()
                    .gap_2()
                    .child(div().flex_1().min_w_0().text_size(dim(13.)).child(path.clone()))
                    .child(tool("copy-path", I::Copy, "复制路径").on_click(cx.listener(
                        move |this, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(path.clone()));
                            this.message("数据库路径已复制", cx);
                        },
                    )))
                    .child(
                        tool("show-path", I::FolderOpen, "在文件管理器中显示")
                            .on_click(cx.listener(|this, _, _, cx| cx.reveal_path(&this.path))),
                    ),
            )
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        btn("export", "导出 JSON 备份")
                            .primary()
                            .icon(I::Download)
                            .disabled(self.file_job.is_some())
                            .on_click(
                                cx.listener(|this, _, w, cx| this.prompt_file(FileAction::Export, w, cx)),
                            ),
                    )
                    .child(dropdown(
                        "strategy",
                        self.strategy.label(),
                        self.strategy,
                        [Strategy::Merge, Strategy::Overwrite].map(|s| (s, s.label().to_owned())).to_vec(),
                        |v, s, _| v.strategy = s,
                        cx,
                    ))
                    .child(
                        btn("import", "导入备份").icon(I::Upload).disabled(self.file_job.is_some()).on_click(
                            cx.listener(|this, _, w, cx| {
                                this.prompt_file(FileAction::Import(this.strategy), w, cx)
                            }),
                        ),
                    ),
            )
            .child(explain(
                "可导入旧版导出的 JSON 文件。备份包含业务数据和证书原件，界面偏好与收件邮箱仅保留在本机。",
            ))
    }

    fn reminder_settings(&self, cx: &Cx) -> Div {
        let configured = mail::configured();
        section("提醒方式", I::Bell)
            .child(explain(
                "启动时及运行期间每分钟检查一次提醒。时间按北京时间计算，同一单元每天每个级别只提醒一次。",
            ))
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Checkbox::new("system-notices")
                            .checked(self.system_notices)
                            .label("同时发送系统通知")
                            .on_click(cx.listener(|this, &value, _, cx| {
                                match this
                                    .db
                                    .set_preference("system_notices", if value { "true" } else { "false" })
                                {
                                    Ok(()) => {
                                        this.system_notices = value;
                                        cx.notify();
                                    }
                                    Err(e) => this.error(e, cx),
                                }
                            })),
                    )
                    .child(spacer())
                    .child(self.check_button(cx)),
            )
            .child(
                row()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .pt_4()
                    .gap_3()
                    .child(label("邮件提醒").font_weight(FontWeight::MEDIUM))
                    .child(if configured {
                        badge("已配置 SMTP", GREEN)
                    } else {
                        badge("未配置 SMTP", MUTED)
                    }),
            )
            .child(explain(if configured {
                "保存收件地址后，新提醒将通过已配置的邮件服务器发送。清空地址并保存可关闭邮件。"
            } else {
                "邮件为可选功能。设置 SMTP 环境变量并重启应用后，可保存地址并发送测试邮件。"
            }))
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        div().flex_1().max_w(dim(360.)).min_w(dim(172.)).child(
                            Input::new(&self.address).cleanable(true).id("mail").aria_label("收件邮箱"),
                        ),
                    )
                    .child(btn("save-mail", "保存邮箱").on_click(cx.listener(|this, _, _, cx| {
                        if let Err(e) = this.save_mail(cx) {
                            this.error(e, cx);
                        }
                    })))
                    .child(
                        btn("test-mail", "发送测试邮件")
                            .disabled(!configured || self.mail.is_empty())
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.address.read(cx).value().trim() != this.mail {
                                    this.error(anyhow::anyhow!("请先保存收件邮箱"), cx);
                                } else {
                                    this.send_mail(Vec::new(), cx);
                                }
                            })),
                    ),
            )
    }

    pub(super) fn settings(&self, cx: &Cx) -> Div {
        let ctrl = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
        let shortcuts = section("界面与快捷键", I::Keyboard)
            .child(
                row()
                    .gap_3()
                    .flex_wrap()
                    .child(label("界面缩放"))
                    .child(row().id("settings-zoom").child(self.zoom_controls(cx)))
                    .child(muted("支持 50% 至 200%")),
            )
            .child(explain(format!("{ctrl} + N 新建　 {ctrl} + F 搜索　 {ctrl} + R 刷新　 {ctrl} + , 设置")))
            .child(explain(format!(
                "{ctrl} + 滚轮或 ± 缩放　 {ctrl} + 0 重置　 Alt + ← 返回　 Alt + Home 仪表盘"
            )))
            .child(explain(format!("{ctrl} + Shift + N 新建待办　 {ctrl} + Enter 保存　 Esc 关闭弹窗")));
        col()
            .max_w(dim(980.))
            .child(self.heading("设置"))
            .child(self.data_settings(cx))
            .child(self.reminder_settings(cx))
            .child(shortcuts)
            .child(muted(format!("Taskmgr Lite  {}   ·   GPUI   ·   SQLite", env!("CARGO_PKG_VERSION"))))
    }
}
