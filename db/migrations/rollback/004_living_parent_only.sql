CREATE TABLE IF NOT EXISTS map.schema_migrations (
  version integer PRIMARY KEY,
  applied_at timestamptz NOT NULL DEFAULT now()
);
INSERT INTO map.schema_migrations (version) VALUES (1) ON CONFLICT (version) DO NOTHING;
ALTER TABLE map.jobs ADD COLUMN IF NOT EXISTS parent_revision uuid;
DROP INDEX IF EXISTS map.map_revision_parent;
ALTER TABLE map.revisions ADD COLUMN IF NOT EXISTS parent_revision uuid;
CREATE INDEX IF NOT EXISTS map_revision_parent ON map.revisions(parent_map_id, parent_revision);
