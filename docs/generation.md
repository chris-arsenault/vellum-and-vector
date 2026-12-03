# Generation

The current generator is `crates/atlas-generation-v2`.
[ADR 0020](adr/0020-current-generation-outcome-owning-processes.md) records its
architecture: each process owns one geographic outcome, products are immutable
revisions, and each affected process runs once per candidate.

**Historical generation** in the app opens the earlier generator, described in the
[historical generation guide](generation-workflows.md).

## Design catalogues

The [process catalogue](design/generation-v2/processes.dataset.json) records each
owner's inputs, outputs and controls. The
[strategy catalogue](design/generation-v2/strategies.dataset.json) records how it works
at each map scale. The
[product catalogue](design/generation-v2/numerical-representation.dataset.json) records
units, representation, spatial access and revision semantics. The stage in Rust selects
the implemented strategies. Rows marked **In development** describe work to come. Read
rows with `sulion dataset read <path>`.

## Stages after geology

The candidate selects a strategy for each outcome at the map's scale. Magical sources
provide physical forcing to temperature, ocean circulation, wind and moisture. Ice and
drainage use that climate and terrain. Soils, biomes, cover and resources then supply
settlement, land use, trade, affiliation, territory, routes and regional works.

Each magical craft is a process of its own, run where its medium and sources exist.
Fire, Aurora, Pressure and Salt follow hydrology. Greenwood and Veil follow soils and
come before biomes, so biomes realize Greenwood's ground. Barrow heaths, the Salt of mass
burials, and Hallowed follow regional places. Each craft moves a stock through its
medium on the drainage stations: warmth through fractured rock, charge through ice,
force through deep water, brine through permeable ground, vitality through rooting
ground, sanctity along walked routes. Its landscapes are the outlines of where that
stock gathered, so their margins are where the process ran out. The later of two crafts
records where they meet. Veil tears where two crafts strain against each other. Hallowed
records what its wards hold back of every earlier craft. Crafts change ice, rivers,
coasts, rock and the air that ecology reads through those products' effective views.

The world's past heads the climate stage. No history is run. The world-past process draws
three episodes from the seed: an older warm high stand, the last great cold with its
fallen sea, and a later wetter pluvial. Every process that keeps evidence reads the same
episodes, so their evidence agrees:

- **Ice** reaches as far as the great cold's cooling and leaves relict sheets, troughs
  and moraines there.
- **Lakes** fill each hollow again under the pluvial's climate. Where that lake stood
  higher, its dry bed and old shoreline remain.
- **Rivers** that reach the open sea ran on down the shelf at the low stand. Their
  drowned valleys lie off today's mouths.
- **The high stand** left raised shores on low open coasts.
- **Vents** carry a last eruption set by what feeds them: a moving structure, a spent
  one, or a hot spot's track, where they grow older with distance from its head. Time
  wears a cone lower and gullied. A vent is active, dormant or extinct by that age, and
  Fire's veins are spent where their vent is extinct.
- **Biome refugia** hold the habitat the pluvial or glacial climate gave their ground.

Language families follow hydrology and come before the crafts. Homelands are drawn where
the land is habitable. Each family's speech spreads on a rough front: fast along rivers
and coasts, slowed by height, drought and cold, and slowest across the sea. The first
family to arrive owns the ground, and each sea takes the family of its nearest shore.
Families are not published as features. Each family speaks with one of the five atlas naming
cultures in `atlas-names`, each built on a corpus of real place names. Neighbouring
families use different cultures where possible. A culture's language descends from the
family at its seat.

Publication decides what the map shows. Every product offers its records to the
gazetteer in `atlas-generation-v2`, which gives each kind one treatment:

- A **reference** record stays in its product for later processes and is not shown:
  small streams and distributaries, soils, surface cover, resources, hazards, fault
  traces, rock provinces, magic source records, communities and economic detail.
- A **mapped** record is shown as it is.
- A **place** is shown and named.

Places of a joining class (ranges, forests, deserts, marshes) that lie within the
class's distance of each other join into one named place. A record with none to join
is itself the place, and it keeps its identity and any name an author gave it.
Landmasses are continents or islands by their size.

