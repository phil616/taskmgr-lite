-- UUIDs use 16 bytes, timestamps use UTC, decimal quantities use exact text.
CREATE TABLE projects (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('active','completed','archived')),
    color TEXT NOT NULL,
    icon TEXT NOT NULL,
    sort_order INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE TABLE units (
    id BLOB PRIMARY KEY CHECK(length(id) = 16),
    project_id BLOB REFERENCES projects(id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    type TEXT NOT NULL CHECK(type IN ('time_countdown','time_countup','count_countdown','count_countup')),
    status TEXT NOT NULL CHECK(status IN ('active','paused','completed','archived')),
    priority TEXT NOT NULL CHECK(priority IN ('low','normal','high','critical')),
    tags TEXT NOT NULL CHECK(json_type(tags) = 'array'),
    color TEXT NOT NULL,
    target_time TEXT,
    start_time TEXT,
    display_unit TEXT NOT NULL CHECK(display_unit IN ('days','hours','minutes','seconds')),
    remind_before_days TEXT NOT NULL CHECK(json_type(remind_before_days) = 'array'),
    remind_after_days TEXT NOT NULL CHECK(json_type(remind_after_days) = 'array'),
    current_value TEXT,
    target_value TEXT,
    step TEXT NOT NULL,
    unit_label TEXT NOT NULL,
    allow_exceed INTEGER NOT NULL CHECK(allow_exceed IN (0,1)),
    remind_on_values TEXT NOT NULL CHECK(json_type(remind_on_values) = 'array'),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;
CREATE INDEX units_project ON units(project_id);
CREATE INDEX units_status ON units(status);

CREATE TABLE unit_logs (
    id BLOB PRIMARY KEY,
    unit_id BLOB NOT NULL REFERENCES units(id) ON DELETE CASCADE,
    delta TEXT NOT NULL,
    value_before TEXT NOT NULL,
    value_after TEXT NOT NULL,
    note TEXT NOT NULL,
    operated_at TEXT NOT NULL
) STRICT;
CREATE INDEX logs_unit_time ON unit_logs(unit_id, operated_at DESC);

CREATE TABLE notifications (
    id BLOB PRIMARY KEY,
    unit_id BLOB NOT NULL REFERENCES units(id) ON DELETE CASCADE,
    level TEXT NOT NULL CHECK(level IN ('info','warning','critical')),
    message TEXT NOT NULL,
    is_read INTEGER NOT NULL CHECK(is_read IN (0,1)),
    triggered_at TEXT NOT NULL,
    read_at TEXT
) STRICT;
CREATE INDEX notifications_time ON notifications(triggered_at DESC);
CREATE INDEX notifications_scan ON notifications(unit_id, level, triggered_at);

CREATE TABLE attachments (
    id BLOB PRIMARY KEY,
    filename TEXT NOT NULL,
    content_type TEXT NOT NULL,
    size INTEGER NOT NULL CHECK(size BETWEEN 1 AND 4194304 AND size = length(content)),
    created_at TEXT NOT NULL,
    content BLOB NOT NULL
) STRICT;

CREATE TABLE certificates (
    id BLOB PRIMARY KEY,
    attachment_id BLOB NOT NULL REFERENCES attachments(id) ON DELETE CASCADE,
    type TEXT NOT NULL CHECK(type IN ('x509','gpg')),
    common_name TEXT NOT NULL,
    subject TEXT NOT NULL,
    issuer TEXT NOT NULL,
    serial_number TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    algorithm TEXT NOT NULL,
    dns_names TEXT NOT NULL,
    emails TEXT NOT NULL,
    user_ids TEXT NOT NULL,
    not_before TEXT NOT NULL,
    expires_at TEXT,
    revoked INTEGER NOT NULL CHECK(revoked IN (0,1)),
    countdown_unit_id BLOB REFERENCES units(id) ON DELETE SET NULL
) STRICT;
CREATE INDEX certificates_file ON certificates(attachment_id);
CREATE INDEX certificates_countdown ON certificates(countdown_unit_id);

-- Exactly one owner. Real foreign keys remove orphan links on either deletion.
CREATE TABLE attachment_links (
    id BLOB PRIMARY KEY,
    attachment_id BLOB NOT NULL REFERENCES attachments(id) ON DELETE CASCADE,
    project_id BLOB REFERENCES projects(id) ON DELETE CASCADE,
    unit_id BLOB REFERENCES units(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL,
    CHECK((project_id IS NULL) <> (unit_id IS NULL)),
    UNIQUE(attachment_id, project_id),
    UNIQUE(attachment_id, unit_id)
) STRICT;
CREATE INDEX links_project ON attachment_links(project_id);
CREATE INDEX links_unit ON attachment_links(unit_id);

CREATE TABLE preferences (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

PRAGMA user_version = 1;
