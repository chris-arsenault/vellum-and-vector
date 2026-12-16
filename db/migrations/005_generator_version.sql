-- The engine owns the private checkpoint. Authored maps and building interiors
-- have no generation checkpoint. V2 also generates real-scale ground maps.
ALTER TABLE map.revisions ADD COLUMN generator_version smallint
  CHECK (generator_version IN (2, 3));

UPDATE map.revisions SET generator_version = 2
WHERE real_scale IS NULL OR real_scale->>'kind' = 'ground';
