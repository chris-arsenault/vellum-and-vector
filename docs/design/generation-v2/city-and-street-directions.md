# Outcome-Oriented Design Directions for City and Street Generation

How v2 city and street processes are built under
[ADR 0020](../../adr/0020-current-generation-outcome-owning-processes.md) and
[directions.md](directions.md). Companion to
[city-and-street-guidance.md](city-and-street-guidance.md), which preserves the raw
historical v1 owner guidance and session provenance verbatim.

Read both documents together: `city-and-street-guidance.md` records **what the owner
wants maps to look like and why**; this document translates every domain requirement
into **one-pass, outcome-owning v2 processes** with clear ownership, predictable
controls, and no cross-process feedback loops.

---

## 1. Translating V1 Intent into Outcome-Oriented V2 Design

Every visual and domain goal from v1 remains valid, but v1's cross-process multi-round
simulation on a shared triangle lattice is retired ([ADR 0020](../../adr/0020-current-generation-outcome-owning-processes.md),
[ADR 0021](../../adr/0021-historical-generator-removed.md)).

| V1 Mechanism (Retired) | Durable Domain Goal (Kept) | V2 Outcome-Oriented Realization |
| --- | --- | --- |
| 18 interleaved cross-process city/street rounds | Coherent co-adaptation of walls, roads, density, squares, blocks, and quarters | **One pass per candidate** across 6 processes (`city-program` → `city-layout` → `street-layout` → `local-holdings` → `premises` → `local-works`). Bounded internal search/iteration is permitted *inside* one owner; nothing re-runs an upstream process. |
| "Chaotic emergent interactions" | Distinct, non-uniform cities and readable districts with local variation | **Predictable causal mechanisms** with orthogonal axes, named constants, `atlas-chance` distributions, and recorded causes on every feature ([directions.md](directions.md)). |
| Shared triangle lattice density fields | Near-full built urban districts (~85–95% coverage) vs diffuse outskirts/hamlets | **Vector geometry (`forming`, GEOS, `atlas-hpc`) + continuous spatial fields** whose area, block depth, plot packing, and floor capacity close mathematically against population and buildable ground. |
| Hardcoded generator templates | Combinatorial variety (physical + cultural + fantasy/magic) matching City & Street | **ADR 0020 templates** (saved collections of author instructions, controls, pins, civic order, and craft preferences) plus orthogonal process controls that never compete on the same knobs. |
| Cross-round building `raise`/`ease` ledgers | Market squares, smiths' rows, noble streets, upgraded anchors, magic quarters | **Bounded single-pass priority siting** inside `premises` and `local-works`: site anchors/POIs first, evaluate local standing/trade/craft fields on the accepted street-and-parcel graph, then realize secondary buildings and services. |
| Buildings later causing alleys/roads to appear | Filled block interiors, back-lanes, courtyard passages, driveways, street addresses | **Upfront block-depth & access ownership in `street-layout` and `local-holdings`**, driven by upstream density/program/civic-order demands so blocks never ship with hollow green centers. |

---

## 2. Scale Routing, Thresholds, and Map-Kind Contract

### City-vs-street threshold (mandatory gate)

Every settlement sits on one of two paths — never a degenerate middle state:

1. **Below city/district threshold (hamlets, villages, small towns):**
   - **Skip `Urban composition` completely.** Refine directly from Region to **Street
     composition** (`standalone-streets`, `standalone-holdings`, `standalone-buildings`,
     `standalone-services`).
   - Threshold basis: a settlement enters `Urban composition` only when its population
     and built footprint physically warrant **at least two meaningful districts** (e.g.,
     not a 300-person hamlet or 3,000-person market town). Below that threshold, the
     settlement never produces a one-district city overlay; it opens directly as a
     real-scale settlement plan embedded in its surrounding farmland and countryside.
2. **Above threshold (mid-to-large cities and capitals):**
   - **Two-level refinement only:** Region → **City map** (`Urban composition`) →
     **District street map** (`Street composition`, `district-*` strategies).
   - **No third intermediate sub-district tier.** District catchment and density must
     produce **~5–12 playable districts** (roughly 6–10 on a ~200k city) without
     hardcoding a count.

