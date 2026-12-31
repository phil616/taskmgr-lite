use anyhow::Result;
use chrono::{TimeDelta, Utc};
use rust_decimal::Decimal;
use taskmgr_lite::{
    certificates::PublicFile,
    db::{Change, Store},
    model::*,
    time::parse,
};

fn counter(title: &str) -> Unit {
    let mut u = Unit::new(title, Kind::CountDown);
    u.target_value = Some(Decimal::new(3, 1));
    u.step = Decimal::new(1, 1);
    u.unit_label = "GB".into();
    u.tags = vec!["中文".into(), "note, quoted".into()];
    u
}

#[test]
fn single_file_persists_exact_values_and_activity() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("测试 路径.sqlite3");
    let u = counter("备份");
    {
        let mut db = Store::open(&path)?;
        db.save_unit(&u, None)?;
        for _ in 0..3 {
            db.change(u.id, Change::Up, "每次 0.1")?;
        }
        assert!(db.change(u.id, Change::Up, "").is_err());
        assert!(db.change(u.id, Change::Set(Decimal::ONE), "").is_err());
        db.set_preference("zoom", "120")?;
    }
    assert_eq!(std::fs::read_dir(&dir)?.count(), 1);
    assert!(std::fs::read(&path)?.starts_with(b"SQLite format 3\0"));
    let mut db = Store::open(&path)?;
    let catalog = db.catalog()?;
    let mut saved = catalog.unit(u.id).unwrap().clone();
    assert_eq!(saved.tags, u.tags);
    assert_eq!(saved.current_value, u.target_value);
    assert_eq!(saved.progress(Utc::now()), Some(1.0));
    assert_eq!(db.preference("zoom")?.as_deref(), Some("120"));
    assert_eq!(db.logs(u.id, 0)?.0, 3);
    saved.allow_exceed = true;
    db.save_unit(&saved, catalog.unit(saved.id))?;
    db.change(u.id, Change::Up, "超额")?;
    db.change(u.id, Change::Down, "调整")?;
    db.change(u.id, Change::Set(Decimal::ZERO), "归零")?;
    let (count, logs) = db.logs(u.id, 0)?;
    assert_eq!(count, 6);
    assert_eq!(logs[0].value_before, Decimal::new(3, 1));
    assert_eq!(logs[0].delta, Decimal::new(-3, 1));
    assert_eq!(logs[0].note, "归零");
    db.delete_unit(u.id)?;
    assert_eq!(db.logs(u.id, 0)?.0, 0);
    Ok(())
}

#[test]
fn batch_assignment_is_atomic_and_project_deletion_keeps_units() -> Result<()> {
    let mut db = Store::in_memory()?;
    let mut project = Project::new("上线");
    let a = counter("带宽");
    let b = Unit::new("记录天数", Kind::TimeUp);
    db.save_project(&project, None)?;
    db.save_unit(&a, None)?;
    db.save_unit(&b, None)?;
    assert!(db.assign(&[a.id, Id::new_v4()], Some(project.id)).is_err());
    assert_eq!(db.catalog()?.unit(a.id).unwrap().project_id, None);
    db.assign(&[a.id, b.id], Some(project.id))?;
    let catalog = db.catalog()?;
    project.title = "已上线".into();
    db.save_project(&project, catalog.project(project.id))?;
    assert!(db.catalog()?.units.iter().all(|u| u.project_id == Some(project.id)));
    db.assign(&[b.id], None)?;
    assert!(db.change(b.id, Change::Up, "").is_err());
    db.set_status(a.id, Status::Completed)?;
    db.delete_project(project.id)?;
    let data = db.catalog()?;
    assert_eq!(data.units.len(), 2);
    assert!(data.units.iter().all(|u| u.project_id.is_none()));
    assert_eq!(Summary::of(&data.units, Utc::now()).completed, 1);
    Ok(())
}

