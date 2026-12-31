use super::*;

#[gpui_kit::test]
fn standalone_todo_markdown_edit_search_check_reopen_and_delete(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    let description = "## 计划\n\n- **审阅**\n- 更新 `Release` 文档";
    app.interact(cx, |w, cx| {
        w.click("nav-todos", cx);
        w.press("ctrl-n", cx);
        w.click("submit-dialog", cx);
    });
    app.read(cx, |app| {
        assert!(app.dialog_error.as_deref().unwrap().contains("标题"));
        assert!(app.data.todos.is_empty());
    });
    app.interact(cx, |w, cx| {
        w.click("todo-title", cx);
        w.input("**发布** 1.0", cx);
        w.click("todo-description", cx);
        w.input(description, cx);
        w.click("todo-preview", cx);
        assert!(w.try_find("todo-description").is_none());
        w.click("todo-preview", cx);
        w.press("ctrl-enter", cx);
    });
    let id = app.read(cx, |v| {
        assert!(v.dialog.is_none(), "{:?}", v.dialog_error);
        let item = &v.data.todos[0];
        assert_eq!(v.page, Page::Todo(item.id));
        assert_eq!(item.title, "**发布** 1.0");
        assert_eq!(item.description, description);
        assert_eq!((item.project_id, item.unit_id, item.completed_at), (None, None, None));
        item.id
    });
    app.interact(cx, |w, cx| {
        w.click(format!("edit-todo-{id}"), cx);
        w.press("secondary-a", cx);
        w.input("发布 1.1", cx);
        w.click("submit-dialog", cx);
        w.press("ctrl-f", cx);
        w.input("没有结果", cx);
        assert!(w.try_find(format!("todo-row-{id}")).is_none());
        w.press("secondary-a", cx);
        w.input("release", cx);
        w.click(format!("toggle-todo-{id}"), cx);
        w.click("todos-open", cx);
        assert!(w.try_find(format!("todo-row-{id}")).is_none());
        w.click("todos-done", cx);
        w.click(format!("open-todo-{id}"), cx);
    });
    app.read(cx, |v| {
        let item = v.data.todo(id).unwrap();
        assert_eq!(item.title, "发布 1.1");
        assert_eq!(item.description, description);
        assert!(item.completed_at.is_some());
    });
    app.click(cx, "complete-todo");
    app.read(cx, |v| assert!(v.data.todo(id).unwrap().completed_at.is_none()));
    app.interact(cx, |w, cx| {
        w.click(format!("delete-todo-{id}"), cx);
        w.press("escape", cx);
        w.click(format!("delete-todo-{id}"), cx);
        w.click("submit-dialog", cx);
    });
    app.read(cx, |v| {
        assert!(v.data.todos.is_empty());
        assert_eq!(v.page, Page::Todos);
        assert!(v.data.units.is_empty());
    });
}

