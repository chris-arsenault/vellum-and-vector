-- Lean finished-map GIS boundary (ADR 0030 superseding ADR 0029):
-- cross-scale place_id, geometry, footprint, and relations remain in map.features / map.relations;
-- generation-time multiscale resolution state and role geometry live in ByteStore SubjectSet<D>.
DROP TABLE IF EXISTS map.feature_roles;
DROP TABLE IF EXISTS map.feature_profiles;
