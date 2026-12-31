-- A project and a timer are independent, optional references. Neither owns
-- the todo. Removing either one leaves the other link and the todo intact.
CREATE TABLE todos (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    project_id BLOB REFERENCES projects(id) ON DELETE SET NULL,
    unit_id BLOB REFERENCES units(id) ON DELETE SET NULL,
    title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 128),
    description TEXT NOT NULL,
    completed_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;
CREATE INDEX todos_project ON todos(project_id);
CREATE INDEX todos_unit ON todos(unit_id);

-- Apply the same invariant to inserts, bulk reassignment and backup merges,
-- including a merge that changes the type of a previously linked timer.
CREATE TRIGGER todos_insert_timer BEFORE INSERT ON todos
WHEN NEW.unit_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM units WHERE id = NEW.unit_id AND type IN ('time_countdown', 'time_countup')
)
BEGIN
    SELECT RAISE(ABORT, '请选择存在的时间倒计时或时间正计时单元');
END;

CREATE TRIGGER todos_update_timer BEFORE UPDATE OF unit_id ON todos
WHEN NEW.unit_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM units WHERE id = NEW.unit_id AND type IN ('time_countdown', 'time_countup')
)
BEGIN
    SELECT RAISE(ABORT, '请选择存在的时间倒计时或时间正计时单元');
END;

CREATE TRIGGER preserve_todo_timer BEFORE UPDATE OF type ON units
WHEN OLD.type <> NEW.type AND NEW.type NOT IN ('time_countdown', 'time_countup')
     AND EXISTS (SELECT 1 FROM todos WHERE unit_id = OLD.id)
BEGIN
    SELECT RAISE(ABORT, '关联待办的时间单元不能替换为数值单元');
END;

PRAGMA user_version = 3;
