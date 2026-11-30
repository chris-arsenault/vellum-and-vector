# Maps, authoring and the platform

This file is the design foundation for the map itself and the tools round it: real-scale
map kinds and how they are drawn, authoring tools and authored maps, the command set the
screen and agents share, the viewer, the surface raster, storage, publication, building
art and CI. It holds what is built, what was never exercised, the causes of defects found,
and the designs settled and not yet built. The companion files are
[the backlog](../backlog.md),
[generation findings](generation-findings.md),
[people and refinement](people-and-refinement.md) and
[settlements and cities](settlements-and-cities.md); this one is
`docs/design/maps-authoring-and-platform.md`.

## Where the durable documents already hold this

Read these first. This file adds only what none of them holds.

| Document | What it holds |
| --- | --- |
| [ADR 0015](../adr/0015-finished-maps-and-execution-hosts.md) | A finished map is a GIS product; browser or LAN host; the surface raster mechanism; checkpoints; deletion |
| [ADR 0016](../adr/0016-real-scale-maps.md) | Real-scale kinds; hexes built from triangles; free shapes; authoring on the 2D map |
| [ADR 0017](../adr/0017-gis-native-storage-and-rust-native-data.md) | Identities, map rows, feature columns, rasters, generation records, capture, previews, town state |
| [ADR 0019](../adr/0019-authored-maps.md) | Authored maps: blank ocean, coasts, the height raster, one command set, placeable kinds |
| [Product contract](../product-spec.md) | Behaviour: layers and views (7), editing (12), workflows (13), agent access (14) |
| [LAN backend](../lan-backend.md) | The LAN service, its database, and the agent (MCP) server with its tool list |
| [Local atlas](../local-atlas.md) | The native harness and its one kept world |
| [AGENTS.md](../../AGENTS.md) | Crate boundaries, test boundaries, documentation rules |
| [README](../../README.md) | Setup, commands, CI and deployment |

## Present state

What exists, and what has never been run for real or accepted. "Tested" means unit tests
and UI tests on small supplied maps.

- **Real-scale frame, hex grid, layers and hex marks.** Built, reviewed in code and tested.
- **Generated real-scale ground, caves and settlements.** The code was written in one
  batch with no generation runs while it was written. No generated real-scale map has
  been accepted, and none was generated after most of the fixes went in. Since 2026-11-30
  the v1 group that forms real-scale ground, cover and caves is not registered
  ([backlog](../backlog.md) entry 37). The findings are in
  [generation findings](generation-findings.md) and
  [settlements and cities](settlements-and-cities.md).
- **True sizes and the map key.** Built. Never judged on a generated map.
- **Editing on real-scale maps** (the switch at the first edit, creator layers, undo,
  junctions). Built, reviewed in code and tested. The PostGIS side of the edit store
  compiles and has never had an integration run.
- **Land and cave tools.** Built and tested on a supplied map. Never tried on a generated
  map, which is where their two examples live: moving a generated river, and a drawn cave
  wall that shows the rock it cuts.
- **Town tools.** Built and tested. No building art is shipped.
- **Structure maps and interior tools.** Built and tested, including save and reload.
- **Authored maps and their editor.** Built, with unit tests. The editor has never been
  opened in a browser. No test clicks through the mounted editor. Its looks were reasoned
  about and never viewed. Terrain editing in the pure-browser mode is not confirmed.
  Whether the authored terrain raster reaches the viewer through publication was an
  assumption that no note records as checked.
- **The agent (MCP) server.** Built. Its tests run against a stand-in backend. It has
  never run against a live backend.
- **The surface raster reconstruction.** Built, in normal publication on both hosts,
  deployed, and looked at on native output and on the deployed browser application.
- **GIS-native storage and Rust-native data.** Built. The timed end-to-end city run that
  was to close the work has no recorded result.
- **Overlays for rock and people.** Recorded as built in a commit message. The code was
  not checked for this file.
- **Browser suite.** After the 2026-11-30 clean slate, ten of twelve scenarios in four
  files fail. Shared CI does not run browser scenarios.

## Real-scale map kinds and how they are drawn

### What it must do

