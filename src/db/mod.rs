//! One embedded SQLite connection. No service or transport sits between a view
//! and these operations. Files and logs are loaded separately from the catalog.
use std::{collections::HashMap, path::Path, time::Duration};

use anyhow::{Context, Result, ensure};
use chrono::Utc;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use rust_decimal::Decimal;

use crate::{certificates::PublicFile, model::*, reminders::Reminder, time::Instant};
use rows::*;

pub mod backup;
mod rows;

const DB_VERSION: i32 = 3;
const APP_ID: i32 = 0x544d4752; // TMGR
pub const PAGE_SIZE: usize = 20;

pub struct Store {
    connection: Connection,
}

#[derive(Default)]
pub struct Catalog {
    data_version: i64,
    pub projects: Vec<Project>,
    pub units: Vec<Unit>,
    unit_indices: HashMap<Id, usize>,
    pub todos: Vec<Todo>,
    pub attachments: Vec<Attachment>,
    pub certificates: Vec<Certificate>,
    pub links: Vec<Link>,
    pub unread: usize,
    pub notification_count: usize,
}

impl Catalog {
    pub fn project(&self, id: Id) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == id)
    }

    pub fn unit(&self, id: Id) -> Option<&Unit> {
        self.unit_indices
            .get(&id)
            .and_then(|&i| self.units.get(i))
            .filter(|u| u.id == id)
            .or_else(|| self.units.iter().find(|u| u.id == id))
    }

    pub fn todo(&self, id: Id) -> Option<&Todo> {
        self.todos.iter().find(|t| t.id == id)
    }

    /// (completed, total) for a project, timer or the whole workspace.
    pub fn todo_progress(&self, scope: Option<Owner>) -> (usize, usize) {
        self.todos
            .iter()
            .filter(|t| scope.is_none_or(|owner| t.belongs_to(owner)))
            .fold((0, 0), |(done, total), t| (done + usize::from(t.completed_at.is_some()), total + 1))
    }

    pub fn linked(&self, attachment_id: Id, owner: Owner) -> bool {
        self.links.iter().any(|l| l.attachment_id == attachment_id && l.owner == owner)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Change {
    Up,
    Down,
    Set(Decimal),
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path).with_context(|| format!("无法打开数据库 {}", path.display()))?;
        Self::init(db)
    }

    /// Independent connection for background downloads and consistent backups.
    pub fn open_read_only(path: &Path) -> Result<Self> {
        Self::open_existing(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
    }

    // Workers must never create or upgrade a database if the file moved.
    fn open_existing(path: &Path, flags: OpenFlags) -> Result<Self> {
        let db = Connection::open_with_flags(path, flags)?;
        db.busy_timeout(Duration::from_secs(3))?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.pragma_update(None, "trusted_schema", false)?;
        let application: i32 = db.query_one("PRAGMA application_id", [], |r| r.get(0))?;
        let version: i32 = db.query_one("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(application == APP_ID && version == DB_VERSION, "无法识别任务管理器数据库");
        Ok(Self { connection: db })
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut db: Connection) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(3))?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.pragma_update(None, "trusted_schema", false)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i32 = tx.query_one("PRAGMA user_version", [], |r| r.get(0))?;
        let application: i32 = tx.query_one("PRAGMA application_id", [], |r| r.get(0))?;
        if version == 0 && application == 0 {
            let objects: usize =
                tx.query_one("SELECT count(*) FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'", [], |r| {
                    r.get(0)
                })?;
            ensure!(objects == 0, "此文件已有其他数据库表，请使用新的 SQLite 文件");
            tx.execute_batch(include_str!("schema.sql"))?;
            tx.pragma_update(None, "application_id", APP_ID)?;
        } else {
            ensure!(application == APP_ID, "没有识别到任务管理器数据库，请检查文件路径");
            ensure!((1..=DB_VERSION).contains(&version), "数据库版本 {version} 不受支持");
        }
        if version < 2 {
            tx.execute_batch(include_str!("dismissed.sql"))?;
        }
        if version < 3 {
            tx.execute_batch(include_str!("todos.sql"))?;
        }
        tx.commit()?;
        // A rollback journal only exists during a write or crash recovery.
        if db.path().is_some_and(|s| !s.is_empty()) {
            let journal: String = db.query_one("PRAGMA journal_mode = DELETE", [], |r| r.get(0))?;
            ensure!(journal == "delete", "无法使用 SQLite 单文件模式");
        }
        Ok(Self { connection: db })
    }

    fn write(&mut self, f: impl FnOnce(&Connection) -> Result<()>) -> Result<()> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        f(&tx)?;
        tx.commit()?;
        Ok(())
    }

    pub fn preference(&self, name: &str) -> Result<Option<String>> {
        Ok(self
            .connection
            .query_one("SELECT value FROM preferences WHERE key=?", [name], |r| r.get(0))
            .optional()?)
    }

    pub fn set_preference(&self, name: &str, value: &str) -> Result<()> {
        self.connection.execute(
            "INSERT INTO preferences(key,value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [name, value],
        )?;
        Ok(())
    }

    /// SQLite changes this connection-local counter for writes by another process.
    pub fn has_external_changes(&self, snapshot: &Catalog) -> Result<bool> {
        let version: i64 = self.connection.query_one("PRAGMA data_version", [], |r| r.get(0))?;
        Ok(snapshot.data_version != version)
    }

    pub fn catalog(&self) -> Result<Catalog> {
        let db = self.connection.unchecked_transaction()?;
        let units = select(&db, "SELECT * FROM units ORDER BY created_at DESC", [], unit)?;
        let data = Catalog {
            data_version: db.query_one("PRAGMA data_version", [], |r| r.get(0))?,
            projects: select(
                &db,
                "SELECT * FROM projects ORDER BY sort_order, created_at DESC",
                [],
                project,
            )?,
            unit_indices: units.iter().enumerate().map(|(i, u)| (u.id, i)).collect(),
            units,
            // All lists share this order, including project and timer previews.
            todos: select(
                &db,
                "SELECT t.* FROM todos t LEFT JOIN units u ON u.id=t.unit_id AND u.type='time_countdown'
                 ORDER BY t.completed_at IS NOT NULL, t.completed_at DESC, u.target_time IS NULL,
                          u.target_time, t.created_at DESC, t.rowid DESC",
                [],
                todo,
            )?,
            attachments: select(
                &db,
                "SELECT id, filename, content_type, size, created_at FROM attachments ORDER BY created_at DESC",
                [],
                attachment,
            )?,
            certificates: select(&db, "SELECT * FROM certificates ORDER BY rowid", [], certificate)?,
            links: select(&db, "SELECT * FROM attachment_links ORDER BY created_at", [], link)?,
            unread: db.query_one("SELECT count(*) FROM notifications WHERE is_read=0", [], |r| r.get(0))?,
            notification_count: db.query_one("SELECT count(*) FROM notifications", [], |r| r.get(0))?,
        };
        db.commit()?;
        Ok(data)
    }

    /// Compare the edit's starting snapshot inside the same write transaction.
    /// An edit may outlive a change, deletion or restore in a second window.
    pub fn save_project(&mut self, item: &Project, original: Option<&Project>) -> Result<()> {
        self.write(|db| {
            let saved = db.query_row("SELECT * FROM projects WHERE id=?", [item.id], project).optional()?;
            ensure!(saved.as_ref() == original, "项目已更改或删除，请关闭表单并刷新后重试");
            let mut item = item.clone();
            item.updated_at = Utc::now();
            put_project(db, &item)
        })
    }

    pub fn delete_project(&self, id: Id) -> Result<()> {
        changed(self.connection.execute("DELETE FROM projects WHERE id=?", [id])?)
    }

    /// An optional new timer and its todo must either both be written or neither.
    pub fn save_todo(
        &mut self,
        item: &Todo,
        original: Option<&Todo>,
        new_timer: Option<(Kind, Instant)>,
    ) -> Result<()> {
        self.write(|db| {
            let saved = db.query_row("SELECT * FROM todos WHERE id=?", [item.id], todo).optional()?;
            ensure!(saved.as_ref() == original, "待办已更改或删除，请关闭表单并刷新后重试");
            if let Some(id) = item.project_id {
                let exists: bool =
                    db.query_one("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?)", [id], |r| r.get(0))?;
                ensure!(exists, "所选项目已删除，请取消关联或刷新后再试");
            }
            let mut item = item.clone();
            item.updated_at = Utc::now();
            if let Some((kind, time)) = new_timer {
                let mut timer = Unit::new(&item.title, kind);
                match kind {
                    Kind::TimeDown => timer.target_time = Some(time),
                    Kind::TimeUp => timer.start_time = Some(time),
                    _ => anyhow::bail!("待办只能关联时间倒计时或时间正计时单元"),
                }
                timer.project_id = item.project_id;
                put_unit(db, &timer)?;
                item.unit_id = Some(timer.id);
            }
            put_todo(db, &item)
        })
    }

    pub fn delete_todo(&self, id: Id) -> Result<()> {
        changed(self.connection.execute("DELETE FROM todos WHERE id=?", [id])?)
    }

    pub fn assign_todos(&mut self, todos: &[Id], owner: Owner) -> Result<()> {
        self.write(|db| {
            let (sql, target) = match owner {
                Owner::Project(id) => ("UPDATE todos SET project_id=?, updated_at=? WHERE id=?", id),
                Owner::Unit(id) => ("UPDATE todos SET unit_id=?, updated_at=? WHERE id=?", id),
            };
            let mut stmt = db.prepare(sql)?;
            let now = Utc::now();
            for id in todos {
                changed(stmt.execute(params![target, now, id])?)?;
            }
            Ok(())
        })
    }

    pub fn save_unit(&mut self, unit: &Unit, original: Option<&Unit>) -> Result<()> {
        let mut item = unit.clone();
        item.updated_at = Utc::now();
        if item.kind.is_count() {
            item.check_value(item.value())?;
        }
        self.write(|db| {
            let before = find_unit(db, item.id)?;
            ensure!(before.as_ref() == original, "单元已更改或删除，请关闭表单并刷新后重试");
            if let Some(old) = &before {
                ensure!(old.kind == item.kind, "不能更改已有单元的计时类型");
            }
            put_unit(db, &item)?;
            if let Some(old) = before
                && item.kind.is_count()
                && old.value() != item.value()
            {
                record_change(db, &old, item.value(), "编辑单元", item.updated_at)?;
            }
            Ok(())
        })
    }

    pub fn delete_unit(&self, id: Id) -> Result<()> {
        changed(self.connection.execute("DELETE FROM units WHERE id=?", [id])?)
    }

    pub fn set_status(&self, id: Id, status: Status) -> Result<()> {
        changed(
            self.connection.execute(
                "UPDATE units SET status=?, updated_at=? WHERE id=?",
                params![status, Utc::now(), id],
            )?,
        )
    }

    pub fn assign(&mut self, units: &[Id], project: Option<Id>) -> Result<()> {
        self.write(|db| {
            let mut stmt = db.prepare("UPDATE units SET project_id=?, updated_at=? WHERE id=?")?;
            let now = Utc::now();
            for id in units {
                changed(stmt.execute(params![project, now, id])?)?;
            }
            Ok(())
        })
    }

    pub fn change(&mut self, id: Id, change: Change, note: &str) -> Result<()> {
        self.write(|db| {
            let unit = find_unit(db, id)?.context("计时单元不存在")?;
            let value = match change {
                Change::Set(v) => Some(v),
                Change::Up => unit.value().checked_add(unit.step),
                Change::Down => unit.value().checked_sub(unit.step),
            }
            .context("数值超出支持范围")?;
            unit.check_value(value)?;
            let now = Utc::now();
            record_change(db, &unit, value, note, now)?;
            changed(db.execute(
                "UPDATE units SET current_value=?, updated_at=? WHERE id=?",
                params![value.to_string(), now, id],
            )?)
        })
    }

    pub fn logs(&self, id: Id, page: usize) -> Result<(usize, Vec<UnitLog>)> {
        let total =
            self.connection
                .query_one("SELECT count(*) FROM unit_logs WHERE unit_id=?", [id], |r| r.get(0))?;
        let logs = select(
            &self.connection,
            "SELECT * FROM unit_logs WHERE unit_id=? ORDER BY operated_at DESC, rowid DESC LIMIT ? OFFSET ?",
            params![id, PAGE_SIZE, page * PAGE_SIZE],
            log,
        )?;
        Ok((total, logs))
    }

    pub fn notifications(
        &self,
        read: Option<bool>,
        level: Option<Level>,
        page: usize,
    ) -> Result<(usize, Vec<Notification>)> {
        let tx = self.connection.unchecked_transaction()?;
        let total: usize = tx.query_one(
            "SELECT count(*) FROM notifications
             WHERE (?1 IS NULL OR is_read=?1) AND (?2 IS NULL OR level=?2)",
            params![read, level],
            |r| r.get(0),
        )?;
        let index = page.min(total.saturating_sub(1) / PAGE_SIZE);
        let rows = select(
            &tx,
            "SELECT * FROM notifications WHERE (?1 IS NULL OR is_read=?1) AND (?2 IS NULL OR level=?2)
             ORDER BY triggered_at DESC, rowid DESC LIMIT ? OFFSET ?",
            params![read, level, PAGE_SIZE, index * PAGE_SIZE],
            notification,
        )?;
        tx.commit()?;
        Ok((total, rows))
    }

    pub fn mark_read(&self, id: Option<Id>) -> Result<()> {
        self.connection.execute(
            "UPDATE notifications SET is_read=1, read_at=? WHERE is_read=0 AND (?2 IS NULL OR id=?2)",
            params![Utc::now(), id],
        )?;
        Ok(())
    }

    pub fn delete_notification(&mut self, id: Id) -> Result<()> {
        self.write(|db| {
            db.execute(
                "INSERT INTO dismissed_reminders(unit_id,level,triggered_at)
                        SELECT unit_id,level,triggered_at FROM notifications WHERE id=?
                        ON CONFLICT(unit_id,level) DO UPDATE
                        SET triggered_at=max(dismissed_reminders.triggered_at,excluded.triggered_at)",
                [id],
            )?;
            changed(db.execute("DELETE FROM notifications WHERE id=?", [id])?)
        })
    }
}

