# 0030 — Lean finished-map GIS and multiscale generation subjects in ByteStore

- Status: Accepted
- Date: 2026-12-13

## Context

Under [ADR 0015](0015-finished-maps-and-execution-hosts.md),
[ADR 0017](0017-gis-native-storage-and-rust-native-data.md), and
[ADR 0026](0026-curated-persistent-generation-containers.md), published maps in `atlas-map` and
`atlas-gis` serve finished cartography, inspection, export, and authoring without generation
resources present, while V2 generation products persist in range-readable `ByteStore` packs.

ADR 0029 placed generation-time 6D resolution bookkeeping (`GeographicProfile`, `ResolutionState`,
`Commitment`, `FeatureAuthority`) and multi-role geometry (`NamedRole`, `map.feature_profiles`,
`map.feature_roles`) into published SQLite and PostGIS schemas. Neither the frontend viewer nor
child-map generation read those GIS tables—child maps inherit parent state through `ByteStore`
generation products—leaving dead database ceremony in `atlas-gis` while generation processes still
needed a unified multiscale single-feature container and executable spatial/physical primitives.

## Decision

Split finished-map cartographic storage cleanly from the multiscale generation-time feature
container, and provide a four-pillar progressive resolution library in
`crates/atlas-generation-v2/src/resolution`:

1. **Lean finished-map GIS contract (`atlas-map`, `atlas-gis`):**
   - `MapFeature` retains only durable cartographic facts: map-local `id`, cross-scale `place_id`
     (distinct from `entity_id`, which points strictly to `MapEntity` records), presentation
     `geometry`, optional `footprint`, typed `relations` (`partOf`, `manifestationOf`,
     `representationOf`), `causes`, and layer `attributes`.
   - Drop `GeographicProfile`, `NamedRole`, `map.feature_profiles` / `map_feature_profiles`, and
     `map.feature_roles` / `map_feature_roles` (via PostgreSQL migration `005_lean_gis_features.sql`
     and baseline SQLite schema replacement).
2. **Unified multiscale single-feature container (`Subject<D>` and `SubjectSet<D>`):**
   - Inside `atlas-generation-v2`, `Subject<D>` holds cross-scale `place_id`, presentation
     `geometry`, manifold `CarrierAnchor` (`Free`, `OnCourse`, `OnBody`), typed `RoleSet` (`Locus`
     with `slack_m`, `Body` with `parent_baked`, `CourseStretch`, `Influence` with `reach_m`, and
     `DistributionRole` with `WholePopulation` / `RemainderOnly` accounting), `Authority`,
     `Salience` (`Landmark` vs. `Subordinate`), `SemanticRelation`s, and the process's strongly
     typed domain payload `D` (preserving [ADR 0020](0020-current-generation-outcome-owning-processes.md)).
   - `Subject<D>` implements `SpatialItem` with `item_bounds()` equal to the union of primary
     geometry bounds, `slack_m`, `Body` aprons, `Influence` reach, and `DistributionRole` support.
   - `SubjectSet<D>` wraps ADR 0026 `SpatialSet<Subject<D>>`, so `slice_bounds(child_frame)`
     captures off-map volcano aprons and thermal/mist influences in $O(\text{intersecting chunks})$
     byte-range reads.
   - At publication, `Subject<D>::to_meta()` projects `Body` into `MapFeature.footprint` and
     `SemanticRelation`s into `MapFeature.relations`, while `Salience::Subordinate` suppresses
     gazetteer place-label promotion on minor constituents.
3. **Four-pillar progressive resolution shelf (`crate::resolution` + `atlas-hpc` + `atlas-publication`):**
   - **Pillar 1 (`container`, `runner`):** `SubjectSet<D>` and `refine_subjects` (automatic
     `OnCourse`/`OnBody` carrier re-projection onto refined meanders/bodies, stay-put `slack_m`
     reconciliation without name teleporting, `WholePopulation` giant discounting, `Occupied`
     exclusions, and `PartOf` complex decomposition).
   - **Pillar 2 (`organizers`):** `organize_along_course` (backed by packed
     `atlas_hpc::PrefixProfile` multi-window integrals and grade contrast), `organize_on_network`
     (junction boosting and anisotropic along-strike vs. cross-strike competition),
     `organize_patches_and_margins` (world-warped `forming` regimes), and
     `organize_interface_sites` (dual-manifold opposing-bank/constriction pairing).
   - **Pillar 3 (`shaping`):** Executable physical terrain and corridor shapers
     (`carve_valley_corridor`, `carve_transverse_scarp`, `grade_sill_and_basin`,
     `sculpt_edifice_form` with `parent_baked` relief-doubling suppression,
     `sculpt_sub_edifice_form`, `shape_modulated_corridor`, and `articulate_transverse_crest`).
   - **Pillar 4 (`FeatureKindFacts` in `atlas-publication`):** Single-point feature vocabulary
     metadata (`publication`, `placeClass`, `namingPattern`) eliminating scattered per-kind switch
     tables and retiring placeholder deferral feature kinds (`steep-reach`, `cataract-step`).

## Consequences

- Viewing, inspection, export, and TypeScript contracts (`packages/map`) stay lean and purely
  cartographic, while generation processes share one persistent multiscale container and rich
  spatial/physical building blocks.
- Domain processes do not publish unresolved parent swaths as fake cartographic vector layers;
  coarse distributions and parent commitments travel internally through `ByteStore` products and
  `SubjectSet<D>`.
