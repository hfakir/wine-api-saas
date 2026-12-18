#!/usr/bin/env bash
set -e
rm -f wine_ratings.db
sqlite3 wine_ratings.db <<'SQL'
CREATE TABLE wine_ratings (
  id INTEGER PRIMARY KEY, name TEXT, region TEXT,
  variety TEXT, rating REAL, notes TEXT
);
CREATE TEMP TABLE staging (idx, name, grape, region, variety, rating, notes);
.mode csv
.import --skip 1 wine-ratings.csv staging
INSERT INTO wine_ratings (id, name, region, variety, rating, notes)
SELECT CAST(idx AS INTEGER), name, NULLIF(region,''), NULLIF(variety,''),
       CAST(NULLIF(rating,'') AS REAL), NULLIF(notes,'')
FROM staging;
SELECT COUNT(*) FROM wine_ratings;
SQL
