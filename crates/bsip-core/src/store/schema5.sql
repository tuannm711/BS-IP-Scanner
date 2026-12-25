-- Monitoring. Local times are minutes since midnight, all others are seconds since 1970.
ALTER TABLE scan ADD COLUMN by_service INTEGER NOT NULL DEFAULT 0;
CREATE TABLE monitor (
    site_id INTEGER PRIMARY KEY REFERENCES site(id) ON DELETE CASCADE,
    active INTEGER NOT NULL,
    every INTEGER NOT NULL,
    fails INTEGER NOT NULL,
    slow_ms INTEGER NOT NULL,
    internet INTEGER NOT NULL,
    quiet INTEGER NOT NULL,
    quiet_from INTEGER NOT NULL,
    quiet_to INTEGER NOT NULL,
    kinds TEXT NOT NULL
);
CREATE TABLE schedule (
    id INTEGER PRIMARY KEY,
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    active INTEGER NOT NULL,
    how TEXT NOT NULL,
    range TEXT NOT NULL,
    repeat TEXT NOT NULL,
    last INTEGER NOT NULL
);
CREATE INDEX schedule_by_site ON schedule (site_id);
-- What is asked again and again. A target that is not watched any more keeps its history.
CREATE TABLE watch (
    id INTEGER PRIMARY KEY,
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    goal TEXT NOT NULL,
    -- 0 when the goal is no device.
    device_id INTEGER NOT NULL DEFAULT 0,
    hours TEXT NOT NULL,
    active INTEGER NOT NULL,
    UNIQUE (site_id, goal, device_id)
);
-- state: 0 present, 1 slow, 2 lost.
CREATE TABLE minute (
    watch_id INTEGER NOT NULL REFERENCES watch(id) ON DELETE CASCADE,
    time INTEGER NOT NULL,
    seconds INTEGER NOT NULL,
    state INTEGER NOT NULL,
    ms_sum INTEGER NOT NULL,
    ms_count INTEGER NOT NULL,
    ms_max INTEGER,
    PRIMARY KEY (watch_id, time)
) WITHOUT ROWID;
-- Computed from the minutes, and kept when they are deleted.
CREATE TABLE hour (
    watch_id INTEGER NOT NULL REFERENCES watch(id) ON DELETE CASCADE,
    time INTEGER NOT NULL,
    first INTEGER NOT NULL,
    until INTEGER NOT NULL,
    seconds INTEGER NOT NULL,
    lost INTEGER NOT NULL,
    ms_sum INTEGER NOT NULL,
    ms_count INTEGER NOT NULL,
    ms_max INTEGER,
    PRIMARY KEY (watch_id, time)
) WITHOUT ROWID;
CREATE TABLE outage (
    id INTEGER PRIMARY KEY,
    watch_id INTEGER NOT NULL REFERENCES watch(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    started INTEGER NOT NULL,
    ended INTEGER,
    found INTEGER NOT NULL,
    handled INTEGER,
    note TEXT NOT NULL DEFAULT ''
);
CREATE INDEX outage_by_watch ON outage (watch_id, started);
-- What is to be told. The far texts are for Telegram.
CREATE TABLE notice (
    id INTEGER PRIMARY KEY,
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    created INTEGER NOT NULL,
    topic TEXT NOT NULL,
    look TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    line TEXT NOT NULL,
    far TEXT NOT NULL,
    far_line TEXT NOT NULL,
    held INTEGER NOT NULL,
    shown INTEGER NOT NULL,
    sent INTEGER NOT NULL
);
-- The state of the service, and what the user wants from it.
CREATE TABLE service (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    version TEXT NOT NULL DEFAULT '',
    started INTEGER NOT NULL DEFAULT 0,
    alive INTEGER NOT NULL DEFAULT 0,
    state TEXT NOT NULL DEFAULT '',
    site_id INTEGER NOT NULL DEFAULT 0,
    done INTEGER NOT NULL DEFAULT 0,
    total INTEGER NOT NULL DEFAULT 0,
    next_scan INTEGER NOT NULL DEFAULT 0,
    next_how TEXT NOT NULL DEFAULT '',
    revision INTEGER NOT NULL DEFAULT 0,
    checked INTEGER NOT NULL DEFAULT 0,
    paused_until INTEGER NOT NULL DEFAULT 0,
    silent_until INTEGER NOT NULL DEFAULT 0,
    scan_wanted INTEGER NOT NULL DEFAULT 0,
    word TEXT NOT NULL DEFAULT ''
);
INSERT INTO service (one, word) VALUES (1, lower(hex(randomblob(16))));
-- Who scans now. The claim ends by itself, so a crash blocks nobody.
CREATE TABLE scanning (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    by_service INTEGER NOT NULL,
    until INTEGER NOT NULL
);
INSERT INTO scanning VALUES (1, 0, 0);
