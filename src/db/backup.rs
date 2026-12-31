//! JSON interchange with ops-task-manager-backup schema 1–4. File selection
//! and confirmation are handled in the UI, only validated backups get applied.
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    io::Write,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::Utc;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tempfile::NamedTempFile;

use super::{Store, rows::*};
use crate::{certificates, model::*, time::Instant};

const FORMAT: &str = "ops-task-manager-backup";
const SCHEMA: u32 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Strategy {
    #[default]
    Merge,
    Overwrite,
}

impl Strategy {
    pub fn label(self) -> &'static str {
        match self {
            Self::Merge => "合并导入",
            Self::Overwrite => "覆盖恢复",
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Application {
    name: String,
    version: String,
}

#[derive(Serialize, Deserialize)]
struct File {
    #[serde(flatten)]
    meta: Attachment,
    #[serde(serialize_with = "encode", deserialize_with = "decode")]
    content: Vec<u8>,
}

fn encode<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&STANDARD.encode(bytes))
}

fn decode<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<u8>, D::Error> {
    let s = String::deserialize(de)?;
    STANDARD.decode(s).map_err(serde::de::Error::custom)
}

// Older exports may have links to features removed on the slim branch.
fn links<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<Link>, D::Error> {
    let rows: Vec<serde_json::Value> = nullable_list(de)?;
    rows.into_iter()
        .filter(|row| matches!(row["owner_type"].as_str(), Some("project" | "unit")))
        .map(|row| serde_json::from_value(row).map_err(serde::de::Error::custom))
        .collect()
}

#[derive(Serialize, Deserialize)]
struct Data {
    #[serde(deserialize_with = "nullable_list")]
    projects: Vec<Project>,
    #[serde(deserialize_with = "nullable_list")]
    units: Vec<Unit>,
    // "todos" in old exports belonged to a separate, group-based feature.
    // Give project/timer-based todos their own unambiguous field.
    #[serde(skip_serializing_if = "Option::is_none")]
    todo_items: Option<Vec<Todo>>,
    #[serde(default, deserialize_with = "nullable_list")]
    unit_logs: Vec<UnitLog>,
    #[serde(default, deserialize_with = "nullable_list")]
    notifications: Vec<Notification>,
    #[serde(default, deserialize_with = "nullable_list")]
    attachments: Vec<File>,
    #[serde(default, deserialize_with = "nullable_list")]
    certificates: Vec<Certificate>,
    #[serde(default, deserialize_with = "links")]
    attachment_links: Vec<Link>,
}

#[derive(Serialize, Deserialize)]
struct Package {
    #[serde(default)]
    format: String,
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    exported_at: Option<Instant>,
    #[serde(default)]
    encoding: String,
    #[serde(default)]
    app: Option<Application>,
    data: Data,
}

pub struct Backup(Data);

impl Backup {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let bytes = decode_text(bytes)?;
        let package: Package = serde_json::from_slice(&bytes).context("备份文件 JSON 格式错误")?;
        ensure!(
            matches!(package.format.as_str(), "" | FORMAT | "ops-task-manager-export"),
            "不支持的备份格式"
        );
        ensure!(package.schema_version <= SCHEMA, "备份版本过高，请更新应用");
        let mut data = package.data;
        ensure!((package.schema_version >= 4) == data.todo_items.is_some(), "待办数据与备份版本不匹配");
        if let Some(todos) = &data.todo_items {
            unique(todos.iter().map(|t| t.id))?;
            for t in todos {
                t.validate()?;
            }
        }
        unique(data.projects.iter().map(|p| p.id))?;
        unique(data.units.iter().map(|u| u.id))?;
        unique(data.notifications.iter().map(|n| n.id))?;
        unique(data.unit_logs.iter().map(|l| l.id))?;
        unique(data.attachments.iter().map(|a| a.meta.id))?;
        unique(data.certificates.iter().map(|c| c.id))?;
        unique(data.attachment_links.iter().map(|l| l.id))?;
        for p in &data.projects {
            p.validate()?;
        }
        for u in &data.units {
            u.validate()?;
        }
        reparse_files(&mut data)?;
        Ok(Self(data))
    }

    pub fn summary(&self) -> String {
        let d = &self.0;
        format!(
            "{} 个项目，{} 条待办，{} 个单元，{} 条记录，{} 条通知，{} 个附件，{} 张证书，{} 个关联",
            d.projects.len(),
            d.todo_items.as_ref().map_or(0, Vec::len),
            d.units.len(),
            d.unit_logs.len(),
            d.notifications.len(),
            d.attachments.len(),
            d.certificates.len(),
            d.attachment_links.len()
        )
    }
}

