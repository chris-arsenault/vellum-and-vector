# ADR 0034: Living parent boundary, bounded pack garbage collection, and three-layer multiscale refinement

- **Status:** Accepted
- **Date:** 2026-12-15
- **Governs:** GIS (`python/src/atlas/gis`), Generation (`python/src/atlas/generation`, `crates/atlas-generation-v2`), Host storage (`python/src/atlas/generation/packs.py`)

## Context

Three structural issues accumulated along the parent/child refinement boundary:

1. **Immutable parent-revision pinning forced unbounded retention and orphaned children.**
   Pinning every child map to an immutable `parent_revision_id` required retaining every
   historical `ByteStore` pack and PostGIS revision row referenced by any child, while
   advancing a parent map to later stages left existing children unable to see newly
   completed parent stages without recreating the child.
2. **Recursive ancestor evaluation and eager parent opening violated `depth = 1` laziness.**
   Reconstructing `Terrain.parent` recursively at runtime forced opening and evaluating
   every ancestor up to the root world (`depth = N`) and left Regional (`Country`,
   `Province`, `Local`) interiors regenerating macro ground relief independently from the
   parent except inside an `8%` border collar.
3. **Virtual cell-grid thresholds and sliced `SubjectSet` headers caused boundary bugs.**
   `ScaleContext` carried virtual cell-count proxies (`REGIONAL_TARGET_CELLS`, `spacing_m`,
   `finest_m`, `min_cells_across`); `SubjectSet::load_from` stripped off-window pack
   headers so occurrences that settled off-screen on the parent could re-spawn inside an
   adjacent child crop; non-zero-mean `Ridges`/`Turbulence` band-pass slices shifted child
   macro elevation upward; additive child `Reshaping` double-carved inherited trunk
   valleys; and river/road refinement could drift off already-articulated waterfalls,
   bridges, and mountain passes.

## Decision

### 1. Living `parent_map_id`, per-owner watermarks, and bounded revision GC

- Child maps reference their **living `parent_map_id`**, resolved against `map.heads` in
  PostGIS and `<parent_map_id>/head.avpk` in `ByteStore`. `parent_revision_id` is removed
  from GIS descriptions, checkpoints, and `Manifest`.
- Each child `RevisionManifest` records `parent_inputs: BTreeMap<String, Id>`: for every
  parent product its processes read, by owner, the version the child was made from. A
  product keeps its earlier mark until every child process that read it has read it again:
  - Advancing a parent map to new stages immediately unlocks dependent child stages via
    `schedule.py` against the parent's current head.
  - Editing or regenerating an upstream parent stage leaves existing children playable and
    viewable from their own persisted packs. A parent product that was changed, withdrawn
    or made since the child read it is listed in the map's `parentChanges`, which the
    Generation sidebar names. Explicit `Edit::RefreshParent` redraws the first child
    process that reads one of them and everything after it, preserving child-authored
    pins, protected masks, and control overrides.
- Both `ByteStore` (`gc_map_packs`) and PostGIS (`prune_revisions`) retain only
  the active head plus `MAX_PRIOR_REVISIONS = 3` undo revisions per map, pruning
  superseded manifests, unreferenced product packs, family sidecars, and `.parent-surface`
  sidecars.

### 2. Lazy `depth = 1` parent slicing into self-contained child packs

- Opening a child draft reads only the child's manifest and opens the immediate
  (`depth = 1`) parent manifest header lazily (`0` parent product packs read on open; `0`
  grandparent manifests or packs ever opened).
- Running a dirty child stage faults in only `parent_reads_of(dirty_owners)` scoped to the
  child's padded refinement window (`TiledField::slice_window_with_offset` including
  regional `boundary` metadata, `Reshaping::cropped`, and window-scoped `SubjectSet` /
  `SpatialSet` / `SpatialGraph` queries).
- Once a child stage finishes, its persisted pack under `<child_map_id>/` is completely
  self-contained for viewing, publication, and grandchild (`depth = 1`) refinement.

### 3. Grid-free `ScaleContext`

- `ScaleContext` exposes continuous physical observable lengths (`resolve_m` for
  localization/decomposition and `detail_m` for body/effect articulation and settled
  uncertainty) derived continuously from physical map extent and `Quality`, the same way
  for a world, a region and a city. Virtual cell-grid counts (`WORLD_CELL_AREA`,
  `REGIONAL_TARGET_CELLS`, `spacing_m`, `finest_m`, `min_cells_across`) are removed.