### Population bands and the agreement clause

- Population bands follow high-fantasy ("Forgotten Realms") exaggerated realism:
  tens to a few thousand for standalone street maps; ~20k–50k for mid cities;
  ~300k–500k for capitals; up to ~2M for exceptional metropolises.
- **Agreement clause ([ADR 0016](../../adr/0016-real-scale-maps.md)):** Major parent
  landmarks appear and roughly agree on child maps. Parent census is a rough starting
  input, not a strict conservation lock — readable, grounded layout takes priority over
  numerical exactness. Child edits and rerolls never back-propagate to parents.

### Inspection contract (`local_atlas`)

- Standalone street maps (hamlets, villages, small towns) and city-district street maps
  must both render full real-scale street/holding/building/landmark pictures (whole
  settlement and town-center close-up) with roofs color-coded by function (residential,
  economic, civic). Inspecting a hamlet or small town as a single purple
  `settlement-footprint` polygon on `layer-settlements.png` is a harness bug
  ([report.rs](../../../crates/atlas-host/src/bin/local_atlas/report.rs#L336-L368)).

---

## 3. Outcome-Owning Processes: Boundaries, Mechanisms, and Acceptance

The v2 catalogues (`processes.dataset.json`, `strategies.dataset.json`) already define
the six-process DAG. Below is the outcome-oriented direction for each owner, including
where the current implementation and catalogue need tightening.

### 3.1 `city-program` (`district-intent`) — *Urban composition*

**Owns:** City-wide civic identity, pervasive practised magic craft (if any), district
programs (economic role × social character × district-wide traits), major work requests
vs hotspot POI requests, and continuous mixed-use spatial demand responses. Does **not**
own final district polygons, roads, or walls.

**Required design changes & mechanism:**
- **Orthogonal Civic Order (replace scalar `civic_order: f64`):** Model civic order as
  a structured governance/spatial-order choice (e.g., princely seat, council of elders,
  autocracy, slave-holding city, freehold, democracy, merchant council — extensible,
  not an exhaustive list) that maps to distinct layout parameters: wealth disparity /
  standing segregation, citadel-vs-open fortification posture, planned-vs-organic street
  order, and commerce/housing mixing. Published by City and inherited by every District
  street map.
- **Pervasive practised magic craft:** Weighted by local medium presence across the 7
  magic systems (often none). When drawn, elevates that craft's spatial presence across
  city programs and district street siting (e.g., Veil portal quarters, Firecore foundry
  clusters) so fantasy geography shapes urban morphology rather than producing identical
  medieval suburbs.
- **District siting & diversity (no bullseye center-first rings):** Anchor the founding
  district to a real physical/historical nucleus (waterfront/harbor, river crossing,
  highway junction, defensive crest, or inherited work — often off-center on coasts or
  valleys) rather than forcing District #0 onto the exact geometric center and filling
  the rest with a farthest-point wedge ring. Place subsequent district centers over dry
  land (excluding oceans `height <= 0` as well as rivers/lakes) using physical catchment
  reach (scaling with settlement band so real cities yield ~5–12 substantial districts
  with zero empty or micro-sliver districts) modulated by local geology, ecology, and
  climate (`UrbanGround`: soil fertility/drainage/depth, wetlands/woodland, hazards,
  temperature/aridity, prevailing wind — e.g. estates upwind/sheltered/dry, workshops
  downwind/near approaches, provision on fertile ground). Apply repetition penalties
  across economic role and social character; keep `Ordinary` exclusive; require real
  geographic/magic/wall evidence for traits without impossible prerequisites; ensure
  traits act as **district-wide spatial responses**, never disguised single POIs.
- **Varied parks & green space (no mandatory giant central park):** Never force a single
  oversized central park onto every city's crossroads. Scale park count (0–3+), area,
  and siting from city climate/aridity, civic order, ecology (wetlands, woodlands,
  riverbanks, steep scenic ledges), and district greenery demand — preferring waterfront
  promenades, hillside/ravine belts, marginal wet ground, or off-center neighborhood
  commons over swallowing the city center.
- **Strict separation of Major Works vs Hotspot POIs:**
  - *Major works* (wonder scale — palace, great library, cathedral/abbey, citadel,
    colossus, major harbor): count drawn by population-band distribution (rare on small
    towns, ~50% on mid cities, 2–3 on capitals, 3–5+ on megacities), each with a
    catalogue-declared physical footprint range and spatial influence radius (never raw
    world-scale polygons!). Site with seeded variation (never purely deterministic
    argmax) and allow half-finished or ruined major works as a low-odds outcome.
  - *Hotspot POIs* (prominent local places — market hall, guildhall, academy, major
    inn, temple): placed at social/economic hotspots at rough city locations to seed
    downstream district uses.
- **Mixed-use spatial demands (European model):** Demand responses diffuse away from
  principal avenues like capillaries and allow interior trade/work pockets (boosted at
  intersections); an economic role is a *dominant mix*, never single-use exclusion.

**Authoring & reroll contract:** Pin/request specific districts, civic order, major
works, or parks; reroll `city-program` independently to explore different social/civic
identities on the same site.

**Outcome acceptance:** Without labels, a city's district programs visibly differentiate
in density, use mix, civic structure, and magic/terrain character; no repeated identical
districts; no world-scale circular reservation blobs.

---

### 3.2 `city-layout` (`city-network-and-partition`) — *Urban composition*

**Owns:** The organic built city body and surrounding outskirts margin, walked emergent
walls and gates, principal road network and crossings, sited major-work/park
reservations, and authoritative terrain-responsive district polygons and road-bounded
tracts. Does **not** own local streets, parcels, or ordinary buildings.

**Required design changes & mechanism:**
- **Organic built city body + outskirts margin (replace inherited circle):** Form the
  built urban body from resident concentration, terrain slope, water barriers (rivers,
  lakes, **and ocean coastlines `height <= 0`**), local ecology/geology (`UrbanGround`:
  wetlands/marshes, dense forest, bedrock hazards, soil drainage), and incoming
  approaches using `forming` + `atlas-chance` noise (never a rectangle, never a circle,
  and never straight Mach-cone highway ramps). Keep a surrounding outskirts margin
  inside the map frame for farms, gate suburbs, natural areas, parks, and nearby
  satellites; preserve independent neighboring towns instead of absorbing them unless
  contiguous built ground connects them. Snap unpinned districts and destinations
  cleanly inside `body` instead of stamping detached circular islands or clipping works
  away.
- **Walked emergent walls & gates (replace uniform inward buffer `enclose`):** Run a
  bounded internal multi-era wall builder *inside* `city-layout` (no orchestrator
  rounds):
  - Earlier eras target the denser core of their era; present era targets the current
    built rim (weighted by threat, chronicle conflict/siege/realm-seat history,
    settlement role, and civic order's fortification posture).
  - **Distribution requirement at default controls:** Across diverse real cities at
    default `LayoutControls.enclosure`, cities must naturally span the full spectrum:
    **unwalled cities** (peaceful markets/ports/freeholds), **partial walls**
    (landward coastal/river/cliff arcs, frontier ramparts, or dismantled/breached older
    circuits), **single standing circuits**, and **multi-era walls** (nested inner +
    outer circuits or worn older inner walls). Never collapse into "all cities get one
    complete wall."
  - Builders walk along the defensible rim using bounded look-ahead with smooth L2
    curvature cost (avoiding L1 deadzone straight-chord polygon corners) and real
    organic radial/terrain variation even on flat plains, closing onto existing wall
    stretches or terminating at wide water and steep cliffs; wear/quarrying decays older
    stretches. Reject degenerate walls sheltering <1% of the city and short confetti
    dashes.
  - Standing enclosure raises interior density support relative to unwalled outskirts;
    principal roads crossing standing walls establish gates.
- **Two-stage principal ways (curved approaches + multi-tier city arterials/collectors):**
  1. *Locally curved incoming approaches:* Inherited `RegionalWays` entering the city
     map have kilometre-scale world/region vertex spacing; pin their map-edge entry
     points and water crossings for parent agreement, then resample and curve them
     smoothly along local terrain contours, wetlands/hazards, and `atlas-chance` noise
     both across the surrounding countryside and through the city — never dead-straight
     2-point chords.
  2. *Hierarchical arterial + collector network:* Do **not** stop at a minimal spanning
     tree over terminals. Knit districts, gates, major works, hotspots, and waterfronts
     together with **primary arterials** (approach continuations and trunk hubs),
     **inter-district collectors** (connecting adjacent districts and crossing every
     substantial ward so no district is a roadless void), and **circumferential /
     intramural avenues** where walls or contours invite them — scaling road width by
     gathered traffic, curving with `atlas-chance` noise modulated by `planned_order`,
     and keeping fine residential streets/lanes/alleys for `street-layout` (Phase 4).
- **Major works & organic open spaces:** Site major works early in response to actual
  terrain/access using their declared architectural footprints (`Courtyard`, `Bastion`,
  `Quay`, `Precinct` — never raw world polygons); shape parks around terrain, water,
  wetlands, and roads using genuinely varied multi-lobe forms (never `k.buffer(point, r)`
  circles and never pinched `cos²` peanuts).
- **Terrain-responsive district partition & tracts:** Partition the organic built body
  along walls, rivers, principal ways (which subdivide large faces so district edges
  follow real curved roads rather than coarse Voronoi sawteeth), and terrain-weighted
  Voronoi growth. Allocate tract population and density expectation from buildable
  support, climate compactness, and wall shelter, leaving non-district countryside
  outside.

**Authoring & reroll contract:** Pin walls, gates, principal ways, parks, or district
polygons; reroll layout on a pinned program or preserve compatible geometry on program
tweaks. Local earthworks/crossings use declared bounded terrain/water amendments.

**Outcome acceptance:** Tested across **6+ diverse real cities** at default controls:
organic non-circular outlines with outskirts (respecting coasts/wetlands/hazards),
genuine wall variety (unwalled, partial, single, multi-era), curved incoming approaches
through countryside and city, connected multi-tier city arterials/collectors, non-bullseye
district mosaics, and varied off-center/site-driven parks (no giant central peanut).

---

### 3.3 `street-layout` (`district-streets` & `standalone-streets`) — *Street composition*

**Owns:** Full metric circulation graph (inherited principal avenues keeping City IDs,
secondary streets, lanes, interior block back-lanes/mews, alleys, footpaths/tracks, and
outskirt driveways), real street widths, water crossings (bridges/fords), hillside
stairs/switchbacks, and **convergence open spaces** (town squares, market greens,
plaza clearings). Does **not** own parcels or buildings.

**Required design changes & mechanism (resolving the one-pass street failure):**
- **Density-driven block subdivision upfront:** Because `premises` cannot feed back to
  add streets later, `street-layout` must directly generate **block geometry whose
  interior depth matches local density**:
  - *Dense city districts / walled cores:* grow a connected hierarchy of streets,
    secondary cross-streets, and interior back-lanes/alleys so developable block faces
    have realistic urban depth (roughly 2× lot depth, ~25–55 m across) with **no
    stranded 150 m hollow green interiors**.
  - *Low-density estates, standalone towns, hamlets, and rural fringe:* start from a
    founding kernel (crossroads, landing, market green, workplace, or approach) with
    main roads extending out into the countryside, looser curved lanes, and diffuse
    tracks/long driveways reaching outskirt farmsteads.
- **Curved, intersecting, terrain-aware geometry (replace straight Delaunay spokes):**
  - Grow branching/looping street networks using bounded internal corridor search over
    terrain grade, water, reservations, and civic order (planned/orthogonal vs organic
    curved grain via spatially varying alignment/spacing controls, never straight-line
    spokes).
  - Allow clean street intersections/crossings, stairs on steep slopes, and adaptive
    spacing relaxation in cramped terrain (e.g., relaxing 20 m spacing down to 10 m for
    cramped mountain byways rather than dropping streets).
- **Organic town squares & market greens:** Form open civic/market spaces natively at
  primary street/approach convergences (and inherited destination anchors) by shaping
  the surrounding street ring around a polygon clearing — especially vital on standalone
  villages and towns (*"an open area surrounded by business with houses scattered on
  roads"*). Never stamp a hardcoded special-case stencil.
- **District borders are not walls:** Connect district streets smoothly to inherited
  principal ways and boundary approaches without treating the district polygon edge as
  an artificial barrier.

**Authoring & reroll contract:** Pin streets, crossings, squares, or protected
corridors; adjust density, order, connectivity, and frontage depth; optional explicit
grading/bridge amendments.

**Outcome acceptance:** Distinct street hierarchy (thoroughfare → street → lane → alley →
track) with organic curves, readable town squares, realistic dense block grain in city
districts, and loose countryside-connected roads in hamlets/towns.

**Inherited v2 skeleton defaults to audit & replace in Phase 4 (`street.rs`, `street/access.rs`, `street/grading.rs`):**
- `Neighborhood` (`street.rs:47-59, 66-67, 114-143`) drops `DistrictProgram` (`role`, `social`, `traits`) and `CityCharter` (`civic_order`, `posture`, `practised_craft`), leaving only `demand` + one flat settlement-wide `wealth` scalar. Carry full program/charter context into `Neighborhood` (and downstream stages).
- Standalone mode (`street.rs:144-186`) copies raw circular `s.envelope`, sets `density = s.development.clamp(0.12, 0.88)` (making hamlets city-dense), and dumps raw world-scale `places.sites` polygons into `result.reserved` (`access.rs:260-264`); district mode drops `working_land` outskirts and nulls `census` on partial tract coverage (`102-106`).
- `Link` (`access.rs:81-96`), `GradeProfile::Road` (`grading.rs:10-14, 141-147`), and `services::walk` (`services.rs:633-679`) assume straight 2-point `[from, to]` segments — upgrade all three to polyline geometry so curved streets keep unified identity, grades, and walk reach.
- `fixed_ways()` (`access.rs:239-251, 456-511`) linearly subdivides straight regional ways every ~36 m; `city_works()` ignores `WorkKind::Bridge` (`301`); `water()` (`street.rs:287-307`) ignores `channel-surface` landforms.
- `seed_area()` (`access.rs:512-545`) stamps a world-aligned `(nx × ny)` grid at `65–130 m` spacing (`StreetKind::Track` is dead code); `propose()` drops countryside extensions outside `homes` and rejects edges crossing fixed ways (`604-631`); `allow_bridges` / `allow_grading` off-by-default switches sever streams `> 3.5 m` and grades `> 0.24` (`62-78, 632-666`) — **remove both toggles** so bridges and grading are always enabled within physical feasibility; `alignment` snaps to world N-S/E-W; raw Delaunay + Kruskal MST drops ~70% of loops (`694-791`); `destinations()` treats `Hotspot` POIs like immovable obstacles with zero convergence squares (`546-603`).

---

### 3.4 `local-holdings` (`district-holdings` & `standalone-holdings`) — *Street composition*

**Owns:** Complete parcel, yard, courtyard, common, garden, and working-field partition
of all developable faces bounded by `street-layout`, water, walls, and inherited
reservations. Does **not** own building geometry or effective vegetation.

**Required design changes & mechanism (eliminating hollow green block centers):**
- **Full-face polygon partition (replace road-side fixed-depth rectangle stamping):**
  - Extract every developable face formed by the street network, waterways, walls, and
    reservations (using GEOS polygonization/difference).
  - Partition each face **completely** using frontage-oriented cuts, depth/area targets,
    corner-lot handling, and rear/courtyard access — never stamping disconnected 20 m
    rectangles off road segments and leaving the interior vacant.
  - *Dense urban blocks:* narrow frontage attached-lot strips, corner plots, and
    interior **lodging courts / shared service yards** reached by narrow alley/passage
    entries so ~85–95% of buildable district ground is accounted for by active parcels
    and intentional courts/commons.
  - *Estates, standalone towns, and hamlets:* larger varied plots, gardens, orchards,
    crofts, walled compounds, and contiguous working-land field strips/pastures shaped
    around contours and streams.
- **Deliberate open spaces:** Reserve plazas/market greens (from `street-layout`
  convergences), local commons, shared courtyards, and gardens where demand and civic
  order support them; respect inherited City parks/reservations untouched.
- **Geometric cleanliness:** Zero overlapping parcels, zero road encroachments, zero
  inaccessible slivers; every parcel records its street entry, frontage width, depth,
  access rights, and use intent.

**Authoring & reroll contract:** Pin parcel boundaries, parks, or commons; reroll plot
subdivision and use mix without changing accepted streets.

**Outcome acceptance:** Varied, non-overlapping parcel fabric filling entire city blocks
with zero hollow voids; clear visual contrast between narrow tenement plots, estate
grounds, market squares, and rural field strips.

**Inherited v2 skeleton defaults to audit & replace in Phase 5 (`street/holdings.rs`):**
- Zero polygonization/block-face extraction (`holdings.rs:180-208, 239-332`): marches each `Link` stamping fixed-depth rectangles (`12–20 m` depth that *shrinks* as density rises), leaving 40–100 m hollow green interiors and greedy insertion-order corner slivers (`>= 27%`, skipping links `< 3 m`, abandoning remainders `< 2.6 m`).
- `Holding` (`35-49, 324-325`) stores *unclipped* proposed `frontage_m`/`depth_m` on clipped polygons and omits corner, plaza-frontage, standing, or court-access metadata needed by `premises`.
- `holding_use()` (`73-84, 299-309, 422-456`) uses binary frontage (`Alley` vs all else), ignores `CivicOrder`/`SocialCharacter`/corners/squares, and scatters `Garden` (`0.32`), `Common` (`0.26`), and `Court` randomly on dense urban road frontages (punching 15–25% unbuildable holes into dense blocks).
- Working land (`266-286, 343-363`) uses the same road-side rectangle stamper instead of contour/stream-shaped contiguous fields, and omits `Farmstead` whenever `fields.len() < 3`.
- Coordinate with Phase 7 (`millrace.rs:348-353`): full-face parcel partitioning means multi-lot millraces must negotiate explicit easements rather than rejecting any neighbor holding touch.

---

### 3.5 `premises` (`district-buildings` & `standalone-buildings`) — *Street composition*

**Owns:** True-scale building footprints, architectural forms, stories/capacity,
entrances and **street addresses**, occupancy/households, condition, and readable local
trade/standing quarters. Does **not** own parcels, interior rooms, or major facility
records.

**Required design changes & mechanism (replacing coin-flip isolated boxes):**
- **Typed, TTRPG-focused, palette-swappable POI & premises catalogue:** Define premises
  types with prominence, footprint range, tier, wealth/standing, occupancy model, and
  spatial influence (standing/prestige, trade draw, nuisance, craft affinity) — keeping
  economy light and palette-swappable (e.g., artisan premises specializing into
  bookseller, jeweler, goldsmith, smith, apothecary).
- **Bounded single-pass priority siting with local spatial fields (inside `premises`):**
  1. Place pinned buildings, requested premises, and anchor buildings for inherited
     hotspot POIs / major-work margins first.
  2. Draw settlement/district signature trades (non-exclusive; weighted by local economy
     and practised magic craft).
  3. Walk remaining holdings in priority order (high-access corners/squares/frontage
     first), maintaining lightweight local fields on the accepted street-and-parcel
     graph:
     - *Standing/prestige field:* great houses and civic institutions raise street
       regard; when civic order defers to standing, wealthier households claim
       high-regard streets first, separating noble streets from common ones.
     - *Trade clustering field:* early workshops/shops lower cost for compatible trades
       along the same street (forming smiths' rows, market frontage, craft quarters)
       while keeping European mixed-use diversity.
     - *Tier elevation:* strong local demand/standing upgrades eligible anchor sites to
       higher-tier premises rather than scattering flat uniform boxes.
- **Density-faithful building forms & real coverage:**
  - **Remove the arbitrary ~50% lot-rejection coin flip in dense districts.** In dense
    city districts, occupied buildable parcels fill at **~85–95% coverage** via attached
    row buildings (shared side walls), courtyard houses, tenement lodging courts, and
    mixed-use shopfronts with upper-floor housing.
  - In estates, hamlets, and outskirts, place looser detached crofts, farmsteads,
    compounds, and outbuildings with generous yards/gardens and organic spacing.
  - Vary stories/floors by crowding, wealth, and wall shelter so roof count scales
    sub-linearly with population (never >1 roof/person on hamlets, never flat roof
    counts on large towns).
- **Street addresses & entrances:** Assign every occupied building a walkable entrance
  and street address referencing its access way (or shared court/driveway).

**Authoring & reroll contract:** Pin or request specific buildings, entrances, uses, or
occupancy; explicit bounded terrain grading / cover clearance amendments only when
permitted; reroll premises on pinned lots without altering roads or parcels.

**Outcome acceptance:** On a function-colored roof render (residential, economic, civic),
a GM immediately reads dense attached city blocks (~85–95% coverage), market squares,
artisan rows, noble streets, tenements, and loose rural homesteads — every occupied
building cleanly seated inside its lot with a street address.

**Inherited v2 skeleton defaults to audit & replace in Phase 6 (`street/premises.rs`):**
- Explicit coin-flip lot rejection (`premises.rs:271-273`, `local.unit > c.density * (0.65 + 0.35 * d.density)`) drops 18–40%+ of buildable lots even at maximum urban density.
- Hidden coverage caps inside `footprint()` (`128-144, 471-539`): attached depth capped at `0.32 + 0.5 * c.coverage` (~67%), non-attached width at `~79.5%`, `Tenement`/`CourtHouse`/`Compound` carve out a ~25% U-void (capping tenement coverage at ~50%), single box per lot sized from unclipped `frontage_m`/`depth_m`, and footprints `<= 13 m²` silently dropped.
- `permit_grading: false` / `permit_clearance: false` (`138-139, 286-298`) silently skip hillside (`rise > 0.18`) and wooded (`woodland > 0.85`) lots — **remove both off-by-default feature switches** so foundation grading and cover clearance run whenever physically feasible.
- Raw vector iteration (`15-22, 242-256, 423-450`) never reads `i.program`, uses a 6-variant `Occupation` enum, and restricts `c.trade_clustering` to toggling `Workshop` vs `Warehouse` — zero priority siting, zero Hotspot/MajorWork anchors, zero standing/trade fields, zero tier elevation, zero magic craft expression.
- `build()` (`308-421`) ignores `area.census` before `populate()` (giving hamlets >1 roof/person with empty houses), sets `Workshop` `residential = 0.` (violating European mixed-use), and omits street addresses (`43-59, 147-155`).

---

### 3.6 `local-works` (`district-services` & `standalone-services`) — *Street composition*

**Owns:** Local civic institutions, communal services, small public works, and
local magic-craft wards/sources (wells, mills + millraces, market/meeting grounds,
shrines, schools, watchhouses, public workshops, sanitation sites, local defenses).

**Required design changes & mechanism:**
- **Need-driven, non-uniform siting:** Identify genuine service gaps from realized
  households/premises, walkable reach, water/drainage, and civic/cultural support —
  never forcing an identical urban facility checklist onto every district or small
  hamlet.
- **Single-authority reuse:** When a facility occupies a building, reference its
  constituent `premises` record rather than duplicating building geometry; never
  duplicate inherited regional or City major works.
- **Declared local amendments:** Waterworks (millraces), local earthworks, or
  evidenced magic wards/sources emit typed bounded amendments committed atomically with
  `local-works` (no automatic replay of streets or premises).

**Outcome acceptance:** Usable, connected local facilities proportionate to settlement
size and character, with contrasting civic geography across different towns and
districts.

**Inherited v2 skeleton defaults to audit & replace in Phase 7 (`street/services.rs`, `street/millrace.rs`):**
- Universal hardcoded demand thresholds (`services.rs:508-516`: `School: 24`, `Mill: 14`, `Market: 16`, `Watchpost: 18`) stamp identical facility checklists onto 25-person villages and dense city districts alike.
- `facility_geometry()` (`101-105, 589-632`) stamps circular `k.buffer` blobs (`615`) and fixed `4×5 m` boxes (`606-613`) and duplicates building footprints onto `"landmarks"` instead of referencing `premises` records.
- Duplication guard (`477-489`) checks only 2 regional pairs (`Sanctuary->Shrine`, `MarketHall->Market`), ignoring all other regional places and all City `MajorWork`s/`Hotspot`s.
- `Well` (`358-371`) only sites within 8 m of a rare regional `"spring"` on an empty lot (making wells practically unreachable); `Sanitation` (`391-394`) requires an empty `Common`/`WorkYard` lot and starves at 85–95% block coverage; `ServiceKind` (`6-31`) lacks a local magic-craft ward/source kind.
- `Site::defense` (`261-329`) measures against raw `s.envelope` instead of `layout.bodies`/walls and ignores `OrderPosture.fortification`; `Site::civic` (`431-438`) crowns random shops as markets instead of siting markets on convergence squares; `roads[&lot.street]` / `walk()` (`175, 633-679`) panic on court passages and assume straight `distance(from, to)`.
- `millrace.rs` (`36-72, 244-250, 348-361`): `permit_water_works: false` by default (**remove this off-by-default toggle** so gravity millraces run whenever physically feasible), rigid 3-point V-bend trace, and `MillSite::available()` rejects any millrace touching a neighbor holding (which breaks once Phase 5 fills all faces; update easement logic and `tests/waterworks.rs:188-203` together).

---

## 4. Hard Anti-Patterns (Reject Before Code)

Consistent with [directions.md](directions.md), reject any city or street design before
writing code if any of the following holds:

1. **Cross-process feedback rounds** or re-running an upstream process to absorb a
   downstream result.
2. **A hamlet or small town routed through City/District** (producing a 1-district
   overlay instead of opening directly in Street view).
3. **A circular or rectangular city outline**, or a city wall produced by uniformly
   buffering the settlement outline inward.
4. **A wall-type enum** or **hardcoded district count** instead of physical reach and
   emergent walked geometry.
5. **World-scale `regional_places` polygons copied verbatim** into a city or standalone
   street map, **circular `buffer(point, r)` parks/facilities**, **pinched `cos²` peanut
   parks**, or a **mandatory oversized central park / bullseye center-first district
   ring**.
6. **Verbatim straight world/region highway chords**, **sparse spanning-tree city
   thoroughfares**, **straight Delaunay road spokes**, or **fixed-depth fishbone
   frontage rectangles** leaving hollow green block interiors in dense districts.
7. **Uniform wall outcomes across cities** (all cities walled or all unwalled at default
   controls) or **random coin-flip / hidden-cap building drops** leaving a city district
   at 15–55% coverage instead of ~85–95% built fabric.
8. **Blindly ignoring local geology, ecology, or climate** (oceans, wetlands, hazards,
   soils, temperature/aridity, prevailing wind) when siting districts, bodies, parks,
   walls, and roads.
9. **Disproportionate codebase complexity:** City + Street code must remain comparable
   in size and clarity to Geology, Climate, Ecology, and Civilization — simplify and
   delete rather than layering patches.

---

## 5. Recommended Delivery Sequence & Verification

Follow [directions.md](directions.md)'s one-process-per-phase workflow, starting with
visibility and scale routing so every subsequent phase can be judged honestly on real
maps:

1. **Harness & threshold gate first:** Fix `local_atlas/report.rs` to render full
   function-colored street/plot/building maps (`town.png`, `town-centre.png`) for v2
   standalone street maps as well as city districts, and establish the explicit
   city-vs-street threshold gate (updating `processes.dataset.json` /
   `strategies.dataset.json` alongside).
2. **Street fabric (`street-layout` → `local-holdings` → `premises` → `local-works`):**
   Rebuild the street pipeline first — it serves hamlets, small towns, AND city
   districts — proving dense block fill (~85–95% in city districts), loose organic
   hamlets/outskirts, curved graded streets, town squares, readable trade/standing
   quarters, and street addresses via fast unit tests and real renders of a hamlet,
   small town, and city district.
3. **City composition (`city-program` → `city-layout`):** Upgrade organic city outlines
   with outskirts, orthogonal civic order and magic craft, major works vs hotspot POIs,
   walked emergent walls, and two-stage curved/graded principal roads, verifying on
   small and large cities.
4. **Cross-scale visual gate:** Inspect four scales on the kept local atlas world
   (hamlet, small town, small/mid city, large city + district street view) with roofs
   and districts colored by function, confirming zero regressions across scales.
