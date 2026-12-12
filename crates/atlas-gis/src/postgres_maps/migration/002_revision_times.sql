-- Revisions record when their map was created and when they were last written. Revisions
-- stored before this have no recorded times and keep both empty.
ALTER TABLE map.revisions
  ADD COLUMN IF NOT EXISTS created_at timestamptz,
  ADD COLUMN IF NOT EXISTS updated_at timestamptz;
