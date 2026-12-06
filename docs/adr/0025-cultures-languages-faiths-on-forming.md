# ADR 0025: Cultures, languages and faiths on `forming` and `WorldChronicle`

**Status:** Accepted  
**Date:** 2026-12-06  
**Governs:** Generation (`language-families`, `cultures`, `atlas-names`)

## Context

`language-families` and `cultures` previously ran on a 2D `StationGrid` (`languages/lattice.rs` and `Country::survey`) and made a wall-to-wall partition of the entire world with independent conquest history, hardcoded `match ancestry` tables, coin-flip schisms, and flat naming culture lookup. That contradicted the off-lattice place-forming direction, duplicated `WorldChronicle`'s history, left no unpeopled wilderness, and could not express mixed hubs alongside pure isolationist heartlands or evolving speech.

## Decision

1. **Off-lattice geometry via `forming`:** Both `language-families` and `cultures` run completely off `StationGrid` and `Country::survey`. `languages/lattice.rs` is deleted. `forming::form_by_seed` adds per-seed favour weighting on top of `forming::form` so each culture's tolerances gate unpeopled ground (ice, polar, hyper-arid, `Wildlife::dangerous`, `Magic` wild zones) directly in front growth.
2. **Non-covering majority `Lands` + nested `Heartlands` + overlapping causal `Ranges`:**
   - Majority `Lands` use `Extent::Budget` over peopled ground, seeded from `WorldChronicle.peoples`, authored homelands, and unseated habitable rural regions (`RURAL_HOMELAND_KM2` scaled by `diversity`). Unpeopled ground returns `None`.
   - Each homeland forms a nested `Heartland` sized by `(1 - openness)`. Isolationist heartlands (`openness <= 0.25`) enforce `>= 90%` own folk share even beside open neighbors.
   - Contrasting `NaturalRegions`, coastal shore bands, and navigable-river corridors form non-overlapping `Regional Traditions`.
   - `WorldChronicle` hubs (`Entrepot`, `FrontierMarket`, `DoorPort`, `ColonialPort`) crystallize a `Blended Culture` when no single parent exceeds 65% and at least two hold 20%+, plus maritime/river `Common Tongues`.
   - Overlapping `Ranges` arise strictly from explicit causes: open-border frontiers (blocked at crests/straits), overrun language/conquered chronicle substrates, and trade diasporas.
3. **Declarative civilization catalogues:** Three catalogues under `civilization/catalogues/` (`folk`, `ways`, `devotion`) separate physical/cultural traits from algorithms. `FolkKind` unifies catalogue ancestries and emergent folks synthesized when `familiar` is low or extreme niches (salt basins, aurora ice, fire vents) have no strong catalogue fit.
4. **Decoupled faiths and multi-share queries:** Ancestral faiths arise from homeland ground/crafts; spreading faiths grow from `WorldChronicle` `SacredSeat`s across cultural borders; non-exclusive overlaps produce `Syncretic` faiths; schisms require an explicit spatial split (strait/barrier) or conquered substrate collision. `CultureLookup::demographics_at(p)` reports multi-share cultures, languages, and faiths alongside backward-compatible `at(p)`.
5. **Tier 1 linguistic evolution in `atlas-names`:** `Voice` carries `{ culture, seed, drift, blend, substrate }`. `Names::generate_voice` performs normalized-row Markov interpolation for blended hubs and common tongues, substrate-root + superstrate-ending compounding for conquered/layered places, and legibility-checked 1-step curated branch drift (`Lenition`, `Fortition`, `VowelRaise`, `VowelOpen`, `Palatalize`, `Apocope`). Full NameForge phonotactic generation for emergent non-catalogue folks is deferred to the backlog (Tier 2).

## Consequences

- `cultures` reads `world-chronicle` and `fauna`, bypassing `Country::survey` completely; downstream processes (`settlements`, `working-land`, `economy`, `realms`, `regional-places`) query `CultureLookup` backed by prepared `AreaMask`s.
- Publication adds `cultural-heartland`, `cultural-range`, and `common-tongue` (`Treatment::Mapped`) under the `cultures` layer, keeping all existing culture/language/faith kinds intact.
- Refined Regions inherit their parent's cast and clip extents to the regional frame.
