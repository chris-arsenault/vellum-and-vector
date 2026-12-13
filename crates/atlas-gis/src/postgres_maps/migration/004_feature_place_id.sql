-- Cross-scale geographic place identity separate from entity_id (ADR 0001, ADR 0029).
ALTER TABLE map.features ADD COLUMN IF NOT EXISTS place_id uuid;
CREATE INDEX IF NOT EXISTS map_feature_place ON map.features(map_id, revision, place_id);
