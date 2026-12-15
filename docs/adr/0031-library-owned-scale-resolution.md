# 0031 — Library-owned progressive geographic resolution

- Status: Accepted
- Date: 2026-12-14

## Context

[ADR 0030](0030-lean-gis-and-multiscale-generation-subjects.md) introduced one stored
multiscale record (`Subject<D>` in `SubjectSet<D>`) and a candidate-reconciliation runner.

In its initial domain migrations (waterfalls and volcanoes), each domain module still ran
its own ad-hoc pipeline: scanning terrain for finished features, testing `ScaleContext`
directly, managing budgets per map, and reshaping terrain or river corridors in custom
post-passes outside the library. Three structural failures resulted:

- **Every feature became a bespoke pipeline.** Adding a multiscale family meant writing
  hundreds of lines of custom scan, match, split, and ground-shaping loops.
- **Waterfalls were classified rather than generated.** Coarse maps carry no sharp bed
  discontinuity to scan, so steep rivers held nothing for regional maps to localize, or
  post-resolution shaping passes gated on `.metric` flags and bypassed resolution state.
- **Epistemic commitment and physical radii were conflated.** Either records lacked
  explicit commitment state, or physical existence was conflated with cartographic sheet
  decluttering ("renown"), causing occurrence counts to swing with arbitrary crop sizes
  rather than physical lattice resolution.

The owner's direction, recorded in the active plan:

> these features are expected to be generative, not classifier. and they are expected to
> deform the actual terrain

> we need some kind of feature class that contains these values and holds identity and
> realization across scales.

> So are we going to have to build a the pipeline like this for every feature? That's not
> necessarily bad, but it's not what I expected and I think it speaks to a lack of
> architecture

## Decision

`crates/atlas-generation-v2/src/resolution` owns the progressive geographic resolution
step (`resolve`), grounded directly in the Generation V2 Geographic Resolution design
study. Domain modules implement `Family` and never test map scale, spend budgets by hand,
or run post-`resolve` ground-shaping loops.

1. **Explicit epistemic commitment (`Distribution` vs `Established`).** Every `Subject<D>`
   in `SubjectSet<D>` is either:
   - an aggregate **`Distribution`** over a `Course`, `Network`, or `Region` support with
     a physical `budget`, `claimed` share, characteristic `spacing_m`, positional search
     `uncertainty_m`, inequality (`concentration`), and `clustering`; or
   - an **`Established`** individual occurrence carrying distinct Radius Test extents
     (`Radii`), positional uncertainty (`Locus.uncertainty_m`), `articulated` and
     `decomposed` completion flags, optional occupied `Body`, and cross-process `Effect`s.
2. **Distinct physical dimensions (The Radius Test).** Four physical lengths remain
   separate and are never collapsed into a sheet-fraction decluttering score:
   - `Radii.extent_m`: physical body span, governing when `Articulate` builds the local
     `Body` and physical `Ground` deformation against `ScaleContext.detail_m` ([ADR 0034](0034-living-parent-boundary-and-multiscale-refinement.md)).
   - `Radii.localize_m` (and `Radii.constituent_m`): physical system-anomaly scale at
     which a map's observable resolution length (`ScaleContext.resolve_m`) localizes an
     occurrence out of a `Distribution` or decomposes a complex into `PartOf`
     constituents.
   - `Locus.uncertainty_m`: positional uncertainty left by a coarse map within which a
     finer map's `Settle` pass narrows the locus onto refined physical carriers.
   - `Effect.reach_m`: environmental influence reach, captured across map borders even
     when the source lies off-map.
3. **One library-owned scale pass (`resolve`).** On every map, `resolve` executes:
   - **Inherit:** carry intersecting and off-map-reaching parent subjects, preserving
     prior articulation while merging `known` / authored records by `Authority`.
   - **Open distributions:** register aggregate `Distribution`s discovered on this map,
     discounting overlapping parent distributions and accounting for established non-part
     occurrences first.
   - **Localize:** draw a deterministic rank-ordered occurrence stream (`Sequence`) from
     each distribution's own lineage `Id` (largest first), stopping once occurrences fall
     below `ScaleContext.resolve_m` and skipping any `Id` already present in the immediate
     parent's resident pack-header `id_index` (`SubjectSet::contains_id`, zero off-map
     chunk reads). Longer or wider supports with fixed `spacing_m` yield
     more occurrences rather than oversized giants, and neighboring crops localize the
     same occurrences without double-spending the budget or duplicating off-screen settled
     features.
   - **Settle:** narrow un-articulated inherited loci within `uncertainty_m` onto finer
     carrier sites (`organize_along_course`, `organize_on_network`), staying put once
     articulated.
   - **Articulate, Decompose & Manifest:** call `Family::articulate` **once** when a map's
     fine mesh first resolves `extent_m`, emitting `Articulation<Self::Ground>` (`Body` +
     typed physical `Ground` work); recursively decompose complexes into `PartOf`
     constituents (`Family::decompose`) when `constituent_m` resolves; and shape
     anisotropic `Effect` footprints (`Family::effect_footprint`) when `reach_m` resolves.
