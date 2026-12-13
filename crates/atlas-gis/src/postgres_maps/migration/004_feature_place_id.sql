-- Cross-scale geographic place identity separate from entity_id (ADR 0001, ADR 0029),
-- and trim unused 1D course chainage columns (stretches use 2D course geometry directly).
ALTER TABLE map.features ADD COLUMN IF NOT EXISTS place_id uuid;
CREATE INDEX IF NOT EXISTS map_feature_place ON map.features(map_id, revision, place_id);
ALTER TABLE map.feature_roles
  DROP COLUMN IF EXISTS start_m,
  DROP COLUMN IF EXISTS end_m,
  DROP COLUMN IF EXISTS total_m;
