-- Customer profiles. Everything about them is encrypted; a site only gets a number of its own,
-- because ids are given again after a site was deleted.
ALTER TABLE site ADD COLUMN key INTEGER NOT NULL DEFAULT 0;
UPDATE site SET key = random();
CREATE TABLE vault (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    header BLOB NOT NULL
);
CREATE TABLE sealed (
    sort INTEGER NOT NULL,
    id INTEGER NOT NULL,
    bytes BLOB NOT NULL,
    PRIMARY KEY (sort, id)
);
