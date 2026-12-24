-- Switches and routers, read over SNMP. All texts called secret are encrypted by Windows for this
-- computer.
CREATE TABLE snmp_access (
    id INTEGER PRIMARY KEY,
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    -- 2 or 3
    version INTEGER NOT NULL,
    user TEXT NOT NULL,
    hash TEXT NOT NULL,
    -- The community, or the password for signatures.
    secret TEXT NOT NULL,
    privacy_secret TEXT NOT NULL
);
CREATE TABLE snmp_use (
    device_id INTEGER PRIMARY KEY REFERENCES device(id) ON DELETE CASCADE,
    access_id INTEGER NOT NULL REFERENCES snmp_access(id) ON DELETE CASCADE,
    -- When it was asked last, and why that failed; empty when it did not.
    tried INTEGER NOT NULL DEFAULT 0,
    trouble TEXT NOT NULL DEFAULT ''
);
-- The last good reading of a device.
CREATE TABLE gear (
    device_id INTEGER PRIMARY KEY REFERENCES device(id) ON DELETE CASCADE,
    time INTEGER NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL,
    contact TEXT NOT NULL,
    place TEXT NOT NULL,
    uptime INTEGER NOT NULL,
    maker TEXT NOT NULL,
    model TEXT NOT NULL,
    serial TEXT NOT NULL,
    firmware TEXT NOT NULL,
    power_used INTEGER,
    power_most INTEGER
);
CREATE TABLE gear_port (
    device_id INTEGER NOT NULL REFERENCES gear(device_id) ON DELETE CASCADE,
    port INTEGER NOT NULL,
    name TEXT NOT NULL,
    text TEXT NOT NULL,
    up INTEGER NOT NULL,
    enabled INTEGER NOT NULL,
    speed INTEGER NOT NULL,
    fastest INTEGER,
    errors INTEGER NOT NULL,
    native INTEGER,
    tagged TEXT NOT NULL,
    grouped INTEGER,
    feeds INTEGER,
    power INTEGER,
    PRIMARY KEY (device_id, port)
) WITHOUT ROWID;
CREATE TABLE gear_vlan (
    device_id INTEGER NOT NULL REFERENCES gear(device_id) ON DELETE CASCADE,
    number INTEGER NOT NULL,
    name TEXT NOT NULL,
    PRIMARY KEY (device_id, number)
) WITHOUT ROWID;
CREATE TABLE gear_learned (
    device_id INTEGER NOT NULL REFERENCES gear(device_id) ON DELETE CASCADE,
    mac TEXT NOT NULL,
    port INTEGER NOT NULL,
    vlan INTEGER
);
CREATE INDEX gear_learned_by_device ON gear_learned (device_id);
CREATE TABLE gear_near (
    device_id INTEGER NOT NULL REFERENCES gear(device_id) ON DELETE CASCADE,
    port INTEGER NOT NULL,
    name TEXT NOT NULL,
    mac TEXT,
    ip INTEGER,
    far_port TEXT NOT NULL,
    model TEXT NOT NULL
);
CREATE INDEX gear_near_by_device ON gear_near (device_id);
-- Its own addresses (own = 1, mac or ip with prefix) and those it knows of others.
CREATE TABLE gear_address (
    device_id INTEGER NOT NULL REFERENCES gear(device_id) ON DELETE CASCADE,
    own INTEGER NOT NULL,
    ip INTEGER,
    prefix INTEGER,
    mac TEXT
);
CREATE INDEX gear_address_by_device ON gear_address (device_id);
-- The counters of damaged packets over the last day.
CREATE TABLE gear_error (
    device_id INTEGER NOT NULL REFERENCES gear(device_id) ON DELETE CASCADE,
    port INTEGER NOT NULL,
    time INTEGER NOT NULL,
    errors INTEGER NOT NULL,
    PRIMARY KEY (device_id, port, time)
) WITHOUT ROWID;
-- Where a device was seen last.
CREATE TABLE seat (
    device_id INTEGER PRIMARY KEY REFERENCES device(id) ON DELETE CASCADE,
    gear_id INTEGER NOT NULL REFERENCES device(id) ON DELETE CASCADE,
    port INTEGER NOT NULL,
    vlan INTEGER,
    wireless INTEGER NOT NULL,
    since INTEGER NOT NULL,
    last INTEGER NOT NULL
);
CREATE INDEX seat_by_gear ON seat (gear_id);
-- Switches without an address, and connections, that the user wrote down.
CREATE TABLE box (
    id INTEGER PRIMARY KEY,
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    name TEXT NOT NULL
);
CREATE TABLE link (
    id INTEGER PRIMARY KEY,
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    child_device INTEGER REFERENCES device(id) ON DELETE CASCADE,
    child_box INTEGER REFERENCES box(id) ON DELETE CASCADE,
    parent_device INTEGER REFERENCES device(id) ON DELETE CASCADE,
    parent_box INTEGER REFERENCES box(id) ON DELETE CASCADE,
    port TEXT NOT NULL
);
CREATE INDEX link_by_site ON link (site_id);
-- The port a finding is about, so that two ports of a switch can have one each.
ALTER TABLE finding ADD COLUMN place TEXT NOT NULL DEFAULT '';
DROP INDEX finding_open;
CREATE UNIQUE INDEX finding_open ON finding (device_id, kind, ip, place) WHERE handled IS NULL;
-- Minutes between two readings by the service.
ALTER TABLE monitor ADD COLUMN gear INTEGER NOT NULL DEFAULT 1;
ALTER TABLE monitor ADD COLUMN gear_every INTEGER NOT NULL DEFAULT 30;
UPDATE monitor SET kinds = kinds || ',line_down,new_switch,vlan_changed';
