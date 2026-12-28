CREATE TABLE IF NOT EXISTS imported_profiles(
 id INTEGER PRIMARY KEY,
 kind TEXT NOT NULL,
 content_hash BLOB NOT NULL CHECK(length(content_hash)=32),
 uuid TEXT,
 display_name TEXT NOT NULL,
 group_name TEXT NOT NULL,
 camera TEXT,
 lens TEXT,
 store_name TEXT NOT NULL,
 status TEXT NOT NULL,
 reason TEXT NOT NULL DEFAULT '',
 revision INTEGER NOT NULL DEFAULT 1,
 imported_us INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS imported_profiles_hash ON imported_profiles(content_hash);
CREATE INDEX IF NOT EXISTS imported_profiles_uuid ON imported_profiles(uuid);
CREATE INDEX IF NOT EXISTS imported_profiles_kind ON imported_profiles(kind, status);
