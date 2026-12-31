//! SQLite row codecs shared by the desktop views and transactional backups.
use anyhow::Result;
use rusqlite::{Connection, Params, Row, params, types::Type};
use serde::de::DeserializeOwned;

use crate::model::*;

pub(super) fn select<T>(
    connection: &Connection,
    sql: &str,
    args: impl Params,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut stmt = connection.prepare_cached(sql)?;
    let rows = stmt.query_map(args, map)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn json<T: DeserializeOwned>(row: &Row<'_>, name: &str) -> rusqlite::Result<T> {
    let i = row.as_ref().column_index(name)?;
    let data: String = row.get(i)?;
    serde_json::from_str(&data)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(i, Type::Text, Box::new(e)))
}

// Field names are static SQL identifiers. ON CONFLICT preserves rows referenced
// by other tables when an existing id is edited or merged from a backup.
macro_rules! write_row {
    ($db:expr, $table:literal, $id:expr, $($name:ident: $value:expr),+ $(,)?) => {{
        let sql = concat!(
            "INSERT INTO ", $table, " (id", $( ",", stringify!($name), )+
            ") VALUES (?1", $( ",:", stringify!($name), )+
            ") ON CONFLICT(id) DO UPDATE SET ",
            "id=excluded.id", $( ",", stringify!($name), "=excluded.", stringify!($name), )+
        );
        $db.prepare_cached(sql)?.execute(params![$id, $($value),+])?;
        Ok(())
    }};
}

