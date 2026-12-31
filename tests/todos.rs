use anyhow::Result;
use chrono::TimeDelta;
use serde_json::{Value, json};
use taskmgr_lite::{
    db::{
        PAGE_SIZE, Store,
        backup::{Backup, Strategy},
    },
    model::*,
    time::parse,
};

#[test]
fn upgrades_existing_workspace_in_place_and_persists_markdown_in_one_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("已有工作区.sqlite3");
    let project = Project::new("旧项目");
    {
        let old = rusqlite::Connection::open(&path)?;
        old.execute_batch(include_str!("../src/db/schema.sql"))?;
        old.execute_batch(include_str!("../src/db/dismissed.sql"))?;
        old.pragma_update(None, "application_id", 0x544d4752_i32)?;
        old.execute(
            "INSERT INTO projects VALUES (?1, '旧项目', '', 'active', '', '', 0, ?2, ?2)",
            rusqlite::params![project.id, project.created_at],
        )?;
    }
    let mut t = Todo::new("**这是纯文本**");
    t.description = "# 任务\n\n- **准备**\n- `测试`\n\n保留换行  \n下一行".into();
    {
        let mut db = Store::open(&path)?;
        assert_eq!(db.catalog()?.projects, std::slice::from_ref(&project));
        db.save_todo(&t, None, None)?;
        let snapshot = db.catalog()?;
        let saved = snapshot.todo(t.id).unwrap();
        assert_eq!((saved.project_id, saved.unit_id, saved.completed_at), (None, None, None));
        db.assign_todos(&[t.id], Owner::Project(project.id))?;
    }
    {
        let db = Store::open(&path)?;
        let snapshot = db.catalog()?;
        let saved = snapshot.todo(t.id).unwrap();
        assert_eq!(saved.title, t.title);
        assert_eq!(saved.description, t.description);
        assert_eq!(saved.project_id, Some(project.id));
        assert_eq!(db.catalog()?.projects, [project]);
    }
    let check = rusqlite::Connection::open(&path)?;
    assert_eq!(check.query_one("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?, 3);
    assert_eq!(check.query_one("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?, "ok");
    drop(check);
    assert_eq!(dir.path().read_dir()?.count(), 1);
    Ok(())
}

#[test]
fn many_todos_can_share_a_clock_independently_of_their_projects() -> Result<()> {
    let mut db = Store::in_memory()?;
    let first = Project::new("研发");
    let second = Project::new("交付");
    db.save_project(&first, None)?;
    db.save_project(&second, None)?;
    let mut timer = Unit::new("交付日", Kind::TimeDown);
    timer.project_id = Some(first.id);
    timer.target_time = Some(parse("2028-07-01 21:00")?);
    db.save_unit(&timer, None)?;
    let mut ids = Vec::new();
    for n in 0..(2 * PAGE_SIZE + 1) {
        let mut t = Todo::new(format!("交付前核对 {n}"));
        t.project_id = Some(first.id);
        ids.push(t.id);
        db.save_todo(&t, None, None)?;
    }
    db.assign_todos(&ids, Owner::Unit(timer.id))?;
    assert!(db.assign_todos(&[ids[0], Id::new_v4()], Owner::Project(second.id)).is_err());
    let all = db.catalog()?;
    assert_eq!(all.todos.len(), ids.len());
    assert!(all.todos.iter().all(|t| t.project_id == Some(first.id) && t.unit_id == Some(timer.id)));
    db.assign_todos(&ids[..2], Owner::Project(second.id))?;
    db.delete_project(first.id)?;
    let all = db.catalog()?;
    assert_eq!(all.todo(ids[0]).unwrap().project_id, Some(second.id));
    assert_eq!(all.todo(ids[2]).unwrap().project_id, None);
    assert!(all.todos.iter().all(|t| t.unit_id == Some(timer.id)));
    db.delete_todo(ids[0])?;
    assert!(db.catalog()?.unit(timer.id).is_some());
    db.delete_unit(timer.id)?;
    let all = db.catalog()?;
    assert_eq!(all.todos.len(), ids.len() - 1);
    assert!(all.todos.iter().all(|t| t.unit_id.is_none()));
    assert_eq!(all.todo(ids[1]).unwrap().project_id, Some(second.id));
    Ok(())
}

#[test]
fn timer_changes_drive_order_deadlines_and_elapsed_time_until_completion() -> Result<()> {
    let mut db = Store::in_memory()?;
    let now = parse("2028-07-02 08:00")?;
    let earlier = now - TimeDelta::hours(3);
    let later = now + TimeDelta::hours(1);
    let a = Todo::new("稍后到期");
    let b = Todo::new("已过期");
    let c = Todo::new("累计时长");
    db.save_todo(&a, None, Some((Kind::TimeDown, later)))?;
    db.save_todo(&b, None, Some((Kind::TimeDown, earlier)))?;
    db.save_todo(&c, None, Some((Kind::TimeUp, earlier)))?;
    let snapshot = db.catalog()?;
    assert_eq!(snapshot.todos.iter().map(|t| t.id).collect::<Vec<_>>(), [b.id, a.id, c.id]);
    let clock = |t: &Todo| snapshot.unit(t.unit_id.unwrap()).unwrap();
    let a = snapshot.todo(a.id).unwrap();
    let b = snapshot.todo(b.id).unwrap();
    let c = snapshot.todo(c.id).unwrap();
    assert_eq!(
        a.timing(clock(a), now),
        Some(TodoTiming::Deadline { at: later, remaining: TimeDelta::hours(1) })
    );
    assert_eq!(
        b.timing(clock(b), now),
        Some(TodoTiming::Deadline { at: earlier, remaining: TimeDelta::hours(-3) })
    );
    assert_eq!(
        c.timing(clock(c), now),
        Some(TodoTiming::Duration { start: earlier, elapsed: TimeDelta::hours(3) })
    );
    assert_eq!(c.timing(clock(a), now), None);
    let mut changed = clock(a).clone();
    changed.target_time = Some(earlier - TimeDelta::days(1));
    db.save_unit(&changed, Some(clock(a)))?;
    assert_eq!(db.catalog()?.todos[0].id, a.id);
    let mut completed = c.clone();
    completed.completed_at = Some(now);
    db.save_todo(&completed, Some(c), None)?;
    let current = db.catalog()?;
    let done = current.todo(c.id).unwrap();
    assert_eq!(done.timing(clock(c), later), c.timing(clock(c), now));
    assert_eq!(current.unit(clock(c).id), Some(clock(c)));
    let mut reopened = done.clone();
    reopened.completed_at = None;
    db.save_todo(&reopened, Some(done), None)?;
    assert_eq!(
        db.catalog()?.todo(c.id).unwrap().timing(clock(c), later),
        Some(TodoTiming::Duration { start: earlier, elapsed: TimeDelta::hours(4) })
    );
    Ok(())
}

#[test]
fn bad_links_invalid_forms_and_stale_edits_never_leave_orphan_timers() -> Result<()> {
    let mut db = Store::in_memory()?;
    let new_clock = Some((Kind::TimeUp, parse("2027-05-01 12:00")?));
    for title in ["", "  ", "a\nb", &"任".repeat(129)] {
        assert!(db.save_todo(&Todo::new(title), None, new_clock).is_err());
    }
    let mut item = Todo::new("工作");
    item.description = "字".repeat(10_001);
    assert!(db.save_todo(&item, None, new_clock).is_err());
    assert!(db.catalog()?.units.is_empty());
    item.description.clear();
    item.project_id = Some(Id::new_v4());
    assert!(db.save_todo(&item, None, None).is_err());
    item.project_id = None;
    item.unit_id = Some(Id::new_v4());
    assert!(db.save_todo(&item, None, None).is_err());
    item.unit_id = None;
    db.save_todo(&item, None, None)?;
    let original = db.catalog()?;
    for kind in [Kind::CountDown, Kind::CountUp] {
        let counter = Unit::new("不是时钟", kind);
        db.save_unit(&counter, None)?;
        assert!(db.assign_todos(&[item.id], Owner::Unit(counter.id)).is_err());
        item.unit_id = Some(counter.id);
        assert!(db.save_todo(&item, original.todo(item.id), None).is_err());
    }
    item.unit_id = None;
    db.save_todo(&item, original.todo(item.id), new_clock)?;
    assert!(db.save_todo(&item, original.todo(item.id), new_clock).is_err());
    assert_eq!(db.catalog()?.units.len(), 3);
    let current = db.catalog()?;
    db.delete_todo(item.id)?;
    assert!(db.save_todo(&item, current.todo(item.id), new_clock).is_err());
    assert!(db.catalog()?.todos.is_empty());
    assert_eq!(db.catalog()?.units.len(), 3);
    Ok(())
}

#[test]
fn todo_backup_roundtrips_merge_overwrite_and_rejects_corrupt_links_atomically() -> Result<()> {
    let mut source = Store::in_memory()?;
    let project = Project::new("研究");
    source.save_project(&project, None)?;
    let mut t = Todo::new("记录");
    t.description = "## 标题\n\n- **检查**".into();
    t.project_id = Some(project.id);
    t.completed_at = Some(parse("2027-04-01 13:00")?);
    source.save_todo(&t, None, Some((Kind::TimeUp, parse("2027-04-01 12:00")?)))?;
    source.save_todo(&Todo::new("未分配"), None, None)?;
    let raw = source.export()?;
    let full: Value = serde_json::from_slice(&raw)?;
    assert_eq!(full["schema_version"], 4);
    let backup = Backup::read(&raw)?;
    assert!(backup.summary().contains("2 条待办"));
    let mut db = Store::in_memory()?;
    db.save_todo(&Todo::new("本地"), None, None)?;
    for _ in 0..2 {
        db.import(&backup, Strategy::Merge)?;
        assert_eq!(db.catalog()?.todos.len(), 3);
    }
    db.import(&backup, Strategy::Overwrite)?;
    assert_eq!(source.catalog()?.todos, db.catalog()?.todos);
    assert_eq!(serde_json::from_slice::<Value>(&db.export()?)?["data"], full["data"]);
    for field in ["unit_id", "project_id"] {
        let mut bad = full.clone();
        bad["data"]["todo_items"][0][field] = json!(Id::new_v4());
        let broken = Backup::read(&serde_json::to_vec(&bad)?)?;
        assert!(db.import(&broken, Strategy::Overwrite).is_err());
        assert_eq!(db.catalog()?.todos, source.catalog()?.todos);
    }
    let mut bad = full.clone();
    bad["data"]["units"][0]["type"] = json!("count_countup");
    bad["data"]["todo_items"] = json!([]);
    let broken = Backup::read(&serde_json::to_vec(&bad)?)?;
    assert!(db.import(&broken, Strategy::Merge).is_err());
    assert_eq!(db.catalog()?.units, source.catalog()?.units);
    for value in [Value::Null, json!([full["data"]["todo_items"][0], full["data"]["todo_items"][0]])] {
        bad["data"]["todo_items"] = value;
        assert!(Backup::read(&serde_json::to_vec(&bad)?).is_err());
    }
    let legacy = Backup::read(include_bytes!("fixtures/legacy-v3.json"))?;
    db.import(&legacy, Strategy::Merge)?;
    assert_eq!(db.catalog()?.todos.len(), 2);
    db.import(&legacy, Strategy::Overwrite)?;
    assert!(db.catalog()?.todos.is_empty());
    Ok(())
}