fn unique(ids: impl Iterator<Item = Id>) -> Result<()> {
    let mut found = HashSet::new();
    for id in ids {
        ensure!(!id.is_nil() && found.insert(id), "备份中出现重复或空的 ID");
    }
    Ok(())
}

fn reparse_files(data: &mut Data) -> Result<()> {
    let mut by_file = HashMap::<Id, Vec<Certificate>>::new();
    for cert in data.certificates.drain(..) {
        by_file.entry(cert.attachment_id).or_default().push(cert);
    }
    let mut files = HashSet::new();
    for file in &mut data.attachments {
        let meta = &mut file.meta;
        meta.filename = certificates::filename_only(&meta.filename)?.to_owned();
        meta.size = file.content.len() as u64;
        meta.content_type = "application/octet-stream".into();
        files.insert(meta.id);
        let mut saved = by_file.remove(&meta.id).context("缺少证书元数据")?;
        let parsed = certificates::parse(meta.id, &file.content)
            .with_context(|| format!("无效的附件 {}", meta.filename))?;
        ensure!(parsed.len() == saved.len(), "附件 {} 的证书信息不完整", meta.filename);
        for mut cert in parsed {
            let index = saved
                .iter()
                .position(|c| c.fingerprint.eq_ignore_ascii_case(&cert.fingerprint))
                .context("证书指纹与原文件不匹配")?;
            let old = saved.swap_remove(index);
            cert.id = old.id;
            cert.countdown_unit_id = old.countdown_unit_id;
            data.certificates.push(cert);
        }
    }
    ensure!(
        by_file.is_empty() && data.attachment_links.iter().all(|l| files.contains(&l.attachment_id)),
        "备份中缺少原始证书附件"
    );
    Ok(())
}

fn decode_text(bytes: &[u8]) -> Result<Cow<'_, [u8]>> {
    let from_bytes = match bytes {
        [0xff, 0xfe, ..] => u16::from_le_bytes,
        [0xfe, 0xff, ..] => u16::from_be_bytes,
        _ => return Ok(Cow::Borrowed(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))),
    };
    ensure!(bytes.len().is_multiple_of(2), "UTF-16 备份不完整");
    let words: Vec<_> = bytes[2..].as_chunks::<2>().0.iter().copied().map(from_bytes).collect();
    Ok(Cow::Owned(String::from_utf16(&words)?.into_bytes()))
}