fn changed(n: usize) -> Result<()> {
    ensure!(n == 1, "记录不存在或已删除，请刷新后重试");
    Ok(())
}

fn find_unit(db: &Connection, id: Id) -> Result<Option<Unit>> {
    Ok(db.query_row("SELECT * FROM units WHERE id=?", [id], unit).optional()?)
}

fn record_change(db: &Connection, unit: &Unit, next: Decimal, note: &str, now: Instant) -> Result<()> {
    ensure!(note.chars().count() <= 512, "备注不能超过 512 个字符");
    let before = unit.value();
    put_log(
        db,
        &UnitLog {
            id: Id::new_v4(),
            unit_id: unit.id,
            delta: next.checked_sub(before).context("变更量超出支持范围")?,
            value_before: before,
            value_after: next,
            note: note.into(),
            operated_at: now,
        },
    )
}

impl Store {
    pub fn add_file(&mut self, file: PublicFile, owner: Option<Owner>) -> Result<Id> {
        let id = file.meta.id;
        self.write(|db| {
            put_attachment(db, &file.meta, &file.content)?;
            for cert in &file.certificates {
                put_certificate(db, cert)?;
            }
            if let Some(owner) = owner {
                link_file(db, id, owner)?;
            }
            Ok(())
        })?;
        Ok(id)
    }