#[gpui_kit::test]
fn project_and_clock_checklists_can_share_and_unlink_todos(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    app.interact(cx, |w, cx| {
        w.press("ctrl-shift-n", cx);
        w.input("先建待办", cx);
        w.click("submit-dialog", cx);
        w.click("nav-projects", cx);
        w.click("create-project", cx);
        w.input("上线", cx);
        w.click("submit-dialog", cx);
        w.click("create-todo", cx);
        w.input("提交工单", cx);
        w.click("todo-deadline", cx);
        w.click("todo-date", cx);
        w.input("2028-02-30", cx);
        w.click("submit-dialog", cx);
    });
    app.read(cx, |v| {
        assert!(v.dialog_error.as_ref().unwrap().contains("北京时间"));
        assert!(v.data.units.is_empty());
        assert_eq!(v.data.todos.len(), 1);
    });
    app.interact(cx, |w, cx| {
        w.click("todo-date", cx);
        w.press("secondary-a", cx);
        w.input("2024-07-01 18:30:15", cx);
        w.click("submit-dialog", cx);
    });
    let (project, unit, a, b) = app.read(cx, |v| {
        assert!(v.dialog.is_none(), "{:?}", v.dialog_error);
        let project = v.data.projects[0].id;
        assert_eq!(v.page, Page::Project(project));
        let unit = &v.data.units[0];
        assert_eq!(unit.title, "提交工单");
        assert_eq!(unit.target_time, Some(time::parse("2024-07-01 18:30:15").unwrap()));
        assert_eq!(unit.kind, Kind::TimeDown);
        assert_eq!(unit.project_id, Some(project));
        let t = &v.data.todos[0];
        assert_eq!(t.project_id, Some(project));
        assert_eq!(t.unit_id, Some(unit.id));
        (project, unit.id, t.id, v.data.todos[1].id)
    });
    app.interact(cx, |w, cx| {
        w.click("assign-todos", cx);
        w.click(format!("select-{b}"), cx);
        w.click("submit-dialog", cx);
        w.click("show-todos", cx);
        w.click("todos-overdue", cx);
        assert!(w.find(format!("todo-row-{a}")).visible());
        assert!(w.try_find(format!("todo-row-{b}")).is_none());
        w.click(format!("open-todo-{a}"), cx);
        w.click("todo-open-unit", cx);
        w.click("assign-todos", cx);
        w.click(format!("select-{b}"), cx);
        w.click("submit-dialog", cx);
        w.click("create-todo", cx);
        w.input("验收", cx);
        w.click("submit-dialog", cx);
    });
    app.read(cx, |v| {
        assert_eq!(v.page, Page::Unit(unit));
        assert_eq!(v.data.todos.len(), 3);
        assert!(v.data.todos.iter().all(|t| t.project_id == Some(project) && t.unit_id == Some(unit)));
    });
    app.interact(cx, |w, cx| {
        w.click("show-todos", cx);
        assert!(w.find("todo-clear-unit").visible());
        w.click(format!("toggle-todo-{b}"), cx);
        w.click(format!("edit-todo-{b}"), cx);
        w.click("todo-none", cx);
        w.click("submit-dialog", cx);
        assert!(w.try_find(format!("todo-row-{b}")).is_none());
        w.click("todo-clear-unit", cx);
        w.click(format!("open-todo-{b}"), cx);
        w.click("todo-owner", cx);
        w.click(format!("delete-project-{project}"), cx);
        w.click("submit-dialog", cx);
    });
    app.read(cx, |v| {
        let item = v.data.todo(b).unwrap();
        assert!(item.completed_at.is_some());
        assert_eq!(item.unit_id, None);
        assert!(v.data.todos.iter().all(|t| t.project_id.is_none()));
        assert_eq!(v.data.unit(unit).unwrap().status, Status::Active);
        assert_eq!(v.data.todo(a).unwrap().unit_id, Some(unit));
    });
}

#[gpui_kit::test]
fn selecting_a_project_and_a_running_timer_does_not_create_a_second_one(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    app.interact(cx, |w, cx| {
        w.click("quick-time_countup", cx);
        w.input("演练计时", cx);
        w.click("quick-date", cx);
        w.click("submit-dialog", cx);
        w.click("nav-projects", cx);
        w.click("create-project", cx);
        w.input("发布准备", cx);
        w.click("submit-dialog", cx);
        w.click("nav-todos", cx);
        w.click("create-todo", cx);
        w.input("记录", cx);
        w.click("todo-project", cx);
        w.input("发布", cx);
    });
    app.interact(cx, |w, cx| {
        w.press("enter", cx);
    });
    app.interact(cx, |w, cx| {
        w.click("todo-existing", cx);
        assert!(w.find("todo-timer").visible());
        w.click("submit-dialog", cx);
    });
    app.read(cx, |v| {
        assert!(v.dialog_error.as_deref().unwrap().contains("请选择"));
        assert!(v.data.todos.is_empty());
    });
    app.interact(cx, |w, cx| {
        w.click("todo-timer", cx);
        w.input("演练", cx);
    });
    app.interact(cx, |w, cx| {
        w.press("enter", cx);
    });
    app.interact(cx, |w, cx| w.press("secondary-enter", cx));
    let (todo, unit) = app.read(cx, |v| {
        assert!(v.dialog.is_none(), "{:?}", v.dialog_error);
        assert_eq!(v.data.units.len(), 1);
        let t = &v.data.todos[0];
        assert_eq!(t.project_id, Some(v.data.projects[0].id));
        assert_eq!(t.unit_id, Some(v.data.units[0].id));
        assert_eq!(v.data.units[0].project_id, None);
        assert_eq!(v.page, Page::Todo(t.id));
        (t.id, v.data.units[0].id)
    });
    app.click(cx, "nav-todos");
    app.click(cx, format!("todo-clock-{todo}"));
    app.read(cx, |v| assert_eq!(v.page, Page::Unit(unit)));
}

