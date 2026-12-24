-- What a device said about itself. The conclusion is drawn again whenever the data is read.
ALTER TABLE device ADD COLUMN identified INTEGER;
CREATE TABLE device_clue (
    device_id INTEGER NOT NULL REFERENCES device(id) ON DELETE CASCADE,
    field TEXT NOT NULL,
    text TEXT NOT NULL,
    PRIMARY KEY (device_id, field, text)
);
