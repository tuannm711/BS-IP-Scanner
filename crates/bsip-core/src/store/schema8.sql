-- Assessments of a site, and what every check gave.
CREATE TABLE assessment (
    id INTEGER PRIMARY KEY,
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    time INTEGER NOT NULL,
    -- Out of 100; NULL when nothing was measured.
    score INTEGER,
    by_service INTEGER NOT NULL
);
CREATE INDEX assessment_site ON assessment (site_id, time);
CREATE TABLE outcome (
    assessment_id INTEGER NOT NULL REFERENCES assessment(id) ON DELETE CASCADE,
    code TEXT NOT NULL,
    points INTEGER,
    -- Why there are no points: a code, or 'left_out'.
    why TEXT NOT NULL,
    have REAL NOT NULL,
    whole REAL NOT NULL,
    -- Numbers of devices, with commas; ports as device:port.
    devices TEXT NOT NULL,
    ports TEXT NOT NULL,
    -- When it was measured, if that was not now.
    kept INTEGER,
    PRIMARY KEY (assessment_id, code)
) WITHOUT ROWID;
-- Checks that do not apply at a site.
CREATE TABLE left_out (
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    code TEXT NOT NULL,
    reason TEXT NOT NULL,
    created INTEGER NOT NULL,
    PRIMARY KEY (site_id, code)
);
CREATE TABLE speed (
    id INTEGER PRIMARY KEY,
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    time INTEGER NOT NULL,
    -- The other computer; NULL for the internet.
    partner_ip INTEGER,
    partner TEXT NOT NULL,
    -- Mbps and milliseconds.
    down REAL NOT NULL,
    up REAL NOT NULL,
    delay REAL,
    busy REAL,
    loss REAL,
    wireless INTEGER NOT NULL,
    by_service INTEGER NOT NULL
);
CREATE INDEX speed_site ON speed (site_id, time);
-- What the user bought, and which addresses the DHCP server hands out.
CREATE TABLE line (
    site_id INTEGER PRIMARY KEY REFERENCES site(id) ON DELETE CASCADE,
    plan_down REAL,
    plan_up REAL,
    range_first INTEGER,
    range_last INTEGER,
    -- When DHCP servers were looked for last.
    searched INTEGER
);
CREATE TABLE dhcp_server (
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    ip INTEGER NOT NULL,
    address INTEGER NOT NULL,
    gateway INTEGER,
    dns TEXT NOT NULL,
    lease INTEGER,
    first INTEGER NOT NULL,
    -- It answered the last search when this is the time of that one.
    last INTEGER NOT NULL,
    allowed INTEGER NOT NULL DEFAULT 0,
    note TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (site_id, ip)
);
ALTER TABLE monitor ADD COLUMN dhcp INTEGER NOT NULL DEFAULT 1;
ALTER TABLE monitor ADD COLUMN dhcp_every INTEGER NOT NULL DEFAULT 60;
ALTER TABLE monitor ADD COLUMN assess INTEGER NOT NULL DEFAULT 1;
ALTER TABLE monitor ADD COLUMN assess_day INTEGER NOT NULL DEFAULT 25;
-- It takes some hundred megabytes, so only when the user wants it.
ALTER TABLE monitor ADD COLUMN speed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE monitor ADD COLUMN speed_day INTEGER NOT NULL DEFAULT 6;
ALTER TABLE monitor ADD COLUMN speed_at INTEGER NOT NULL DEFAULT 120;
UPDATE monitor SET kinds = kinds || ',dhcp_server,dhcp_room,slow_internet,score';
