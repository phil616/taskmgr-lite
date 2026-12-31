use super::*;
use forms::Target;
use taskmgr_lite::{certificates::PublicFile, db::backup::write_file};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum FileJob {
    Choosing,
    Processing,
    Restoring,
}

enum FileResult {
    Public(PublicFile, Option<Owner>),
    Preview(Box<Backup>, Strategy),
    Saved,
}

#[derive(Clone, Copy)]
pub(super) enum FileAction {
    Upload(Option<Owner>),
    Download(Id),
    Export,
    Import(Strategy),
}

impl FileAction {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Upload(_) => "导入证书",
            Self::Download(_) => "保存原件",
            Self::Export => "导出备份",
            Self::Import(_) => "导入备份",
        }
    }

    fn saving(self) -> bool {
        matches!(self, Self::Download(_) | Self::Export)
    }

    fn perform(self, path: &std::path::Path, database: &std::path::Path) -> Result<FileResult> {
        match self {
            Self::Upload(owner) => Ok(FileResult::Public(PublicFile::read(path)?, owner)),
            Self::Import(strategy) => {
                ensure!(path.is_file(), "请选择备份文件");
                let bytes = std::fs::read(path).context("无法读取备份")?;
                Ok(FileResult::Preview(Box::new(Backup::read(&bytes)?), strategy))
            }
            Self::Download(_) | Self::Export => {
                let db = Store::open_read_only(database)?;
                let content = match self {
                    Self::Download(id) => db.file_bytes(id)?,
                    _ => db.export()?,
                };
                write_file(path, &content, database)?;
                Ok(FileResult::Saved)
            }
        }
    }
}