impl Store {
    /// Apply the confirmed preview on a worker connection to the same file.
    pub fn restore(path: &Path, backup: &Backup, strategy: Strategy) -> Result<usize> {
        Self::open_existing(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?.import(backup, strategy)
    }

    pub fn export(&self) -> Result<Vec<u8>> {
        let tx = self.connection.unchecked_transaction()?;
        let todos = select(&tx, "SELECT * FROM todos ORDER BY created_at, rowid", [], todo)?;
        let data = Data {
            projects: select(&tx, "SELECT * FROM projects ORDER BY sort_order, created_at", [], project)?,
            units: select(&tx, "SELECT * FROM units ORDER BY created_at", [], unit)?,
            todo_items: (!todos.is_empty()).then_some(todos),
            notifications: select(
                &tx,
                "SELECT * FROM notifications ORDER BY triggered_at",
                [],
                notification,
            )?,
            unit_logs: select(&tx, "SELECT * FROM unit_logs ORDER BY operated_at", [], log)?,
            attachments: select(&tx, "SELECT * FROM attachments ORDER BY created_at", [], |row| {
                Ok(File { meta: attachment(row)?, content: row.get("content")? })
            })?,
            certificates: select(&tx, "SELECT * FROM certificates ORDER BY rowid", [], certificate)?,
            attachment_links: select(&tx, "SELECT * FROM attachment_links ORDER BY created_at", [], link)?,
        };
        tx.commit()?;
        let package = Package {
            format: FORMAT.into(),
            // Keep workspaces without todos readable by GPUI 2.0.
            schema_version: if data.todo_items.is_some() { SCHEMA } else { 3 },
            exported_at: Some(Utc::now()),
            encoding: "utf-8".into(),
            app: Some(Application { name: "Taskmgr Lite".into(), version: env!("CARGO_PKG_VERSION").into() }),
            data,
        };
        Ok(serde_json::to_vec_pretty(&package)?)
    }

    /// Returns the number of references to soft-deleted legacy records omitted
    /// during restore. Any other write failure rolls back even in overwrite mode.
    pub fn import(&mut self, backup: &Backup, strategy: Strategy) -> Result<usize> {
        let data = &backup.0;
        let mut skipped = 0;
        self.write(|tx| {
            if strategy == Strategy::Overwrite {
                tx.execute_batch(
                    "DELETE FROM todos; DELETE FROM attachments; DELETE FROM units; DELETE FROM projects;",
                )?;
            }
            for p in &data.projects {
                put_project(tx, p)?;
            }
            for u in &data.units {
                put_unit(tx, u)?;
            }
            if let Some(todos) = &data.todo_items {
                for t in todos {
                    put_todo(tx, t).with_context(|| format!("无法恢复待办「{}」", t.title))?;
                }
            }
            let units: HashSet<Id> =
                select(tx, "SELECT id FROM units", [], |r| r.get(0))?.into_iter().collect();
            let projects: HashSet<Id> =
                select(tx, "SELECT id FROM projects", [], |r| r.get(0))?.into_iter().collect();
            for n in &data.notifications {
                if units.contains(&n.unit_id) {
                    put_notification(tx, n)?;
                } else {
                    skipped += 1;
                }
            }
            for l in &data.unit_logs {
                if units.contains(&l.unit_id) {
                    put_log(tx, l)?;
                } else {
                    skipped += 1;
                }
            }
            for a in &data.attachments {
                put_attachment(tx, &a.meta, &a.content)?;
                // The binary file is authoritative even on a merge. Do not
                // leave certificates from a previous version of the same file.
                tx.execute("DELETE FROM certificates WHERE attachment_id=?", [a.meta.id])?;
            }
            for c in &data.certificates {
                let mut c = c.clone();
                if c.countdown_unit_id.is_some_and(|id| !units.contains(&id)) {
                    skipped += 1;
                    c.countdown_unit_id = None;
                }
                put_certificate(tx, &c)?;
            }
            for l in &data.attachment_links {
                let live = match l.owner {
                    Owner::Project(id) => projects.contains(&id),
                    Owner::Unit(id) => units.contains(&id),
                };
                if live {
                    put_link(tx, l)?;
                } else {
                    skipped += 1;
                }
            }
            Ok(())
        })?;
        Ok(skipped)
    }
}

/// Write beside the destination before replacing it. Never truncate the open
/// database if it is mistakenly selected in a save dialog.
pub fn write_file(path: &Path, bytes: &[u8], database: &Path) -> Result<()> {
    let destination = std::path::absolute(path)?;
    let name = destination.file_name().context("保存路径无效")?;
    let dir = destination.parent().context("保存路径无效")?.canonicalize()?;
    let database = database.canonicalize()?;
    let output = dir.join(name);
    let target = if output.try_exists()? { output.canonicalize()? } else { output.clone() };
    for suffix in ["", "-journal", "-wal", "-shm"] {
        let mut reserved = database.as_os_str().to_owned();
        reserved.push(suffix);
        ensure!(
            target.as_os_str() != reserved && output.as_os_str() != reserved,
            "不能覆盖正在使用的数据库或日志文件"
        );
    }
    let mut temp = NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(output)?;
    Ok(())
}
