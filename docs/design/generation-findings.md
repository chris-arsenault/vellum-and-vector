# Generation findings: land, water, climate, life, magic and places

This file is the design foundation for generated land and what stands on it apart from
people: relief and rock, water, coasts, climate, ice, living cover, magic as fields, the
catalogue of places and landmarks, real-scale ground and caves, and the speed and memory
of generation. It holds requirements no other document states, defects with their causes,
approaches that failed, and designs that were settled and not built. The companion files
are
[docs/backlog.md](../backlog.md) for open work,
[docs/design/people-and-refinement.md](people-and-refinement.md),
[docs/design/settlements-and-cities.md](settlements-and-cities.md) and
[docs/design/maps-authoring-and-platform.md](maps-authoring-and-platform.md).

How to read it:

- In v1 only processes written in the registered form run, and no group that forms land
  is registered. A World map is refused, and a refined map forms no relief, drainage,
  climate, life or magic of its own ([backlog](../backlog.md) entry 37). A remedy
  described below is what v1's code does when its group runs. It is not a statement about
  a map generated today.
- A mechanism that a durable document already describes is named by pointer: the
  [generation guide](../generation-workflows.md), the
  [product contract](../product-spec.md) and the ADRs under `docs/adr/`.
- "Proven" means shown by reading the code path or by a measurement the record cites.
  "Suspected" means stated without either.
- "How the generator does it" appears only where v1 has a mechanism that no durable
  document describes.

## How generated land is judged

The fundamental rule in [AGENTS.md](../../AGENTS.md) governs every subject below: land
comes from several processes that run many times and feed forward and back, and no step
writes a finished pattern. These statements add to it.

- Realistic means heterogeneous. The goal is visible map features of varied shape and
  setting: long thin ones and fat wide ones, at the coast and in the interior. Real-world
  figures tell what to expect. They are not targets, and no Earth height, sea-level fall
  or closing total is an acceptance value.
- Settings support narrow worlds and fat ones, and worlds from mostly flat to mostly
  mountainous.
- A process earns its place by a result a reader can see on the map. A process that moves
  a few percent of a field does not.
- A weak result is fixed in the process that makes it. It is not excused by another
  world, capped, clipped afterwards, filtered in publication or deleted after
  publication.
- Relief is improved by extending and refining what is implemented until it is useful.
  It is not rebuilt, restarted or replaced, and no parallel replacement modules are
  written beside the existing ones (2026-11-05).
- A fix follows from the scale rules ([ADR 0005](../adr/0005-scale-contract.md)) and the
  processes. A change that mends one symptom on one map and breaks the rest is not a fix.
- Code that exists, a number that moved and an interface in place do not show that a
  mechanism works. A test on constructed inputs shows the rule does what it says. The map
  shows whether the goal is met. A run without the mechanism shows whether the mechanism
  is the cause.
- Accepting how a map looks does not establish why it looks that way. The world maps
  that were accepted as good enough do not show that magic leaves lasting rock, that a
  region inherits its parent's structure, or that the forms seen have the causes claimed
  for them.

## Relief and geology

The generation guide ("Rock and relief", "Physical kernel and atlas adapter") describes
the rock column, plate travel, belts and their thrust sheets, roots, relaxation, wear,
deposition and lava.
[ADR 0010](../adr/0010-processes-and-materials-meet-through-modes.md),
[ADR 0011](../adr/0011-processes-couple-through-keys-and-a-ledger.md) and
[ADR 0013](../adr/0013-plates-travel-far-apart-from-strength.md) record the decisions.

### What the map must show

- World and Region terrain show structure: valleys and divides, parallel ridges, fault
  blocks, interior ranges, basins beside ranges, broad raised regions and varied rock,
  magic's rock included. No step declares that end state.
- Relief has direction at small scale. Within a few cells the land differs along a belt
  and across it. A world whose every range is one ridge type, up and slightly less up,
  fails this.
- A default world has major oceans between distinct large landmasses, and broad, fairly
  flat interiors of plain, forest and desert beside rugged ranges. It reads as a whole
  globe of continents and oceans, not as chains of land around shrunken continents.
- Settings span worlds from mostly flat to mostly mountainous. The look v1 reached sits
  near the mountainous end.
- Epochs mix the world. The first epoch's geology, climate and life are carried, mixed
  and worn until they are old structure that is barely seen. Later, weaker epochs make
  the features of the present. A feature formed at an edge ends up inland, and the
  reverse.
- Remnants of this kind are wanted, as illustrations and never as shapes to draw: closed
  sea floor and marine beds stranded on land, salt plains, worn collisions that become
  escarpments and steppes.
- Not every old mountain has to disappear. Old uplands that survive beside younger ranges
  are a valid result.
- On a Region or City map, relief becomes more defined from the rock column and history
  under each parent cell ([ADR 0005](../adr/0005-scale-contract.md),
  [ADR 0008](../adr/0008-regional-refinement-is-conditioned-amplification.md)). It does
  not replay tectonic epochs, stamp templates, add an epoch of erosion or burial, or try
  to recover a landscape from before erosion. v1 never built this refinement of
  elevation.
- The physical history a map keeps records changes that happened. Recording it, or
  refining a map, is not a new event.
- A City defect whose cause is relief is a geology defect. It is recorded and left for
  relief work. The building-slope rule is not loosened to get round it.

### What went wrong and why

- **Little of the design was built.** The relief design was sound. It failed on the map
  because small changes and interfaces with stand-in implementations were reported as
  done.
- **One ridge type.** When relief is drawn from a bell-shaped profile across a belt and
  the deformation front advances with the epoch counter, every range is one smooth ridge
  and ridges ride outward with the front. The remedy is the thrust-sheet belt the guide
  describes: a cell joins a sheet when the front reaches it, keeps its sheet and fault
  segment as the crust carries it, and shortening advances the front, so ridges rise
  where they stand. This was shown on a belt test and a replay. Its effect on a whole
  world was never verified.
- **Mountain building faded over passes.** The relief a pass wrote fell to about an
  eighth of the first pass's. The causes lay in the root reserves, the share of building
  that reaches the surface, and the pass count and strength of the default epochs. After
  the remedy, later passes still raise ranges at active boundaries, quiet ranges hold and
  plains lie between. A run without surface building in later passes loses much of the
  high ground, so the mechanism is shown by its removal.
- **Rock did not limit cutting.** Processes turned one resistance number into hardness
  each in its own way. The remedy is the rock catalogue, the ground owner and the wear
  modes of ADR 0010. The check: on the same river power, hard rock is cut clearly less
  than soft, and a run with all rock equally hard looks different.
- **Rock was speckled and formed no bodies.** Rock kinds lay scattered cell by cell. The
  remedy makes rock bodies from burial, heat, structural uplift to the surface and the
  shells of arcs, so neighbours with one history stay alike. The speckle went. Not met:
  rock does not visibly steer rivers at world scale.
