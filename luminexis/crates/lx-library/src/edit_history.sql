CREATE TABLE edit_steps(
 photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
 step INTEGER NOT NULL CHECK(step >= 0),
 parent INTEGER CHECK(parent < step),
 label TEXT NOT NULL, timestamp_us INTEGER NOT NULL, state BLOB NOT NULL,
 checksum BLOB NOT NULL CHECK(length(checksum)=32),
 preferred INTEGER CHECK(preferred > step),
 PRIMARY KEY(photo_id,step)
) WITHOUT ROWID;
CREATE TABLE edit_heads(
 photo_id INTEGER PRIMARY KEY REFERENCES photos(id) ON DELETE CASCADE,
 cursor INTEGER NOT NULL CHECK(cursor >= 0), revision INTEGER NOT NULL CHECK(revision > 0),
 checksum BLOB NOT NULL CHECK(length(checksum)=32)
);
CREATE TABLE IF NOT EXISTS filters(name TEXT PRIMARY KEY,query TEXT NOT NULL,sort TEXT NOT NULL,view TEXT,decision INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS recent_filters(id INTEGER PRIMARY KEY,query TEXT NOT NULL,sort TEXT NOT NULL,view TEXT,decision INTEGER NOT NULL);
