-- Uses nothing newer than SQLite 3.24. IP addresses are numbers, times are seconds since 1970.
CREATE TABLE site (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    notes TEXT NOT NULL,
    gateway_ip INTEGER,
    gateway_mac TEXT
);
CREATE TABLE site_range (
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    include TEXT NOT NULL,
    exclude TEXT NOT NULL,
    PRIMARY KEY (site_id, position)
);
CREATE TABLE vlan (
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    number INTEGER NOT NULL,
    name TEXT NOT NULL,
    subnet TEXT NOT NULL,
    purpose TEXT NOT NULL,
    PRIMARY KEY (site_id, number)
);
CREATE TABLE device (
    id INTEGER PRIMARY KEY,
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    mac TEXT,
    ip INTEGER NOT NULL,
    network_name TEXT,
    state INTEGER NOT NULL DEFAULT 0,
    name TEXT NOT NULL DEFAULT '',
    owner TEXT NOT NULL DEFAULT '',
    location TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    allowed_vlans TEXT NOT NULL DEFAULT '',
    fixed_ip INTEGER,
    first_seen INTEGER NOT NULL,
    last_seen INTEGER NOT NULL,
    UNIQUE (site_id, mac)
);
CREATE TABLE device_address (
    device_id INTEGER NOT NULL REFERENCES device(id) ON DELETE CASCADE,
    ip INTEGER NOT NULL,
    first_seen INTEGER NOT NULL,
    last_seen INTEGER NOT NULL,
    PRIMARY KEY (device_id, ip)
);
CREATE TABLE scan (
    id INTEGER PRIMARY KEY,
    site_id INTEGER NOT NULL REFERENCES site(id) ON DELETE CASCADE,
    started INTEGER NOT NULL,
    ended INTEGER,
    status TEXT NOT NULL,
    targets TEXT NOT NULL,
    ports TEXT NOT NULL
);
CREATE INDEX scan_by_site ON scan (site_id, started);
CREATE TABLE scan_host (
    scan_id INTEGER NOT NULL REFERENCES scan(id) ON DELETE CASCADE,
    ip INTEGER NOT NULL,
    device_id INTEGER REFERENCES device(id) ON DELETE SET NULL,
    mac TEXT,
    arp INTEGER NOT NULL,
    ping_ms INTEGER,
    ttl INTEGER,
    tcp INTEGER,
    dns TEXT,
    netbios TEXT,
    mdns TEXT,
    netbios_mac TEXT,
    PRIMARY KEY (scan_id, ip)
);
CREATE INDEX scan_host_by_device ON scan_host (device_id);
CREATE TABLE scan_port (
    scan_id INTEGER NOT NULL,
    ip INTEGER NOT NULL,
    port INTEGER NOT NULL,
    PRIMARY KEY (scan_id, ip, port),
    FOREIGN KEY (scan_id, ip) REFERENCES scan_host(scan_id, ip) ON DELETE CASCADE
);
CREATE TABLE finding (
    id INTEGER PRIMARY KEY,
    device_id INTEGER NOT NULL REFERENCES device(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    ip INTEGER NOT NULL,
    detail TEXT NOT NULL,
    created INTEGER NOT NULL,
    handled INTEGER,
    note TEXT NOT NULL DEFAULT ''
);
-- The same finding does not appear twice while it is open.
CREATE UNIQUE INDEX finding_open ON finding (device_id, kind, ip) WHERE handled IS NULL;
CREATE TABLE setting (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