- **Rock kinds did not move with the plates.** Fixed with the rock column's transport.
- **Rock column depth.** A column holds eight layers. Measured on a draft world: few
  columns ever fold layers together, the rock that folding loses lies kilometres deep,
  wear usually strips a couple of hundred metres, and almost no land uses the full
  column. Sixteen layers give the same surface over a short history and differ by about
  one percent over a long one; four layers differ a little more. The count stays at
  eight, is one setting, and every run reports its folds.
- **Erosion does not concentrate.** River, hillslope and ice changes were meant to make
  valleys and divides appear. An audit found no measurable effect. The record does not
  say which change the audit measured. Not remedied.
- **No interior ranges.** When the reactivation of old seams is one number on the seam,
  nothing builds a range inside a plate. The remedy loads a plate in the directions of its
  active contacts, lets a deformation front travel and deforms the shared ground. Maps
  then show distinct rocky systems and narrow ridges beside broader highland. Very long,
  thin, mature interior belts are not shown. Terrain that landmark maintenance holds up
  does not count as evidence.
- **Basins did not come from mountain weight.** The remedy lets standing material bend
  its support and lets connected sediment settle in the lows that result. A map shows a
  basin between different highlands. The run without the mechanism was not made; a review
  of the code path and real sections stood in for it.
- **No broad raised regions.** With fixed ceilings on root crust and no sideways flow of
  over-thick crust, no broad raised region forms. The remedy relaxes roots whether or not
  mountains are being built, and prescribed plateau shoulders are removed. The result
  shows broad against local relief. It does not show a Tibet.
- **Old ground did not fade.** First-epoch mountains still stood at several kilometres at
  the end of a history. A one-range test on a small field found three things. Granite
  wore about a tenth as fast as ordinary rock though it is about two and a half times as
  strong, probably because streams counted strength twice (suspected; the guide now
  states that strength counts once). More than half of the old mountain surface was magic
  rock (measured). Nothing collapsed piled rock, so wide ranges barely fell (measured).
  The remedy is a relaxation that answers the full load of crust and surface rock and
  runs with no tectonic forcing. First-epoch height is carried as an average over an
  area, so it cannot follow one old mountain.
- **Volcanic rock could not inherit or change terrain.** A cone built as a radial slope
  with an apron cannot send lava down existing valleys, keep a resistant cap, and let
  later wear turn the valley into a ridge. The remedy routes lava by its head, yield and
  cooling and lays it through the ground owner. Maps show younger basalt over older
  ground and in a cut that ice once filled. An inverted ridge is not claimed.
- **Sedimentary bands blur.** Repeated coarse remapping of moving crust blends the
  contacts between beds (stated cause, no measurement). Clean repeated bands and
  escarpments that retreat by themselves are not shown. Backlog entry 32 holds the costly
  remedies.
- **Scattered chains around shrunken continents.** Land read as chains round small
  continents, and the largest landmass shrank over a history. The causes: collisions
  piled rock where no convergence happened, and remapping lost continental and oceanic
  area. Found and fixed. Assembly and break-up across the whole globe, and an old belt
  torn apart by a new ocean, are not proven on a map.
- **Plates did not reorganize.** When fault lines exist only between a fixed set of
  province points, a merged plate gets no new outline. The port had also lost plate
  travel as a share of world size; ADR 0013 records the three ways that happened and the
  flat, static worlds each one gave. The same loss later made the default world low,
  quiet plains. All of it is fixed in code.
- **Slope reads gentler on a coarser lattice.** Slope is the difference between
  neighbouring cells, so every reader of slope sees gentler ground when cells are larger
  (inferred from code). Not remedied.
- **Rock boundaries are triangles at Draft detail.** No cause is recorded.
- **A City map cut into strips by relief.** On one City map (Vila) relief divides the
  built ground into strips and separated pockets that do not read as districts. The
  record states relief as the cause and cites no measurement. It waits for elevation
  refinement.

An audit of the remaining limits in mountain building ended as follows.

| Limit the audit named                          | What became of it                   |
| ---------------------------------------------- | ----------------------------------- |
| A fixed reach for a belt                       | Fronts stop by force and material   |
| Stripping stand-ins with no ledger entry       | Removed                             |
| A floor under dissection                       | Removed                             |
| Rift and trench depth saturate                 | Kept as a stated approximation      |
| The coastal landing share is a setting         | Kept: a finite share, then filling  |
| Caldera chance and depth per pass              | Removed with random caldera carving |
| Prominence controls dead on convergent belts   | Removed                             |
| Load response to ice and sediment looked wrong | Slope and ice load corrected        |
| Shape shoulders and alternating blocks         | Removed                             |

Approaches tried or proposed and rejected:

- Widening thrust sheets so repeated structure shows at Draft detail. If Draft cannot
  show it, judge on a finer detail.
- Another reactivation that is one number on a seam.
- A foreland basin placed by itself. Basins come from load.
- Prescribed plateau shoulders, a volcano shape preset, and a caldera chance with no
  mechanism behind it.
- A drawn cliff, or a maintained landmark, standing in for an escarpment that should
  emerge.
- An Earth sea-level figure as a target or a cap.
- For the ground owner: replay from recorded events, a new storage platform, and adapters
  between pairs of processes.
- For Region maps: synthetic rock columns laid over the parent's, fitting to parent
  heights, a list of channels allowed to refine, and repeated parent-height constraints
  (ADR 0008 records the removal).
- Tuning how a map looks to one seed.

### Settled but not built

- **One ocean plate by default.** One plate is ocean by default, the choice is a setting,
  and land is concentrated on the other plates. The record does not say this was built.
  The guide describes what is built: each continent starts on its own plate with ocean
  around it, and ocean plates take the rest.
- **A continent torn apart by a new ocean.** Continents collide early enough that a later
  ocean tears an old belt in two. Backlog entry 30 holds it.
- **Seams that sag into basins.** The guide describes seams near a rift thinning and
  sagging. The record never shows it on a map.
- **A mostly flat world.** Normal and mountainous worlds were accepted. A mostly flat
  world was never shown.
- **Refinement of elevation.** Three v1 process groups were to own it: tectonics,
  erosion and real-scale local terrain. The intent recorded for them: a finer map reveals
  structure from the rock and the fractures it inherits; transport and the change of rock
  stay separate causes; catchments connect, and material leaves and enters across the
  map's edge instead of closing to zero; nothing is denuded or matured a second time.

### How the generator does it

Three things the guide does not state:

- **Order inside a pass.** Plate motion runs mountain building, slope failure and support
  inside itself. A physical epoch and a regional round order ice, river cutting and
  sediment differently. A refined map runs three rounds of development, each standing for
  a shorter span than the one before. Backlog entry 37 records this arrangement and where
  the repository history holds it.
