-- Remember a dismissed reminder only until the next Beijing day. Deleting
-- its notification should not send it again on the next scan.
CREATE TABLE dismissed_reminders (
    unit_id BLOB NOT NULL REFERENCES units(id) ON DELETE CASCADE,
    level TEXT NOT NULL,
    triggered_at TEXT NOT NULL,
    PRIMARY KEY(unit_id, level)
) WITHOUT ROWID, STRICT;

PRAGMA user_version = 2;