4. **First-class `Ground`, built once.** `Family::articulate` returns typed `Self::Ground`
   (`Arc<Form>` for `Volcanics`, `CascadeGround` earthworks and gorges for `Cascades`)
   collected in `Resolved.ground`. An empty articulation leaves `subject.articulated`
   unset so edge-clipped subjects build properly on child maps centered over them. Once
   `subject.articulated` is set, child maps inherit the vector `Amendment`s or landform
   relief without re-emitting or double-carving parent earthworks. When evaluating
   the parent for a local map, the terrain evaluator excludes vector
   `SurfaceChange::Displacement` cuts. The child applies the inherited amendments
   directly so gorges, troughs and scarps stay sharp at metric resolution.
5. **Catalogued families and cross-process media (`FAMILIES`, `MEDIA`, `Presences`).**
   Families register in `FAMILIES` for sidecar persistence beside their owning product.
   Downstream processes query occupied bodies and environmental media (`EffectMedium::Heat`,
   `EffectMedium::Spray`) solely through `Presences::bodies`, `Presences::strongest`, and
   `Presences::reaching`.
6. **Permanent crate-wide architectural enforcement.**
   `packages/atlas-context/src/scaleResolution.architecture.ts` verifies every `FamilyKey`
   maps to an `impl Family` module, rejects sheet-renown terms and fixed-metre clamps
   crate-wide, forbids scale/`Detail`/`.metric` checks inside `Family` modules, forbids
   non-`Family` sibling modules from constructing subjects or duplicating family locus
   shapers, and requires every `crate::resolution` export and `EffectMedium` to have real
   production callers.

The two reference families and media readers:

- **Cascades (`hydrology/waterfalls.rs`).** Super-grade perennial river intervals open
  steep-stretch `Distribution`s via `organize_along_course` over grade-compensated
  `PrefixProfile`s. Occurrences localize by their physical grade-recovery length
  (`drop_m / graded_slope(runoff_m3_s)`) into `CASCADE_FORMS` (`Waterfall`, `Cataract`,
  `Rapids`), articulate orthogonal 4-axis morphology (`BRINK_PLANFORMS × FLOW_SPLITS ×
INCISION_MODES × TOE_RESPONSES`) through one shared `cascade_corridor_locus` before
  `reach_forms` so `channel-surface` modulations and scarp/gorge earthworks agree by
  construction, decompose stepped cataracts into `PartOf` ledges and island-split brinks
  into `PartOf` divided arms, and emit gorge-drifting `EffectMedium::Spray` read
  additively by Ecology (`ecology/regions/conditions.rs`) to raise local mist drip and fog.
- **Volcanics (`landforms/volcanics.rs`).** Active volcanic and rifted provinces open
  edifice-area `Distribution`s; macro giants account for their footprint first, further
  centers localize along fracture networks (`organize_on_network`) into `EDIFICES`,
  articulate `Arc<Form>` relief once, decompose into `PartOf` summit craters/cones and
  flank fissure vents, and emit fracture-aligned `EffectMedium::Heat` read by Hydrology
  (thermal springs) and Magic (Fire anchors).

## Alternatives considered

- **Cartographic "renown" as a fraction of map span.** Conflated label decluttering with
  geographic existence, causing occurrence counts to jump with arbitrary crop dimensions
  rather than physical sampling resolution.
- **Terrain-break classification or post-`resolve` shaping loops.** Failed on coarse slopes
  and split resolution decisions from terrain deformation.
- **Per-map random draws or generic untyped runtime features.** Violated cross-crop
  agreement or ADR 0020 typed outcome ownership.

## Consequences

- Adding a multiscale family means adding a `FamilyKey` to `FAMILIES`, implementing
  `Family` (including typed `Ground` on `articulate`), and calling `resolve`.
- ADR 0030's lean published GIS contract (`SubjectMeta`) and `SubjectSet<D>` persistence
  stand; its early `refine_subjects` reconciliation runner and `parent_baked` flag are
  superseded by `resolve` and `Subject.articulated`.

## Limits

- **1D courses, fracture networks, and point-body edifices only so far.** `Cascades` and
  `Volcanics` exercise 1D course profiles, fracture networks, and central edifices. 2D
  areal patch delineation (wetland complexes, forest stands) and multi-scale settlement /
  crossing resolution remain to be migrated onto `Family`, and will add a 2D areal
  organizer when their first real caller lands.
- **Analytic corridor and scarp shaping awaits `atlas-chance` morphological profiles.**
  Once the four cascade morphology catalogue axes are drawn, `resolution/compose.rs` and
  `resolution/shaping.rs` realize brinks, plunge pools, islands, and scarp earthworks via
  deterministic geometric formulas wrapped in `forming` fractal edges rather than
  band-limited stochastic morphological profiles. This shaping seam is slated for
  replacement once the `atlas-chance` profile framework lands.
- **Top-down inheritance only (no child-to-parent writeback).** `Generalize` remains an
  epistemic invariant: child maps discover new geography within unresolved `Distribution`
  budgets and `Locus.uncertainty_m`, and never mutate already-published parent maps.