#[gpui_kit::test]
fn new_duration_small_window_and_dashboard_link(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    app.interact(cx, |w, cx| {
        w.click("create-todo", cx);
        w.input("取消新建", cx);
        w.click("todo-duration", cx);
        w.press("escape", cx);
    });
    app.read(cx, |v| {
        assert!(v.data.todos.is_empty());
        assert!(v.data.units.is_empty());
    });
    app.interact(cx, |w, cx| {
        w.click("create-todo", cx);
        w.input("持续记录", cx);
        w.click("todo-duration", cx);
        w.click("todo-date", cx);
        w.press("secondary-a", cx);
        w.input("2026-01-01 12:00", cx);
        w.click("submit-dialog", cx);
    });
    let id = app.read(cx, |v| {
        let t = &v.data.todos[0];
        let u = v.data.unit(t.unit_id.unwrap()).unwrap();
        assert_eq!(u.start_time, Some(time::parse("2026-01-01 12:00").unwrap()));
        assert_eq!(u.kind, Kind::TimeUp);
        t.id
    });
    cx.simulate_window_resize(app.window.into(), size(px(640.), px(480.)));
    app.interact(cx, |w, cx| {
        w.click("nav-dashboard", cx);
        w.click(format!("toggle-todo-{id}"), cx);
        w.click("show-todos", cx);
        assert!(w.find(format!("todo-row-{id}")).visible());
        w.click(format!("edit-todo-{id}"), cx);
        assert!(w.find("submit-dialog").visible());
        w.press("escape", cx);
    });
    app.read(cx, |v| {
        assert_eq!(v.page, Page::Todos);
        assert!(v.data.todo(id).unwrap().completed_at.is_some());
        assert_eq!(v.data.units[0].status, Status::Active);
    });
}

#[gpui_kit::test]
fn a_long_project_list_paginates_and_returns_from_todo_details(cx: &mut TestAppContext) {
    let app = Desktop::open(cx);
    let project = Project::new("清单");
    let mut last = Id::nil();
    cx.update(|cx| {
        app.workspace.update(cx, |v, cx| {
            v.db.save_project(&project, None).unwrap();
            for n in 0..=PAGE_SIZE {
                let mut t = Todo::new(format!("阶段 {n}"));
                t.project_id = Some(project.id);
                t.created_at = time::parse("2027-03-04 10:00").unwrap() + TimeDelta::minutes(n as i64);
                if n == 0 {
                    last = t.id;
                }
                v.db.save_todo(&t, None, None).unwrap();
            }
            v.db.save_todo(&Todo::new("未分配"), None, None).unwrap();
            v.refresh(cx);
        })
    });
    cx.simulate_window_resize(app.window.into(), size(px(1250.), px(1900.)));
    app.interact(cx, |w, cx| {
        w.click("nav-projects", cx);
        w.click(format!("open-project-{}", project.id), cx);
        w.click("show-todos", cx);
        assert!(w.try_find(format!("todo-row-{last}")).is_none());
        w.click("items-next", cx);
        w.click(format!("open-todo-{last}"), cx);
        w.press("alt-left", cx);
        assert!(w.find(format!("todo-row-{last}")).visible());
        w.click(format!("toggle-todo-{last}"), cx);
        w.click("todos-open", cx);
        assert!(w.try_find("items-next").is_none());
        w.click("todos-done", cx);
        assert!(w.find(format!("todo-row-{last}")).visible());
    });
    app.read(cx, |v| {
        assert_eq!(v.data.todo_progress(Some(Owner::Project(project.id))), (1, PAGE_SIZE + 1));
        assert_eq!(v.data.todo_progress(None), (1, PAGE_SIZE + 2));
    });
}
