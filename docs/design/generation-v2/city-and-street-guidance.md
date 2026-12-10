# City and Street Generation Guidance

Owner design direction for city maps and street maps, synthesized from the v1 design
sessions (2026-11-16 through 2026-11-30), [ADR 0016](../../adr/0016-real-scale-maps.md),
and historical ADR 0018 (commit `4ed62500`), reconciled with v2's outcome-owning
architecture ([ADR 0020](../../adr/0020-current-generation-outcome-owning-processes.md)
and [directions.md](directions.md)).

Read before redesigning or fixing `urban/` (`city-program`, `city-layout`) or `street/`
(`street-layout`, `local-holdings`, `premises`, `local-works`).

> **How to read examples here:** Named examples from the owner's sessions (specific
> civic orders, wonders, building chains, or fantasy cities) illustrate the breadth and
> shape of the feature space. They are not exhaustive lists or hardcoded special cases.

---

## 1. Scale Ladder, City-vs-Street Threshold, and Map Kinds

### Real-scale map kinds (ADR 0016)

Three real-scale map kinds sit below World and Region maps:

1. **Ground map** — outdoor terrain (and underground spaces for caves) at real metre scale.
2. **Ground map with a settlement plan (street map)** — streets, plots, yards, buildings,
   landmarks, open spaces, and street addresses directly on real-scale terrain. Villages,
   hamlets, suburbs, small towns, and city districts are **one map kind** at different
   density and context, not separate map types.
3. **Structure map** — multi-floor building interiors (largely manual authoring, informed
   by outside context such as magic prevalence).

Only terrain belongs to the ground lattice; water, roads (lines with width varying along
their course), plots, fields, structures, and outdoor clutter are free GIS vector shapes
in metres.

### When a settlement gets a City map vs going straight to Street view

- **Below the city/district threshold (hamlets, villages, small towns):** Skip the
  city/district phase entirely and refine directly from Region to **Street view**. A
  hamlet or small town is never a one-district "city map" overlay; it is a real-scale
  settlement plan embedded in its surrounding farmland and countryside.
- **Above the threshold (mid-to-large cities and capitals):** Refine in **two levels**,
  matching every other layer's large-to-small refinement:
  1. **City map** — coarser than streets and individual houses. Resolves the organic
     city extent, ~5–12 playable districts, principal thoroughfares, walls/gates, major
     works, prominent hotspot POIs, and outskirts.
  2. **District street map** — opens over one district's organic outline (plus a context
     band) and generates the full street network, plots, buildings, local services, and
     addresses inside what the City resolved.
- **No three-level city refinement:** Do not insert an extra sub-district layer between
  City and Street. Fix district spacing and density instead.

### Population scale and the agreement clause

- **Population bands follow high-fantasy ("Forgotten Realms") exaggerated realism:**
  - Hamlets / villages / small towns: tens to a few thousand residents (straight to street view).
  - Mid-sized cities: ~20k–50k (may have walls, 1–2+ districts, ~50% chance of a major work;
    exceptions like a small abbey town exist).
  - Capitals: ~300k–500k (2–3+ major works, 6–10+ districts).
  - Exceptional metropolises: up to ~2M (5–6 major works).
- **Agreement clause:** Major landmarks from a parent map must appear and roughly agree
  on a child map. Population census from parent maps is a rough average, not an exact
  constraint — artistic layout, coherence, and readable geography take precedence over
  numerical conservation. Never back-propagate child changes to the parent.

---

## 2. Organic Outlines, Built Extent, and Urban Density

### Organic outlines — never circles or rectangles

- A refined city or district takes an **organic outline** shaped by resident
  concentration, slope, and standing water — never a rectangle and never a near-circle
  (*"a circular outline is even more bullshit than a rectangle"*).
- Capture stores the organic outline as the child's footprint and adds a surrounding
  context band (roughly a tenth of extent) for outskirts, parks, farms, road stops,
  natural areas, and nearby satellites.
- Do not let neighboring villages collapse into a city's core unless built sprawl
  actually reaches them; a neighboring town of comparable size keeps its own ground.

### Density math and coverage

- **A city must actually be dense, not diffuse countryside:** ~286 people/km² is rural
  countryside. Built ground, population, and city area must close mathematically so
  urban ground is genuinely built up rather than scattered isolated boxes.