- **A refined map's start.** It copies the parent's fields onto its own cells, smooths
  the steps at parent-cell edges and then runs the processes. The smoothing width is tied
  to the parent's cell size, which makes it costly on a map smaller than one parent cell
  (see [Speed and memory](#speed-and-memory)).
- **How relief was measured.** Each world run reported rock bodies by kind and family at
  the surface and at shallow depth, with their shape and their alignment to belts. Probes
  compared each pass's pattern with the ground it landed on and measured ridge spacing,
  cut depth by rock, how often neighbouring rock matched, and seams. Removal runs
  repeated a history with one mechanism switched off. A replay of physical processes
  alone leaves out the magic and life that act in a full history, so it explains a cause
  and does not judge a world.

## Water, rivers and lakes

[ADR 0014](../adr/0014-water-is-a-column-and-a-lasting-network.md) decides that water is
one owned column on every cell and a river network that lasts. The guide describes
regional drainage, river-mouth deposition and how river lines are drawn ("River
centrelines").

### What the map must show

- Rivers reach the sea. A river ends in a lake only in dry country; in humid country the
  lake overflows and the river goes on. Rivers are long and winding, with lakes along
  their courses. They are not highlights on the relief.
- The geography comes from named processes, not from drawn outcomes: lowland flooding and
  deposition that lead to meandering, drainage that elevation alone does not decide, and
  glaciation and river flow following one another.
- An Earth-sized, full-latitude example world ships with the product, so continents hold
  rivers that cross them. Backlog entry 27 says where such rivers run.
- Rivers follow the country. A refined map does not show rivers everywhere whatever the
  climate.
- This is a static map builder. Seasonal rivers, drying reaches and course changes are
  not features of the map (2026-11-13). ADR 0014's monthly profiles and seasonal status
  are internal mechanism.
- No quota or cap sets how many rivers a map has, and no threshold is tuned to a count.
- Sediment settles at river mouths. The guide describes the process.
- There is one definition of a river, the water owner's. Publication does not make or
  regroup one.
- On a finer map, rivers keep their identities, courses, catchments, supply and outlets,
  and gain channel, floodplain and delta detail. Water that enters at the edge is the
  parent river's. There are no invented streams everywhere, no channels one cell long and
  no mouths cut off from the sea.

### What real rivers look like

Research done for the river work, kept as reference:

- Basins gather into trunks. The longest stream grows a little faster than the square
  root of its basin's area, so large basins are long, trunks run far, often along a range
  or a coast before they break through, and a few mouths drain most of a coast. The coast
  between them carries short streams.
- Pattern follows slope and room. Steep, confined channels are nearly straight and follow
  their valley. On gentle ground with room, a river meanders, and its path is commonly
  one and a half times the straight distance or more. Steep reaches heavy with sediment
  braid.
- Bends scale with the river. A meander's wavelength is about eleven channel widths and
  its bend radius two to three. Width grows roughly with the square root of discharge, so
  a larger river makes larger bends.
- Valleys widen downstream, from V-shaped headwaters to a floodplain many channel widths
  across between valley walls.
- Lakes lie along courses: ribbon lakes in glacial troughs behind rock bars and moraines,
  lakes dammed by landslides and fans, long lakes in basins beside faults, and oxbows
  left by cut-off bends. A lake in a humid country overflows and its river goes on. A
  river ends in a lake or a salt flat only where evaporation exceeds inflow.

### What went wrong and why

**Rivers on a refined Region map.** The causes below were found on one coastal region of
one draft world, by reading the code and measuring the result. On that map no channel
cell drained into the sea, a typical river was about twenty kilometres long, river paths
were within a few percent of straight lines, and nine lakes were published.

- **Rivers end inland at lakes.** When a captured lake or a closed basin of the parent is
  a root of the drainage network, water that reaches it stops, and nothing carries the
  lake's overflow onward. Every river that feeds a lake ends there and the lake reads as
  a pond at a river's tip. Proven.
- **Rivers stop beside the sea.** When every shore cell is a root, no channel cell drains
  into an ocean cell, so a drawn river ends one cell inland. Proven. A second cause is
  suspected and untested: a finer map publishes only the significant reaches of a course,
  and the network's outlets do not follow the coast as it develops. After the first
  remedies, drawn rivers still stopped short of the shore in every case seen, large
  trunks included. Not recorded as fixed.
- **Few long rivers and empty lowlands.** When every land cell beside the sea is a root
  at sea level and the network is a least-cost tree to the nearest root, a coastal plain
  drains as many short parallel strips straight to the shore. It does not gather into a
  few trunks that run along the plain to a mouth. The size a channel needed to count also
  doubled on flat ground, so a lowland strip rarely counted. Proven.
- **Straight rivers and a comb of parallel grooves.** A least-cost path over a nearly
  even cost field is a straight line. A term that follows the rock's grain makes mountain
  channels straight along strike, which is the comb seen in the relief. Nothing bends a
  channel inside its valley: there is no floodplain and no meander, and the drawn line
  follows cell centres. Proven. After the remedies, range flanks still drain by close
  parallel valleys, long straight tributaries still cross smooth uplands, and one thick
  straight river in a screenshot was never explained.
- **Rivers read as relief highlights.** When the land beside every channel rises at the
  full hillslope gradient from the bank, each channel is a V-cut crevice whatever its
  size. Real valleys widen with discharge into flat floors. Proven. After the remedy,
  valley incision is still weak.
- **Few lakes.** Lakes came only from the parent's lakes and from hollows that were kept.
  No process made lakes along courses. After the remedies, glaciated regions hold many
  lakes and lakes along unglaciated courses stay rare.

The remedies recorded for these: parent rivers that carve the valleys a region inherits;
the world's erosion run at the map's scale; hillslope steps; meander migration; and,
later, lakes set by a water budget with routing and river ownership shared with the world
(ADR 0014). A review after the first of them found the maps slightly better, with none of
these features near done, and left open whether the approach was right.

**Rivers everywhere.** Refinement produces rivers in every country, wet or dry. The cause
is not established. The water rework of ADR 0014 is in place and did not settle it:
finishing the architecture was a precondition, and passing tests did not show the
outcome. Three kinds of evidence misled the work. Pictures of the parent hid its rivers
and lakes. "Wetter" and "drier" labels were relative, so they did not show that a country
was dry. Rivers drawn at equal width did not show discharge. Drying, water loss and course
changes were ideas for finding the cause, not features to build.

**River-mouth deposition went missing.** The water rework removed the settling of
sediment at river mouths, and it was asked back. The restoration was recorded as in
progress; the guide describes the process as present. Delivered sediment settles on the
seabed by wave and current, with its material history and cargo, and the rest joins the
sea's load.

**Rivers carried from a parent map.**

- A child's share of a river is measured against the world river's line, so refining a
  region a second time reads positions wrongly (suspected; not built or tested).
- A followed river stops at a lake cell that has no onward flow target, so the stretch
  below the lake may lose the parent's identity (suspected; not measured).
- One long parent river continued as three cells on a region. Never explained.
- The share of a parent's river that a child holds is mapped roughly from its line.
  Position along the river counts cells while the share counts length. The rules for
  which rivers matter sit outside the river's own catalogue entry. Proven by code
  reading.

**Lakes.**

- Lakes are crag-shaped, not rounded, and rivers run along lake shores. No cause is
  recorded.
- A lake's outline steps along cells where the outline of its member cells is tighter
  than the contour at its water level. Proven by code reading. Not remedied.
- Lakes under ice are described under [Climate, ice and life](#climate-ice-and-life).

**Drawn lines.**

- A line through the centres of triangle cells zigzags with a period of one cell, because
  the cells alternate between two offset rows. Smoothing turns the zigzag into an even
  sine wave without removing it. River drawing cancels the zigzag except on cells next to
  sea or lake, on water cells and on a river's first cell. The record attributes the wavy
  rivers on the reviewed maps to land that false lakes under ice had turned into water
  cells, with no check on a map. A second cause is suspected only: the meander model
  gives one bend length to a whole stretch. The road half of this defect is in
  [people and refinement](people-and-refinement.md).
- One large Draft world fails natively in its river step, with a geometry that collapses
  at its declared precision. The same world generates in the browser. Not investigated.

Approaches tried or proposed and rejected:

- A river design that drew meanders, chose mouths and laid valley floors. It constructed
  outcomes and named no missing process.
- Mending rivers in publication. Rivers follow from the drainage network and the land;
  the cause is fixed there.
- A least-cost tree to the nearest shore as the drainage rule. It is the cause of the
  short straight rivers above. By the last record of that work, one least-cost pass still
  organizes a region's first drainage; by the fundamental rule that is a constructed
  step.
- Seasonal rivers, drying and course changes as requirements.
- A threshold or quota tuned to a wanted number of rivers.

### Settled but not built

- **Very long rivers in tectonic lows.** Major rivers occupy the long lows that tectonics
  makes and cut through ranges where they cross. Backlog entry 27 holds the design.
- **Lakes along courses.** The research above lists how real ones form. No design exists.
- **Smoothing at mouths and sources.** River drawing covers the cells it skips, and the
  size of meander bends is checked on a real map.
- **Finding why refinement makes rivers everywhere.** Trace, in order: what is captured
  from the parent, the named courses a child inherits, the small-channel quantities it
  inherits, the water that falls on the map and enters it, the size at which gathered
  water counts as a river on this map, and what is drawn. Then test whether climate
  inputs, stores, bed loss and the places water ends explain it. Then choose the simplest
  repair the evidence supports, and check it on independent and nested maps. No missing
  physical process is presumed.

### How the generator does it

- **Meander migration.** A reach on a gentle floor moves across it by its own curvature
  and the curvature upstream, with cut-offs at necks and chutes. Width follows discharge.
  A confined reach keeps the valley's line. The oxbows that cut-offs leave are not
  published.
- **Hillslope steps.** A step between two cells rises over one hillslope's length, not
  over the cell's width, so a valley side is not as wide as a cell.
- **First drainage on a refined map.** By the last record of that work, one least-cost pass
  over the captured terrain, rock and waters organizes the detail once. It runs no hidden
  history of uplift and erosion. After it, drainage uses the shared conditioning, lakes,
  routing and river ownership that ADR 0008 and ADR 0014 describe. An earlier record of
  the same work says drainage is grown by erosion in place of shortest paths.

## Coasts and the map edge

[ADR 0003](../adr/0003-frontend-session.md) and the guide state that a map has no
outside. ADR 0008 describes the compact frame of a region that crosses the world's seam.
ADR 0013 makes indented coasts and several continents the default.

### What the map must show

- The edge of a map is handled in the lattice and the map's own representation, and
  nowhere else. No process, detector, travel rule, capture step or publisher tests
  whether a cell is inside the map.
- Amounts do not have to close inside a map. Sediment, water and magic stock cross the
  edge.
- On a finer map a coast inherits the real water, land and outside coast of its parent.
  No ocean appears at a map edge because the map ends there. Named coasts and links
  between seas persist.

### What went wrong and why

- **A region at the world's edge failed to refine.** When the cell that hands rock on to
  a child is found by a different rule from the one that samples the child's material,
  rock can arrive at a cell with no bed to hold it, and the map fails. The remedy finds
  both by one rule. The cause was stated with the fix, not measured.
- **A strip of cells beyond the map.** A refined map's lattice carried a strip of cells
  beyond its footprint. They were ordinary cells, told apart only by a mask, and every
  loop over all cells treated them as map. The code made up for it with dozens of mask
  checks while hundreds of loops still visited every cell. Proven by code reading. The
  remedy: the lattice numbers only the map's cells, and a separate boundary support holds
  read-only values for the numerical edge. Crust that arrives across the edge is booked
  as inflow, not as ground the edge cell kept. What this does to water outlets, arriving
  crust and smoothing at the edge was never looked at on a generated map. The towns and
  roads the strip produced are in [people and refinement](people-and-refinement.md).
- **A region across the world's seam.** The frame's compact bounds were computed and then
  thrown away, and the fields were laid out over the raw bounding box of the split
  footprint, so cell spacing followed the empty gap in the chart. Proven and fixed. A
  shared support reference also stops a smaller frame from lifting the seabed.
- **Blocky notches in coasts.** No cause is recorded.
- **Terrain settings changed coasts and islands.** Fixed and checked by eye. The record
  holds no cause.
- **Straight strips of land across sea.** See landmark maintenance under
  [Places and landmarks](#places-and-landmarks).

Rejected: locking a child's boundary to its parent, and numerical agreement with the
parent at the edge.

## Climate, ice and life

The guide describes the latitude climate, ice by mass balance, and living cover ("Ecology
and organic geology"). "Life" here is cover and its disturbance, not the range of species.

### What the map must show

- Dry belts are not even bands round the world. Mountains and storms break them.
- Ice margins follow the ice, not the outlines of parent cells.
- Ice leaves the land readable. The product contract states the topographic rule.
- A refined map shows varied vegetation. Cutting by rivers does not leave it bare.
- On a finer map, climate responds to the finer relief. Landforms are classified from the
  relief that is there, and classification fabricates no geology. Ice keeps the evidence
  of former and present ice apart and adds no glaciation. Life shows finer present
  differences of habitat without replaying growth, die-off or burial.

### What went wrong and why

- **Block-shaped ice margins on refined maps.** Status flags overrode the present
  thickness of ice, so ice cover followed parent-cell rectangles. Proven and fixed: one
  shared rule reads present thickness. Rejected on the way: smoothing the margin for
  looks, and assuming another seam defect.
- **Ice fields that hid everything.** Pale areas over land hid contours and terrain. The
  first reading blamed the topographic style. The corrected reading: the areas were
  lakes. Lake detection filled hollows in the rock bed and never read the ice above them.
  Ice may cut below the water level under thick ice, which carves closed basins, and the
  lake step flooded those. Lake cells kept a thin ice cover, which gave the mottle. Both
  readings come from code. The remedy: water ponds only where the ice would float, and
  ice tints the terrain so colour, shading and contours stay visible. Not seen on a
  generated map.
- **Sea level fell far in a cold age.** In a replay of physical processes alone, the sea
  dropped by more than a kilometre and the present brought little of it back. The cause:
  the advance of ice mass was applied twice. The remedy: later steps refresh ice flow
  without adding time, grounded ice always loads its support, and the ocean is read again
  after ice mass changes. The fall then stays within a few hundred metres. The large fall
  was never shown in a full history. No Earth figure was adopted as a target.
- **Dry belts too even.** Fixed and checked by eye. The record holds no cause.
- **River cutting outruns plant recovery.** On a refined map repeated cutting strips soil
  and forest faster than the shortened recovery of plants restores them, and the map
  shows little variation in vegetation. Measured on one refinement. The history the map
  inherits is correct. Not remedied.
- **Unclear glacial evidence.** Rivers drawn across ice are ambiguous. Glacial deposits
  are kept after a thaw, but moraine ridges are not recognizable at Draft detail. No
  cause is recorded.
- **Negative precipitation.** A run of Standard worlds turned it up. It was fixed in work
  whose record is not held here.

## Magic on the land

[ADR 0004](../adr/0004-coupling-through-each-systems-medium.md) and
[ADR 0007](../adr/0007-magic-systems-are-materials.md) decide how the seven systems act.
The guide describes their place in the epoch sequence and how each alters rock through
the ground owner. It also states the acceptance: an early magical process leaves a trace
that a later map shows after the process stops. Systems never net against each other on
one number.

- **What was shown.** Three draft histories, each continued without magic, showed every
  system leaving exposed rock of its own. Salt's was one small outcrop of lake residue.
  This was judged by review and by tests. The world maps were accepted afterwards with
  magic's lasting rock named as work not finished.
- **Magic rock on old mountains.** In the small-field test of old mountains, more than
  half the surface was magic rock. The record draws no conclusion from it.
- **Two systems have no landmark to inject.** Hallowed and Veil have no origin that a
  landmark can place (ADR 0006).
- **On a finer map** magic shows through the media and stocks the map inherits. No new
  source appears, and no source is made from a class or a label.
- **Magic working channels are published.** A Region map publishes several hundred raster
  layers that are magic working channels. Publishing only the layers a map uses is open
  work ([backlog](../backlog.md) entry 90).

## Places and landmarks

[ADR 0006](../adr/0006-landmarks-are-injected-causes.md) decides major landmarks.
[ADR 0005](../adr/0005-scale-contract.md) decides what a map realizes, holds latent or
leaves absent. The guide describes named relief, significance at each scale and how
landmarks are sited and maintained.
[ADR 0012](../adr/0012-people-live-on-the-lands-layers.md) and
[ADR 0019](../adr/0019-authored-maps.md) state that the catalogue publishes places and
that every kind in it can be placed by hand. How a child map relates to its parent is in
[people and refinement](people-and-refinement.md): major landmarks appear and roughly
agree, and nothing is fitted to the parent.

### What the map must show

- Each kind of place has one definition. It is defined, published and applied through
  its catalogue entry, and the generator holds no second definition.
- Each effect a place has on the land has one writer and is applied once.
- A write that belongs to one place moves into that place's entry. A process that acts
  on the whole field stays a process, and the entry says it does not apply.
- A kind that moves into the catalogue loses its old publisher in the same change.
  Nothing bridges the old publisher to the new one.
- A concept the catalogue lacks becomes a slot in its contract, not a helper beside it.
- A place records its host (a river, a ridge, a range) when it is placed. Links are not
  rebuilt later from positions, and the order in which layers publish does not change
  them.
- Each kind has a real size and a scale at which it resolves into the actual thing. On a
  coarser map a record means something else: a fall somewhere in this cell, or a series
  of falls. One record can stand for several things. Sizes are roughly real with a very
  long tail. A symbol claims no size and no precision.
- A waterfall is a steep drop. Where one stands it shapes the river's profile: a step, a
  lip and a plunge. Its place comes from that profile. Falls do not stand on reaches that
  only slope, at even spacing, or off any river.
- A valley is a landform with a floor and walls. It is not a trace of its river.
- A mountain range publishes peaks in keeping with its size. A whole range with two peaks
  fails this.
- Works of people smaller than a cell do not appear as places on a World map or a first
  Region map. The guide and ADR 0005 say how farm country shows.
- The numbers and effects in catalogue entries are first estimates. They are tuned from
  how the map looks.
- A landmark's site and form come from the rock, water, life and people that support it.
  A landmark is not stamped on ground that does not support it, and one is not erased
  because a map's frame changed.

### What went wrong and why

- **Places had two definitions.** A separate publisher stood beside the place function,
  so each place was defined twice. The remedy as far as it went: one contract and engine;
  every kind's entry in the new shape; the old publishers of named landforms, peaks,
  valleys, living cover, lakes, rule places and waterfalls retired; significance tests
  and causes moved into the entries; places drawn by a stored importance. Not moved:
  ranges, ridges and the other area kinds.
- **Waterfalls everywhere.** Falls stood all over the map, many off any river, at nearly
  even spacing, on reaches that only slope. Falls came from a step test on the river
  profile. Their origin rule was lopsided: one origin, the great drop, took most falls on
  a region, and two others, ledge and portage, fired rarely or never. Why falls stood off
  rivers was studied in work whose record is not held here. The old waterfall classifier
  is retired and origins and forms are on the contract. The budget design below is not
  started.
- **A carried fall with no drop.** A fall carried to a finer map stood at the end of its
  river with a drop of nothing, where the parent recorded tens of metres. The step only
  lowers the bed below the lip, and at a river's end there is no bed below (stated from
  one record; not tested).
- **Valleys are the rivers.** Published valleys trace river lines almost exactly. No
  cause is recorded.
- **A range with two peaks.** The cause is not in the record. The peak model was rebuilt
  with causes, forms and one name. Left open: carried peaks with no origin; forms that
  look stamped; peaks made by towns and late publication on a World map never checked on
  a map; names that keep the word "Peak" on carried records.
- **Carried places can fail to resolve.** The contract allows an outcome in which a
  carried place is not realized, and a search for its counterpart can come back empty.
  About thirty entries still ask to drop a place, and the carry step ignores the request.
  Proven by code reading. A rule that can answer "absent" has the wrong shape
  ([ADR 0009](../adr/0009-named-entities-persist-and-cells-are-shares.md)). The work was
  parked.
- **Gorges stay put when their river moves.** A gorge is a line, so the carry step leaves
  it unmoved. One gorge stood on a cell with no channel (one observation).
- **Relations and slots that do nothing.** The relations "needs", "excludes", "contains"
  and "pairs with" are declared and never read. An importance value is calculated that
  nothing reads. Slots for variety, naming term, the landform a place is recognized by,
  origins and appearance are unwritten on most kinds. A town that takes a name leaves
  the old name in the labels of other records.
- **Landmark maintenance raised land across sea.** On one world a thin straight strip of
  land crossed open sea. On a sampled cell with no continental crust, nearly all the
  surface rock had been added by landmark maintenance. Suspected cause: maintenance
  applied along the path a carried landmark took. The trace was not done.
- **Whole-map crowding.** Recorded as open, with no detail and no cause.
- **The cost of publishing everything was assumed.** That every place can be published
  with a stored importance, at a cost the catalogue and the drawn layer can bear, was
  never measured.

Approaches tried or proposed and rejected:

- Bridging old publishers to the catalogue.
- Filters after generation, and deleting places after publication.
- An outcome that drops a place.
- Rebuilding a place's link to its host from positions.
- Code built round the old records of a saved world.
- Keeping separate publishers for layers that are not place kinds. A later decision moves
  the area kinds onto the contract.

### Settled but not built

- **Falls from a whole-cell budget.** A river cell that drops a hundred metres over twenty
  kilometres may be flat with one drop of a hundred metres. The cell's whole drop is its
  budget, and rock and chance decide how it is spent: as an even slope or as steep drops.
  Falls come from that spending. It replaces the step test and needs the rock catalogue.
- **What a coarse record means, per kind.** The requirement above stands. The per-kind
  decisions were never written. Every entry does state a true size and a short account
  (see below).
- **Ranges and ridges as area entries.** A range and a ridge become area entries with
  lineage and hosting. Peaks and passes stand on them and record the link when placed. A
  ridge may need a crest line inside its area.
- **The other area kinds.** Living cover, lake, wetland, valley, plateau, fjord, bay,
  area-shaped magic kinds, ocean, fault, road, lane, political region, and a realm as one
  area with extents for sovereignty, control and claim. Each retires its old publisher in
  the same change.
- **Carried places that always resolve.** Every carried kind resolves to a real place,
  including two places that would collapse into one and a place left where it was. Under
  the parent-child rule this is owed for major landmarks only.
- **Places that follow their host.** River lineage, and falls and mouths that follow
  their river, are built, on thin evidence: one fall and two mouths. The general
  interface is recorded as proposed and not built. Gorges and second-level refinement
  are not covered.
- **Relations that act.** Each relation is turned on when its kind is worked, or deleted.
- **Peak forms from local erosion**, in place of forms that look stamped. An idea, not a
  design.
- **A fall that shapes its profile, and a valley as a landform.** Requirements with no
  mechanism written beyond the budget design.

### How the generator does it

- **The entry contract.** An entry states a kind's publication role, a stored importance,
  its magic targets, how each carrier moves it, its links to hosts and its costs. Three
  engines read the entries: one publishes, one applies effects, one works out costs.
  Hallowed places have entries. The viewer filters places by stored importance and view.
- **Rivers as areas.** A river is on the area contract with lineage, so a place on it can
  name it as host.
- **True size and account.** Every entry states a true size and a short account. A place
  drawn as a point takes a reference size with a least, a typical and a largest value and
  a long tail, or its own facts: a summit's prominence, a crossing's river width, a
  settlement's people. A place drawn from its cells takes the extent they cover. A kind
  with no body says why. One record is one place, except falls.
- **Landmarks.** ADR 0006 and the guide describe siting, injected causes and the
  maintained signature.

## Real-scale ground and underground

[ADR 0016](../adr/0016-real-scale-maps.md) decides real-scale maps: hexes built from the
shared triangles, land that is generated, and a parent that supplies starting conditions
only. The real-scale map kinds, their drawing and their tools are in
[maps, authoring and platform](maps-authoring-and-platform.md). Generated streets, plots
and fields are in [settlements and cities](settlements-and-cities.md).

### What the map must show

- Land is generated for every real-scale kind except a building's floors.
- Things are their real size. A forest map at coarse hexes and a glen at the finest read
  as real places: streams with banks, clearings, trails, and named places at a plausible
  size.
- A cave under soluble rock reads as dissolved passages. Under other rock it reads as
  fissures or lava tubes. Entrances sit on the ground map.
- Detailed features relate to the land, water and occupation round them. Nothing floats,
  overlaps or is fabricated.

No generated real-scale map was judged acceptable, and none was generated after most of
the fixes below went in.

### What went wrong and why

- **The regional method does not fit.** A real-scale map runs the full sequence a Region
  runs. Three rounds of world-scale erosion and of people's effects on a map five
  kilometres across is the wrong model of how a glen or a river valley gets its shape.
  The trench, the straight rivers and the lakes below were symptoms of this, patched one
  at a time. This is the analysis's own reasoning; no measurement is cited.
- **Ground cover is broadly uniform.** Finished town maps show wide areas of one cover
  with little variation. No cause is recorded and none was looked for.
- **Flat blocks with straight walls.** Class values copied from the nearest parent cell
  put every contact on the parent's grid. Relief noise was sized to the parent's cell,
  which is larger than the whole map, and its strength jumped at those contacts. The
  first real-scale sequence also skipped the development rounds. Proven by code reading.
  The remedies: contacts are warped, relief varies at the map's own size at most, and the
  full regional sequence runs. The last is the choice judged wrong above.
- **A trench in place of a river.** Every cell of the inherited valley took the parent's
  full depth of cut, so the river became a flat-floored trench about a kilometre wide and
  well over a hundred metres deep, filled as a lake over a quarter of the map. Proven by
  code reading and by a picture of the stage where it first appears. The remedy tapers
  the cut from the course outward. On a map made after it the trench is a sloped valley
  that drains.
- **Rivers on the parent's straight legs.** Carried rivers were the parent's own
  geometry, straight between cells many kilometres apart. The remedy applies one smooth
  bend to the river network, the captured courses and, once, every captured record, so a
  town stays on its river. On a map made after it the river wanders. The parent's network
  of ways is not bent, so travel still uses straight lines while roads are drawn bent.
- **A town moved to the map's edge.** The bend was not anchored at the map's centre and
  carried a town more than a kilometre to the edge (stated; no basis cited). Anchored in
  code and not seen since.
- **A river that ended short of the map's edge.** No cause is recorded. A later fix clips
  a course after bending it, which may bear on it.
- **River widths as shares of the world.** A river's width came out as a share of the
  world's size whatever its bed. The scale every map measures by was built from the
  world, and generation did not know its map was real-scale. Proven by code reading. The
  remedy gives channels real widths.
- **Place rules as shares of the map.** Rules for which landforms count as places used
  shares of the map. They now use real sizes on real-scale maps.
- **Faults in what is carried.** Found by review and fixed: a carried place did not take
  its bent position; a record could be bent twice; a course outside the frame was clamped
  to the frame instead of dropped; a river junction made pools away from its own stretch;
  cave chambers ran past the frame.
- **Caves outside the map.** Caves read the lattice's margin beyond the frame, so caves
  and entrances were placed outside it. Proven and fixed.
- **No caves in soluble rock yet.** Only volcanic ground has produced caves on a map.
  Another map had none, because its ground holds no rock that forms caves (stated, not
  checked).
- **Job failures from slips in the code**, all fixed: rock beds and their cargo took
  different donors once contacts were warped; the cave step read a surface raster by
  lattice cell; and layers that exist only at real scale broke World generation.
- **A new map first shows flat parent pixels.** A real-scale map is first published
  cropped from its parent's rasters, one or two flat pixels, and stays that way for the
  minutes generation takes.
- **Every number is a first guess.** Sizes for places, how thin cover must be for rock to
  show, trail costs, the density of trees and stones, and how far a carried river wanders
  were never seen on a generated map.
- **A town with almost no buildings.** Main streets stopped at the trench, so a town of
  some twenty thousand people housed about a hundred buildings. The town and field
  defects are in [settlements and cities](settlements-and-cities.md).

**How the verification went wrong.** For a day, maps were generated and patched while
water, rock, trails, cover and three tool sets were not yet built, and each fix cost a
run of every system at once that took from minutes to most of an hour. The pictures came
from the raw data view: shaded rasters, every hex outlined, all layers on and no legend.
Code reviews ran without a map. They found real defects, and none of their fixes has been
seen on a map.

### Settled but not built

- **A ground method made for real scale.** It takes the parent's context as starting
  conditions, shapes relief at real size, adds water as lines with real widths, then
  cover, then people's features. It is an outline. The next step named is a short design
  that says what it keeps from the parent and which regional processes it reuses, if any.
- **A written target for each map kind.** What a good river map at coarse hexes, a
  village, a cave level and a glen at the finest hexes look like, with two or three
  published tabletop maps as references.
- **A check of seconds for each part**, which draws only that part's output on a simple
  made-up input.
- **Review pictures drawn as the map is presented**, with a legend, one run for each
  batch of fixes.
- **A lattice that subdivides the parent's triangles exactly**, as geometric alignment
  only. Not built: the lattice is centred on the frame.
- **Other generated clutter.** Generation scatters plants and stones. Whether it scatters
  other clutter is deferred.

### How the generator does it

ADR 0016 and the guide state the principles. The steps themselves are described nowhere
else. By the fundamental rule several are constructed: trails are least-cost walks, and
outcrops, pools and crossings cut a field at a level. They are recorded here for what
each puts on the map.

- **Ground.** Class values from the parent meet along warped contacts. Relief varies at
  the map's own size at most. Every class value of a child cell comes from one donor
  cell, so a rock bed and its cargo arrive together.
- **The inherited valley.** The parent's cut tapers from the course outward, so the
  valley has sloping sides and drains.
- **One bend.** One smooth bend, scaled to the parent's cell and anchored at the map's
  centre, is applied to the river network, the captured courses and, once at the start,
  every captured record. A course is bent and then clipped. A record wholly outside the
  map is removed.
- **Hex ground class.** A hex publishes the surface class that covers most of its
  triangles. A hex more than half rock reads as exposed rock.
- **Channels at real size.** Width grows with the square root of discharge, by a factor
  set by the rock family of the bed: loose beds are widest and igneous beds narrowest.
  Depth follows from discharge and width. Fords, bridges, trails, caves and river cutting
  read these widths.
- **Pools.** A pool is a place found on a drawn channel: where a short stretch is much
  flatter than its reach, at a confluence, and on the outside of a tight bend. Pools keep
  a few channel widths apart and are sized in channel widths.
- **Exposed rock and cliffs.** Triangles with thin loose cover or a steep slope join into
  outcrops. Long narrow bands that are steeper still become cliff lines with a height.
- **Trails.** Each settlement, cave entrance, spring, peak, waterfall, magic practice
  site, mine and outlying building walks by least cost to the nearest way or settlement.
  Cost rises with grade, tree cover, wetland and water. A laid trail is cheap to follow,
  so later trails join it.
- **Crossings.** Where a way meets a drawn channel with no bridge or ford near, shallow
  water gives a ford and deep water gives a bridge, on roads and streets only. A deep
  crossing on a track or trail gets nothing.
- **Cover.** On maps with small hexes, single trees, shrubs, boulders and reeds are
  scattered with a kept distance, from the shares each triangle holds, at long-tailed
  sizes from the catalogue. None stands on a way, on water or on a building.
- **Places at real size.** On a real-scale map the rules for a pass, ridge, valley,
  gorge, plateau, dome, cirque, moraine, lake, waterfall and peak use real sizes. Fjord,
  volcano, crater, exceptional ice and the length of a magical course stay relative to
  the map.
- **Map key.** Each place carries a sentence of what it is, its size and why it is here.
  A point place at least about a hex across publishes an outline of its size. Places are
  numbered in reading order, north to south and then west to east, and a panel lists
  number, name and account. Fords and bridges are not numbered.
- **Caves.** One process reads the map's own ground. Each land cell's host is the first
  bed within reach that its rock opens. Soluble rock dissolves along the routes of
  groundwater, so passages branch toward springs. Volcanic ground, and Fire's basalt,
  keep lava tubes down the surface flow. Fractured hard rock opens fissures. Fire's vein
  opens thermal passages. Greenwood's sinkhole ground dissolves whatever the rock.
  Chambers sit where passages meet and where fractures cross. Levels are bands of depth.
  An entrance is where a passage meets the ground. Each connected set of passages is one
  named cave.

## Speed and memory

[ADR 0017](../adr/0017-gis-native-storage-and-rust-native-data.md) records the storage
and data rewrite. Backlog entry 36 holds the hot paths that rewrite left. The harness and
its reports are in [docs/local-atlas.md](../local-atlas.md).

### What is asked

- Generation and publication allocate nothing and make no strings while they run. Memory
  is set aside at the start of a step: scratch arrays for work and preallocated vectors
  for everything else. This takes data structures made for the purpose.
- One module joins all final text after generation. Some strings are needed, and JSON
  suits records with no schema of their own (ADR 0017).
- Every part at this scale is a named software pattern. Data structures may change. The
  engine's architecture paradigms and their guard tests do not.
- The reference is the memory discipline of the-canonry-game. Only that discipline is
  taken from it; AGENTS.md rules out copying its processes.
- Results may change for speed. Numerical equivalence with the code before is not a goal.
  The build may stay broken through a large change, and nothing is patched to keep CI
  green on the way.
- Speed changes are structural and are made together. Timing each change before and
  after, a lineage of one change at a time, and byte-identical output are not required.
  Structural work is not put off in favour of small patches.
- Speed work on real-scale generation waits until those maps are worth having.

The kernel design below was written to these and is paused, with nothing started.

### Where the time and memory go

Read from code for the kernel design, after the storage rewrite:

- A band's data is shared and copied on the first write after a snapshot, so the first
  write copies the whole map.
- Carrying people with the crust snapshots every band of the people's layers, about
  forty, and then clears each, so each is copied in full. A new list is built for each
  read of the identity column, for each cell and for each transport target.
- Place effects copy an entry's list of places once when it declares and five more times
  for carriers. The cache of places is keyed by a string formatted on each lookup. The
  cache is emptied at the start and end of declaring, so every entry's places are found
  again over the whole map. Taking a key is a linear search, and each new key makes a
  change set the size of the map.
- A query answer is a new whole-map band each time, filled cell by cell through a map
  lookup and boxed responders. Results are kept as shared values made on each evaluation.
- Hot loops read bands one element at a time. Access to rock cargo hashes and allocates
  for each cell. Coastal erosion reads whole rock columns with their cargo for every
  cell.

Measured:

- On one large-city chain, three steps took about half of all generation time outside the
  town: place effects, water evolution and the river erosion of earlier ages. Water
  evolution, river erosion, coastal forcing and publication were not read for the design,
  and publication was not timed again after the rewrite.
- Six Standard worlds, generated one after another, each took more than an hour and
  several gigabytes of working memory. That was not judged adequate.
- Those runs turned up four faults, known here only by the titles of their repairs:
  negative precipitation, working bands that were replaced and not released, ground
  sections that could not be represented, and slope evaluation that worked again over
  ground faces that had not changed. Plate motion was then made cheaper (fixed velocity
  samples, one face lookup, a local adaptive step, traces resampled at cell scale) and so
  was publication (naming geometry prepared once, export projected page by page, one
  adjacency shared by eras and polities, sparse river floors, and the exhaustive audit of
  places made optional). No timings compare before and after.
- The naming step ran out of memory in three of five draft worlds, and the run went on
  without names. The remedy shares the buffering of multi-part geometry and scopes
  naming. A failed step now fails the job, as the guide states.
- One Region took five times as long as others, or more, on like settings. The cause is
  unknown.
- On a real-scale map every step took about a minute whatever it did. Nearly all the time
  was in one smoothing routine whose sweeps grow with the square of the smoothing width
  over the triangle size, and the width was tied to the parent's cell. Proven by a native
  profile. A shortcut applies when the width is at least the map's longer side. It does
  not apply to a map wider than the parent's cell: a map a few times larger took most of
  an hour, and its slowest steps took eight to ten times as long for about two and a half
  times the triangles (inferred to be the same cost; not profiled again).
- Each real-scale map publishes about nine hundred raster layers, which takes about a
  minute. Most, such as magic stocks for each epoch and the attributes of every rock
  layer, mean nothing on a map that small.
- A large real-scale map fails on submission in the browser and runs natively. Suspected
  from a native trace: the browser engine runs out of its memory limit. No change was
  kept.

### Settled but not built

The generator kernel. Everything here is a design on paper.

- **Three layers.** At the start of a job, catalogues are compiled: kinds, layers,
  channels, processes, causes and answer keys become small integer ids, with names kept
  as metadata. A kernel that has no standard library and no allocator holds each step's
  work for a round, over preallocated arrays; running out of capacity returns a typed
  error. A driver sizes each step's workspace during setup and calls the kernel for the
  rounds. After generation one join builds every id, name, label and attribute from keys
  of kind, id and seed.
- **A named pattern for each part.** Microkernel for the layers. Symbol table for
  catalogue compilation and the join. Structure-of-arrays for workspaces. Double buffer
  for per-cell bands. Object pool with generation counters for identities. Arena for
  per-step memory. Compressed sparse rows for lists of varying length. Sparse set with
  epoch stamps for visited sets. Bulk-synchronous steps for declared changes. A closed
  set of strategies, as an enumeration, for responders and causes.
- **Data structures.** Dense slices and swapping double buffers for per-cell values.
  Strided arrays for fixed-width records per cell. Offset tables filled in two passes for
  lists of varying length. Fixed-capacity vectors in which full is an error.
  Epoch-stamped sets for visited cells. Fixed-capacity heaps and bucket queues. A
  fixed-capacity open-addressing table for keyed lookup. Slots with generation handles
  for identities. An append arena, reduced per key at the step's end, for declared
  changes. Query answers written into a band the caller supplies.
- **Capacities.** Each step declares its capacities from the mesh size, the catalogue
  counts and the current record counts. A capacity bounds what is active, not everything
  ever made. Records that grow from round to round are sized as the current count plus
  the most one step can add, and grow only between steps. A step with no derivable bound
  needs redesign, not a buffer that grows.
- **Enforcement.** The ban holds by construction: the kernel cannot name a growable
  vector, a string, a box or a map. A list of lint bans on an ordinary crate is the
  fallback. Steps convert one at a time behind a guard test that lists unconverted steps
  and fails until the list is empty. During the move, kernel steps borrow the same bands
  as unconverted steps. A test counts allocations and requires none in a converted step's
  rounds after setup.
- **Order of conversion.** The crate and its guard. The structures and catalogue
  compilation. The spine: dense double-buffered bands, answers into supplied bands,
  causes as an enumeration, and the split of setup from rounds. Place effects and people.
  Water evolution and river erosion. The publication join. The other steps outside the
  town, in order of measured time. The town last.
- **Strings and JSON.** The design narrows the allowance for strings and JSON to
  catalogue compilation and the final join.
- **Not adopted.** State held as integer fixed-point with a ban on floats. The design
  says the project does not need deterministic reductions. It was written before the
  direction that every draw repeats, and it does not say how sums made in parallel stay
  the same from run to run.
- **Unverified assumptions.** The small maths library is precise enough for every
  process. The kernel builds for the browser engine. Every step has a derivable capacity
  bound.
- **Its inventory is of the old v1.** The design counts the steps of v1 as it stood
  before only completed processes were registered.

Two smaller designs:

- **Rock columns read without their cargo.** Coastal erosion, water evolution and the
  river erosion of earlier ages each need their own change to how they read a rock
  column: read the layers a process needs, and move cargo only where material moves
  (backlog entry 36).
- **Real-scale speed.** A general fix for the smoothing cost, and publication of only
  the raster layers a real-scale map uses. No mechanism is written beyond the shortcut.