#[test]
fn certificate_links_lifetime_and_recreating_countdown() -> Result<()> {
    let mut db = Store::in_memory()?;
    let p = Project::new("基础设施");
    db.save_project(&p, None)?;
    let raw = include_bytes!("fixtures/ml-dsa-chain.pem");
    let make_file = || PublicFile::new("ca.pem", raw.to_vec());
    assert!(db.add_file(make_file()?, Some(Owner::Unit(Id::new_v4()))).is_err());
    assert!(db.catalog()?.attachments.is_empty());
    let file = db.add_file(make_file()?, Some(Owner::Project(p.id)))?;
    assert_eq!(db.file_bytes(file)?, raw);
    let data = db.catalog()?;
    assert_eq!(data.certificates.len(), 2);
    let cert = &data.certificates[0];
    let unit_id = db.countdown(cert.id)?;
    assert_eq!(db.countdown(cert.id)?, unit_id);
    let saved = db.catalog()?;
    assert_eq!(saved.units[0].target_time, cert.expires_at);
    assert_eq!(saved.units[0].remind_before_days, [30, 7, 1]);
    assert_eq!(saved.units[0].project_id, Some(p.id));
    db.unlink(file, Owner::Unit(unit_id))?;
    db.link_files(&[file, file], Owner::Unit(unit_id))?;
    assert_eq!(db.catalog()?.links.len(), 2);
    db.delete_unit(unit_id)?;
    let recreated = db.countdown(cert.id)?;
    assert_ne!(recreated, unit_id);
    db.delete_project(p.id)?;
    assert_eq!(db.catalog()?.links.len(), 1);
    db.delete_file(file)?;
    let final_state = db.catalog()?;
    assert!(final_state.links.is_empty() && final_state.certificates.is_empty());
    assert_eq!(final_state.units[0].id, recreated);
    let unlimited = PublicFile::new("bob.gpg", include_bytes!("fixtures/unlimited.gpg").to_vec())?;
    let id = unlimited.certificates()[0].id;
    db.add_file(unlimited, None)?;
    assert!(db.countdown(id).is_err());
    Ok(())
}

#[test]
fn all_reminder_types_and_daily_dedup() -> Result<()> {
    let now = parse("2026-01-02 23:59:00")?;
    let mut db = Store::in_memory()?;
    let mut down = Unit::new("交付", Kind::TimeDown);
    down.target_time = Some(now + TimeDelta::days(3));
    down.remind_before_days = vec![1, 3];
    let mut up = Unit::new("连续", Kind::TimeUp);
    up.start_time = Some(now - TimeDelta::days(7));
    up.remind_after_days = vec![7, 30];
    let mut overdue = Unit::new("过期", Kind::TimeDown);
    overdue.target_time = Some(now);
    let mut count = counter("达标");
    count.remind_on_values = vec![Decimal::new(1, 1)];
    let mut n = Unit::new("累计", Kind::CountUp);
    n.remind_on_values = vec![Decimal::ONE];
    for u in [&up, &down, &overdue, &count, &n] {
        db.save_unit(u, None)?;
    }
    assert_eq!(db.scan(now)?.len(), 3);
    db.change(count.id, Change::Up, "")?;
    db.change(n.id, Change::Up, "")?;
    let events = db.scan(now)?;
    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|n| n.notification.level == Level::Info));
    assert_eq!(db.catalog()?.unread, 5);
    assert!(db.scan(now)?.is_empty());
    db.mark_read(Some(events[0].notification.id))?;
    assert_eq!(db.notifications(Some(false), None, 0)?.1.len(), 4);
    db.mark_read(None)?;
    assert!(db.notifications(Some(false), None, 0)?.1.is_empty());
    for (u, status) in [(&up, Status::Archived), (&count, Status::Completed), (&overdue, Status::Paused)] {
        db.set_status(u.id, status)?;
    }
    let tomorrow = now + TimeDelta::minutes(1);
    assert_eq!(db.scan(tomorrow)?.len(), 2);
    assert_eq!(db.catalog()?.unread, 2);
    let data = db.catalog()?;
    let s = Summary::of(&data.units, tomorrow);
    assert_eq!(s.expired, 0);
    assert_eq!(s.expiring, 1);
    assert_eq!(s.active, 2);
    assert_eq!(s.total(), 5);
    db.delete_notification(events[0].notification.id)?;
    assert_eq!(db.notifications(None, None, 0)?.1.len(), 6);
    Ok(())
}

