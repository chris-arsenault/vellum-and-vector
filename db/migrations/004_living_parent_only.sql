-- Living parent reference only (ADR 0034): drop pinned parent_revision columns
-- and retire the legacy atlas-gis integer version table.
DROP INDEX IF EXISTS map.map_revision_parent;
ALTER TABLE map.revisions DROP COLUMN IF EXISTS parent_revision;
CREATE INDEX IF NOT EXISTS map_revision_parent ON map.revisions(parent_map_id);
ALTER TABLE map.jobs DROP COLUMN IF EXISTS parent_revision;
DROP TABLE IF EXISTS map.schema_migrations;
