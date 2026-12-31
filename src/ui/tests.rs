//! Exercise the same GPUI views, SQLite operations and file picker callbacks as the app.
use super::*;
use gpui::{TestAppContext, WindowHandle, size};
use gpui_kit::{base::Root, test::TestWindowExt as _};
use tempfile::TempDir;

struct Desktop {
    window: WindowHandle<Root>,
    workspace: Entity<Workspace>,
    files: TempDir,
}

impl Desktop {
    fn open(cx: &mut TestAppContext) -> Self {
        let files = tempfile::tempdir().unwrap();
        let path = files.path().join("tasks.sqlite3");
        let db = Store::open(&path).unwrap();
        let data = db.catalog().unwrap();
        cx.update(|cx| {
            init(cx);
            cx.set_reduce_motion(true);
        });
        let mut workspace = None;
        let window = cx.open_window(size(px(1280.), px(910.)), |w, cx| {
            let view = cx.new(|cx| Workspace::new(db, data, path, w, cx));
            workspace = Some(view.clone());
            Root::new(view, w, cx)
        });
        Self { window, workspace: workspace.unwrap(), files }
    }

    fn interact(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.window.into(), |_, w, cx| {
            w.render_frame(cx);
            f(w, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn click(&self, cx: &mut TestAppContext, id: impl Into<ElementId>) {
        self.interact(cx, |w, cx| w.click(id, cx));
    }

    fn read<T>(&self, cx: &mut TestAppContext, f: impl FnOnce(&Workspace) -> T) -> T {
        cx.update(|cx| f(self.workspace.read(cx)))
    }

    fn choose_path(&self, cx: &mut TestAppContext, path: PathBuf) {
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|_| Some(vec![path]));
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn create_goal_adjust_log_and_change_status(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    app.interact(cx, |w, cx| {
        w.click("quick-count_countdown", cx);
        w.input("每周训练", cx);
        w.click("unit-target", cx);
        w.input("5.5", cx);
        w.click("unit-label", cx);
        w.input("公里", cx);
        w.click("unit-tags", cx);
        w.input("运动，运动、晨跑", cx);
        w.click("unit-thresholds", cx);
        w.input("1, 4", cx);
        w.click("submit-dialog", cx);
    });
    let id = app.read(cx, |app| {
        assert!(app.dialog_error.is_none(), "{:?}", app.dialog_error);
        let u = &app.data.units[0];
        assert_eq!(u.title, "每周训练");
        assert_eq!(u.tags, ["运动", "晨跑"]);
        assert_eq!(u.kind, Kind::CountDown);
        assert_eq!(u.target_value, Some(Decimal::new(55, 1)));
        assert_eq!(app.page, Page::Unit(u.id));
        u.id
    });
    app.click(cx, format!("up-{id}"));
    app.read(cx, |app| {
        assert_eq!(app.logs.0, 1);
        assert_eq!(app.data.unread, 1);
        assert_eq!(app.data.unit(id).unwrap().value(), Decimal::ONE);
    });
    app.interact(cx, |w, cx| {
        w.click("set-value", cx);
        w.press("secondary-a", cx);
        w.input("6", cx);
        w.click("change-note", cx);
        w.input("公园", cx);
        w.click("submit-dialog", cx);
    });
    app.read(cx, |app| {
        assert!(app.dialog_error.as_ref().unwrap().contains("目标值"));
        assert_eq!(app.logs.0, 1);
    });
    app.interact(cx, |w, cx| {
        w.click("change-value", cx);
        w.press("secondary-a", cx);
        w.input("4.5", cx);
        w.press("ctrl-enter", cx);
    });
    app.click(cx, "status-completed");
    app.read(cx, |app| {
        assert_eq!(app.logs.0, 2);
        assert_eq!(app.logs.1[0].note, "公园");
        assert_eq!(app.logs.1[0].delta, Decimal::new(35, 1));
        assert_eq!(app.data.unit(id).unwrap().status, Status::Completed);
    });
    app.click(cx, "nav-notifications");
    app.click(cx, "only-unread");
    app.click(cx, "read-all");
    app.read(cx, |app| {
        assert_eq!(app.data.unread, 0);
        assert!(app.notifications.is_empty());
        assert_eq!(app.data.notification_count, 1);
    });
}

#[gpui_kit::test]
fn projects_search_and_assignment(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    app.interact(cx, |w, cx| {
        w.click("create-unit", cx);
        w.input("设备更新", cx);
        w.click("quick-date", cx);
        w.click("submit-dialog", cx);
    });
    let unit = app.read(cx, |app| app.data.units[0].id);
    app.interact(cx, |w, cx| {
        w.click("nav-projects", cx);
        w.click("create-project", cx);
        w.input("维护", cx);
        w.click("icon-server", cx);
        w.click("submit-dialog", cx);
    });
    let project = app.read(cx, |app| {
        let project = &app.data.projects[0];
        assert_eq!(project.icon, "mdi-server");
        project.id
    });
    app.click(cx, "assign-units");
    app.click(cx, format!("select-{unit}"));
    app.click(cx, "submit-dialog");
    app.read(cx, |app| assert_eq!(app.data.unit(unit).unwrap().project_id, Some(project)));
    app.click(cx, format!("delete-project-{project}"));
    app.click(cx, "submit-dialog");
    app.read(cx, |app| {
        assert_eq!(app.page, Page::Projects);
        assert!(app.data.projects.is_empty());
        assert_eq!(app.data.unit(unit).unwrap().project_id, None);
    });
    app.interact(cx, |w, cx| {
        w.click("nav-units", cx);
        w.click("unit-search", cx);
        w.input("无匹配", cx);
    });
    app.interact(cx, |w, cx| {
        assert!(w.try_find(format!("card-{unit}")).is_none());
        w.press("secondary-a", cx);
        w.input("设备", cx);
    });
    app.interact(cx, |w, cx| {
        assert!(w.find(format!("card-{unit}")).visible());
        w.click("list", cx);
        assert!(w.find(format!("unit-row-{unit}")).visible());
    });
}

#[gpui_kit::test]
fn certificate_file_to_countdown_backup_and_restore(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    app.click(cx, "nav-certificates");
    app.click(cx, "upload");
    app.choose_path(cx, PathBuf::from("tests/fixtures/example.pem"));
    let (file, cert) = app.read(cx, |v| {
        assert!(v.file_job.is_none());
        let c = &v.data.certificates[0];
        (c.attachment_id, c.id)
    });
    app.click(cx, format!("cert-{cert}"));
    app.click(cx, "close-dialog");
    app.click(cx, format!("download-{file}"));
    let saved = app.files.path().join("copy.pem");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| Some(saved.clone()));
    cx.run_until_parked();
    assert_eq!(std::fs::read(saved).unwrap(), include_bytes!("../../tests/fixtures/example.pem"));
    app.click(cx, format!("countdown-{cert}"));
    let unit = app.read(cx, |v| {
        let unit = v.data.certificates[0].countdown_unit_id.unwrap();
        assert_eq!(v.page, Page::Unit(unit));
        assert!(v.data.linked(file, Owner::Unit(unit)));
        unit
    });
    app.click(cx, "nav-settings");
    app.click(cx, "export");
    let backup = app.files.path().join("backup.json");
    cx.simulate_new_path_selection(|_| Some(backup.clone()));
    cx.run_until_parked();
    assert!(backup.exists());
    app.click(cx, "nav-certificates");
    app.click(cx, format!("delete-file-{file}"));
    app.click(cx, "submit-dialog");
    app.read(cx, |v| {
        assert!(v.data.certificates.is_empty());
        assert!(v.data.unit(unit).is_some());
    });
    app.click(cx, "nav-settings");
    app.click(cx, "import");
    app.choose_path(cx, backup);
    app.read(cx, |v| {
        assert!(matches!(v.dialog, Some(Dialog::Import { .. })));
        assert!(v.data.certificates.is_empty());
    });
    app.click(cx, "submit-dialog");
    app.read(cx, |v| {
        assert_eq!(v.data.certificates[0].id, cert);
        assert!(v.data.linked(file, Owner::Unit(unit)));
        assert_eq!(v.data.units.len(), 1);
    });
}

#[gpui_kit::test]
fn shortcuts_and_resizing_keep_actions_reachable(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    cx.simulate_window_resize(app.window.into(), size(px(640.), px(480.)));
    app.interact(cx, |w, cx| {
        w.press("ctrl-n", cx);
        assert!(w.find("submit-dialog").visible());
        w.press("escape", cx);
        w.click("nav-settings", cx);
        assert!(w.find("export").visible());
        w.click("nav-units", cx);
        w.click("zoom-in", cx);
    });
    app.read(cx, |app| {
        assert_eq!(app.page, Page::Units);
        assert_eq!(app.zoom, 110);
        assert_eq!(app.db.preference("zoom").unwrap().as_deref(), Some("110"));
    });
}

#[gpui_kit::test]
fn bad_date_can_be_corrected_before_saving_and_pausing(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    app.interact(cx, |w, cx| {
        w.click("quick-time_countup", cx);
        w.input("运行计时", cx);
        w.click("unit-date", cx);
        w.input("2026-02-30 12:30", cx);
        w.click("submit-dialog", cx);
    });
    app.read(cx, |app| {
        assert!(app.dialog_error.is_some());
        assert!(app.data.units.is_empty());
    });
    app.interact(cx, |w, cx| {
        w.click("unit-date", cx);
        w.press("secondary-a", cx);
        w.input("2026-01-01 09:00", cx);
        w.click("submit-dialog", cx);
        w.click("status-paused", cx);
    });
    let id = app.read(cx, |app| {
        let u = &app.data.units[0];
        assert_eq!(u.title, "运行计时");
        assert_eq!(u.status, Status::Paused);
        assert_eq!(u.start_time, Some(time::parse("2026-01-01T01:00:00Z").unwrap()));
        u.id
    });
    app.click(cx, format!("edit-{id}"));
    app.interact(cx, |w, cx| {
        w.input("取消", cx);
        w.press("escape", cx);
    });
    app.read(cx, |app| assert_eq!(app.data.unit(id).unwrap().title, "运行计时"));
    app.click(cx, format!("delete-{id}"));
    app.click(cx, "submit-dialog");
    app.read(cx, |app| assert!(app.data.units.is_empty()));
}

#[gpui_kit::test]
fn cancelling_native_file_prompts_or_overwrite_is_non_destructive(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    app.click(cx, "welcome-import");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    app.read(cx, |app| {
        assert!(app.file_job.is_none());
        assert!(app.dialog.is_none());
    });
    let path = app.files.path().join("existing.json");
    std::fs::write(&path, b"untouched").unwrap();
    app.click(cx, "nav-settings");
    app.click(cx, "export");
    cx.simulate_new_path_selection(|_| Some(path.clone()));
    cx.run_until_parked();
    app.read(cx, |app| assert!(matches!(app.dialog, Some(Dialog::Replace { .. }))));
    app.click(cx, "cancel-dialog");
    assert_eq!(std::fs::read(&path).unwrap(), b"untouched");
    app.click(cx, "import");
    app.choose_path(cx, path);
    app.read(cx, |app| {
        assert!(app.dialog.is_none());
        assert!(app.toast.as_ref().is_some_and(|(_, warning, _)| *warning));
        assert!(app.data.units.is_empty());
    });
}

#[gpui_kit::test]
fn existing_certificate_attaches_and_unlinks_without_losing_original(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    app.click(cx, "nav-certificates");
    app.click(cx, "upload");
    app.choose_path(cx, PathBuf::from("tests/fixtures/gpg-v4.asc"));
    let file = app.read(cx, |app| app.data.attachments[0].id);
    app.interact(cx, |w, cx| {
        w.click("nav-projects", cx);
        w.click("create-project", cx);
        w.input("签名证书", cx);
        w.click("submit-dialog", cx);
        w.click("attach", cx);
    });
    app.click(cx, format!("select-{file}"));
    app.click(cx, "submit-dialog");
    app.read(cx, |app| assert!(app.data.linked(file, Owner::Project(app.data.projects[0].id))));
    app.click(cx, format!("unlink-{file}"));
    app.click(cx, "submit-dialog");
    app.read(cx, |app| {
        assert!(app.data.links.is_empty());
        assert_eq!(app.db.file_bytes(file).unwrap(), include_bytes!("../../tests/fixtures/gpg-v4.asc"));
    });
}

#[gpui_kit::test]
fn maximum_zoom_exposes_compact_navigation_and_can_reset(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    cx.simulate_window_resize(app.window.into(), size(px(640.), px(480.)));
    app.interact(cx, |w, cx| {
        for _ in 0..10 {
            w.press("ctrl-=", cx);
        }
        assert!(w.find("navigation-menu").visible());
        assert!(w.find("compact-reset").visible());
        w.click("compact-reset", cx);
        assert!(w.find("nav-projects").visible());
    });
    app.read(cx, |app| assert_eq!(app.zoom, 100));
}

#[gpui_kit::test]
fn editing_an_old_form_keeps_newer_changes_in_a_second_window(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    app.interact(cx, |w, cx| {
        w.click("quick-count_countup", cx);
        w.input("维修次数", cx);
        w.click("submit-dialog", cx);
    });
    let id = app.read(cx, |app| app.data.units[0].id);
    app.click(cx, format!("edit-{id}"));
    let mut other = Store::open(&app.files.path().join("tasks.sqlite3")).unwrap();
    other.change(id, Change::Up, "现场操作").unwrap();
    app.interact(cx, |w, cx| {
        w.press("secondary-a", cx);
        w.input("旧表单", cx);
        w.click("submit-dialog", cx);
    });
    app.read(cx, |app| {
        assert!(app.dialog_error.as_ref().unwrap().contains("已更改"));
        assert!(app.dialog.is_some());
    });
    app.interact(cx, |w, cx| {
        w.press("escape", cx);
        w.press("ctrl-r", cx);
    });
    app.read(cx, |app| {
        let unit = app.data.unit(id).unwrap();
        assert_eq!(unit.title, "维修次数");
        assert_eq!(unit.value(), Decimal::ONE);
        assert_eq!(app.logs.1[0].note, "现场操作");
    });
}

#[gpui_kit::test]
fn welcome_import_and_failed_overwrite_keep_existing_data_and_preview(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    app.click(cx, "welcome-import");
    app.choose_path(cx, PathBuf::from("tests/fixtures/legacy-v3.json"));
    app.click(cx, "submit-dialog");
    let original = app.read(cx, |app| {
        assert_eq!(app.data.units.len(), 2);
        assert_eq!(app.data.projects[0].title, "示例项目");
        app.data.units.clone()
    });
    let path = app.files.path().join("broken.json");
    let mut source: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../tests/fixtures/legacy-v3.json")).unwrap();
    source["data"]["units"][0]["project_id"] = serde_json::json!(Id::new_v4());
    std::fs::write(&path, serde_json::to_vec(&source).unwrap()).unwrap();
    app.click(cx, "nav-settings");
    cx.update(|cx| app.workspace.update(cx, |view, _| view.strategy = Strategy::Overwrite));
    app.click(cx, "import");
    app.choose_path(cx, path);
    app.click(cx, "submit-dialog");
    app.read(cx, |app| {
        assert!(matches!(app.dialog, Some(Dialog::Import { strategy: Strategy::Overwrite, .. })));
        assert!(app.dialog_error.as_deref().unwrap().contains("导入失败"));
        assert!(app.file_job.is_none());
        assert_eq!(app.db.catalog().unwrap().units, original);
    });
    app.click(cx, "cancel-dialog");
    app.read(cx, |app| assert!(app.dialog.is_none()));
}

#[gpui_kit::test]
fn recipient_is_optional_local_only_and_can_be_cleared(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    app.interact(cx, |w, cx| {
        w.click("nav-settings", cx);
        w.click("mail", cx);
        w.input("invalid", cx);
        w.click("save-mail", cx);
    });
    app.read(cx, |app| {
        assert!(app.mail.is_empty());
        assert!(app.db.preference("mail").unwrap().is_none());
        assert!(app.toast.as_ref().unwrap().1);
    });
    let recipient = "private-address@example.org";
    app.interact(cx, |w, cx| {
        w.click("mail", cx);
        w.press("secondary-a", cx);
        w.input(recipient, cx);
        w.click("save-mail", cx);
    });
    app.read(cx, |app| {
        assert_eq!(app.mail, recipient);
        assert_eq!(app.db.preference("mail").unwrap().as_deref(), Some(recipient));
        let backup = String::from_utf8(app.db.export().unwrap()).unwrap();
        assert!(!backup.contains(recipient));
    });
    // Another window turned off email. A test click must refuse to use the
    // stale address without reaching the SMTP transport.
    let other = Store::open(&app.files.path().join("tasks.sqlite3")).unwrap();
    other.set_preference("mail", "").unwrap();
    cx.update(|cx| app.workspace.update(cx, |view, cx| view.send_mail(Vec::new(), cx)));
    app.read(cx, |app| assert!(app.toast.as_ref().unwrap().0.contains("收件邮箱已更改")));
    app.interact(cx, |w, cx| {
        w.click("mail", cx);
        w.press("secondary-a", cx);
        w.press("backspace", cx);
        w.click("save-mail", cx);
    });
    app.read(cx, |app| {
        assert!(app.mail.is_empty());
        assert_eq!(app.db.preference("mail").unwrap().as_deref(), Some(""));
    });
}

mod todos;