Each place is named in the language of its ground (host `geology/naming`). Rivers,
ranges, seas and other places of the land take the culture of the family that first
spoke over them. Settlements, realms, peoples and landmarks take the living language
whose region holds them, which speaks with its family's culture. Each family and living
language draws its own names from that culture. The class adds its term: River,
Mountains, Lake and so on. An authored name comes first, and no two places share a name.

City maps compose district programs, principal ways and district boundaries within
settlement envelopes. At street scale a selection overlapping a city district uses its
program and tracts. A street selection elsewhere, and outdoor ground, use settlement
and working-land evidence for access, holdings, buildings and local services. Empty
ground can remain unoccupied.

Later works can revise earlier geography within their footprint. Ice, then running water,
solution and weathering, reshape the terrain in one pass each, with no feedback loop. Each
works on the drainage stations: it wears ground by its work and the rock's erodibility,
carries the material down its flow, and lays it where that flow slackens or ends, as
fans, plains, filled basins, till and outwash. What it carries is conserved. Material
either settles on land, or leaves at the coast, where some of it builds deltas. Relict
ice presses the land down. The result is a displacement field on the station lattice,
with fractal texture below station spacing. The terrain reads that field at any
resolution, so a refined region sees the same reshaped ground. The fields also publish
landforms and deposit kinds. Ground worn below sea level where it opens to the sea
becomes sea. Ground an author protects, or that lies outside a confined footprint, keeps
its height. Ice reshapes the ground before water routes over it.
Working land and building foundations can clear vegetation. A permitted
dam can impound water, and a permitted millrace can divert part of a stream and return
it downstream. The finished map records the causing product and the revised features.

The Generation sidebar lists the stages active at the selected scale. Generation runs
one stage at a time: a new map runs geology, and each later stage runs on request. The
map's settings record how many stages have run; a stage beyond that has no products and
publishes nothing. Each outcome retains its selected strategy, settings, seed and
upstream revision identities. Reroll an outcome to vary it, or reroll a stage to vary
its active outcomes together. A change keeps its own stage and returns later stages to
pending.
Changing a process republishes the map through the existing edit and undo workflow.
The finished map exposes vector features, terrain and climate raster layers through GIS.

## Geology stage

**New world** opens the setup wizard. **Generate** runs geology, publishes the world and
opens it in the full-screen viewer. Open the geology stage's settings in the
**Generation** sidebar to edit its foundation.

Continents owns land and water boundaries. Geological structure places material
provinces and fault networks on that geography. Landforms defines the shapes of ranges,
basins and other relief. Elevation combines those shapes with the coast, substrate and
author constraints into a signed surface in metres. The surface can be queried at a
point or sampled into tiles at the requested fidelity.

### World frame and detail

World setup defaults to a cylindrical map covering both hemispheres. Choose open east–west edges, a northern or pole-to-pole extent, or custom south and north latitudes. Equal-area spacing interpolates the sine of latitude. Even-degree spacing interpolates latitude directly. Both preserve longitude at the polar edges. Regional capture retains the world's latitude reference and joins a selection across the longitude seam in a compact local frame.

Draft, Standard and Fine set physical sampling distance. Setup estimates cell area, spacing and count for the selected extent. A region inherits the parent's quality unless the creator chooses another. Its scale level advances with selection depth and area. On small continental maps, the elevation grid retains enough samples across the extent to describe bays and mountain flanks. The setup estimate includes this adjustment. Street and ground derive sampling distance from the chosen hex size.

Continental growth uses the selected resolution to size its Voronoi cells. Changing resolution can change which ground each continent occupies, even with the same seed. Coastal roughness reaches down to the growth cell, so a finer resolution adds bends to a jagged coast rather than smoothing it. Shorelines, geological contacts, crest profiles and elevation each use the selected scale for their own sampling.

### How a world is constructed