impl Workspace {
    pub(super) fn prompt_file(&mut self, action: FileAction, window: &mut Window, cx: &mut Cx) {
        if self.file_job.is_some() {
            return;
        }
        let suggested = match action {
            FileAction::Export => Some(format!(
                "taskmgr-lite-{}.json",
                self.now.with_timezone(&time::beijing()).format("%Y%m%d-%H%M%S")
            )),
            FileAction::Download(id) => {
                self.data.attachments.iter().find(|a| a.id == id).map(|a| a.filename.clone())
            }
            _ => None,
        };
        let dir = dirs::download_dir().filter(|p| p.is_dir()).or_else(dirs::home_dir).unwrap_or_default();
        let initial = suggested.as_ref().map(|name| dir.join(name)).unwrap_or_default();
        self.file_job = Some(FileJob::Choosing);
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let selected: Result<Option<PathBuf>> = async {
                if action.saving() {
                    cx.update(|_, cx| cx.prompt_for_new_path(&dir, suggested.as_deref()))?.await?
                } else {
                    cx.update(|_, cx| {
                        cx.prompt_for_paths(gpui::PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some(action.title().into()),
                        })
                    })?
                    .await?
                    .map(|paths| paths.and_then(|v| v.into_iter().next()))
                }
            }
            .await;
            let _ = view.update_in(cx, |this, w, cx| {
                this.file_job = None;
                match selected {
                    Ok(Some(path)) => this.select_file(action, path, w, cx),
                    Ok(None) => cx.notify(),
                    Err(_) => {
                        let path = field(initial.to_string_lossy().to_string(), "文件路径", w, cx);
                        this.open_dialog(Dialog::Path { action, path }, w, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn select_file(
        &mut self,
        action: FileAction,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Cx,
    ) {
        if action.saving() && path.exists() {
            self.open_dialog(Dialog::Replace { action, path }, window, cx);
        } else {
            self.process_file(action, path, window, cx);
        }
    }

    pub(super) fn process_file(
        &mut self,
        action: FileAction,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Cx,
    ) {
        self.close_dialog(window, cx);
        self.file_job = Some(FileJob::Processing);
        let database = self.path.clone();
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        cx.spawn_in(window, async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    action.perform(&path, &database).with_context(|| format!("{}失败", action.title()))
                })
                .await;
            let _ = view.update_in(cx, |this, w, cx| {
                this.file_job = None;
                cx.notify();
                match result {
                    Ok(FileResult::Public(file, owner)) => {
                        let count = file.certificates().len();
                        match this.db.add_file(file, owner) {
                            Ok(_) => {
                                this.reset_file_filters(w, cx);
                                this.refresh(cx);
                                this.message(format!("已从 {name} 导入 {count} 张证书"), cx);
                            }
                            Err(e) => this.error(e, cx),
                        }
                    }
                    Ok(FileResult::Preview(backup, strategy)) => {
                        this.open_dialog(Dialog::Import { backup, name, strategy }, w, cx)
                    }
                    Ok(FileResult::Saved) => this.message(format!("文件已保存 · {name}"), cx),
                    Err(e) => this.error(e, cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn restore_backup(&mut self, window: &mut Window, cx: &mut Cx) {
        let Some(Dialog::Import { backup, name, strategy }) = self.dialog.take() else {
            return;
        };
        self.close_dialog(window, cx);
        self.file_job = Some(FileJob::Restoring);
        let path = self.path.clone();
        cx.spawn_in(window, async move |view, cx| {
            let (result, backup) = cx
                .background_executor()
                .spawn(async move { (Store::restore(&path, &backup, strategy), backup) })
                .await;
            let _ = view.update_in(cx, |this, window, cx| {
                this.file_job = None;
                match result {
                    Ok(skipped) => {
                        this.history.clear();
                        this.reset_filters(window, cx);
                        this.reset_todo_filters(window, cx);
                        this.reset_file_filters(window, cx);
                        this.project_search.update(cx, |s, cx| s.set_value("", window, cx));
                        this.project_status = None;
                        this.read_filter = None;
                        this.level_filter = None;
                        this.refresh(cx);
                        if skipped == 0 {
                            this.message("备份已导入", cx);
                        } else {
                            this.message(format!("备份已导入，跳过 {skipped} 条失效引用"), cx);
                        }
                    }
                    Err(error) => {
                        this.open_dialog(Dialog::Import { backup, name, strategy }, window, cx);
                        this.error(error.context("导入失败，原数据保持不变"), cx);
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn reset_file_filters(&mut self, window: &mut Window, cx: &mut Cx) {
        self.cert_page = 0;
        self.cert_kind = None;
        if !self.cert_search.read(cx).value().is_empty() {
            self.cert_search.update(cx, |f, cx| f.set_value("", window, cx));
        }
    }

    pub(super) fn file_matches(&self, file: &Attachment, kind: Option<CertKind>, query: &str) -> bool {
        let name_matches = query.is_empty()
            || file.filename.to_lowercase().contains(query)
            || file.id.to_string().contains(query);
        if kind.is_none() && name_matches {
            return true;
        }
        self.data.certificates.iter().any(|c| {
            c.attachment_id == file.id
                && kind.is_none_or(|kind| c.kind == kind)
                && (name_matches
                    || c.id.to_string().contains(query)
                    || [&c.common_name, &c.issuer, &c.subject, &c.serial_number, &c.fingerprint]
                        .into_iter()
                        .chain(&c.dns_names)
                        .chain(&c.user_ids)
                        .chain(&c.emails)
                        .any(|s| s.to_lowercase().contains(query)))
        })
    }

    pub(super) fn certificates(&self, cx: &Cx) -> Div {
        col()
            .child(self.heading("证书管理").child(self.upload(None, cx)))
            .child(self.attachment_panel(None, cx))
    }

    fn upload(&self, owner: Option<Owner>, cx: &Cx) -> Button {
        btn("upload", "导入证书")
            .icon(I::FileUp)
            .primary()
            .disabled(self.file_job.is_some())
            .on_click(cx.listener(move |this, _, w, cx| this.prompt_file(FileAction::Upload(owner), w, cx)))
    }

    pub(super) fn attachment_panel(&self, owner: Option<Owner>, cx: &Cx) -> Div {
        let q = self.cert_search.read(cx).value().trim().to_lowercase();
        let files: Vec<_> = self
            .data
            .attachments
            .iter()
            .filter(|file| {
                owner.is_none_or(|owner| self.data.linked(file.id, owner))
                    && self.file_matches(file, self.cert_kind, &q)
            })
            .collect();
        let count = files.len();
        let mut list = panel();
        if let Some(owner) = owner {
            list = list.child(
                row()
                    .px_5()
                    .pt_4()
                    .gap_2()
                    .flex_wrap()
                    .child(title("证书附件"))
                    .child(muted(count.to_string()))
                    .child(spacer())
                    .child(btn("attach", "关联已有证书").icon(I::Link2).on_click(
                        cx.listener(move |this, _, w, cx| this.choose(Target::Files(owner), w, cx)),
                    ))
                    .child(self.upload(Some(owner), cx)),
            );
        } else {
            list = list.child(
                row()
                    .gap_2()
                    .px_5()
                    .pt_4()
                    .flex_wrap()
                    .child(title(format!("{count} 个文件")))
                    .child(muted("支持 X.509 证书、证书链和 GPG 公钥，单个文件最大 4 MiB。")),
            );
        }
        if owner.is_none() || count > 5 || !q.is_empty() || self.cert_kind.is_some() {
            list = list.child(
                row()
                    .p_4()
                    .gap_3()
                    .flex_wrap()
                    .child(div().flex_1().min_w(dim(144.)).max_w(dim(420.)).child(units::search(
                        "file-search",
                        &self.cert_search,
                        "搜索证书",
                    )))
                    .child(dropdown(
                        "cert-kind",
                        self.cert_kind.map(CertKind::label).unwrap_or("全部类型"),
                        self.cert_kind,
                        units::options("全部类型", CertKind::ALL, CertKind::label),
                        |v, k, _| {
                            v.cert_kind = k;
                            v.cert_page = 0;
                        },
                        cx,
                    )),
            );
        } else {
            list = list.child(div().h_3());
        }
        if count == 0 {
            return list.child(empty(I::ShieldCheck, "暂无匹配的证书", "可直接导入证书文件。请勿导入私钥。"));
        }
        for file in files.into_iter().skip(self.page_index(count, true) * PAGE_SIZE).take(PAGE_SIZE) {
            list = list.child(self.file_row(file, owner, cx));
        }
        list.when(count > PAGE_SIZE, |v| v.child(self.pager(count, true, cx)))
    }

    fn file_row(&self, file: &Attachment, owner: Option<Owner>, cx: &Cx) -> Div {
        let id = file.id;
        let caption = format!("{:.1} KiB  ·  {}", file.size as f64 / 1024., time::format(file.created_at));
        let mut entry = col().py_4().px_5().gap_3().border_t_1().border_color(rgb(LINE));
        let links = self.data.links.iter().filter(|link| link.attachment_id == id).count();
        entry = entry.child(
            row()
                .gap_2()
                .child(tile(I::FileKey, BLUE))
                .child(
                    col()
                        .ml_1()
                        .flex_1()
                        .child(label(file.filename.clone()).font_weight(FontWeight::SEMIBOLD))
                        .child(muted(caption)),
                )
                .when(self.width > 560., |v| v.child(muted(format!("已关联 {links} 项"))))
                .child(
                    tool(format!("download-{id}"), I::Download, "保存原件")
                        .disabled(self.file_job.is_some())
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.prompt_file(FileAction::Download(id), w, cx)
                        })),
                )
                .child(if let Some(owner) = owner {
                    tool(format!("unlink-{id}"), I::Link2Off, "解除关联").on_click(
                        cx.listener(move |this, _, w, cx| this.confirm(Confirm::Unlink(id, owner), w, cx)),
                    )
                } else {
                    tool(format!("delete-file-{id}"), I::Trash, "删除文件")
                        .on_click(cx.listener(move |this, _, w, cx| this.confirm(Confirm::File(id), w, cx)))
                }),
        );
        entry.children(
            self.data
                .certificates
                .iter()
                .filter(|c| c.attachment_id == id && self.cert_kind.is_none_or(|k| k == c.kind))
                .map(|cert| self.certificate_row(cert, cx)),
        )
    }

    fn certificate_row(&self, c: &Certificate, cx: &Cx) -> Div {
        let id = c.id;
        let expiry = match c.expires_at {
            None => "永不过期".to_string(),
            Some(t) => format!("到期于 {}", time::format(t)),
        };
        let period = format!("{}  ·  {} 生效  ·  {expiry}", c.kind.label(), time::format(c.not_before));
        let countdown = c.countdown_unit_id.is_some();
        row()
            .flex_wrap()
            .px_3()
            .py_3()
            .rounded_md()
            .bg(rgb(LIGHT))
            .gap_2()
            .child(
                col()
                    .flex_1()
                    .min_w(dim((self.width - 68.).clamp(160., 350.)))
                    .gap_1()
                    .child(label(c.name().to_owned()).font_weight(FontWeight::MEDIUM))
                    .child(div().text_color(rgb(MUTED)).text_size(dim(12.)).child(period)),
            )
            .child(validity(c, self.now))
            .child(btn(format!("cert-{id}"), "详情").small().on_click(
                cx.listener(move |this, _, w, cx| this.open_dialog(Dialog::Certificate(id), w, cx)),
            ))
            .when(!c.revoked && c.expires_at.is_some(), |v| {
                v.child(
                    btn(format!("countdown-{id}"), if countdown { "查看倒计时" } else { "创建倒计时" })
                        .icon(I::Hourglass)
                        .small()
                        .on_click(cx.listener(move |this, _, w, cx| match this.db.countdown(id) {
                            Ok(unit) => {
                                this.refresh(cx);
                                this.navigate(Page::Unit(unit), w, cx);
                                if !countdown {
                                    this.scan(false, cx);
                                }
                            }
                            Err(e) => this.error(e, cx),
                        })),
                )
            })
    }

    pub(super) fn certificate_details(&self, id: Id, cx: &Cx) -> Div {
        let Some(c) = self.data.certificates.iter().find(|c| c.id == id) else {
            return col().child("证书已被删除");
        };
        let x509 = c.kind == CertKind::X509;
        let original = self
            .data
            .attachments
            .iter()
            .find(|a| a.id == c.attachment_id)
            .map(|a| format!("{} ({} 字节)", a.filename, a.size))
            .unwrap_or_default();
        let mut details = col()
            .gap_3()
            .child(row().gap_2().child(title(c.kind.label())).child(validity(c, self.now)))
            .child(div().text_color(rgb(SUB)).text_size(dim(13.)).child(if x509 {
                "以下信息来自证书文件，未验证信任链或在线吊销状态。"
            } else {
                "有效期来自主公钥的自签名，撤销状态仅依据文件中的撤销签名。"
            }));
        let fields = [
            ("原始文件", original),
            ("名称", c.common_name.clone()),
            ("使用者", c.subject.clone()),
            ("签发者", c.issuer.clone()),
            ("算法", c.algorithm.clone()),
            (if x509 { "序列号" } else { "Key ID" }, c.serial_number.clone()),
            (if x509 { "生效时间" } else { "创建时间" }, time::precise(c.not_before)),
            ("到期时间", c.expires_at.map(time::precise).unwrap_or_else(|| "无限期".to_string())),
            ("域名", c.dns_names.join("、")),
            ("邮箱", c.emails.join("、")),
            ("用户标识", c.user_ids.join("、")),
            (if x509 { "SHA-256 指纹" } else { "OpenPGP 指纹" }, c.fingerprint.clone()),
            ("证书 ID", id.to_string()),
            ("文件 ID", c.attachment_id.to_string()),
        ];
        for (key, value) in fields.into_iter().filter(|(_, s)| !s.is_empty()) {
            details = details.child(
                row()
                    .gap_2()
                    .child(muted(key).w(dim(96.)).flex_shrink_0())
                    .child(div().flex_1().min_w_0().child(value.clone()))
                    .child(tool(format!("copy-{key}"), I::Copy, "复制").on_click(cx.listener(
                        move |_, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()));
                        },
                    ))),
            );
        }
        for link in self.data.links.iter().filter(|l| l.attachment_id == c.attachment_id) {
            let (page, name) = match link.owner {
                Owner::Unit(id) => (Page::Unit(id), self.data.unit(id).map(|u| u.title.clone())),
                Owner::Project(id) => (Page::Project(id), self.data.project(id).map(|u| u.title.clone())),
            };
            if let Some(name) = name {
                details = details.child(
                    row().gap_2().child(muted(page.name()).w(dim(76.))).child(label(name).flex_1()).child(
                        tool(format!("open-{}", link.id), I::ArrowUpRight, "前往")
                            .on_click(cx.listener(move |this, _, w, cx| this.navigate(page, w, cx))),
                    ),
                );
            }
        }
        details
    }
}

fn validity(cert: &Certificate, now: Instant) -> Div {
    let state = cert.validity(now);
    let (name, color) = match state {
        Validity::Revoked => ("已撤销", RED),
        Validity::Expired => ("已过期", RED),
        Validity::Future => ("尚未生效", MUTED),
        Validity::Unlimited => ("无限期", BLUE),
        Validity::Expiring => ("即将到期", ORANGE),
        Validity::Valid => ("有效", GREEN),
    };
    if matches!(state, Validity::Expiring | Validity::Valid)
        && let Some(t) = cert.expires_at
    {
        return badge(
            format!("剩余 {}", time::duration((t - now).num_seconds().max(1), DisplayUnit::Days)),
            color,
        );
    }
    badge(name, color)
}