pub(super) fn project(row: &Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row.get("id")?,
        title: row.get("title")?,
        description: row.get("description")?,
        status: row.get("status")?,
        color: row.get("color")?,
        icon: row.get("icon")?,
        sort_order: row.get("sort_order")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

pub(super) fn put_project(db: &Connection, p: &Project) -> Result<()> {
    p.validate()?;
    write_row!(db, "projects", p.id,
        title: p.title, description: p.description, status: p.status, color: p.color, icon: p.icon,
        sort_order: p.sort_order, created_at: p.created_at, updated_at: p.updated_at)
}

pub(super) fn todo(row: &Row<'_>) -> rusqlite::Result<Todo> {
    Ok(Todo {
        id: row.get("id")?,
        project_id: row.get("project_id")?,
        unit_id: row.get("unit_id")?,
        title: row.get("title")?,
        description: row.get("description")?,
        completed_at: row.get("completed_at")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

pub(super) fn put_todo(db: &Connection, t: &Todo) -> Result<()> {
    t.validate()?;
    write_row!(db, "todos", t.id,
        project_id: t.project_id, unit_id: t.unit_id, title: t.title,
        description: t.description, completed_at: t.completed_at,
        created_at: t.created_at, updated_at: t.updated_at)
}

pub(super) fn unit(row: &Row<'_>) -> rusqlite::Result<Unit> {
    Ok(Unit {
        id: row.get("id")?,
        project_id: row.get("project_id")?,
        title: row.get("title")?,
        description: row.get("description")?,
        kind: row.get("type")?,
        status: row.get("status")?,
        priority: row.get("priority")?,
        tags: json(row, "tags")?,
        color: row.get("color")?,
        target_time: row.get("target_time")?,
        start_time: row.get("start_time")?,
        display_unit: row.get("display_unit")?,
        remind_before_days: json(row, "remind_before_days")?,
        remind_after_days: json(row, "remind_after_days")?,
        current_value: row.get::<_, Option<String>>("current_value")?.map(|s| parse_num(&s)).transpose()?,
        target_value: row.get::<_, Option<String>>("target_value")?.map(|s| parse_num(&s)).transpose()?,
        step: parse_num(&row.get::<_, String>("step")?)?,
        unit_label: row.get("unit_label")?,
        allow_exceed: row.get("allow_exceed")?,
        remind_on_values: json(row, "remind_on_values")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn parse_num(s: &str) -> rusqlite::Result<rust_decimal::Decimal> {
    s.parse().map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(e)))
}

pub(super) fn put_unit(db: &Connection, u: &Unit) -> Result<()> {
    u.validate()?;
    write_row!(db, "units", u.id,
        project_id: u.project_id, title: u.title, description: u.description, type: u.kind, status: u.status,
        priority: u.priority, tags: serde_json::to_string(&u.tags)?, color: u.color,
        target_time: u.target_time, start_time: u.start_time, display_unit: u.display_unit,
        remind_before_days: serde_json::to_string(&u.remind_before_days)?,
        remind_after_days: serde_json::to_string(&u.remind_after_days)?,
        current_value: u.current_value.map(|v| v.to_string()),
        target_value: u.target_value.map(|v| v.to_string()), step: u.step.to_string(),
        unit_label: u.unit_label, allow_exceed: u.allow_exceed,
        remind_on_values: serde_json::to_string(&u.remind_on_values)?,
        created_at: u.created_at, updated_at: u.updated_at)
}

pub(super) fn log(row: &Row<'_>) -> rusqlite::Result<UnitLog> {
    Ok(UnitLog {
        id: row.get("id")?,
        unit_id: row.get("unit_id")?,
        delta: parse_num(&row.get::<_, String>("delta")?)?,
        value_before: parse_num(&row.get::<_, String>("value_before")?)?,
        value_after: parse_num(&row.get::<_, String>("value_after")?)?,
        note: row.get("note")?,
        operated_at: row.get("operated_at")?,
    })
}

pub(super) fn put_log(db: &Connection, l: &UnitLog) -> Result<()> {
    write_row!(db, "unit_logs", l.id,
        unit_id: l.unit_id, delta: l.delta.to_string(), value_before: l.value_before.to_string(),
        value_after: l.value_after.to_string(), note: l.note, operated_at: l.operated_at)
}

pub(super) fn notification(row: &Row<'_>) -> rusqlite::Result<Notification> {
    Ok(Notification {
        id: row.get("id")?,
        unit_id: row.get("unit_id")?,
        level: row.get("level")?,
        message: row.get("message")?,
        is_read: row.get("is_read")?,
        triggered_at: row.get("triggered_at")?,
        read_at: row.get("read_at")?,
    })
}

pub(super) fn put_notification(db: &Connection, n: &Notification) -> Result<()> {
    write_row!(db, "notifications", n.id,
        unit_id: n.unit_id, level: n.level, message: n.message, is_read: n.is_read,
        triggered_at: n.triggered_at, read_at: n.read_at)
}

pub(super) fn attachment(row: &Row<'_>) -> rusqlite::Result<Attachment> {
    Ok(Attachment {
        id: row.get("id")?,
        filename: row.get("filename")?,
        content_type: row.get("content_type")?,
        size: row.get("size")?,
        created_at: row.get("created_at")?,
    })
}

pub(super) fn put_attachment(db: &Connection, a: &Attachment, content: &[u8]) -> Result<()> {
    write_row!(db, "attachments", a.id,
        filename: a.filename, content_type: a.content_type, size: a.size, created_at: a.created_at, content: content)
}

pub(super) fn certificate(row: &Row<'_>) -> rusqlite::Result<Certificate> {
    Ok(Certificate {
        id: row.get("id")?,
        attachment_id: row.get("attachment_id")?,
        kind: row.get("type")?,
        common_name: row.get("common_name")?,
        subject: row.get("subject")?,
        issuer: row.get("issuer")?,
        serial_number: row.get("serial_number")?,
        fingerprint: row.get("fingerprint")?,
        algorithm: row.get("algorithm")?,
        dns_names: json(row, "dns_names")?,
        emails: json(row, "emails")?,
        user_ids: json(row, "user_ids")?,
        not_before: row.get("not_before")?,
        expires_at: row.get("expires_at")?,
        revoked: row.get("revoked")?,
        countdown_unit_id: row.get("countdown_unit_id")?,
    })
}

pub(super) fn put_certificate(db: &Connection, c: &Certificate) -> Result<()> {
    write_row!(db, "certificates", c.id,
        attachment_id: c.attachment_id, type: c.kind, common_name: c.common_name, subject: c.subject,
        issuer: c.issuer, serial_number: c.serial_number, fingerprint: c.fingerprint, algorithm: c.algorithm,
        dns_names: serde_json::to_string(&c.dns_names)?, emails: serde_json::to_string(&c.emails)?,
        user_ids: serde_json::to_string(&c.user_ids)?, not_before: c.not_before, expires_at: c.expires_at,
        revoked: c.revoked, countdown_unit_id: c.countdown_unit_id)
}

pub(super) fn link(row: &Row<'_>) -> rusqlite::Result<Link> {
    Ok(Link {
        id: row.get("id")?,
        attachment_id: row.get("attachment_id")?,
        owner: match row.get("project_id")? {
            Some(id) => Owner::Project(id),
            None => Owner::Unit(row.get("unit_id")?),
        },
        created_at: row.get("created_at")?,
    })
}

pub(super) fn put_link(db: &Connection, link: &Link) -> Result<()> {
    let (project_id, unit_id) = match link.owner {
        Owner::Project(id) => (Some(id), None),
        Owner::Unit(id) => (None, Some(id)),
    };
    db.execute(
        "INSERT INTO attachment_links(id, attachment_id, project_id, unit_id, created_at)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET attachment_id=excluded.attachment_id, project_id=excluded.project_id,
             unit_id=excluded.unit_id, created_at=excluded.created_at
         ON CONFLICT DO NOTHING",
        params![link.id, link.attachment_id, project_id, unit_id, link.created_at],
    )?;
    Ok(())
}