    pub fn file_bytes(&self, id: Id) -> Result<Vec<u8>> {
        Ok(self.connection.query_one("SELECT content FROM attachments WHERE id=?", [id], |r| r.get(0))?)
    }

    pub fn delete_file(&self, id: Id) -> Result<()> {
        changed(self.connection.execute("DELETE FROM attachments WHERE id=?", [id])?)
    }

    pub fn link_files(&mut self, files: &[Id], owner: Owner) -> Result<()> {
        self.write(|db| {
            for id in files {
                link_file(db, *id, owner)?;
            }
            Ok(())
        })
    }

    pub fn unlink(&self, file: Id, owner: Owner) -> Result<()> {
        let (sql, id) = match owner {
            Owner::Project(id) => ("DELETE FROM attachment_links WHERE attachment_id=? AND project_id=?", id),
            Owner::Unit(id) => ("DELETE FROM attachment_links WHERE attachment_id=? AND unit_id=?", id),
        };
        self.connection.execute(sql, [file, id])?;
        Ok(())
    }

    pub fn countdown(&mut self, id: Id) -> Result<Id> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let cert = tx.query_one("SELECT * FROM certificates WHERE id=?", [id], certificate)?;
        ensure!(!cert.revoked, "已撤销的证书无法生成到期倒计时");
        let deadline = cert.expires_at.context("证书没有到期时间")?;
        if let Some(unit) = cert.countdown_unit_id {
            return Ok(unit);
        }
        let name: String = cert.name().chars().take(123).collect();
        let mut item = Unit::new(format!("{name} 证书到期"), Kind::TimeDown);
        item.target_time = Some(deadline);
        item.remind_before_days = vec![30, 7, 1];
        item.tags.push("证书".into());
        item.project_id = tx
            .query_row(
                "SELECT project_id FROM attachment_links WHERE attachment_id=? AND project_id IS NOT NULL
             ORDER BY created_at, rowid LIMIT 1",
                [cert.attachment_id],
                |r| r.get(0),
            )
            .optional()?;
        put_unit(&tx, &item)?;
        link_file(&tx, cert.attachment_id, Owner::Unit(item.id))?;
        tx.execute("UPDATE certificates SET countdown_unit_id=? WHERE id=?", [item.id, id])?;
        tx.commit()?;
        Ok(item.id)
    }
}