- **Near-full district coverage:** Inside a city district's buildable ground, target
  **~85–95% urban coverage** (*"city districts should be near 100% coverage. that's kind
  of what it means to be in a city"*). A 20–30% sparse scatter is a failure.
- **Processes create density, not post-hoc formulas:** Density differences — dense
  crowded tenements, denser quarters inside standing walls, spacious low-density noble
  estates, diffuse homesteads on outskirts — must emerge from interacting social and
  spatial processes (crowding, wealth, wall shelter, proximity to roads/works), not a
  single static equation or tiling pass.
- **District count:** Aim for **~5–12 districts** (roughly 6–10 on a ~200k city) — a
  count a GM and players can actually use. Never produce 250 micro-districts and never
  produce empty or 500-resident sliver districts. Control this through physical
  catchment/reach rather than hardcoding a count.

---

## 3. City Map Fidelity, Differentiation, and Orthogonal Axes

### What a City map is (and is not)

- **Reference mental model:** The stylized overview map of a multi-zone RPG city
  (e.g., *Baldur's Gate* / *Neverwinter Nights*) showing 6–12 distinct districts, major
  thoroughfares, walls and gates, major works, prominent POIs at rough locations, parks,
  and surrounding countryside.
- **Leave street detail to the street map:** The City map decides what a single district
  cannot decide alone — overall built extent, district outlines and character, principal
  ways, walls/gates, major works, and civic order. Do not over-constrain district
  interiors at city scale.
- **Holistic city extent:** City processes know the whole city's extent and geography
  from the start. Avoid treating the city as blind local patches that place walls
  covering <1% of the city or drop major works in identical spots regardless of terrain.

### Orthogonal axes of differentiation

The goal is an engine that produces **distinct, memorable high-fantasy cities**, not
identical suburbs. Differentiation must run along **independent, orthogonal axes** that
modify *different* process parameters rather than competing on the same knobs:

1. **Settlement templates (physical + cultural, dual-scale):**
   - Cover both physical layout traditions (planned/orthogonal, radial, terraced/cliff,
     waterfront/canal, circular-compass) and cultural archetypes (monastic, martial,
     mercantile, zealot, stratified compound-and-slums).
   - Each template provides matched guidance at **both** City mode and District/Street
     mode (small towns apply the district/street mode directly).
2. **Civic order (orthogonal to economics):**
   - Captures governance, power, and wealth distribution — e.g., princely seat, council
     of elders, autocracy, slave-holding city, freehold, democracy, merchant council.
   - Expresses itself through **spatial structure**, not building lists: wealth
     disparity and segregation vs evenness, fortified citadel core vs open polity,
     planned broadways vs cramped organic lanes, mixed vs segregated commerce/housing,
     and how strongly social standing dictates residential siting.
   - Published by the City map and inherited by every district street map.
3. **District program (economic role × social character × district-wide traits):**
   - Economic roles and social characters combine with repeated city-wide choices
     becoming progressively less likely so districts visually differentiate (market
     quarter, workshops, tenements, estates, civic/learned precinct, newcomers).
   - **Traits are district-wide effects**, not disguised single POIs or major works (even
     if one home, spring, or ruined wall explains the origin). Never lock traits behind
     prerequisites impossible to satisfy on real cities.
4. **High-fantasy & magic ("exaggerated realism"):**
   - The seven magic systems, vertical/multi-level geography, cliffside fortresses, and
     wonders must visibly reshape cities and streets when their medium is present (e.g.,
     a settlement on a stable Veil tear developing portal-linked quarters, or a Firecore
     nexus driving clustered foundries and hearths).
   - A city can draw a pervasive practised craft weighted by local medium presence, which
     spreads from early practitioners into quarters over development rounds.

### European mixed-use model, not American zoning

- Major thoroughfares on the City map are **not the only roads**; unrealized local
  streets permeate every district.
- Trade frontage, workshops, and civic pockets must diffuse outward from principal roads
  like capillaries and also appear in interior pockets away from avenues, with extra
  affinity at road intersections.
- A district's economic role means a **trade-dominated mix**, never trade-exclusive
  single-use zoning.

---

## 4. City Subsystems: Walls, Principal Roads, Major Works, and POIs

### Walls — emergent and walked, never enumerated types or uniform insets

- **No wall-type enum and no uniform inward-buffer ring** around the city outline.
- Walls emerge from incremental building across historical eras and development turns,
  subject to wear, quarrying, and urban outgrowth:
  - Earlier eras wall the denser core of their own era; later growth can spill past an
    old wall, leaving an **interior / outgrown wall** (which becomes a district trait) or
    **multiple concentric/overlapping walls**.
  - Natural outcomes across seeds and histories include: a closed circuit, an open arc
    anchored on water or cliffs, nested old + new walls, half-decayed ruins, a short
    stump, or **no wall at all**.
  - A wall ringing much more than built ground is acceptable only as a rare outcome,
    never the default; a wall sheltering <1% of a city is invalid by construction.
- **Spatial mechanics:**
  - Builders walk along the rim of dense contiguous built ground, closing onto existing
    wall stretches or terminating cleanly at wide water / unscalable cliffs.
  - Standing walls shelter interior ground, raising density and investment behind them
    relative to unwalled outskirts.
  - Principal roads crossing a standing wall establish **gates**.

### Principal roads

- **Separate into two explicit stages:**
  1. *Endpoint and trip-demand selection:* connect incoming regional approaches, major
     works, and district/economic centers.
  2. *Organic routing:* reuse existing corridors where reasonable, gather shared traffic
     to widen major arteries, and suppress parallel thoroughfares a few metres apart.
- **No straight-line graphs or circuit-board traces:** Curves respond to elevation,
  water, population, magic, and local noise (with planned civic orders favoring
  straighter runs and rough/organic sites favoring curved paths).
- **Steep terrain and crossings:** Handle steep drops with contour-following switchbacks
  or bridges (never flat-ground zig-zags or three-legged "M" kinks, and never snapping to
  a grid too coarse for road geometry).

### Major works vs Hotspot POIs

Keep these two constructs strictly separate:

- **Major works (wonder scale):** Grand palace, great library, cathedral/abbey,
  colossus, major harbor/citadel.
  - Count scales by settlement band (rare exception on small towns, ~50% on mid cities,
    2–3 on capitals, 3–5+ on megacities).
  - Each major work family declares its physical footprint and **reach/influence** in
    the POI catalogue rather than copying raw world-scale blobs.
  - Sited early in response to local geography and surroundings (not fixed at the same
    spot every run). Half-finished or failed major projects are a valid realistic outcome.
- **Hotspot POIs:** Prominent everyday/specialized places from the POI catalogue (market
  hall, guildhall, academy, major inn, temple) sited at social/economic hotspots on the
  City map with rough locations, seeding local uses when a district opens at street scale.

---

## 5. Street Maps (Standalone Settlements and City Districts)

### Iterative organic growth from kernels — never single-shot fishbone layouts

The owner's single strongest street-level critique across v1 was that **pre-planning the
whole road graph once and hanging fixed-depth strips off it never looks like a real
settlement**:

- **Grow from kernels over iterative rounds:** Start from a founding kernel (a
  crossroads, landing, market green, workplace, or inherited avenue entry) and run
  development rounds so extents, street hierarchy, open space, and building density
  visibly evolve from round 1 to final state.
- **Early & outskirt looseness vs core density:** Small settlements and urban outskirts
  start as loose, haphazard collections of individual buildings, homesteads, and yards —
  not tightly packed uniform blocks. As rounds progress and crowding rises, cores infill,
  subdivide, and build upward while outskirts stay diffuse.
- **Roads follow use as well as lead it:** Do not require a pre-built road before every
  early building can exist. Allow foot traffic / proto-roads to harden into lanes and
  alleys, and connect isolated outskirt buildings via tracks or long driveways so
  **nearly every occupied building has a street address**.
- **Shared engine for standalone towns and city districts:** City districts inherit
  their outline, tracts, principal avenues (keeping their City IDs), walls/gates, major
  works, civic order, and density expectation from the City map, then grow through the
  same street development rounds as standalone hamlets and towns.

### Street network geometry and hierarchy

- **Distinct road hierarchy with real widths:** Thoroughfares, streets, lanes, alleys,
  and tracks/driveways must visibly differ in width and role, with main cross-roads
  extending cleanly out into the surrounding countryside on standalone settlements.
- **Curved, intersecting, terrain-aware geometry:** Support curved paths, proper
  intersections/crossings, stairs on steep grades, and adaptive spacing relaxation in
  cramped sites (e.g., relaxing a 20 m road spacing down to 10 m for cramped mountain
  byways rather than failing to place streets).

### Open spaces, blocks, plots, and building form

- **Town squares, plazas, parks, and commons are essential:** *"A real medieval village
  is not roads and houses, it's an open area surrounded by business with houses scattered
  on roads."* Open spaces must emerge and evolve organically (remaining a market green,
  becoming paved/monumental with a fountain/statue, or partially infilling under extreme
  pressure) — never hardcoded special-case stencils.
- **Fill interior block depth in dense settlements:** Do not leave hollow green voids
  behind single-row street frontage. In dense towns and city districts, occupied streets
  open interior land behind them via back-lanes, alleys, courtyards, and lodging courts
  so blocks achieve real urban coverage (~85–95% in city districts).
- **Varied plot sizes and building forms:**
  - Loose outskirts & estates: crofts, homesteads, gardens, orchards, courtyard houses,
    and walled compounds on larger plots.
  - Dense cores & tenements: narrow frontage, connected/row buildings, multi-story
    structures, and lodging courts; crowded households build upward before wiping out
    every yard.
  - Roof count scales with population (sub-linearly as multi-story/connected buildings
    take over in larger towns, never flat or >1 roof per person on tiny hamlets).

### Feedback loops, POI influence, and readable quarters

- **Typed POI catalogue (TTRPG-focused, palette-swappable):** Define POIs with
  prominence, footprint range, tier, wealth/status, and spatial influence rather than
  heavy city-builder economic chains. Allow palette-swap specializations (e.g., artisan
  workshop -> bookseller, jeweler, goldsmith, boutique).
- **High-level verbs/fields, not authored chains:** Buildings exert anisotropic local
  effects (prestige/standing, trade draw, sanitation/nuisance, learning, craft affinity)
  and can **raise** existing nearby buildings to higher tiers or **ease** placement of
  compatible uses:
  - *Standing loop:* great houses and institutions raise street regard; higher-standing
    households claim high-regard sites, naturally forming noble streets beside common ones.
  - *Trade clustering:* early workshops lower cost for like trades (first smith makes a
    smiths' street).
  - *Signature trades:* each settlement draws a few signature trades weighted by its
    economy/district so settlements don't all converge on the same mix.
  - *Non-exclusive specialization:* a town is never restricted to a single specialization.
- **Visual readability test:** On a roof-colored map (residential, civic, economic), a
  GM should be able to point at the image and immediately identify the market square,
  artisan row, noble quarter, tenements, and rural homesteads.

---

## 6. Why Current V2 Outputs Failed (Gap Analysis)

| Area | Owner Guidance | Current V2 Behavior | Root Cause in V2 |
| --- | --- | --- | --- |
| **Hamlet & small town workflow** | Below the city/district threshold, skip City/District and go straight to Street view. | No threshold gate in `CityProgram` or host; `local_atlas` rendered only `layer-settlements.png` (one purple footprint polygon) for `Marenabotn` and `Belmonteberg`. | [report.rs](../../../crates/atlas-host/src/bin/local_atlas/report.rs#L336-L368) checks v1 `feature.kind == "building"` and `attribute("occupation")`, so `town.png`/`town-centre.png` are never rendered for v2 street maps; `district-detail.png` only fires when `city` tracts exist. |
| **Street layout & block coverage** | Organic growth from kernels over rounds; curved streets & alleys; town squares; ~85–95% coverage in city districts; full block interiors via back-lanes/courtyards; connected & multi-story buildings; street addresses. | `FixCheck-District-Ottercoombe/district-detail.png` shows straight diagonal Delaunay spokes, 20 m fishbone rectangles hanging off roads, giant empty green block centers (~15–20% coverage), overlapping corner slivers, uniform isolated boxes, no plazas, no addresses. | [access.rs](../../../crates/atlas-generation-v2/src/street/access.rs) builds one-shot straight Delaunay links; [holdings.rs](../../../crates/atlas-generation-v2/src/street/holdings.rs) stamps fixed-depth rectangles along links only; [premises.rs](../../../crates/atlas-generation-v2/src/street/premises.rs#L271) rejects ~45–55% of lots by coin flip and places one box per lot with no growth rounds, back-lanes, or feedback loops. |
| **City outline & extent** | Organic edge shaped by resident concentration, slope, and standing water, plus outskirts margin. | Circular/oval settlement blob inherited verbatim as `body`. | [urban.rs](../../../crates/atlas-generation-v2/src/urban.rs#L42-L46) intersects `s.envelope` directly without organic terrain/density shaping or outskirts synthesis. |
| **City walls** | Walked incrementally over eras/turns; emergent circuits, arcs, nested old walls, ruins, stumps, or no wall; shelters interior density. | Single uniform inward-buffered ring (`k.buffer(&s.envelope, -setback)`) on every qualifying city. | [layout.rs](../../../crates/atlas-generation-v2/src/urban/layout.rs#L367-L476) (`enclose`). |
| **Major works & parks** | Sited early in response to surroundings with declared footprint & influence; separate from hotspot POIs; organic open space. | Copies giant world-scale `regional_places` polygons swallowing 30–50% of the city, plus a single circular `k.buffer(point, radius)` park. | [layout.rs](../../../crates/atlas-generation-v2/src/urban/layout.rs#L338-L365) (`reservation`) and [program.rs](../../../crates/atlas-generation-v2/src/urban/program.rs#L238-L260). |
| **Principal roads** | Two-stage endpoint selection + organic curved routing, grade switchbacks/bridges, no circuit-board straight chords or close parallels. | Sparse straight Delaunay chords between stations with no curving or switchbacks. | [ways.rs](../../../crates/atlas-generation-v2/src/urban/ways.rs). |
| **Differentiation & magic** | Orthogonal templates (city+district), civic orders, mixed-use diffusion, strong magic/high-fantasy expression. | `civic_order` collapsed to one `f64`; no settlement templates; minimal magic coupling; uniform district demand. | [program.rs](../../../crates/atlas-generation-v2/src/urban/program.rs) and [character.rs](../../../crates/atlas-generation-v2/src/urban/character.rs). |
| **District count & scale** | ~5–12 meaningful districts on cities; Forgotten Realms population bands. | 30k–86k cities yield 2–4 districts; no threshold separating cities from street-only towns. | [program.rs](../../../crates/atlas-generation-v2/src/urban/program.rs#L170-L176). |

---

## 7. Engineering & Scope Guardrails (V1 Lessons + V2 Directions)

These standing process rules came directly out of v1's failures and v2's `directions.md`:

- **Keep city and street complexity proportionate:** *"Geology, climate, ecology, social,
  cities, streets should be roughly comparable complexity. If we have 75% of the code
  base for cities it's fucked."* Delete dead weight instead of layering patches.
- **No v1 lattice carryover:** Follow [ADR 0020](../../adr/0020-current-generation-outcome-owning-processes.md)
  and [directions.md](directions.md) — form places, blocks, parcels, corridors, and
  walls natively in vector/spatial geometry with `atlas-chance` and `atlas-hpc`, not on
  v1's triangle lattice.
- **No special-case stencils or hardcoded counts:** Outcomes come from explicit,
  predictable mechanisms with named constants and `atlas-chance` distributions — never
  patching one seed or bolting on special cases for individual landmark types.
- **Test fast and visually across multiple scales:** Prove each mechanism in seconds
  with constructed unit tests (clear margins, no fingerprints), implement all interacting
  process changes before tuning, and judge visual quality across at least four scales
  (hamlet, small town, mid/small city, large city + district street view) with roofs
  color-coded by function.

---

## Source Provenance

Synthesized via `sulion-retrieve` (`--include user-only`) and git reference `4ed62500`:

| Source | Dates | Primary Topics |
| --- | --- | --- |
| [ADR 0016](../../adr/0016-real-scale-maps.md) & session `48f84a72` | 2026-11-16..17 | Real-scale map kinds, hex ladder, vector shapes off the lattice, agreement clause |
| Session `01a1e7cb` | 2026-11-17 | First town critiques, artistic layout over census accuracy, typed TTRPG POI catalogue |
| Session `01a1ebc4` | 2026-11-18..20 | Organic growth from kernels, town squares, curved streets, loose early/outskirt spacing, driveways/addresses, Forgotten Realms pop bands, high-fantasy magic, feedback loops (`raise`/`ease`) |
| Historical ADR 0018 (`4ed62500`) & session `d31f85a9` | 2026-11-19..21 | Two-level City -> District refinement, organic outlines, walls phase, major works vs hotspot POIs, dual-mode templates, rejecting 3-level refinement |
| Session `01a1fff6` | 2026-11-21..22 | City density vs diffuse countryside ("286/km² is countryside, not a city") |
| Session `01a206ee` | 2026-11-23..25 | 6–12 districts (not 250), non-circular outlines, holistic city extent, two-stage curved roads + switchbacks, European mixed-use diffusion, district-wide traits, city-vs-street threshold |
| Session `01a2166e` | 2026-11-26..27 | Near-100% (~90%) district coverage, closing density math, built ground from processes |
| Session `cfbbeaf2` | 2026-11-27..30 | Orthogonal civic orders, walked walls (no wall-type enum), seeded chaotic interactions, magic-shaped cities, keeping city/street code complexity proportionate |
| Session `e54bd96a` | 2026-11-30 | Clean-slate v2 transition (no v1 mappers/wrappers; design catalogues decoupled from code) |
