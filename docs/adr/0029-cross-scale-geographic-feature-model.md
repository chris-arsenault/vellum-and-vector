# 0029 — First-class cross-scale geographic feature model across GIS and generation

- Status: Accepted
- Date: 2026-12-13

## Context

Under [ADR 0017](0017-gis-native-storage-and-rust-native-data.md) and
[ADR 0020](0020-current-generation-outcome-owning-processes.md), each V2 generation process
owns its numerical/HPC working state and publishes vector records through `atlas-map::MapFeature`
into SQLite and PostGIS (`atlas-gis`).

However, `MapFeature` carried only a single presentation `geometry`, an optional `footprint`,
an untyped JSON `attributes` map, an unpopulated `entity_id`, and empty `relations` on generated
maps. Every generation process therefore improvised ad-hoc record shapes (`Form`, `HydroFeature`,
`Place`, magic records) and flattened them to one geometry + untyped JSON at publication.

This created four recurring architectural defects during progressive refinement across scales
(`World → Country → Province → City → Ground`):

1. **Single-geometry collapse & radius ambiguity:** A single feature could not expose multiple
   named spatial roles simultaneously (e.g. a volcano's `Locus` search center, `Body` edifice,
   `Network` fissure axes, and `Influence` thermal reach; or a waterfall's `Course` river
   interval, `Body` cataract extent, split `Course` crest lines, and `Influence` mist reach).
2. **Lost epistemic commitment:** Child maps could not tell from published features whether a
   parent record represented favorable `Potential`, an aggregate `Distribution` (whole population
   vs. unresolved remainder), a particular `Established` subject, or a partially `Resolved`
   complex.
3. **Collapsed resolution dimensions:** Attempting to tie geographic resolution to a single 1D
   sampling-resolution ladder violated the independence of *existence*, *location*, *extent*,
   *structure*, *composition*, and *relationships* (e.g. an iconic world waterfall or an authored
   fortress has determined existence and river/site relationships while its internal structure
   and extent remain open).
4. **Ad-hoc parent capture & missing semantic links:** Without spatially indexed named roles
   (including padded `Influence` reach and `Locus` uncertainty), off-map parent causes were easy
   to miss on crop, and `PartOf` / `ManifestationOf` / `RepresentationOf` relationships never
   reached `map.relations`.

## Decision

Introduce a first-class, strongly typed cross-scale geographic feature representation in
`atlas-map`, persisted natively in both PostGIS and SQLite by `atlas-gis` (following ADR 0017's
typed-column and WKB-geometry rules) and shared directly by `atlas-generation-v2` and
`atlas-host`:

1. **Cross-map geographic identity (`MapFeature.place_id` vs. `MapFeature.entity_id`):**
   - Continue [ADR 0001](0001-spatial-authority.md)'s identity contract by promoting `place_id`
     to a first-class typed column on `MapFeature`, `map_features` (SQLite), and `map.features`
     (PostGIS). Map-local `id` identifies the record on one map; `place_id` links representations
     of the same geographic place across scales (`World → Region → City → Ground`).
   - Keep `entity_id` strictly for `MapEntity` references (`map.entities` — settlements,
     polities, and peoples read by drawing/settlement views). The two columns never compete.
2. **Named spatial roles (`MapFeature.roles: Vec<NamedRole>`):** Alongside primary presentation
   `geometry`, a feature may carry named spatial roles typed by geographic meaning:
   - `Locus` (position + optional positional search uncertainty),
   - `Site` (individually situated occurrence),
   - `Body` (occupied physical extent + characteristic linear size),
   - `Region` (character/classification area or swath),
   - `Course` (path geometry + optional physical `CourseReference` interval on a reference course),
   - `Network` (connected courses and junctions),
   - `Influence` (origin geometry + reach distance + strength),
   - `Spacing` (characteristic separation + clustering factor),
   - `FieldRef` (pointer to an HPC product/raster channel and bounds, never duplicating dense
     grids).
   Both PostGIS (`map.feature_roles` with GiST index on capture envelope and WKB geometry) and
   SQLite (`map_feature_roles` + `map_role_bounds` R-tree) index role capture bounds natively so
   `FeatureQuery { include_roles: true }` captures off-map aprons, influences, and search domains
   in one indexed spatial query.
3. **Structured geographic profile (`MapFeature.profile: Option<GeographicProfile>`):** Persisted
   as typed integer-coded columns in `map.feature_profiles` / `map_feature_profiles` (omitted for
   plain real-scale drawings without cross-scale geographic semantics):
   - `Commitment`: `Potential`, `Distribution { accounting: WholePopulation | UnresolvedRemainder }`,
     `Established`, or `Resolved { complete }`.
   - `ResolutionState`: six **independent** dimensions (`existence`, `location`, `extent`,
     `structure`, `composition`, `relationships`), each independently `Open`, `Approximate`, or
     `Determined` — explicitly rejecting any global 1D completeness score tied to sampling spacing.
   - `FeatureAuthority`: authoring intent (`Generated`, `Preferred`, `Required`, `Pinned`) with
     independent default and per-dimension overrides.
4. **Stored semantic relations:** Populate `MapFeature.relations` (`map.relations`) with
   `representationOf:<role>`, `partOf`, and `manifestationOf` from generation products, keeping
   incidental containment (`LocatedWithin`) as a spatial query rather than stored ownership.
5. **Boundaries preserved:**
   - HPC numerical arrays, evaluators, and domain algorithms stay private inside each owning
     process in `crates/atlas-generation-v2` (ADR 0020). No generic runtime behavior interpreter
     is introduced.
   - `atlas-map` and `atlas-gis` remain independent of generation and host crates.
   - Viewing, inspection, and export continue reading published GIS storage only.

## Consequences

- Per ADR 0017, GIS schemas are replaced rather than migrated; existing local databases and
  saved browser catalogues of the older schema are recreated cleanly.
- `crates/atlas-generation-v2/src/resolution` operates directly on the canonical `atlas-map`
  types (removing its earlier 1D `ScaleReadiness` ladder) so generation, publication, GIS
  storage, and the TypeScript inspector speak one shared representational language.
- TypeScript contracts are regenerated into `packages/map/src/generatedFeatureModel.ts` via
  `make contracts`.
