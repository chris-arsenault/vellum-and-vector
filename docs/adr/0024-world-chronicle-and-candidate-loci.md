# 0024 — World chronicle and candidate loci before cultures

- Status: Accepted
- Date: 2026-12-06

## Context

Under [ADR 0023](0023-civilization-on-the-country.md), civilization ran cultures first on its
own station survey (`Country`), then founded hundreds of settlements by spacing × rural-folk
threshold. That produced two structural problems:

1. **No shared civilizational past.** Putting cultures first meant ports and frontier markets
   had no place to arise before ethnic patches existed, so blended merchant isles or frontier
   markets outside isolationist homelands could not emerge naturally. Flipping settlements
   before cultures without a history inverted the deadlock: geography alone could only pin
   choke points (passes, mouths, harbours) and could not explain contested border keeps,
   ruined capitals, or folk-specific mountain/forest seats.
2. **Breadth over depth.** Founding on a station lattice tied settlement count to field shape
   and conflated population size with world-map importance, burying small significant places
   (a 1,000-person keep on a contested pass, a 3-craft retreat) under hundreds of generic
   towns.

Climate and hydrology already solved the physical version of this problem with
`world-past` (`crates/atlas-generation-v2/src/past.rs`): one small, immutable past drawn once
and inherited verbatim by refined regions, read by every downstream physical process.

## Decision

Introduce a lightweight, immutable **`world-chronicle`** process (`processes.rs` id
`world-chronicle`, right after `resources` and before `cultures`) that runs strictly off the
station lattice (never reads `StationGrid`, `Country` or legacy `Cultures`):

1. **Latent Candidate Loci.** Geography proposes a finite set of latent opportunities from
   published features (`NaturalRegions` + links/bodies, `WaterNetwork` navigable reaches,
   distinct-landmass straits, fixed-scale coastal harbours, far-carried mineral provinces from
   `atlas-materials`, magic hearts, Veil door pairs, exact GEOS 3-craft overlaps, and
   authored requests). Nearby loci on the same landmass merge within one day's walk. None are
   published wholesale as settlements.
2. **Sparse multimodal Locus Graph.** Loci connect via `NaturalRegions::links` (Tobler slope
   and formed `Wildlife::dangerous` penalty), navigable rivers, regional coastal sea legs, and
   Veil door shortcuts. Physical homeland spacing stays separate from multimodal travel cost.
3. **Four explicit eras with `atlas-chance`.** Era I anchors founding peoples by off-lattice
   folk affinities (recording deep toponymic substrate from `language-families` without
   equating language with people or realm). Era II activates blended merchant entrepôts,
   frontier markets outside isolationist homelands, twin Veil door ports, and old-power
   conquests/ruins driven by real upstream threats (dragon lairs, volcanoes, Veil wild zones,
   salt pans). Era III seats living realms with an explicit claim reach (leaving unclaimed
   borderlands), fortifies rival border seams and dangerous frontiers into small contested
   keeps and watch-fortresses, and places sacred seats. Era IV draws an explicit area-scaled
   handful of rare non-political curiosities (3-craft retreats, lone mines, notable villages).
4. **Decoupled visibility, geometric siting and Region refinement.** `Settlements` publishes
   every chronicle-activated place at World scale regardless of census (with geometric siting
   off floodplains/danger and decoupled `Order`/size). Refined `Region`s inherit the parent
   `WorldChronicle` unchanged, keep every World place inside their frame by identity and
   chronicle, and activate unused candidate loci plus finer regional sites.

## Alternatives considered

- **Cultures first on a station survey ([ADR 0023](0023-civilization-on-the-country.md)).**
  Cannot coherently produce blended merchant isles or frontier markets around isolationist
  homelands, and ties world counts to station spacing and field shape.
- **Pre-culture geographic places only.** Collapses into choke-point checklists or food-field
  peak-picking and forces history (ruins, conquests, contested keeps) to be bolted on late.
- **Sequential accumulation across `significant-places` → `cultures` → `realms` → `economy`.**
  Simpler to wire, but still lacks a shared past: cultures cannot blend across trade routes
  not yet routed, and ruins/catastrophes cannot shape where living seats stand.

## Consequences

- World settlement counts are restrained (~20–40 deeply storied places on a standard world) and
  move monotonically with four named controls (`peoples`, `upheaval`, `rivalry`, `wonders`).
- Small important places (contested border keeps, arcane retreats, sacred villages, named
  ruins) appear on the world map alongside great cities and preserve substrate naming where
  conquered or ruined.
- `Cultures` (Phase 11) and `Realms` (Phase 15) can migrate off the station lattice onto the
  same shared `WorldChronicle`.
- Supersedes the peoples-first ordering and World settlement lattice founding of
  [ADR 0023](0023-civilization-on-the-country.md).