ADR 0016 and the product contract state the rule: real-scale maps show things at their
real size, are always drawn as hexes, and are built from the one triangular lattice.
What they do not hold:

- **Purposes.** The kinds serve these maps: an outdoor forest; small outdoor areas such
  as a canyon, a cave, a forest path or a glen; small indoor maps such as houses, inns
  and taverns; medium indoor maps such as castles; towns with real street maps and
  addresses; villages and suburbs, which are street maps and outdoors together. There
  is no map kind per size band. A kind follows what a creator makes a map for.
- **Two vocabularies.** Generation has four map types: World, Region, City and Street
  ([ADR 0018](../adr/0018-cities-refine-into-city-and-district-maps.md)). A creator opens
  real-scale kinds: a ground map, with caves as its underground spaces; a ground map
  carrying a settlement plan; and a structure map. The type says which processes run. The
  kind says what the creator sees and can draw. Both stand.
- **Hex sizes.** A creator picks one of six sizes, measured across flats: 1.5 m (5 ft),
  3 m (10 ft), 10 m, 30 m (100 ft), 100 m and 300 m (1,000 ft). Ground maps use all six.
  A settlement plan is offered from 3 m to 100 m. A structure map uses 1.5 m or 3 m. The
  detail setting never changes the hex size. These six replace the Local, Site and
  Interior resolutions.

### How it works now