- A solver's mesh has its own step (`Measures::step_m`), a compute budget that family code
  never reads. A feature keeps the size its carrier gives it on every map; one too small to
  shape stays a point until a finer map shapes it (`ScaleContext::grain_m`).

### 4. Three-layer multiscale refinement law

1. **Layer 1 — Captured parent macro surface across both Regional and Local maps:**
   - During child Geology (`Stage::produce(Kernel::Relief)`), `Terrain::capture_parent`
     samples the immediate parent's `effective_terrain` (including parent `Reshaping`
     valleys, glacial troughs, and height anchors, excluding vector `Displacement` cuts
     re-applied sharply by the child) into a child-owned adaptive `f64` `Surface` sidecar
     (`<elevation_key>.parent-surface`) and sets runtime `Terrain.parent = None`.
   - Both Regional (`Country`, `Province`, `Local`) and Local (`City`, `Street`, `Ground`)
     evaluators use this captured surface across their **entire interior** rather than
     only inside a border collar, smoothly adapting across the `0 m` shore datum where
     regional coastlines refined bays, headlands, or newly emerged islands.
2. **Layer 2 — Feature-owned residual synthesis and non-double-carving reshaping:**
   - Inherited and off-screen `Landforms` (`Orogens`, `Escarpments`, `Volcanics`,
     `Impacts`) whose physical `support()` reaches into the child window run their own
     feature generators at child resolution and contribute `fine_synthesis -
parent_coarse_band` (`local_residual`), synthesizing finer dendritic spurs, rim
     canyons, and volcanic barrancos onto off-screen flanks without shifting macro height.
   - Child ground relief adds zero-mean centered band-pass octaves
     (`Fractal::sample_band_centered`) below `ground_resolved_m`.
   - Child `Reshaping::compose_over(parent, local)` computes residual height deltas
     (`envelope(parent, local) - parent`) across both coarse station grids and adaptive
     `FinePatch`es while carrying forward parent deposits for `Soils`, preventing trunk
     rivers and glacial shields from double-carving on zoom while incising newly resolved
     tributaries at full strength.
3. **Layer 3 — Off-screen reach, `O(log n)` pack-header ID guards, and carrier co-locking:**
   - `SubjectSet::load_from` and `SubjectSet::scoped` keep `SpatialSet` lazy without
     stripping off-window pack headers: off-screen `Body` and `Effect.reach_m` (`Heat`,
     `Spray`, craft auras) query cleanly across child borders into `Presences`, while
     `SubjectSet::contains_id` binary-searches the resident pack-header `id_index` (`0`
     off-map chunk reads, preserved across cylindrical-seam `shift_set`) so occurrences
     that already settled off-screen on the parent never duplicate inside an adjacent
     child crop.
   - River thalweg refinement (`water_adaptive::refine_network`) pins already-articulated
     or position-locked `OnCourse` waterfalls and mouths as exact corridor waypoints on maps
     with adaptive detail, which street and ground maps leave off by default;
     regional overland road refinement (`ways/overland.rs`) and city approach curving
     (`urban/ways.rs`) pin inherited bridges, fords, and mountain passes as corridor
     waypoints while preserving `Pass` identities.

## Alternatives considered

- **Retain immutable `parent_revision_id` with reference-counted cross-map GC.** Rejected:
  every child pinned to an old parent revision still prevents reclaiming large world packs
  and blocks existing children from adopting newly generated parent stages without manual
  re-creation.
- **Evaluate recursive `Terrain.parent` chains at runtime.** Rejected: scales as `O(depth)`
  in both open latency and per-sample terrain evaluation, requires keeping ancestor packs
  resident across arbitrary hierarchy depths, and disagrees with `depth = 1` self-contained
  child packs.
- **Sub-metre numerical boundary reconciliation solvers.** Rejected per product rules:
  continuity comes from sharing the captured adaptive `f64` parent baseline and zero-mean
  band-limited residuals, not inverse boundary solvers or byte-exact replay.

## Consequences

- Updates [ADR 0026](0026-curated-persistent-generation-containers.md) §3 (`Manifest`
  references living `parent: Option<Id>` + `<map_id>/head.avpk` + bounded 3-prior GC +
  `.parent-surface` sidecar) and [ADR 0031](0031-library-owned-scale-resolution.md) §2–3
  (`ScaleContext.resolve_m` / `detail_m`, pack-header `contains_id` off-screen guard, and
  carrier co-locking).