fn link_file(db: &Connection, attachment_id: Id, owner: Owner) -> Result<()> {
    put_link(db, &Link { id: Id::new_v4(), attachment_id, owner, created_at: Utc::now() })
}

impl Store {
    /// Serialize read/check/insert across app instances. Caller can deliver
    /// outbound mail only for newly committed reminders.
    pub fn scan(&mut self, now: Instant) -> Result<Vec<Reminder>> {
        use crate::{reminders, time};
        use chrono::{TimeDelta, TimeZone};
        let start = time::beijing()
            .from_local_datetime(&time::date(now).into())
            .single()
            .context("无效的提醒日期")?
            .with_timezone(&Utc);
        let end = start + TimeDelta::days(1);
        let mut inserted = Vec::new();
        self.write(|db| {
            db.execute("DELETE FROM dismissed_reminders WHERE triggered_at < ?", [start])?;
            let mut existing = db.prepare(
                "SELECT EXISTS(SELECT 1 FROM notifications
                   WHERE unit_id=?1 AND level=?2 AND triggered_at>=?3 AND triggered_at<?4
                 UNION ALL SELECT 1 FROM dismissed_reminders
                   WHERE unit_id=?1 AND level=?2 AND triggered_at>=?3 AND triggered_at<?4)",
            )?;
            let mut active = db.prepare("SELECT * FROM units WHERE status='active'")?;
            for row in active.query_map([], unit)? {
                if let Some(reminder) = reminders::due(&row?, now) {
                    let n = &reminder.notification;
                    let exists: bool =
                        existing.query_row(params![n.unit_id, n.level, start, end], |r| r.get(0))?;
                    if !exists {
                        put_notification(db, n)?;
                        inserted.push(reminder);
                    }
                }
            }
            Ok(())
        })?;
        Ok(inserted)
    }
}
