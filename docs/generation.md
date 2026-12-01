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

## Geology stage

**New world** opens the setup wizard. **Generate** publishes the configured geology and
opens the map in the full-screen viewer. The viewer's **Generation** sidebar controls
the geology stage for that map.

Continents owns land and water boundaries. Geological structure places material
provinces and fault networks on that geography. Landforms defines the shapes of ranges,
basins and other relief. Elevation combines those shapes with the coast, substrate and
author constraints into a signed surface in metres. The surface can be queried at a
point or sampled into tiles at the requested fidelity.

### How a world is constructed

1. **Allocate and grow land.** Continents budgets dry area after pinned outlines,
   routes open-water passages across a coarse cost field, and grows competing
   fronts on a finer Voronoi partition. A front can take only a neighbouring
   cell. Its remaining area, heading, shared edges and correlated field determine
   which arm extends and which embayment fills. Working distances are in metres.
2. **Open and finish the shore.** Continents ranks prospective crossings by the
   smaller surviving block and the length cut through land. Fragmentation lowers
   the resistance to opening a cut. An isthmus can divide while an equally large
   compact mainland stays intact. Compatible cuts separate pieces along a common guide.
   Interior cuts can enclose a sea or open into a bay.
   Shelf islands follow a particular mainland reach. Independent
   oceanic tracks have emergent heads and submerged continuations. Shore
   refinement checks the resulting polygon components, holes and neighbours.
3. **Divide and route the crust.** Geological structure partitions the margins
   and interiors, reserves inactive rock and cuts bands along the local strike.
   Activity selects which traces carry deformation. Offshore it partitions
   shelf, enclosed marine and deep ocean rock. Active margins supply paired arc
   and trench routes. The distribution of deep water and the local crustal
   strike set the orientation of a spreading centre. High-clearance stations
   along that direction supply ridge segments and the transforms between their
   displaced ends.
4. **Build formations.** Landforms allocates major supports around pins and
   resolves competing sites. Ranges carry linked crest heights and saddles.
   Plateaus and basins have a connected interior, edge grade and tilt.
   Fissures carry clustered vents, oceanic tracks carry tapering edifices and
   impact structures have excavation, rim preservation, ejecta and floor fill.
5. **Realize the surface.** Elevation sets the shore datum and the broad grade.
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

These wall-clock measurements cover the four geology processes in a release
build on one development machine on 2026-12-01. For a 6,000 × 3,000 km world
at seed 42, each reroll started from the same initial candidate and
included the downstream work needed for a fresh 144 × 72 preview.

| Preview operation | Native | Chromium (WASM) |
| --- | ---: | ---: |
| Generate from seed | 2.88 s | 3.02 s |
| Reroll Continents | 2.97 s | 3.51 s |
| Reroll Geological structure | 1.52 s | 2.02 s |
| Reroll Landforms | 0.93 s | 1.11 s |
| Reroll Elevation | 0.82 s | 0.95 s |

For a finished map, the native local atlas harness generates the candidate,
publishes it to GIS and exports the local map. That took **11.3 s** at seed 42
and **13.9 s** at seed 713 for the same 6,000 × 3,000 km extent. One
12,000 × 6,000 km run took **43.3 s** with other validation work running
concurrently. Each timing is a single observation. Later generation stages
such as Hydrology and Ice are outside these measurements.

## Libraries and checks

| Need                                    | Where                                                       |
| --------------------------------------- | ----------------------------------------------------------- |
| Chance, noise, fractals, walks          | [Process sampling guide](process-noise.md)                  |
| Packed collections and work buffers     | [`crates/atlas-hpc/src/lib.rs`](../crates/atlas-hpc/src/lib.rs) |
| Fast tests on explicit inputs           | `cargo +stable test -p atlas-chance -p atlas-generation-v2` |
| Benchmarks                              | `make test-perf`                                            |
| A generated map to look at              | [Local atlas](local-atlas.md)                               |
