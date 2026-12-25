-- Security. Every check, and what the services told last. Times are seconds since 1970.
CREATE TABLE safety (
    id INTEGER PRIMARY KEY,
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    started INTEGER NOT NULL,
    ended INTEGER,
    -- "running", "complete" or "stopped".
    status TEXT NOT NULL,
    devices INTEGER NOT NULL DEFAULT 0,
    by_service INTEGER NOT NULL
);
CREATE INDEX safety_by_site ON safety (site_id, started);
CREATE TABLE checked (
    device_id INTEGER PRIMARY KEY REFERENCES device(id) ON DELETE CASCADE,
    first INTEGER NOT NULL,
    time INTEGER NOT NULL,
    -- It stopped answering in the middle.
    silent INTEGER NOT NULL
);
CREATE TABLE answer (
    device_id INTEGER NOT NULL REFERENCES device(id) ON DELETE CASCADE,
    port INTEGER NOT NULL,
    first INTEGER NOT NULL,
    kind TEXT NOT NULL,
    text TEXT NOT NULL,
    -- One line for each: name, tab, version.
    products TEXT NOT NULL,
    system TEXT NOT NULL,
    marks TEXT NOT NULL,
    -- The versions of TLS; NULL without encryption.
    tls TEXT,
    PRIMARY KEY (device_id, port)
);
CREATE TABLE certificate (
    device_id INTEGER NOT NULL,
    port INTEGER NOT NULL,
    subject TEXT NOT NULL,
    issuer TEXT NOT NULL,
    own INTEGER NOT NULL,
    valid_from INTEGER NOT NULL,
    valid_until INTEGER NOT NULL,
    key TEXT NOT NULL,
    bits INTEGER NOT NULL,
    names TEXT NOT NULL,
    PRIMARY KEY (device_id, port),
    FOREIGN KEY (device_id, port) REFERENCES answer(device_id, port) ON DELETE CASCADE
);
CREATE TABLE danger (
    device_id INTEGER NOT NULL REFERENCES device(id) ON DELETE CASCADE,
    issue TEXT NOT NULL,
    port INTEGER NOT NULL,
    mark TEXT NOT NULL,
    first INTEGER NOT NULL,
    gone INTEGER,
    -- How near the end of a certificate was when it was told: 1 for 30 days, 2 for 7 days.
    told INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (device_id, issue, port, mark)
);
-- Dangers that the user lives with until a day.
CREATE TABLE accepted (
    id INTEGER PRIMARY KEY,
    device_id INTEGER NOT NULL REFERENCES device(id) ON DELETE CASCADE,
    issue TEXT NOT NULL,
    -- What was there at that time, one line for each. Anything else is shown all the same.
    signs TEXT NOT NULL,
    reason TEXT NOT NULL,
    created INTEGER NOT NULL,
    until INTEGER NOT NULL,
    told INTEGER NOT NULL DEFAULT 0,
    UNIQUE (device_id, issue)
);
CREATE TABLE danger_note (
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    issue TEXT NOT NULL,
    text TEXT NOT NULL,
    PRIMARY KEY (site_id, issue)
);
-- The service checks only when the user wants it.
ALTER TABLE monitor ADD COLUMN safety INTEGER NOT NULL DEFAULT 0;
ALTER TABLE monitor ADD COLUMN safety_day INTEGER NOT NULL DEFAULT 0;
ALTER TABLE monitor ADD COLUMN safety_at INTEGER NOT NULL DEFAULT 720;
UPDATE monitor SET kinds = kinds || ',danger,certificate,risky_port';