**Stored kinds.** A map records one of three real-scale kinds: ground, structure, or
authored (see [Authored maps](#authored-maps)). A settlement plan is layers on a ground
map, not a stored kind.

**Opening a map.** A creator clicks a point on a parent map and chooses kind, hex size,
map size, detail, seed and name. The frame is a 4:3 rectangle between ten and two hundred
hexes across, centred on the click and inside the parent. The frame and the hex origin
are laid out correctly on a parent that wraps round the world. The map keeps the detail
it was opened at. Going back to the parent is an explicit command. Region tools are not
offered on a real-scale map.

**Layers and draw order.** Only the ground is tied to the lattice. Everything else is a
free shape in metres. From bottom to top:

1. Ground, as rasters.
2. Water: centrelines with a width at each vertex, and outlines where the water is wide.
3. Plots and fields.
4. Ways.
5. Structures: walls are lines with a thickness.
6. Objects and clutter: outlines with a rotation, such as single trees and boulders.
7. The hex grid and its marks.
8. Labels and the map key.
9. Markup, which is not built.

**Hex marks.** Each hex takes play marks from the shapes that cover or cross it: water,
ford, road, wall, building, cover, difficult ground. A hex is marked again when a shape
moves. Each hex also publishes a ground class: the surface class that covers most of its
triangles, with a hex that is more than half rock reading as exposed rock. A fill view
shows one colour per hex.

**True sizes.** A place drawn as a point takes a real-world reference size for its kind:
a least, a typical and a largest size, with a long tail toward the largest. Some kinds
take their size from their own facts instead: a summit from its prominence, a crossing
from its river's width, a settlement from its people. A place drawn from the cells it
covers takes that extent. A kind with no body says why it has none. One record is one
place, except a run of falls. On World and Region maps the reverse holds: a symbol claims
no size and no precision, and one record can stand for several things somewhere inside
its cell.

**Map key.** Each place carries one short sentence in the form what, size, why. A point
place at least about a hex across publishes an outline of its size. Every place gets a
key number in reading order: north to south by hex row, then west to east. The panel
lists number, name and sentence.

### What went wrong and why

- **A new map first shows a few flat squares.** When a real-scale map is created, it is
  first published as a crop of its parent's rasters, so for the minutes generation takes
  it shows one or two flat parent pixels. This follows from capturing first and
  generating second. Nobody has watched it end to end on the server. No remedy is chosen.
- **The hex layer's count reads zero.** On a generated map the catalogue counted no hexes
  while about two thousand were published. The cause is not known. Whether supplied or
  hand-made maps share the fault is not known either.
- **Faults the code review of the frame found and removed.** Width outlines ran on every
  map, where they could fail publication. The hex frame used plain bounds across the seam
  of a world that wraps. Nothing limited how many hexes across a map could be. The review
  screen showed spans for other detail settings that the frame then ignored.

### Settled but not built

- **Lattice inside the parent's triangles.** The design assumed the real-scale lattice
  could be laid as an exact subdivision of the parent's triangles, so every child
  triangle sits inside one parent triangle. This is alignment of shape only; nothing is
  matched in value. It is not built. The lattice starts at the frame's centre.
- **Regions inside regions.** Adding real-scale kinds left regional nesting as it was. A
  region can still be refined into a region.
- **Proposals with a name and no design:** a hexcrawl presentation for World and Region
  maps; printing at one inch per 5 ft hex; exporting walls and doors to a virtual
  tabletop; templates once structure maps exist (product contract 12.4).

### A town plan as a kind of map

Town planning and street maps are their own kind in generation: City and Street are map
types (ADR 0018). For the maps a creator opens, a settlement plan is a family of layers
on a ground map, because a town's streets need its land (ADR 0016). Both stand.

## Authoring on real-scale maps

### What it must do

ADR 0016 holds the rule: land is generated for every kind, tools build on top of it, and
editing is ordinary GIS editing that keeps a feature's identity. It leaves out two
things. A drawn cave wall uses the geology already there to show special features. A
building's interior is drawn by hand and still shows what lies outside, above all how
much of each magic is present (product contract).

### How it works now

**The switch from generated to authored.** The map keeps its identity and revision. Each
edit rewrites the touched features in one transaction, marks again the hexes that the old
and new shapes touch, and stores an undo step holding the before and after. A count of
edits above zero is the switch: from then on publication refuses to replace the map and
Regenerate is disabled. A regeneration that finishes while the map is being edited does
not replace it. An edit must name the map's current revision, so a client holding an old
revision cannot overwrite newer work. In the browser, Save replaces the saved copy of
every authored map it copies.

**Creator layers.** A creator makes named collections, such as "GM secrets" or "Phase two
of the castle". Each can be shown or hidden per viewer and locked for everyone. One layer
is chosen to receive new shapes. Shapes can move between layers; a layer can be merged
down or deleted. The default is "Base layer". Hexes and other derived layers belong to no
creator layer and accept no drawing. A locked layer accepts no attribute edits, moves,
drawing or undo.

**Controls.** A scale bar and a Measure tool; metres or feet; number fields that take
arithmetic and units; snapping to ways, water and hex centres; a tool that stays selected
for repeated placing; alignment guides while moving; Alt-click to reach a shape under
another; select all of one kind; copy and paste style; duplicate; lock; rotate and scale
handles; a property panel; a command palette that is also the list of shortcuts; a
history list that names each step.

**Junctions.** A bridge spans the water and carries the way it crosses, and turns with
that way. A line's end joins the line it is snapped to and follows when that line moves.
Widths are carried along a reshaped line. A line drawn or reshaped under followers and
crossings makes them read their junctions again.

**Land and cave tools.**

- Rivers, streams, paths and trails are drawn and reshaped as lines with a width at each
  vertex. Their crossings stay attached.
- A placed object is an outline at its kind's real size. Sizes come from the catalogue of
  feature kinds and nowhere else.
- A scatter fills a drawn outline with points kept a set distance apart, from one seed.
  Each point is its own feature. The whole scatter is one undo step.
- A hex accepts two edits: its ground class and its cover class (open, light, heavy,
  blocking). These change the hex's own marks. They are not a paint layer. The panel
  offers only the classes the map publishes.
- The first cave wall drawn on a map opens its underground space with a copy of the
  surface hex grid. Undo closes it and redo reopens it.
- A cave wall reads the published rock along its line at its depth and cuts the bed
  there. It shows what that rock gives: flowstone in soluble rock, seams where it crosses
  a Fire vein, rime on Aurora ground.
- A map publishes the classes it allows and the layers it could hold but does not yet.

**Town tools.**

- Street classes and building uses are one vocabulary shared by generation and editing.
- A drawn street joins at its ends to ways within a hex and gives the way it meets a
  vertex there. It takes a name from the settlement's naming culture. Every street it
  touches is renumbered in the same undo step. Plots on locked layers keep their numbers.
- A street cannot be drawn through a building, or across water wider than the
  settlement's bridges span. Over narrow water it gets a bridge.
- A new plot records the street it fronts and is cut back from water, ways and other
  plots.
- A placed building fronts the street of the empty plot it stands in, or else the nearest
  street a short way off, and is fitted to a plot that already exists. It refuses water,
  ways, other buildings and other plots when placed, moved or reshaped.
- Find by address accepts a number and a street, a street alone, or a street's first
  word, and flies to the building.

**Structure maps.**

- A structure map is made from the building's published record with no generation job.
  Generation refuses a request for one. Only a building's floors have no generated land
  ([generation guide](../generation-workflows.md)).
- The starting shell is one outer wall along each edge of the footprint on every level, a
  street door in the middle of the front wall, and levels from cellar to top storey. The
  frame is the footprint with a margin of two hexes.
- Levels can be added and removed. Stairs, ladders, trapdoors and doors connect levels.
  They also connect to other maps: to caves, and to another building's doors, stairs and
  trapdoors. Deleting a stair or its level removes the link at the landing. Disconnect
  lets go of a link whose other end is gone.
- Walls are lines with a thickness and join as other lines do.
- The outside context shown inside is the parent's record of the building, the average of
  each magic system's published coverage under the footprint, and the magic features
  near it.
- Saving a ground map keeps its floor maps, and the reverse. In the browser a new or
  edited floor prompts a Save.
- Editing reads and marks the space being edited: the surface, an underground level or a
  floor.

Cave walls and the outside context read published rock and magic layers. Today only a
generated map or a supplied test map carries those layers.

### What went wrong and why

- **Land inside a building.** A request for a structure map ran the whole real-scale
  ground sequence, so land was generated inside the building. Proven by reading the code.
  Floors are now made without a generation job.
- **Edits read the wrong space.** Editing read and marked only the map's primary space,
  so an edit in an underground space or on another floor was not read or marked in its
  own space. Proven by reading the code. Fixed.
- **Escape closes the editor.** Pressing Escape on the canvas while editing also runs the
  region tools' cancel, which switches the map tool to Inspect and closes the editor.
  Found by a UI test. Not fixed.
- **A building can stand on a street.** A building may overlap a street by up to about
  half the street's width, because clearance tests the street's centre line and not its
  width. Read from the code. Not fixed ([backlog](../backlog.md) entry 35).
- **Rules that lived in the wrong place.** Review found lists and rules held in
  TypeScript or declared more than once: the cave-wall layer, width presets, the cover
  list, the rule for what can connect to what, the shell settings, level names and a
  second table of object sizes. Each now has one declaration in Rust, which is where
  behaviour belongs (AGENTS.md).

### Settled but not built

- **Markup overlay.** A static overlay above everything, with no interaction with the
  map, belonging to no layer. It has its own short bar: pen, marker, arrow, box and
  erase, one count and one Clear. ADR 0016 names it as later work; no backlog entry held
  it before this consolidation.
- **Find, jump points and an opening view.** Find by name, kind and tag, with highlight
  and fly-to; jump points for places to return to; a saved view the map opens on. Useful
  first for big towns.
- **Context ring.** A ring on right-press with fixed compass positions for each kind of
  thing pressed. A proposal, wanted only if the panel and the palette prove too slow.
- **A GM-only layer.** The way secret doors and traps get a version for players is a
  creator layer only the GM sees. Creator layers exist; GM-only features do not.
- **Moving a place inside a town by hand.** A place a creator moves should re-attach to
  streets and buildings the way a generated place does. The design reuses the town
  engine's own operations for this.

## Authored maps

### What it must do

ADR 0019, the product contract and AGENTS.md hold the decisions: a map starts as blank
ocean, the GIS store is its authority, coast polygons decide land and sea, elevation is
the one authored raster, rivers are plain lines, every catalogue kind is placeable, and
agents get the same operations. Since 2026-11-21 authoring of world, region and city maps
takes priority over generation; this replaces the 2026-10-28 deferral and the "real-scale
only" limit of ADR 0016. Generated World and Region maps stay read-only. What those
documents leave out:

- No climate, vegetation or magic overlay is authored. Elevation is the only raster.
- The job is a finished picture, not a rough sketch. The editor must look professional
  and fit the existing interface.

### How it works now

- **Kind.** An authored map is stored as a real-scale map whose kind is "authored". The
  design preferred a flag on an ordinary map and no new kind; the kind is what was built.
- **No parent.** An authored map is made on its own from the New map dialog, at world,
  region or city level. It has no parent map.
- **Terrain tools.** Brush, height line, height area and peak. A stroke previews in the
  client and commits once. On commit the whole terrain file is written again, with every
  display band derived from the height and the coasts.
- **Editor.** Toolbar groups; a browser of kinds with search, categories and favourites;
  one undo across terrain and shapes; the New map dialog. A city map adds a "Streets &
  parcels" group: street with a class, building with a use, plot, and address search.
- **Where terrain edits are handled.** Terrain commands sit in the application layer
  beside the structure-map calls, because the GIS store must not depend on generation and
  writing the raster needed generation's codec. On 2026-11-30 the catalogue of feature
  kinds, the feature records and the raster writer moved into their own crate,
  `atlas-publication`, which depends on the map contracts only. The authored-terrain
  codec still sits in the v1 generation crate. It depends only on that raster writer and
  reads no generation state.

### What went wrong and why

- **Terrain undo is lost on restart.** Shape edits store their undo steps with the map.
  Terrain edits keep theirs in a separate list in memory, so a restart of the host
  forgets them. The design was to keep terrain steps in the same stored step table, each
  holding the rectangle of heights from before the edit. That is not built.

### What the design chose not to build

- No new storage or domain layer for the agent server.
- No tiled raster pyramid and no incremental encoding for the authored raster. Speed work
  waits for a path reported as slow.
- No engine that compiles each height feature to raster separately. One "apply a height
  shape" operation serves lines, areas and peaks.

### Settled but not built

- **Generation on an authored map.** Later work, when generation joins authoring
  (ADR 0019).
- **Terrain editing in the pure-browser mode.** Designed to work through the same file
  boundary as the LAN host. Not recorded as built or tested.
- **Multi-user editing and image overlays.** Later work (ADR 0019).

### Refining an authored map

Refinement from an authored map is out of scope until generation joins authoring (ADR
0019). Each authored map is made alone. The earlier aim, authoring a world and refining
down to regions and cities, waits on that join.

## One command set for the screen and agents

ADR 0019 holds the rule: the screen and the agent server call one command surface, and
the agent server adds no map logic. The [LAN backend notes](../lan-backend.md) describe
the server and list its tools. The product contract (section 14) holds the wider agent
requirements, which remain future scope beyond authoring.

### How it works now

- Shape edits are one command family, handled by the GIS store. Terrain edits are a
  second family, handled by the application layer. An edit that touches both a coast and
  the terrain applies as one step.
- The agent server is a separate small program that an agent starts. It turns each tool
  call into the same backend map call the editor makes, and keeps no state of its own.
- The list of placeable kinds an agent sees is read from the catalogue of feature kinds,
  the same list the editor's palette reads.
- Every edit names the map revision it was made against.

### Undo

- A shape edit stores a step with its before and after, in the map's store. Steps survive
  a restart.
- A terrain edit stores its step in memory only (see [Authored maps](#authored-maps)).
- The editor shows one undo and redo across both.
- Undoing the first cave wall closes the underground space it opened; redo reopens it and
  marks its hexes again.
- A locked layer takes no undo.

## The viewer, overlays and symbols

### What it must do

The product contract (sections 7 and 13) holds layers, views, inspection and workflows.
What it leaves out:

- **Overlays.** Every overlay is kept current with what generation publishes. The rock
  column and the people's layers are shown. Where a capital appears, the map says why it
  is there. An overlay presents stored layers; no second copy of people's or ground data
  is computed for display.
- **Refinement opens the real child.** Refining a region creates the real child map,
  opens it and shows the controls over it (product contract 4.6). A preview that stands
  in for the child is not accepted.
- **A failure in one panel must not lose an open world.**
- **Regional maps draw responsively.**
- **Roofs by function.** A building's roof is coloured by its function: residential,
  civic or economic. The colours are fixed in the viewer for now. A proper overlay for
  function is later work and has no design.

### How it works now

These are built and described in no durable document.

- Every map opens with its feature layers off. Presets still turn families on.
- A panel that fails is contained. This includes a panel whose script or stylesheet was
  removed by a redeploy: the panel shows its error and the map stays open.
- In the layer tree each type has its own visibility. A branch shows as checked only when
  all of its types are shown.
- Places are filtered by the importance stored with them and by the view.
- The overlay list names the people's layers and the rock column in plain words, with
  named classes for traditions, crafts and rock kinds. Legends and ranges read in metres
  and percent. Clicking a cell shows who lives there and the rock column under it. This
  item rests on a commit message, not on a reading of the code.
- The trail of maps, with "Parent map", sits clear of the panel buttons.
- Around a region job: Regenerate finds the child's region; discarding a regeneration
  restores the map it replaced; after a cancel or a failure the settings can be changed
  and the job run again; a region outline is dropped when the user leaves the region
  tools; a job never moves the user to another map; refinement controls open only over
  their own child; a map takes one job at a time.
- The history preset reads "Ice Remembers · four epochs". The word "Canonry" is gone from
  it, because this product is not Canonry.

### What went wrong and why

- **A crash in the symbol editor lost an open world.** The advanced symbol editor asked
  for a file from a build that a redeploy had removed. The request failed, the failure
  took down the whole application, and the unsaved browser world went with it. Proven.
  The viewer now contains failed panels. The deployment still removes old files; see
  [CI and checks](#ci-and-checks).
- **Two straight lines across a map picture.** One world picture shows two straight
  horizontal blue lines crossing land and sea at the same rows. Their cause was not traced.
- **Regional maps drew slowly.** A regional map held four times the cells its span
  needed, and its tiles took about a second for the whole view. Choosing the cell width
  nearest the span cut the cells to a quarter and the tile time to under a third. A
  regional map still draws several times slower than a world. That work left two things
  open: the several hundred raster layers a regional map carries (see
  [Storage, data and publication](#storage-data-and-publication)) and a saved refined
  region to work on.
- **Refinement stopped opening the child first.** The move to Rust replaced the earlier
  flow with a wizard that carried only a selection, and then with a dialog over the
  parent; the child was created only inside the job. The size shown was the selection's
  bounding box, not the real footprint, which is wider and taller. Proven by reading the
  code and its history. Fixed: Refine creates and publishes the real child with the
  parent's captured geography, opens it, shows the dialog over it, runs generation on
  that child, and shows the true footprint size.
- **Ice hid the topographic map.** The topographic style replaced the land colour
  entirely with the ice colour once the ice was thick, and contours were skipped where
  ice was classed as water. Read from the code. Ice now tints the terrain so colour,
  hillshade and contours stay visible (product contract 7.2). Most of what the review
  picture showed was not ice at all but lakes flooding basins under the ice; that cause
  is in [generation findings](generation-findings.md). Two guesses were never checked:
  that the brightness rule turns sunlit ice white, and how much of the blocky ice edge
  is the ice field's own shape.
- **No way back from a region.** The panel buttons covered the "Parent map" link. Fixed.
- **Region selection and jobs raced.** A stale region outline survived leaving the region
  tools, a finishing job pulled the user to another map, controls opened over the wrong
  map, and one map could hold two jobs. Fixed as listed above. No cause is recorded
  beyond the fixes.
- **A cancelled region generation could not be started again.** No cause is recorded.
  Fixed as listed above.
- **Overlays showed neither rock nor people.** No cause is recorded. The list and the
  cell click are recorded as built. Nothing records that the map now shows why a capital
  stands where it does.

### Settled but not built

- **A function overlay** for buildings, to replace the fixed roof colours.
- **A saved refined region for drawing work.** A supplied refined-region map on which
  drawing speed can be worked without generating.

## The surface raster

### What it must do

- The surface shows crisp regions of geographic colour with no square blocks. The
  resolution artefacts that remain in the reference picture are acceptable for now; they
  are not something to reproduce.
- Viewing stays responsive and reads only the GIS store.
- The work covered smooth surface publication, coverage that adapts to the map, readable
  overviews (pyramids), regions that look consistent with their parents, and responsive
  GIS-only workflows.

### What went wrong and why

- **The surface drew as blurry squares.** The blocks are in the surface colour itself,
  with or without water and relief shading; isolating the bands proved it. The cause is
  how a colour was chosen: publication took the winning class at each sample, which is a
  nearest-label projection and loses the shape of the source classes. Evaluating the old
  class winner on the same captured samples at a higher display density kept the same
  broad patchwork. So a denser raster or live tiles do not remove the blocks, and the
  earlier explanation, which blamed the fixed image, was not enough.
- **Overviews lost their relief.** Grouped terrain bands carry a group name in front of
  the band name. The lookup did not recognise it, so relief was not rebuilt on the
  overviews of finished maps. Proven by a test that failed before the fix.
- **Contours broke at tile edges.** A tile was read without its neighbours' edge pixels.
  Reading tiles with a gutter removes the break.

### How it works now

ADR 0015 holds the mechanism: private captures keep each class's contribution from the
lattice; publication rebuilds those contributions on the display grid, chooses the
winning class there, then colours it; terrain has its own publication density; overviews
rebuild relief from their reduced heights; tiles are read with a gutter. What it does not
hold:

- The colours of competing classes are not blended. A broad blend was tried and
  rejected. The appearance from retained contributions is the approved one, and its
  remaining facets are within the bar above.
- A map published before the reconstruction keeps its old raster until it is published
  again.
- The raster writer finds the terrain bands under any group name.
- Maps published before the change keep their old rasters until they are published again.
- The change touched publication only. No generation algorithm, simulation resolution or
  refinement sampling changed for it.

## Storage, data and publication

### What it must do

ADR 0017 and ADR 0015 hold the rules: numbers stay numbers, maps are stored as GIS
layers in one shape on both hosts, and viewing reads only the GIS store. One more rule
belongs beside them: publication does not repair generation. A fault in
rivers, roads or places is fixed where they are made, never by a filter or a deletion at
publication.

### How it works now

- **One crate for what every generator hands over.** Since 2026-11-30 `atlas-publication`
  holds the catalogue of feature kinds and layer styles, the feature records, the raster
  writer with the paged arrays it writes through, lineage and the map type with its hex
  sizes. It depends on the map contracts only (AGENTS.md). Extraction of features from
  v1's numerical state stays in the v1 generation crate. ADR 0015 and ADR 0019 still
  describe the earlier arrangement.
- **Creating a child map** crops each of the parent's raster files once. It does not
  sample every channel again.
- **The local atlas harness** is Rust. It uses no JavaScript and no GeoJSON.
- **What stays text or JSON by decision.** ADR 0017 lists the text keys it keeps. The
  closed plan adds: magic point keys, fault keys, naming seeds and languages, the
  creator-layer id on a feature, and the place keys a way carries for its ends. A
  feature's undeclared attributes stay one open value, because each process reads its own
  keys and no single reader wants a schema per layer. The generator's record store has no
  spatial index, because nothing in generation selects by position. Kinds and layers stay
  text keys in that store's index. People's memory entities, the detail of history
  entries, edit payloads, saved navigation and settings, and magic configuration stay
  JSON.

### What went wrong and why

The findings behind ADR 0017 came from profiles and code reading on one city map about
fifteen kilometres across with tens of thousands of buildings. All are proven that way.
Each names the fault and what replaced it.

- Every map's layers lived in one JSON document of about a thousand layers. It was
  written again whole for each raster group and read whole by every query. Layers are now
  rows.
- Feature geometry crossed into the database as GeoJSON text and was parsed, validated
  and snapped again on every row, after Rust had already done all three. Geometry now
  crosses as binary, in bulk.
- A feature's attributes and relations were one JSON bag, indexed by paths into it. They
  are now typed columns and relation rows.
- Inspection samples copied every raster band into every cell. Samples now hold no band
  values; a reader decodes only the tile under the clicked point.
- Identities were strings, and an identity with a meaning was made from JSON text. They
  are now 128-bit values; one with a meaning is hashed from a fixed-width key.
- Members of closed lists (feature kind, layer, area, actor, domain, cause) were strings
  on every record. Closed lists are now integer codes and identities are typed. Feature
  kinds and layers stay text keys.
- The generator's working feature store was rows of whole-feature JSON, parsed on every
  read at dozens of places. It is now held decoded in memory with the indexes the
  generator selects by.
- Capture from parent to child edited resource descriptions as untyped JSON and moved
  features one at a time. It now uses a typed description and clips in batches.
- The generation service replied in untyped JSON, and each observation kept a whole town
  as JSON in the job's list of events, which grew with the town. Replies are now typed
  and a preview is a file the event points to.
- The findings about a town's street graph and its economy keys are answered in ADR 0017
  under "Towns". The finding about hot numeric loops belongs to
  [generation findings](generation-findings.md) and backlog entry 36.

Other publication and storage findings:

- **Rasters nobody reads at this size.** A real-scale map publishes about nine hundred
  raster layers, and writing them takes about a minute. Most mean nothing on a map a few
  kilometres across: magic stocks for each epoch, the attributes of every rock layer. A
  regional map carries several hundred raster layers that are magic working channels.
  The wanted outcome is that a map publishes only the rasters its size and kind use.
  Dropping the magic working channels waits on a product decision.
- **A raster holds 32-bit numbers.** A cell index above about sixteen million reads back
  rounded from a raster. Samples held wider numbers before the rewrite.
- **Lake outlines step along cells.** A lake's published outline follows the cells that
  belong to it, and that outline is tighter than the contour at the lake's level. Read
  from the code. Not fixed.
- **Naming ran out of memory during publication.** On a full world the naming step
  failed in three of five drafts and the run skipped it without an error. Buffering
  multi-part geometry in one shared way and scoping naming to the features being named
  removed the failure. A step that fails now fails the job (generation guide).
- **Publication repeated its spatial setup.** The fixes: geometry is prepared once for
  naming; export projects one page at a time; eras and polities share one adjacency;
  river floors are stored sparsely; the exhaustive audit of places runs only when the
  harness asks for it. No timing comparison was made.

## Building art

There is no art-generation tool. Building art is made during development and shipped
with the application, and the viewer looks art up by a building's use; the
[generation guide](../generation-workflows.md) states this. Art made with OpenAI's image
generation during development is acceptable for now. A design that generated art as map
assets while the application runs is withdrawn.

What is built: an index shipped with the application maps a building use to an image
file. The index is empty. No art is shipped. Every use shows a plain placeholder, and the
viewer asks for no file.

## CI and checks

The [README](../../README.md) holds the commands and what CI runs. AGENTS.md holds the
test boundaries and the lint gate. The [local atlas notes](../local-atlas.md) hold the
native harness.

### What it must do

- During a large structural change the build and the tests may stay broken until the
  change is whole. Small patches whose only purpose is a green CI run are not wanted.
- Such a change replaces the old structure in place. An inventory of the details the old
  code handled is kept, so the new structure drops none of them.

### What went wrong and why

- **The browser engine stopped linking.** During the storage rewrite the WebAssembly
  build failed at the binding step with a missing heap symbol, on every toolchain on the
  machine. The cause was never recorded. A later change pinned the WebAssembly toolchain,
  and the clean-slate work of 2026-11-30 lists a browser engine build among the checks it
  ran. No note ties the two together.
- **Two architecture checks failed before the storage rewrite began:** keyed containers
  in two town process files, and a spatial-index library as a dependency of the map
  contracts. Nothing records them as fixed. The clean-slate work lists the architecture
  checks among those it ran.
- **Browser scenarios fail after the clean slate.** Ten of twelve fail across the wizard,
  contracts, editing and regional generation files. Seen: settings of unregistered
  process groups show as disabled, the Refine dialog lacks a section a test expects, and
  "Generate region" is enabled where a test expects it disabled. Whether they passed
  before the change was not checked. Shared CI does not run browser scenarios, so CI does
  not show this.
- **A real-scale generation scenario in the browser suite was failing** on alerts about
  generation dependencies while the real-scale sequence was being built. No later note
  says it passes.
- **A redeploy breaks pages that are open.** The shared deployment removes the previous
  build's files, so a page left open across a redeploy asks for files that no longer
  exist. Keeping the previous build's files needs a change outside this repository and a
  decision to make it.