1. **Plan and grow land.** Continents budgets dry area after pinned outlines,
   reserves a ragged open margin at the map edge, and grows competing fronts on a
   jittered Voronoi partition. World dimensions determine the number of sites,
   with enough sites across small worlds to resolve separate interiors. Changing
   the continent count changes how many fronts compete on that partition. Each
   core needs room for about half its continent and keeps clear of the plans
   already drawn, so continents spread over latitude.

   Each continent first draws a plan: one to four blocks that overlap, touch or
   stand apart joined by a narrow wandering land bridge; a spine that wanders out
   from each block's centre; and arms walked out from the spine as peninsulas and
   panhandles. A block is no broader than the open water about it allows; the rest
   of its area runs along a longer spine. Area lost to blocks or arms with no room
   becomes further arms. A warp bends the plan so arms hook and blocks lean.
   Regional variation in metres adds embayments and promontories. A regional
   character field divides the coast into smooth and jagged reaches; Roughness sets
   the jagged share. Jagged reaches carry a rough displacement in metres down to the
   growth cell.

   The front takes the most favourable free cell until it has its share. It stops
   once its best remaining ground lies well outside its plan, and the share it could
   not place passes to fronts with room. When every front has stopped short, all
   reach a step further past their plans. Continents never take ground within two
   cells of one another, so neighbours meet across a strait and keep the sizes their
   shares give them.

2. **Open passages.** After growth, a body of water enclosed by land and holding
   at least half a percent of the map is joined to the world ocean. The strait
   follows the cheapest crossing of land through a rough field of cost, so it finds
   a narrow neck and wanders across it; it is one to three cells wide. Smaller
   enclosed water stays an enclosed sea.
3. **Open and finish the shore.** Continents ranks prospective crossings by the
   smaller surviving block and the length cut through land. A break follows an
   irregular course rather than a straight cut. Fragmentation lowers the resistance
   to opening a cut. An isthmus can divide while an equally large compact mainland
   stays intact. Compatible cuts separate pieces along a common guide. Most
   detached blocks stay across a narrow rift sea. Greater fragmentation lets more of
   them drift: the block turns about one end of the break and moves off, opening an
   ocean wider at one end between conjugate shores, where the map and other land
   leave room. Interior cuts can enclose a sea or open into a bay.
   Shelf islands follow a particular mainland reach. Independent
   oceanic tracks have emergent heads and submerged continuations. Shore
   refinement samples a shared displacement field along the whole coast in
   metres, then checks the resulting polygon components, holes and neighbours.
4. **Divide and route the crust.** Geological structure partitions the margins
   and interiors, reserves inactive rock and cuts bands along the local strike.
   Activity selects which traces carry deformation. Offshore it partitions
   shelf, enclosed marine and deep ocean rock. Active margins supply paired arc
   and trench routes. The distribution of deep water and the local crustal
   strike set the orientation of a spreading centre. High-clearance stations
   along that direction supply ridge segments and the transforms between their
   displaced ends.
5. **Build formations.** Landforms allocates major supports around pins and
   resolves competing sites. Ranges carry linked crest heights and saddles.
   Plateaus and basins have a connected interior, edge grade and tilt.
   Fissures carry clustered vents, oceanic tracks carry tapering edifices and
   impact structures have excavation, rim preservation, ejecta and floor fill.
6. **Realize the surface.** Elevation sets the shore datum and the broad grade.
   It interpolates along and across the accepted traces, grades platforms by
   inward distance, takes the higher overlapping flank, applies excavations
   and fills basin floors. The existing adaptive surface samples these profiles
   in metres. The shelf break controls the offshore slope. Regional maps retain
   the intersecting structural guides and formation identities.

To isolate a change, hold the upstream product and seed fixed. Fragmentation
changes the selection of cuts and shelf chains. Structural activity controls
deformation on the accepted blocks. Changing a basin's fill raises the part
of its bed below that level. Increasing elevation roughness changes terrain
texture on the accepted geography. Each owner uses seeded draws from
`atlas-chance` and passes its result downstream once.

### Mountain ranges and plateaus

A range can cross a broad plateau. Where they overlap, Elevation adds the crest
relief to the height of the plateau. In a 6,000 × 3,000 km world at seed 713,
one plateau covered about 32,500 km² and contained 75 km of mapped range crests.
At world sampling resolution its median elevation was 3,350 m and its highest
sample was 5,049 m.

Collision zones and continental margins use the same range profile. Ridge
branches, saddles, rock texture and neighbouring formations vary its outline,
but each ordinary crest uses the same slope rule on both sides. Escarpments
have a steep face and a gentler backslope. The first pass leaves belt-scale
patterns for later tuning, including a high plateau bordered by exceptional
peaks, a mountain front rising from plains on one side, and a belt of long
parallel ridges separated by lowlands.

