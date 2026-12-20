CREATE TABLE roots(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE);
CREATE TABLE photos(
 id INTEGER PRIMARY KEY, root_id INTEGER NOT NULL REFERENCES roots(id), path TEXT NOT NULL UNIQUE,
 hash BLOB NOT NULL CHECK(length(hash)=32), size INTEGER NOT NULL, mtime_ns INTEGER NOT NULL,
 camera TEXT NOT NULL, lens TEXT NOT NULL, capture_us INTEGER, offset_minutes INTEGER,
 exposure REAL, aperture REAL, iso REAL, focal_length REAL, width INTEGER, height INTEGER, orientation INTEGER,
 present INTEGER NOT NULL DEFAULT 1, rating INTEGER NOT NULL DEFAULT 0 CHECK(rating BETWEEN 0 AND 5),
 flag INTEGER NOT NULL DEFAULT 0 CHECK(flag BETWEEN 0 AND 2), label TEXT,
 l REAL,a REAL,b REAL,day INTEGER,session INTEGER,burst INTEGER
);
CREATE INDEX photos_root ON photos(root_id);
CREATE INDEX photos_hash ON photos(hash);
CREATE INDEX photos_time ON photos(present,capture_us,id);
CREATE INDEX photos_unrated ON photos(present,rating,capture_us,id);
CREATE INDEX photos_burst ON photos(burst,id);
CREATE TABLE tags(photo_id INTEGER REFERENCES photos(id),tag TEXT,PRIMARY KEY(photo_id,tag));
CREATE TABLE edits(photo_id INTEGER REFERENCES photos(id),history TEXT,node INTEGER,PRIMARY KEY(photo_id,history,node));
