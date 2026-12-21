ALTER TABLE photos ADD COLUMN latitude REAL CHECK(latitude BETWEEN -90 AND 90);
ALTER TABLE photos ADD COLUMN longitude REAL CHECK(longitude >= -180 AND longitude < 180);
ALTER TABLE photos ADD COLUMN gps_override INTEGER NOT NULL DEFAULT 0 CHECK(gps_override IN (0, 1));
ALTER TABLE photos ADD COLUMN gps_read INTEGER NOT NULL DEFAULT 0 CHECK(gps_read IN (0, 1));