### Candidates and refinement

Each candidate records its seed, instructions and input product revisions. A reroll
starts from the map's current geology and reruns the affected owners. Drawing a height
anchor changes terrain within its radius. Redrawing a ridge revises both the landform
and the terrain it supports. The editor publishes each change as the map's next revision
and redraws the open map in place; undoing a change publishes the checkpoint before it.
The native harness can also hold unpublished candidates and accept one. Publication
writes the effective features and terrain raster to GIS through the same finished-map
contract in the browser and backend. The host retains the generator checkpoint
separately for later authoring.

A regional candidate captures the selected parent revision and polygon. It inherits
identifiable features, adds detail inside the selection and meets the parent relief at
the edge. An authored world or region can also supply the initial land polygons. Those
coasts become pinned inputs in a new map.

City, Street and outdoor Ground maps reuse the parent coast and province revisions.
Their two local strategies retain overlapping landforms, grow outcrops and ledges
according to the substrate, and add fine relief to the captured parent height. The
Generation sidebar offers Landforms and Elevation for those maps.

### Generation time

These measurements describe the initial Standard-area mesh before the
continental growth and shore-refinement correction. Release-build wall times
on one development machine on 2026-12-01, one
observation per seed and operation with default controls. The native preview
includes all four geology processes, terrain sampling and the harness reply.
The Continents column times the process alone with its corresponding product seed.

| World extent     | Seed | Growth cells | Native Continents | Native preview |
| ---------------- | ---: | -----------: | ----------------: | -------------: |
| 1,000 × 750 km   |   42 |        3,834 |            0.65 s |         2.52 s |
| 6,000 × 3,000 km |   42 |       90,525 |            6.95 s |        10.06 s |
| 6,000 × 3,000 km |  713 |       90,525 |            7.18 s |        10.66 s |

In a Chromium worker, seed 42 at 6,000 × 3,000 km took **16.42 s** for
a 144 × 72 preview. Rerolling from that candidate took 16.67 s for Continents,
4.04 s for Geological structure, 1.86 s for Landforms and 1.51 s for Elevation.
Each reroll includes the affected downstream processes and preview sampling.

The native harness took **19.77 s** at seed 42 and **22.25 s** at seed 713 to
generate, publish and export the 6,000 × 3,000 km world. The same command on the
previous mesh took 8.92 s and 7.53 s respectively. Run the
[local atlas harness](local-atlas.md) against the build being measured:

```sh
make local-up
time scripts/local-atlas.sh world --name Timing-42 --seed 42 --width 6000000 --height 3000000
```

## Spatial representations

Generation asks the same spatial questions millions of times, so each is answered from a
structure built once rather than by the geometry engine per point:

- **Which rock is here.** `structure::ProvinceLocator` finds the province holding a
  point through an index of province envelopes and each outline prepared once. Terrain
  height, drainage stations, ecology and Fire use it.
- **The outline of a field over the lattice.** Lakes, glaciers, landforms, craft
  landscapes and old shores trace their boundary from the lattice faces directly: edges
  two inside faces share cancel, and the rest chain into rings, split where a ring
  passes a vertex twice. No union of cell pieces.
- **Reach of a line.** Magic forcing and terrain earthworks keep their lines as segments
  in `spatial::LineIndex`, searched at their own reach, with supports prepared once.
- **Land as one area.** Landmasses are gathered as they are; only pieces that meet,
  such as copies across a wrapping seam, are dissolved (`spatial::gather`).
- **Shapes inside a mask.** Charting, publication and dry-land cuts keep a shape whole
  when its mask covers it, and cut only the shapes that cross it.

## Libraries and checks

| Need                                | Where                                                           |
| ----------------------------------- | --------------------------------------------------------------- |
| Chance, noise, fractals, walks      | [Process sampling guide](process-noise.md)                      |
| Packed collections and work buffers | [`crates/atlas-hpc/src/lib.rs`](../crates/atlas-hpc/src/lib.rs) |
| Fast tests on explicit inputs       | `cargo +stable test -p atlas-chance -p atlas-generation-v2`     |
| Benchmarks                          | `make test-perf`                                                |
| A generated map to look at          | [Local atlas](local-atlas.md)                                   |
