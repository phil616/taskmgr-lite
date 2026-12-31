use anyhow::Result;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use taskmgr_lite::{
    certificates::PublicFile,
    db::{
        Change, Store,
        backup::{Backup, Strategy, write_file},
    },
    model::*,
    time::parse,
};

fn populated() -> Result<(Store, Id)> {
    let mut db = Store::in_memory()?;
    let p = Project::new("研发");
    let mut u = Unit::new("投入", Kind::CountUp);
    u.project_id = Some(p.id);
    u.step = Decimal::new(123, 2);
    u.remind_on_values = vec![Decimal::ONE];
    db.save_project(&p, None)?;
    db.save_unit(&u, None)?;
    db.change(u.id, Change::Up, "半天")?;
    db.scan(parse("2026-02-03 16:00:00")?)?;
    let file = PublicFile::new("ecc.pem", include_bytes!("fixtures/example.pem").to_vec())?;
    let cert = file.certificates()[0].id;
    db.add_file(file, Some(Owner::Project(p.id)))?;
    db.countdown(cert)?;
    db.add_file(PublicFile::new("public.asc", include_bytes!("fixtures/gpg-v6.asc").to_vec())?, None)?;
    Ok((db, u.id))
}

#[test]
fn json_roundtrip_merge_and_overwrite() -> Result<()> {
    let (db, id) = populated()?;
    let mut destination = Store::in_memory()?;
    destination.set_preference("zoom", "150")?;
    let extra = Project::new("本地保留");
    destination.save_project(&extra, None)?;
    let raw = db.export()?;
    let original: Value = serde_json::from_slice(&raw)?;
    assert_eq!(original["format"], "ops-task-manager-backup");
    assert_eq!(original["app"]["name"], "Taskmgr Lite");
    assert_eq!(original["app"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(original["schema_version"], 3);
    assert_eq!(original["data"]["units"][0]["current_value"], json!(1.23));
    assert_eq!(original["data"]["attachment_links"][0]["owner_type"], "project");
    assert_eq!(original["data"]["notifications"].as_array().unwrap().len(), 1);
    let backup = Backup::read(&raw)?;
    for _ in 0..2 {
        assert_eq!(destination.import(&backup, Strategy::Merge)?, 0);
        let data = destination.catalog()?;
        assert_eq!(data.units.len(), 2);
        assert_eq!(data.projects.len(), 2);
        assert_eq!(data.links.len(), 2);
        assert_eq!(data.certificates.len(), 2);
        assert_eq!(destination.logs(id, 0)?.0, 1);
    }
    destination.import(&backup, Strategy::Overwrite)?;
    let restored: Value = serde_json::from_slice(&destination.export()?)?;
    assert_eq!(original["data"], restored["data"]);
    assert_eq!(destination.preference("zoom")?.as_deref(), Some("150"));
    Ok(())
}

#[test]
fn atomic_overwrite_and_file_validation() -> Result<()> {
    let (mut db, id) = populated()?;
    let original: Value = serde_json::from_slice(&db.export()?)?;
    let mut modified = original.clone();
    modified["data"]["units"][0]["project_id"] = json!(Id::new_v4());
    let broken = Backup::read(&serde_json::to_vec(&modified)?)?;
    assert!(db.import(&broken, Strategy::Overwrite).is_err());
    assert!(db.catalog()?.unit(id).is_some());
    assert_eq!(serde_json::from_slice::<Value>(&db.export()?)?["data"], original["data"]);
    modified = original.clone();
    modified["data"]["certificates"][0]["fingerprint"] = json!("FAKE");
    assert!(Backup::read(&serde_json::to_vec(&modified)?).is_err());
    modified = original.clone();
    modified["data"]["attachments"][0]["content"] = json!("LS0tLS1CRUdJTiBQUklWQVRFIEtFWS0tLS0tCg==");
    assert!(Backup::read(&serde_json::to_vec(&modified)?).is_err());
    modified = original.clone();
    modified["data"]["certificates"][0]["expires_at"] = json!("2099-12-31T00:00:00Z");
    let clean = Backup::read(&serde_json::to_vec(&modified)?)?;
    db.import(&clean, Strategy::Overwrite)?;
    assert_eq!(db.catalog()?.certificates[0].expires_at, Some(parse("2026-02-04T04:05:06Z")?));
    modified["schema_version"] = json!(999);
    assert!(Backup::read(&serde_json::to_vec(&modified)?).is_err());
    assert!(Backup::read(b"{}").is_err());
    Ok(())
}

#[test]
fn legacy_nulls_boms_and_removed_features() -> Result<()> {
    let mut db = Store::in_memory()?;
    let id = Id::new_v4();
    let raw = json!({
        "format":"ops-task-manager-export", "schema_version":1,
        "data":{
            "projects":null, "unit_logs": null, "notifications":null,
            "units":[{
                "id":id, "title":"复习", "project_id":null, "type":"time_countdown",
                "priority":"normal", "status":"active", "tags":null,
                "remind_before_days":[30,7,1], "remind_after_days":null, "remind_on_values":null,
                "target_time":"2027-03-02T18:30:00+08:00",
                "created_at":"2025-01-01T12:00:00+08:00", "updated_at":"2026-02-01T12:00:00+08:00"
            }],
            "attachment_links":[{"owner_type":"note"}], "todos":[{"title":"obsolete"}]
        }
    })
    .to_string();
    let mut le = vec![0xff, 0xfe];
    le.extend(raw.encode_utf16().flat_map(u16::to_le_bytes));
    let mut be = vec![0xfe, 0xff];
    be.extend(raw.encode_utf16().flat_map(u16::to_be_bytes));
    for bytes in [le, be, [b"\xef\xbb\xbf", raw.as_bytes()].concat()] {
        db.import(&Backup::read(&bytes)?, Strategy::Overwrite)?;
        let data = db.catalog()?;
        let unit = data.unit(id).unwrap();
        assert_eq!(unit.target_time, Some(parse("2027-03-02 18:30")?));
        assert_eq!(unit.title, "复习");
        assert!(unit.tags.is_empty());
        assert!(data.links.is_empty());
    }
    Ok(())
}

#[test]
fn saving_a_file_cannot_truncate_the_database() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("任务.sqlite3");
    let db = Store::open(&path)?;
    let output = dir.path().join("导出.json");
    let bytes = db.export()?;
    write_file(&output, b"before", &path)?;
    write_file(&output, &bytes, &path)?;
    assert_eq!(std::fs::read(output)?, bytes);
    for suffix in ["", "-journal", "-wal", "-shm"] {
        let reserved = dir.path().join(format!("任务.sqlite3{suffix}"));
        assert!(write_file(&reserved, b"wrong", &path).is_err());
    }
    #[cfg(unix)]
    {
        let link = dir.path().join("alias.json");
        std::os::unix::fs::symlink(&path, &link)?;
        assert!(write_file(&link, b"wrong", &path).is_err());
    }
    assert!(db.catalog()?.units.is_empty());
    Ok(())
}

// Generated with the previous Go BackupPackage, Unit, Attachment and Certificate
// structures. It exercises the actual wire format independently of our serializer.
#[test]
fn previous_desktop_backup_preserves_ids_links_and_beijing_times() -> Result<()> {
    let fixture = include_bytes!("fixtures/legacy-v3.json");
    let backup = Backup::read(fixture)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("还原.sqlite3");
    let mut store = Store::open(&path)?;
    assert_eq!(store.import(&backup, Strategy::Overwrite)?, 0);
    drop(store);
    let mut store = Store::open(&path)?;
    let all = store.catalog()?;
    assert_eq!(all.projects[0].title, "示例项目");
    assert_eq!(all.units.len(), 2);
    let counter = all.unit(Id::parse_str("651d93cb-fca4-4596-93e8-00646ca35792")?).unwrap();
    assert_eq!(counter.value(), Decimal::new(275, 2));
    assert_eq!(counter.project_id, Some(all.projects[0].id));
    assert_eq!(counter.created_at, parse("2026-01-06 12:30:01.002")?);
    assert_eq!(store.logs(counter.id, 0)?.1[0].note, "检查");
    assert_eq!(store.notifications(Some(false), None, 0)?.1[0].message, "计数达到 2.75");
    let certificate = &all.certificates[0];
    let countdown = store.countdown(certificate.id)?;
    assert_eq!(Some(countdown), certificate.countdown_unit_id);
    assert_eq!(all.unit(countdown).unwrap().target_time, certificate.expires_at);
    assert!(all.linked(certificate.attachment_id, Owner::Unit(countdown)));
    assert_eq!(store.file_bytes(certificate.attachment_id)?, include_bytes!("fixtures/example.pem"));
    assert_eq!(store.catalog()?.units.len(), 2);
    Ok(())
}

#[test]
fn decimal_precision_survives_database_and_json() -> Result<()> {
    let mut db = Store::in_memory()?;
    let mut item = Unit::new("计量", Kind::CountUp);
    let n = Decimal::from_str_exact("12345678.1234567890123456789")?;
    item.current_value = Some(n);
    item.remind_on_values = vec![n];
    db.save_unit(&item, None)?;
    let first = db.catalog()?;
    assert_eq!(first.unit(item.id).unwrap().remind_on_values, [n]);
    let backup = Backup::read(&db.export()?)?;
    db.import(&backup, Strategy::Overwrite)?;
    let second = db.catalog()?;
    assert_eq!(second.unit(item.id).unwrap().value(), n);
    assert_eq!(second.unit(item.id).unwrap().remind_on_values, [n]);
    Ok(())
}

#[test]
fn background_restore_never_creates_or_repurposes_an_unrelated_file() -> Result<()> {
    let (source, _) = populated()?;
    let backup = Backup::read(&source.export()?)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("workspace.sqlite3");
    assert!(Store::restore(&path, &backup, Strategy::Overwrite).is_err());
    assert!(!path.exists());
    let other = rusqlite::Connection::open(&path)?;
    other.execute("CREATE TABLE notes (body TEXT)", [])?;
    drop(other);
    let original = std::fs::read(&path)?;
    assert!(Store::restore(&path, &backup, Strategy::Overwrite).is_err());
    assert_eq!(std::fs::read(&path)?, original);
    Ok(())
}

#[test]
fn stale_legacy_references_do_not_discard_valid_data() -> Result<()> {
    let (source, id) = populated()?;
    let mut json: Value = serde_json::from_slice(&source.export()?)?;
    let missing = Id::new_v4();
    for table in ["notifications", "unit_logs"] {
        json["data"][table][0]["unit_id"] = json!(missing);
    }
    json["data"]["attachment_links"][0]["owner_id"] = json!(missing);
    json["data"]["certificates"][0]["countdown_unit_id"] = json!(missing);
    let backup = Backup::read(&serde_json::to_vec(&json)?)?;
    let mut destination = Store::in_memory()?;
    assert_eq!(destination.import(&backup, Strategy::Overwrite)?, 4);
    let catalog = destination.catalog()?;
    assert!(catalog.unit(id).is_some());
    assert_eq!(catalog.links.len(), 1);
    assert_eq!(catalog.certificates.len(), 2);
    assert!(catalog.certificates.iter().all(|c| c.countdown_unit_id.is_none()));
    assert_eq!(catalog.notification_count, 0);
    assert_eq!(destination.logs(id, 0)?.0, 0);
    Ok(())
}