#[test]
fn refuses_to_modify_an_unrelated_database() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("foreign.db");
    let conn = rusqlite::Connection::open(&path)?;
    conn.execute("CREATE TABLE unrelated(name TEXT)", [])?;
    drop(conn);
    let original = std::fs::read(&path)?;
    assert!(Store::open(&path).is_err());
    assert_eq!(std::fs::read(&path)?, original);
    Ok(())
}

#[test]
fn two_windows_serialize_steps_and_only_one_sends_the_reminder() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("shared.sqlite3");
    let mut a = Store::open(&path)?;
    let mut b = Store::open(&path)?;
    let mut item = Unit::new("并发计数", Kind::CountUp);
    item.step = Decimal::new(1, 1);
    item.remind_on_values = vec![Decimal::ONE];
    let id = item.id;
    a.save_unit(&item, None)?;
    let check = move |store: &mut Store| -> Result<usize> {
        for _ in 0..20 {
            store.change(id, Change::Up, "")?;
        }
        Ok(store.scan(taskmgr_lite::time::parse("2027-01-02 09:30")?)?.len())
    };
    let sent = std::thread::scope(|scope| -> Result<usize> {
        let second = scope.spawn(|| check(&mut b));
        Ok(check(&mut a)? + second.join().unwrap()?)
    })?;
    assert_eq!(sent, 1);
    let snapshot = Store::open_read_only(&path)?;
    assert_eq!(snapshot.logs(id, 0)?.0, 40);
    assert_eq!(snapshot.catalog()?.unit(id).unwrap().value(), Decimal::from(4));
    assert_eq!(snapshot.notifications(Some(false), None, 0)?.1.len(), 1);
    assert!(snapshot.delete_unit(id).is_err());
    Ok(())
}

#[test]
fn dismissed_alerts_stay_deleted_until_the_next_day() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("reminders.sqlite3");
    let mut db = Store::open(&path)?;
    let mut u = Unit::new("例行检查", Kind::TimeDown);
    let now = parse("2027-01-01 23:57:00")?;
    u.target_time = Some(now);
    db.save_unit(&u, None)?;
    let notification = db.scan(now)?.remove(0).notification;
    assert_eq!(db.notifications(Some(false), Some(Level::Critical), 0)?.0, 1);
    assert_eq!(db.notifications(None, Some(Level::Warning), 0)?.0, 0);
    db.mark_read(Some(notification.id))?;
    assert_eq!(db.notifications(Some(true), None, 0)?.0, 1);
    db.delete_notification(notification.id)?;
    drop(db);
    let mut db = Store::open(&path)?;
    assert!(db.scan(now + TimeDelta::minutes(1))?.is_empty());
    assert_eq!(db.notifications(None, None, 0)?.0, 0);
    assert_eq!(db.scan(now + TimeDelta::minutes(3))?.len(), 1);
    Ok(())
}

#[test]
fn schema_upgrade_preserves_existing_rows_and_rejects_future_versions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("existing.sqlite3");
    {
        let db = rusqlite::Connection::open(&path)?;
        db.execute_batch(include_str!("../src/db/schema.sql"))?;
        db.pragma_update(None, "application_id", 0x544d4752_i32)?;
        db.execute("INSERT INTO preferences VALUES('layout', 'list')", [])?;
    }
    {
        let mut db = Store::open(&path)?;
        assert_eq!(db.preference("layout")?.as_deref(), Some("list"));
        let mut u = Unit::new("逾期", Kind::TimeDown);
        u.target_time = Some(Utc::now());
        db.save_unit(&u, None)?;
        let n = db.scan(Utc::now())?.remove(0).notification;
        db.delete_notification(n.id)?;
        assert!(db.scan(Utc::now())?.is_empty());
    }
    let db = rusqlite::Connection::open(&path)?;
    db.pragma_update(None, "user_version", 99)?;
    assert!(Store::open(&path).is_err());
    assert_eq!(db.query_one("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?, 99);
    assert_eq!(db.query_one("SELECT count(*) FROM units", [], |r| r.get::<_, i32>(0))?, 1);
    Ok(())
}

#[test]
fn detects_writes_from_another_desktop_instance() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("change.sqlite3");
    let a = Store::open(&path)?;
    let mut b = Store::open(&path)?;
    let initial = a.catalog()?;
    assert!(!a.has_external_changes(&initial)?);
    a.set_preference("zoom", "110")?;
    assert!(!a.has_external_changes(&initial)?);
    b.save_project(&Project::new("从另一个窗口创建"), None)?;
    assert!(a.has_external_changes(&initial)?);
    let loaded = a.catalog()?;
    assert_eq!(loaded.projects.len(), 1);
    assert!(!a.has_external_changes(&loaded)?);
    Ok(())
}

