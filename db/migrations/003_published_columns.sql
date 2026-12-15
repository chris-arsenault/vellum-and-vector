-- Bring hosted revisions and place identity in line with current LAN publication.
ALTER TABLE map.revisions
  ADD COLUMN IF NOT EXISTS created_at timestamptz,
  ADD COLUMN IF NOT EXISTS updated_at timestamptz;
ALTER TABLE map.features ADD COLUMN IF NOT EXISTS place_id uuid;
CREATE INDEX IF NOT EXISTS map_feature_place ON map.features(map_id, place_id);
