DROP INDEX IF EXISTS map.map_feature_place;
ALTER TABLE map.features DROP COLUMN IF EXISTS place_id;
ALTER TABLE map.revisions
  DROP COLUMN IF EXISTS updated_at,
  DROP COLUMN IF EXISTS created_at;