#[test]
fn stale_forms_never_revert_a_counter_or_recreate_deleted_records() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("tasks.sqlite3");
    let mut first = Store::open(&path)?;
    let mut second = Store::open(&path)?;
    let mut project = Project::new("初版");
    let mut unit = counter("当日用量");
    first.save_project(&project, None)?;
    first.save_unit(&unit, None)?;
    let initial = first.catalog()?;
    let original = initial.unit(unit.id);
    let original_project = initial.project(project.id);
    second.change(unit.id, Change::Up, "另一个窗口")?;
    unit.title = "延迟保存".into();
    assert!(first.save_unit(&unit, original).is_err());
    let current = first.catalog()?;
    let saved = current.unit(unit.id).unwrap();
    assert_eq!(saved.title, "当日用量");
    assert_eq!(saved.value(), Decimal::new(1, 1));
    assert_eq!(first.logs(unit.id, 0)?.0, 1);
    let mut edit = saved.clone();
    edit.title = "更新标题".into();
    first.save_unit(&edit, Some(saved))?;
    assert_eq!(first.catalog()?.unit(unit.id).unwrap().title, edit.title);
    second.delete_unit(unit.id)?;
    assert!(first.save_unit(&edit, Some(saved)).is_err());
    project.title = "项目改名".into();
    second.save_project(&project, original_project)?;
    assert!(first.save_project(&project, original_project).is_err());
    second.delete_project(project.id)?;
    assert!(first.save_project(&project, original_project).is_err());
    let result = first.catalog()?;
    assert!(result.projects.is_empty() && result.units.is_empty());
    Ok(())
}

#[test]
fn paginated_logs_and_notifications_stay_ordered_as_unread_items_disappear() -> Result<()> {
    use taskmgr_lite::db::PAGE_SIZE;
    let mut db = Store::in_memory()?;
    let now = parse("2026-01-01 19:00")?;
    let mut item = Unit::new("每日累计", Kind::CountUp);
    item.remind_on_values = vec![Decimal::ONE];
    db.save_unit(&item, None)?;
    for day in 0..=PAGE_SIZE {
        db.change(item.id, Change::Up, &day.to_string())?;
        assert_eq!(db.scan(now + TimeDelta::days(day as i64))?.len(), 1);
    }
    let (total, logs) = db.logs(item.id, 0)?;
    assert_eq!(total, PAGE_SIZE + 1);
    assert_eq!(logs.len(), PAGE_SIZE);
    assert_eq!(logs[0].value_after, Decimal::from(total));
    assert_eq!(db.logs(item.id, 1)?.1[0].value_after, Decimal::ONE);

    let unread = |db: &Store, page| db.notifications(Some(false), Some(Level::Info), page);
    let (total, last) = unread(&db, 1)?;
    assert_eq!(total, PAGE_SIZE + 1);
    assert_eq!(last.len(), 1);
    assert_eq!(last[0].triggered_at, now);
    db.mark_read(Some(last[0].id))?;
    let (total, adjusted) = unread(&db, 1)?;
    assert_eq!(total, PAGE_SIZE);
    assert_eq!(adjusted.len(), PAGE_SIZE);
    assert_eq!(adjusted[0].triggered_at, now + TimeDelta::days(PAGE_SIZE as i64));
    assert!(db.notifications(Some(true), Some(Level::Warning), 0)?.1.is_empty());
    db.mark_read(None)?;
    assert_eq!(unread(&db, 0)?.0, 0);
    assert_eq!(db.notifications(Some(true), Some(Level::Info), 0)?.0, PAGE_SIZE + 1);
    Ok(())
}
