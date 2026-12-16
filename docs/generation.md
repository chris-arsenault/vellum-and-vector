# Generation

## Generator selection

The LAN and hosted servers expose [the same engines](../python/src/atlas/generation/engines.py)
through the geology `generators` action. A new world defaults to V2.
[Copperhead (V3)](design/copperhead.md) is registered for setup. Run continental
formation with `scripts/science continents`. The editor still requires the
complete geology checkpoint.
Requests for an unavailable engine return HTTP 501 before a job or draft starts.

A hosted job records `generatorVersion` in its request. Existing maps use
the version on their published revision. A new child inherits the current
parent's version. Reopening and retrying check that choice before reading
any private generation state.

## V2 generation

Python plans each V2 generation batch in `python/src/atlas/generation`. The Rust libraries
compute its products and hold their spatial indexes in `crates/atlas-generation-v2`.
[ADR 0020](adr/0020-current-generation-outcome-owning-processes.md) records its
architecture: each process owns one geographic outcome, products are immutable
revisions, and each affected process runs once per candidate.

## Design catalogues

The [process catalogue](design/generation-v2/processes.dataset.json) records each
owner's inputs, outputs and controls. The
[strategy catalogue](design/generation-v2/strategies.dataset.json) records how it works
at each map scale. The
[product catalogue](design/generation-v2/numerical-representation.dataset.json) records
units, representation, spatial access and revision semantics. These datasets are
design references. Read rows with `sulion dataset read <path>`. Rows marked
**In development** describe work to come. The running generator uses the
implemented catalogue in `python/src/atlas/generation/processes.py`.
[Regenerate its Rust projection](development.md#process-catalogue) after edits.

## Process ownership

For V2, the Python package `atlas.generation` owns process order, strategy selection,
controls, seed streams, dependencies and the initial revision lineage. See
`processes.py` for the individual records and `schedule.py` for the eligible
groups. `geology.py` selects the first four operations. `geography.py` selects
inherit, withdraw or run for every later owner, using the models in
`controls.py`. Both selectors use `atlas_native.process_seeds` with the existing
`atlas-chance` streams. Storage identifiers never enter these draws.

The LAN workspace, hosted worker and stage harness use the same Python
`Session` in `drafts.py`. It opens, branches and restores candidates, applies
edit plans and publishes completed stages. Each draft holds its working set
in an `atlas_native.NativeDraft` handle between operations.
The native batch resolves changed upstream revisions before deciding reuse,
loads the declared products, applies amendments and attaches any resulting
notices. `atlas.generation.publication` hands the encoded assets, layers,
feature batches and history to the same Python publisher used for authored maps.

The table records what runs today. Python selects operations, but some of
those operations still implement domain rules in Rust. The generation port
remains incomplete under [ADR 0035](adr/0035-generation-domain-ownership.md).
Paths in the third column are relative to `crates/atlas-generation-v2/src/`.

| Stage              | Owners in execution order                                                                                                                         | Native operations                                                                                    | Inputs and consumers                                                                                                         |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| Geology            | landmass-topology, geological-provinces, landform-definitions, elevation                                                                          | `geology.rs`, `resolution/`, `elevation.rs` compute coasts, substrate, forms and adaptive terrain    | A local selection inherits coast and province identities. Height and forms feed sources and climate.                         |
| Magic foundations  | magic-sources                                                                                                                                     | `magic_foundations/` places sources and reports unresolved requests                                  | Terrain and parent sources feed wind, currents and crafts. Local requests and pins stay with their map.                      |
| Climate            | world-past, wind, ocean-circulation, temperature, moisture                                                                                        | `past.rs`, `geography/physical.rs` draw history and sample a shared climate domain                   | Wind drives currents. Both feed temperature and moisture for ice, drainage and ecology.                                      |
| Hydrology          | ice, rivers-lakes                                                                                                                                 | `geography/physical.rs`, `hydrology/` trace ice and water, reshape terrain and record emergence      | Climate and elevation supply ice and drainage. Languages, soils and settlements consume water.                               |
| Languages          | language-families                                                                                                                                 | `geography/crafts.rs`, `languages.rs` resolve voices and language geography                          | Source, water and terrain context feed species, chronicle, culture and naming.                                               |
| Magical landscapes | magic-fire, magic-aurora, magic-pressure, magic-salt                                                                                              | `geography/crafts.rs`, `crafts/` compute fields and physical changes                                 | Source lineage and climate shape craft effects on terrain, water, coasts and later habitat.                                  |
| Ecology            | natural-regions, soils, magic-greenwood, magic-veil, biomes, biogeography, surface-cover, fauna, resources                                        | `geography/living.rs`, `geography/crafts.rs` compute overlays, species, cover and resources          | Soils use reshaped ground. Local cover also reads parent productive land. The results inform settlement and economy.         |
| Civilization       | world-chronicle, cultures, settlements, productive-land, economy, realms, regional-ways, regional-places, magic-barrows, magic-hallowed, notables | `geography/society.rs`, `geography/crafts.rs` simulate settlement, networks, works and their effects | Language, habitat and resources feed peoples, settlement and trade. Urban composition consumes settlements, ways and places. |
| Urban composition  | city-program, city-layout                                                                                                                         | `geography/local.rs`, `urban/` resolve districts and principal routes                                | Parent settlement context and worked terrain feed the city program. District intersections inform street strategy.           |
| Street composition | street-layout, local-holdings, premises, local-works                                                                                              | `geography/local.rs`, `street/` trace access, holdings, buildings, service coverage and grading      | A street selection can capture a district. Ground uses standalone access. Buildings and works enter the final map.           |

[Rock and crust](../python/src/atlas/generation/materials/) are Python catalogues.
The catalogue service reads the authored models directly. Before the wheel is built,
Python computes the fixed rock properties, ordered crust intervals and effects of
one bed lying over another. Native lithology samples the intervals with spatial
noise. Terrain, water, Fire and soil calculations look up properties by rock key
without calling Python at each site. See [editing the catalogues](development.md#rock-and-crust).

The other material catalogues and naming keep their definitions and functions in
Rust. The wheel carries the `atlas-names` PolyForm Noncommercial license.

## Stages after geology

The candidate selects a strategy for each outcome at the map's scale.
Every process, geology's four included, is an item of the `PROCESSES` catalogue
(`python/src/atlas/generation/processes.py`), projected into `processes.rs` in run order. An item's `reads` supplies the
dependency order, revision lineage and allowed upstream reads. An undeclared read
returns an error.

Climate runs wind, ocean circulation, temperature and moisture in that order. Wind
responds to pressure and terrain. Its published overlays show speed and arrowed
streamlines. Wind stress drives ocean circulation, with streamlines showing the
resulting currents. Temperature reads wind and currents, and moisture reads all
three. Magical sources provide physical forcing to the climate processes.

Ice and drainage use the climate and terrain. Soils, biomes, species, cover, fauna
and resources then supply settlement, land use, trade, affiliation, territory, routes
and regional works.

Ecology works on places and keeps no lattice of its own. A place is a natural region,
or a body an earlier process placed within or across them: a river's plain, a lake, a
salt pan or old lake bed, a volcano, a craft's landscape, the sea over the shelf and
beyond it. Each place carries what it holds, the earlier products integrated over its
shape: the terrain read at its own sampling inside the polygon gives the place's span,
mean slope, lowest ground and its catena — the share of its ground in each fifth of its
height, floor to crest, each with the air over it; the lithology gives its rock, the
water's and ice's fields its deposit, and exact overlays its lakes, floodplains, coast,
closed hollows and craft landscapes. Regions are linked where they meet, each link
with the lowest point of the shared edge, its pass. A question at a point finds the
place holding it. Native code reads the derived rock properties and the deposit
and soil catalogues through `atlas-materials`.

- **Rock** is the lithology's (`structure::Lithology`): each province lays its crust's
  suite of rocks, each its share of the ground — bands repeating every 90 km across a
  fold belt's strike (slate, schist, marble, quartzite, gneiss), and bodies elsewhere:
  sandstone, limestone, shale and mixed beds in a basin, gneiss with granite plutons in
  a shield, basalt and tuff in a lava field. The fields are fixed to the world and keyed
  to each province, so a region reads the same rock. Drainage reads how readily the
  rock at each point passes water (its pores, cracks and solution channels), Fire how
  fast its warmth runs along the rock's cracks, local outcrops how hard the province's
  rocks are, and soils how the rock weathers. Relief and grain are the crust's own:
  they come from its tectonic setting, not its rocks.
- **Places take the form their cause gives them** (`forming`). A process names the form
  and its measures: a **corridor** about a line as wide as asked along it (a river's
  plain, an ore belt, placer gravels); **around** an area's edge or a **shore** inside
  or outside it (a volcanic field, a storm coast); a **halo** about a point as far as
  asked in each direction (a territory); a **level** of a field within an area (a
  basin's floor, a range above its hard winters, an upwelling bank); a **reach** down or
  up a line network (the rivers below a goldfield); a **plume** carried along a field
  and widening (loess downwind); and **growth** from seeds where spread decides. Each
  builds its ground from the earlier feature's own geometry, its edge moved by the
  world's noise, so places that meet read the same noise.
- **Growth** (`forming::form`) forms places the way continents are. A process gives the
  library its style of place: seeds an earlier feature set or chance scattered, what a front
  favours (a density), the toll in metres it pays to cross a boundary, how its
  direction drags it (against the wind), and either a partition of the ground or each
  place's own area or reach. Fronts from every seed advance at once by least travel
  time over a working mesh laid for the call alone, sped and slowed by a noise field
  fixed to the world (knight's moves keep its distances round). In a partition each
  point goes to the front that reaches it first, so on even ground the edge between two
  seeds is their bisector and a boundary tolled T metres holds the edge up to T / 2
  back: a toll larger than the seeds stand apart keeps the edge on its line. A place's
  edge is where its arrival meets its neighbour's or its own stop, interpolated between
  mesh points, then moved by a world-fixed warp held still at fixed edges; where three
  places meet in one mesh square their edges meet at its middle. Ground no seed reaches
  — an island — is a place of its own; a place below the least size joins the neighbour
  across its weakest edge. `forming::statistics` reports count, sizes, coverage,
  overlap, gaps, how closely edges keep to a line and how rough they are.
- **Natural regions** (`ecology/regions.rs`) divide the land into the few large places
  every later process works on; the edges are geography's:
  - each landmass is cut where its crust changes;
  - landform bodies cut it next. A range's body is the ground within its reach (1.35
    widths of its crests, beyond which it adds no height) above its foot — the lower
    quarter of the lowland around its reach, the shore where it runs into the sea, plus
    300 m — edged by the terrain's contour at that height and only where joined to its
    crests; a plateau's or basin's is its footprint; then ice caps;
  - on a world, smooth climate contours cut the rest, traced on the climate at the
    terrain's sampling: the treeline (warmest month 10 °C, which also cuts a range's
    summits off as its alpine belt), the coldest month at −3 °C and 18 °C, and water
    against demand at 0.2 and 0.5.

  Each piece at least the map's least region (20,000 km² on a world, 500 on a region, 5
  finer) seeds a region, formed over the land (`ecology/regions/formed.rs`). Crossing
  from one piece's character to another's is tolled in sides L of the least region: a
  landform's edge 8 L, a change of rock 4 L, a climate line L. Landform edges and rock
  contacts hold on their lines, climate lines bend where seeds stand far from them, and
  smaller pieces are taken by the regions around them across their weakest edge. The
  coast is an edge exactly; an island too small to seed one is a region of its own.

  A refined map keeps its parent's regions with their identities, cut to its frame, as
  parts no region crosses, and divides them only by bodies smaller than its parent's
  least region. River plains are bodies, never regions. The sea beyond the land is two
  places, the shelf and the deep ocean, parted at the 200 m contour of the sea floor.

- **Soils.** Each place holds a catena: one soil for each of its five levels, formed by
  the hillslope rules on that level's air, slope and height above the place's lowest
  ground, its catchment the slope's run down to that ground and never beyond the place.
  A crest is convex and sheds, a foot concave and gathers. Its parent is the place's
  rock, or a deposit: a water-laid deposit on the floor and foot, till and loess on
  every level. Depth comes from how fast the rock weathers and what it leaves
  undissolved, stripped by slope; texture from the rock's quartz or the deposit;
  nutrients from the bases less what rain beyond demand washes out; drainage from
  texture, slope, height above water and closed hollows; salt in dry closed hollows.
  The kind is read from the properties, then the parent. A river's plain holds alluvium,
  a salt pan or old lake bed lake clay in a closed hollow, a volcano basalt; lakes and
  the sea hold no soil. A point's soil is its place's at the level its height stands at.
- **Loess** is laid as sheets. A place lifts dust where it is dry or holds outwash: as
  deep at its downwind edge as its silt and its stretch along the wind give, thinning to
  a third every 200 km, so the sheet reaches as far as two metres of it holds. The sheet
  is formed from seeds a tenth of that reach apart on the source's downwind edge (just
  inside it where the source holds dust, just beyond it where it does not), each
  carried that far. A step costs four times more the further it turns from the local
  wind, up to five times its length straight across it, so dust goes a fifth as far
  across the wind as along it: a sheet runs downwind, bends where the wind turns, and
  its seeds' streaks join. The world's noise speeds and slows it by up to three tenths.
  It stays off arid ground, where dust blows on, and covers its source where that
  ground holds dust. Sheets that meet are one. A place mostly under a sheet takes loess as its
  parent; a region keeps its parent's sheets.
- **Soil lands** are drawn on the bodies that made them, on the Soils layer with their
  rock, deposit and yield: black earth on a loess sheet, bottomlands on river plains,
  salt flats on salt pans and old lake beds, ashlands on volcanoes. Each is at least the
  map's least natural region and its soil holds at least half its ground; soils climate
  makes of rock everywhere are each place's catena and are not drawn. A refined map
  keeps its parent's lands.
- **Biomes** admit, on each place's site — its air, the soil of the level most of its
  ground stands at, its height and slope — the regimes its limits allow. Each limit
  holds on its own: summer warmth and season length, winter cold, water against demand
  with the soil's store and a reachable water table, the dry season, flooding and
  airless ground, salt and rooting depth. Fungal canopies are possible where organic,
  moist ground decays. Each place holds one regime:
  - a refined map's region keeps its parent's;
  - an author's required regime holds the places most of whose ground its area covers;
  - a craft's own body is its media's habitat, and a region at least half of which one
    craft's landscape covers takes that habitat whole;
  - otherwise chance draws it by the place's own roll, each admitted regime by its
    weight raised to 1 + 4 × (1 − diversity) over all so raised: at diversity one half a
    regime at r of a rival's weight takes about r³ / (1 + r³) of the places they share.
  - An author can favour a regime over an area (a southern fungus continent): there it
    competes at twice its weight, never where a limit forbids it.

  Neighbouring regions of one regime are one biome region, edged by the regions' edges;
  a body of another regime than the region around it is a piece of its own. Sheltered
  floors and footslopes favour the regimes the great cold or the pluvial favoured. Lakes
  hold lake water, the sea shelf and deep sea. The map draws the regimes something makes
  — beyond the arid limit or the treeline (desert, tundra, alpine, salt pan), standing
  water, a craft, fungi, an author — at least its least region; the woodland, grassland
  and scrub a moderate climate admits are left unpainted. Each region records why it
  holds — trees grow; too cold, too short a season, too dry, too salt or too thin a soil
  for trees; open ground holding against trees; waterlogged ground; a craft; an author's
  favour — with its mean summer and winter warmth, rain, water against demand and dry
  season. Each number in the rules is a named constant with its reason
  (`ecology/habitats/admit.rs`).

  A limit that runs through a place belts it (`ecology/habitats/belts.rs`). Where the
  catena levels from the crest down, or from the floor up, admit trees when the place's
  dominant level does not, or fail them when it does, the belt is the `band` of height
  where those levels begin: the treeline across a range, wetter slopes above a desert.
  In a place too dry for trees whose river banks the water table lifts to what trees
  need, the belt is a corridor along each river as wide as the banks stay within reach
  of the water: the metres the table reaches above the river over the floor's slope.
  Where a place's own regime is another, heath fringes its coast as deep as the sea's
  wind reaches, and salt marsh lies on the floor of that fringe. Each belt draws its
  regime from what its own ground admits, as a place does, so chance may keep the
  place's regime where a limit only weakens it. The map draws a belt that is a figure or
  that stands trees against its place's limit; a point in a belt reads the belt's
  regime.

- **Biogeography** keeps the world's living things as one tree: a lineage (a kind a
  reader learns once), optional groups, a species for each kind of ground it lives on,
  and a form of a species for each climate it spans. Its arenas are made of places: the
  sea's bodies that meet, and the land's regions parted by its heights — mountain
  regions above the treeline, so heights stand as high as the climate sets the treeline
  — into lowland parts (a lowland under 20,000 km² closed in by heights belongs to them)
  and the bodies of heights between them, where alpine life lives. Two lowland parts
  touching one body of heights meet across its narrowest crossing.
  Each kind of member a community needs (a canopy tree, a herd grazer, a hunting flyer)
  arises once as a lineage in one arena and spreads as far as its dispersal carried it
  over the land's history:
  - across water that stayed open when the glacial sea was low — the gap between the
    lands as they stood with the land the low sea bared, traced from the terrain —
    where the crossing is within the dispersal's reach (spores 1,500 km, flight 600,
    water 300, wind 200, animal-carried 100, walking 20, scaled by the connectivity
    control);
  - between blocks that rifted apart, always as species long apart;
  - across ranges, where walkers and what animals or water carry live on both sides only
    as species of their own, while flyers and what the wind carries cross as one;
  - a crossing wider than 0.3 × (1.6 − endemism) of the dispersal's reach makes the far
    population species of its own.

  Land with 150,000 km² of a kind's ground that no lineage of that kind reached grows its
  own; smaller land keeps only what reached it. The two most central kinds a community
  calls for are always founded, the rest with chance 0.35 + 0.65 × diversity, and a
  central kind gains a rival lineage in another large land with chance 0.4 × diversity.
  A species needs 2,000 km² of its ground to found or hold a range there, room for a
  population that persists, the same on any map; ground is measured in the square
  kilometres of the places holding it, and a lineage's origin is drawn by ground. A
  lineage combines independent choices: body plan, feeding role, dispersal, how it lives
  with its kind, and traits of its body. Each species adds the habits and traits its
  ground calls for. Each land draws its own style — giant, luminous and armoured forms,
  and how fungal its communities lean, more so where its ground is fungal — so lands of
  one climate differ.
  - **The bestiary** (`ecology/bestiary.rs`) holds the creatures readers expect:
    dragons with their chromatic and metallic species, gryphons, giant spiders, sea
    serpents, unicorns, treants, mandrakes and glowcaps. Each entry fixes its body
    plan, powers, rarity and, for each species, the ground it needs, such as fire
    country, high rock, swamp, coast or deep sea. The familiar control sets how many a
    world holds, and authors can include or exclude one by name. A world places each
    creature where its ground is, in the arenas it could spread to, kept to that
    ground. A creature lives where its ground has room for its own territories: one for
    a legendary creature, three for a rare one, a dozen for others. Common and uncommon
    creatures fill their ground beside everyday kinds. Rare and legendary ones are
    counted one by one: each entry states the territory one of its kind holds, and its
    rarity the share of the territories its ground offers that its kind fills. Adding an entry is all a new creature needs. An author can favour a
    creature over an area (a dragon-infested continent): it is present, every kind of
    it whose ground holds there lives there, it is at home there, and its species are
    marked as the author's favour for fauna to carry forward. It never lives where a
    kind's ground fails: red dragons still need fire country.
  - **Signature species** belong to one distinctive landscape: land apart across wide
    water, ground a craft made its own, fungal and salt country, heights, a desert's
    heart, a great wetland. Their number follows the square root of the landscape's area
    and the diversity control — at the default about one at 1,000 km², two at 16,000 and
    four at 64,000 — with no floor and no ceiling, so an islet too small to round to one
    keeps only what reached it. Each signature leans further from the ordinary than the
    staples, bears its ground's mark, and carries a trait a game can turn on.
  - A refined map keeps its parent's tree and adds signatures for distinctive
    landscapes too small for its parent to see.

- **Flora, fungi and natural cover** is what stands on each place now. Biomes say what
  kind of country a place is; cover fills its tallest growth, ground layer and fungi
  each with one species of its land that lives there, drawn by how well it fits the
  layer (fit cubed, so the best-fitting holds most places), and gives the growth its
  closure and age. City, street and ground maps draw the stands and hold trees,
  mushrooms, shrubs, reeds and boulders sized by their species; world and region maps
  draw no cover.
  - Age is history (`ecology/cover/disturbance.rs`). Each wooded or fungal place has a
    return interval for fire (25 years at the strongest dry-season weather, longer as
    it wanes, none in wet ground), storms (150 years at full exposure: the share of its
    ground within 20 km of the sea and on steep slopes) and floods (30 years on ground
    that floods fully); the disturbance control at one half gives these, at one twice
    as often, at nought none. The years since a point was reset spread exponentially
    about the joint interval, never older than the 300 years of history. A place's stand
    stands at their mean, and records the share of its ground younger than the 25 years
    a scar stays in grass and shrubs, 1 − e^(−25 / interval): most of a wood that burns
    every 25 years, almost none of one that never burns.
  - The scars a map shows are placed: a world its great ones (2,000 km² and more), a
    refined map those as large as its least region. They set out at the rate the
    intervals give over the history, each in a year drawn evenly and of a size drawn
    long-tailed (at least 50 km², one in x² x times that, up to 20,000). A fire or storm
    scar is an ellipse drawn out along the wind, one breadth longer for every 5 m/s,
    its edge ragged, on the ground its cause can cross; a flood scours a river's whole
    plain. Each scar is a stand of its own age, and a refined map keeps its parent's.
  - A young stand is grass, then shrubs, then young canopy closing over 80 years; an
    old canopy opens in treefall gaps.
- **Fauna** follows one food web from the ground up, in order:
  1. Plant and fungus eaters live as densely as their place's cover feeds them: open
     growth for grazers, and in woods their glades and young ground; woody edges, shrubs
     and young woods for browsers; fungal growth for
     fungus-eaters, the shallows for filter-feeders. Density is a share of what the
     richest ground feeds a kind, times the species' own abundance (rarer kinds live
     thinner) and the abundance control (40% of what the food could feed at nought, all
     of it at one). It is the same on every map, so World and Region agree.
  2. A creature counted one by one (rare and legendary) holds territories. Each place
     of its ground gives it a share of a full territory for its ground: a hunter by what
     it takes there, a plant-eater by its food, a plant or fungus by the ground's
     growth. Its ground has room for the territories those shares add up to, over the
     territory its bestiary entry states for the richest ground. A dragon on thin prey
     needs a wider country, so fewer dragons fit. Lairs are set in its best-fed places
     first, at points drawn inside them, each at least two territories' reach from every
     other, so territories never overlap however the land is divided; each is held as
     often as the creature's rarity allows (a legendary creature one in five), or with
     chance 0.8 in an author's area favouring it. Each held territory is a lair (a grove
     for a plant) that records what its holder hunts and whether an author favoured it.
     The territory is formed from its lair over the ground its holder lives on, as
     readily as each place feeds it against its best-fed place, until it holds its
     kind's territory; short where its ground runs out. It is never drawn.
  3. A holder that hunts keeps its prey at half density over its territory: each place
     by the share of its ground the territory covers.
  4. Lesser hunters and scavengers then live as their prey feeds them, more prey feeding
     them more and levelling off toward all they can eat (1 − e^−prey), so no hunter
     lives where it has nothing to eat. Around a dragon's lairs herd grounds, game and
     lesser hunters fall back.

  Wildlife ranges lie on natural regions (`ecology/fauna/ranges.rs`). A kind holds a
  region where a reader meets it (0.1 density or more) over at least half the region's
  ground, at a standing of its mean density there. Each way of living — herds of plant
  and fungus eaters, territorial animals and hunters living together (a pack defends its
  hunting ground), solitary animals, colonies — draws in each region only the kind of greatest
  standing; fish hold waters but draw none. One kind's held regions that meet are the
  ground of one range, drawn where they are at least the map's least region, as biomes
  and soil lands are; an islet's holding is recorded but not drawn. The range is that
  ground's heart (`ecology::heart`): formed from the region the kind stands best in,
  over each region as readily as its standing there against the best, until it covers
  the regions' ground each counted by that share — so a kind thick throughout fills its
  regions, and one thick in a few fills those and thins across the rest, its edge shaped
  by the world's noise rather than drawn along the regions' edges. A world draws only its great herds' ranges: a herd contends for a region there
  only where the country's own growth is its food — grazers on open ground, browsers on
  shrubland, fungus-eaters under a fungal canopy — so the thin herds of woods' glades
  are left to finer maps; a refined map keeps its parent's ranges
  with their identities and draws every way of living on the regions they leave. A
  colony's range has one breeding ground, on a coast, cliff or wet ground drawn in
  proportion to density. A migrant herd summers on the regions whose coldest month falls
  below −3 °C and winters on the rest, the two joined by the easiest route for its kind
  over the regions' links: from valley to pass to valley, each climb to a pass costing
  a walker its length again at a 4% grade, a wader less and a flyer nothing, the line
  rounded through its valleys and passes; one whose regions lie on one side stays put. Every holding, drawn or not, is recorded
  for the processes after fauna. Each shown biome region has a community of its dominant
  plants and fungi and the animals met there. A refined map keeps its parent's lairs, and
  their prey stay thin there.

  **Danger** (`ecology/danger.rs`) is each place's chance that crossing it meets harm,
  and the kind most to fear there. A kind's peril follows its body and traits: a hunter of
  a wolf's length harms people and of a great bear's kills, venom, webs and shrieks harm,
  a breath of fire or frost kills. A harmful kind where it lives most thickly is met on a
  quarter of crossings, a deadly one on every crossing; a lair's holder is met surely at
  its lair and less toward its territory's edge — a place takes a third of that, the
  mean over a territory, by the share of its ground the territory covers, and a point
  its own by its distance from the lair. Chances combine as independent meetings. A
  natural region where harm is more likely than not under one kind is dangerous country
  under that kind; such regions of one kind that meet are the ground of one stretch of
  it, drawn where they are at least the map's least region, the stretch their heart by
  how sure harm is in each. A lair's holder is met surely only near its lair, so its
  danger shows on the lair. Lairs move on a reroll and their danger with them.

  Every species record also says what people take from the kind (meat, hide, scale,
  venom, remedy, hoard) and how they can keep it (a mount to ride and pack, or herded
  stock), from its body and traits, for the processes after fauna to read.

- **Resources and hazards** (`ecology/resources/`) are formations. Each names where it
  can arise — its settings, places earlier processes made — how rich it comes to be
  there, the ground it holds by the form its cause gives it, and what it records with
  its setting. Adding a kind is one formation and its facts in `atlas-materials`, whose
  commodity catalogue lists the settings each commodity forms in and with what share,
  the shape its districts take, how far its grains travel down rivers and how deep it
  lies.
  - **Mining districts.** Every volcanic arc, fold belt, province's fault corridors,
    shield or metamorphic province, sedimentary basin, salt pan or old lake bed, volcano
    that still stirs and fire or aurora landscape is a setting with one chance at a
    system: a long-tailed richness, most coming to nothing, a few rich (the abundance
    control raises the richness, the diversity control lowers the bar). Its commodity is
    drawn among those the catalogue gives the setting, by their shares. A belt district
    is a corridor along its arc, fold or fault within reach of a drawn centre; a field
    district a halo about its province's or volcano's heart; a floor district a basin's
    lower two fifths by height, or the pan itself. Each grows with its richness to its
    full size at three times the bar.
  - **Placers** run down the river that drains a gold or gem district: the nearest
    river whose water lies below the district's ground. The grains travel as far as the
    catalogue says in all, to the river and on down it, as wide as the river's bars or
    the map's terrain reading, thinning downstream. A refined map adds the lenses inside
    its districts, as many as their grade and the clustering control earn.
  - **Fishing banks** lie over the shelf where upwelling brings rich water up, by the
    level of its upwelling. **Volcanic fields** lie on the land about each stirring
    volcano that erupts with force (shield volcanoes half the time) as far as 0.4 of its
    width beyond its cone, fields that meet joined. **Flood country** is a river plain at
    least half under the floods hydrology laid. **Avalanche country** is a range's ground
    above where its winters turn hard; a range's slopes are steep by what raised it.
    Every place records the share of it that floods, under its river or in hollows that
    flood in a wet season. **Storm coasts** are
    the land's shore under a storm track, as deep inland as 0.15 of the track's width.
    **Blights** reach about the Veil's and the confluences' landscapes, 20 km at full
    strength.
  - A refined map draws the ground a reader walks: landslide ground and the beds of
    stone, clay, gravel, salt and peat, each the part of its place at the catena levels
    that hold it. A world records them on each place for later processes, with timber,
    forage, fungal harvests, game, fish and venom from cover and fauna, and the share of
    each place that floods, slides or avalanches.

Each magical craft is a process of its own, run where its medium and sources exist.
Fire, Aurora, Pressure and Salt follow hydrology. Greenwood and Veil follow soils and
come before biomes, so biomes realize Greenwood's ground. Barrow heaths, the Salt of mass
burials, and Hallowed follow regional places. Each craft carries its power through its
medium, and each landscape is the place form that carrying gives it, reaching as far as
the power stays above the landscape's mark (`crafts/`):

- **Fire**: a vein's warm and ember ground are corridors along its fractures, as wide at
  each point as the rock there conducts the warmth, with a tongue along each fault it
  reaches; a fallen core's are a halo about its crater, its debris a plume downwind and
  its gravel the rivers below. Ice inside the melting ground melts; the thaw belt is the
  shore just outside the ice that the warmth reaches.
- **Aurora**: charged ice is each ice body holding what its kind keeps of the sky's
  charge; rime ground the plume of what thin ice lets go, carried down the cold; the melt
  line the shore just outside charged ice; a cold valley the old ice field that still
  holds charge.
- **Pressure**: each ray is a beam, a corridor at sea as wide as its force stays above a
  mark, narrowing as it fades; crossing beams reinforce. Where a beam reaches the water
  off a coast that stands open to the deep, the coast is crushed and worn back as far as
  the excess carries; behind a shelf the broken force wells up as fog, a plume carried
  inland on the wind until the ground rises. Fronts' wakes and storms are corridors.
- **Salt**: the dried pans and the fringes of closed saline lakes hold brine as long as
  the climate stays dry; glass flats are the driest pans; the seep is a plume downhill as
  far as the rain lets the brine last, further through permeable ground; dust a plume
  downwind; sabkha the low dry coast beside Pressure's still wakes; barrow heath the
  ground about a killing ground (Salt-rite burial grounds, rival battlefields, catastrophe
  ruins, and authored mass burials) and its downslope seep under its own burial-brine
  profile.
- **Greenwood** spreads, so its living ground is grown: fronts from springs, peat and old
  wood cross ground as readily as it roots growth, stopping at rock, water and ice where
  their vitality falls below living. Within it dry country is well meadow about springs
  and oasis elsewhere, poorly drained ground fen, the rest deepwood.
- **Veil** strains the front between Fire's and Aurora's, Pressure's and Aurora's, or
  Greenwood's and Salt's landscapes; living ground relaxes it, salt ground holds it. A
  tear opens at the heart of a strained front: a door's trace when stable, paired with
  another, a wider wild zone with another survey's ground when not.
- **Hallowed**: a ward is a halo about each vowed sanctuary and old centre, a corridor
  along the walked routes out from it scaled against an absolute highway reference load
  (invariant to unrelated roads elsewhere on the map), and a corridor along vowed
  `TempleDomain` borders; the rim is the shore outside where sanctity falls away.

The later of two crafts records where their landscapes share ground, as a meeting of
the two. Hallowed records what its wards hold back of every earlier craft. Crafts change
ice, rivers, coasts and rock through those products' effective views, and each
landscape kind warms, cools or wets the air over it for the processes after.

The world's past heads the climate stage. No history is run. The world-past process draws
three episodes from the seed: an older warm high stand, the last great cold with its
fallen sea, and a later wetter pluvial. Every process that keeps evidence reads the same
episodes, so their evidence agrees:

- **Ice** reaches as far as the great cold's cooling and leaves relict sheets, troughs
  and moraines there.
- **Lakes** fill each hollow again under the pluvial's climate. Where that lake stood
  higher, its dry bed and old shoreline remain.
- **Rivers** that reach the open sea ran on down the shelf at the low stand. Their
  drowned valleys carve bathymetric channels into the shelf off today's mouths
  (`Earthwork::ChannelBed`) and are kept as `Reference` records rather than active
  published river features.
- **The high stand** left raised shores on low open coasts.
- **Vents** carry a last eruption set by what feeds them: a moving structure, a spent
  one, or a hot spot's track, where they grow older with distance from its head. Time
  wears a cone lower and gullied. A vent is active, dormant or extinct by that age, and
  Fire's veins are spent where their vent is extinct.
- **Biomes** favour, on sheltered floors and footslopes, the regimes the great cold or
  the pluvial favoured.

Language families follow hydrology and come before the crafts (`languages.rs`,
[ADR 0025](adr/0025-cultures-languages-faiths-on-forming.md)). They run completely off
the station lattice using `forming` in three layers:

- **Old families.** A world has about one for every 700,000 km² of land, more as the
  diversity control rises; when homelands find no room apart, fewer are made and the
  count asked for is kept beside them. Homelands are drawn on livable ground (mild,
  watered, low, best by a river) and keep that ground. Each family's speech spreads via
  `forming::form` (`Extent::Partition`): fastest along rivers and over lowland, slowed by
  height, drought and cold, slowest across the sea. The first family to arrive owns the
  ground.
- **Expansions.** As many families as the expansions control asks (two by default)
  later overran older speech via `forming::form` (`Extent::Budget`), where families can
  reach one another's ground. Before each, the family with the most livable ground of
  other families within its reach is likeliest to expand next. Heights, drylands, cold
  and sea slow expansions far more than they slowed the first spread. Each expansion
  keeps its order, its age, and the share of each family's ground it overran; each family
  keeps the share of its first land it still holds.
- **Pockets and branches.** Where an expansion stalled, the older family survives as a
  relict, kept by its refuge: highland, desert, cold, an island, or only the end of the
  expansion's reach. A pocket smaller than 15,000 km² is absorbed into the speech around
  it. Each family parts per connected polygon component into dialect branches carrying a
  curated 1-step `VoiceDrift` (`Lenition`, `Fortition`, `VowelRaise`, `VowelOpen`,
  `Palatalize`, `Apocope`) and recording what set each apart: the homeland's core, a
  strait, a range, a refuge, or distance alone.

Each sea takes the family and branch of its nearest shore via prepared `LanguageLookup`.
Each family speaks with one of the five atlas naming cultures in `atlas-names`, chosen by
terrain/climate voice affinity and neighbor contrast. The ground keeps the old family
that first spoke there beside the one that speaks there now, so rivers, ranges, seas and
living things keep their oldest names under an expansion while towns take living speech
(with substrate-root + superstrate-ending compounding on conquered cities).

### Civilization

Civilization begins with a shared, immutable **World chronicle** (`world-chronicle`,
[ADR 0024](adr/0024-world-chronicle-and-candidate-loci.md)) running strictly off the
station lattice, mirroring `world-past`:

- **World chronicle** extracts latent candidate loci from published upstream features
  (distinct-landmass straits, fixed-scale natural harbours, navigable river mouths and
  confluences, landform passes on `NaturalRegions::links`, far-carried mineral provinces
  from `atlas-materials`, magic hearts, paired Veil doors, exact 3-craft overlaps and
  authored requests), merges same-landmass loci within a day's walk, and builds a sparse
  multimodal locus graph. Four explicit eras (`peoples`, `upheaval`, `rivalry`, `wonders`)
  co-evolve founding peoples by off-lattice folk affinities (recording deep language
  substrate without equating language with people or realm), blended entrepôts and frontier
  markets, twin Veil door ports, old-power conquests and threat-backed ruins, living realms
  with bounded claims, contested border keeps and watch-fortresses, sacred seats and rare
  non-political curiosities. Its output contract exposes per-place typed `presence` layers
  (`Native`, `RulingElite`, `TradeQuarter`, `Substrate`, `Refugee`, `Colony`, `Pilgrim`),
  active multimodal `corridors` with waypoints and volume, `HistoricRealm` seats and
  inter-realm relations (`Rival`, `Ally`, `Tributary`, `Member`, `SuccessorOf`), and role
  capability helpers while keeping `LocusGraph` private inside `world-chronicle`. Each
  activated place is sited geometrically off floodplains and dangerous country and keeps
  its full event log and structured cause IDs. Refined regions inherit their parent's
  chronicle unchanged.
- **Cultures, living languages and faiths** (`cultures`, [ADR 0025](adr/0025-cultures-languages-faiths-on-forming.md)) run off the station lattice via `forming::form_by_seed` (`Extent::Budget`) and declarative catalogues (`civilization/catalogues/{folk,ways,devotion}.rs`). Cast homelands come from `WorldChronicle.peoples`, authored homelands, and unseated habitable natural regions (`diversity` scales rural homelands; `familiar` governs catalogue vs. emergent `FolkKind`s). Majority `Lands` stay out of ice, dangerous wildlife country, wild zones, and remote wilderness (`at(p) == None`). Each homeland keeps a nested `Heartland` sized by `1 - openness` (isolationist heartlands enforce `>= 90%` own folk), contrasting `Regional Traditions` along natural regions, coasts, and navigable rivers, `Blended Cultures` and `Common Tongues` crystallized along chronicle corridors at trade hubs (`place.is_trade_hub()`), and overlapping causal `Ranges` (open-border frontiers blocked at crests/straits, conquered/overrun substrates, and trade diasporas). Ancestral faiths follow homeland ground and crafts; spreading faiths grow from `SacredSeat`s across cultural borders (`faith_reach`), form `Syncretic` faiths on non-exclusive overlap, and schism only across spatial barriers or conquered substrates. `CultureLookup::demographics_at(p)` reports multi-share cultures, languages, and faiths; `atlas-names` applies Tier 1 evolution (normalized Markov blending, substrate-root + superstrate-ending compounding, and legibility-guarded 1-step branch drift).
- **Settlements** (`civilization/settlements/`) run strictly off `Country::survey` and
  `StationGrid`, computing rural carrying density per `NaturalRegion` and
  `BodyKind::RiverPlain` zone via `GroundReader` and `Cultures` (zero on unpeopled or
  dangerous ground) and routing hinterlands and `satellite_of` linkage over a sparse
  region/river/coastal/door travel graph. At World scale, settlements realize every
  chronicle place regardless of census (keeping small contested keeps, ruins, sacred seats
  and arcane retreats visible beside great cities), turning non-anchored seats of
  `Pattern::Mobile` peoples into `Order::Camp`, sizing central places monotonically with
  culture `Ways.urbanism`, rural hinterland draw and `SettlementControls`, reading
  demographics from `Cultures::demographics_at` plus chronicle `presence` (preserving
  isolationist `>= 90%` heartlands and `CommonTongue` shares), and drawing organic
  built-ground envelopes with `forming::halo` clipped to dry workable land. At Region
  scale, settlements preserve every parent World place inside the frame by identity and
  chronicle, activate unused chronicle loci on peopled ground, and populate lesser places
  (market towns, villages, and nomadic camps) anchored to rivers, passes, resources,
  practised craft sites, and world-anchored peopled rural valleys spaced by travel cost.

- **Working land** (`civilization/provisioning/`) runs off `Country::survey` and
  `StationGrid`. Each language family in `Cultures::languages` tames wild everyday species
  from `Biota` suited to its homeland climate and living leanings (inherited on Regions).
  At World scale, `forming` draws bounded, single-polygon regional agricultural and
  pastoral belts around living settlements (splitting river floodplains for wet,
  flood-recession and irrigated fields, giving `ManagedWood` a wooded-margin niche, and
  assigning `Range` to mobile peoples); at Region scale, non-mobile settlements add inner
  von Thünen rings via `forming::halo`. `use_at(p)` queries tracts via pure-Rust
  ray-casting, cleared wooded tracts emit per-tract `CoverChange` clearings, and
  `Provision` totals feed `Economy` directly.
- **Economy** (`civilization/livelihood/`, `civilization/catalogues/goods.rs`) runs off
  `Country::survey` and `Network::build` over a sparse off-lattice multimodal `TradeGraph`
  (Tobler overland links + danger, asymmetric downstream/upstream navigable rivers,
  seafaring-gated coastal hops, paired Veil doors, and `WorldChronicle.corridors`). Living
  settlements (ruins excluded) aggregate supplies across the declarative `GOODS` catalogue
  from `WorkingLand` tracts, published `Resources` (including offshore upwelling fishing
  banks boosted by salt), `Wildlife` herd/monster yields (`AntlerHorn`, `MonsterSpoils`,
  `Remedies`), `WorldChronicle` ruin salvage (`Relics`), river-waterpowered urban
  workshops (`Tools`, `Cloth`, `Arms`, `Ships`, scaled by `GovernanceFacts`), and
  practised `Magic` crafts (recording the upstream `Landscape.id`). Gravity matching ships
  volume-accurate loads (barring Pressure's `Charges` from Veil doors), routes authored
  `partners` onto `TradeGraph` for real traffic/transit, and carries cross-border parent
  exchanges into refined Regions.

- **Realms** form off `Country::survey` and `StationGrid` via `forming::form_by_seed`
  from `WorldChronicle.realms` (living capitals, fallen predecessors, rivals, and
  contested keeps) plus governance-driven fragmentation and authored `independent` /
  `allegiance` controls. Each political `Form` carries distinct mechanics via `FormFacts`:
  kingdoms and temple domains project from capitals (temple domains preferentially over
  shared-faith ground), confederacies launch joint fronts across peer council seats,
  khanates sweep herding range while holding cultivated fields lightly, merchant city-
  states hold compact coastal hinterlands and federate into maritime `League`s along
  value-weighted sea/river/door trade, and Veil-door capitals project attenuated enclaves
  across paired doors. Separate overlapping `claim` geometries widen with `frontier` and
  absorb fallen-predecessor and overrun-substrate lands; diplomacy rests on km² claim-
  territory overlap, chronicle flashpoints, shared faith plus trade value, and hegemon
  claims; every `"hold"` feature sits on its settlement's actual coordinates, and Region
  refinement clips and preserves border-crossing parent polities.

- **Routes** realize multimodal travel off `Country::survey` and `Network::build` from
  `Economy` trade, `Realms` rule (capitals to seats and frontier keeps), pilgrimage to
  sanctuaries, `satellite_of` market feeders, and authored `required` / `protected` /
  `pins` controls, classified by absolute `density`-scaled load bands rather than map
  quantiles. Overland ways run local continuous-terrain A\* over `Terrain::evaluator`
  with world-fixed `atlas_chance::Noise`, polity-driven builder styles (winding herd
  tracks through monumental or surveyed-straight causeways), trunk-first sharing,
  `Wildlife` lair/danger and `protected` avoidance, and herd/spring/ruin/valley magnets,
  placing `WaterNetwork` crossings (`ford`, `ferry-crossing`, `bridge`) and terrain-crest
  `Pass`es. `RiverRoute` traces published `WaterNetwork::reaches` polylines; `SeaLane`
  and strait `Ferry` (`<= 45 km`) run wrap-aware open-water A\* steered by `Wind`,
  `Ocean` surface currents, coastal cabotage, and sea-ice/storm avoidance. Deterministic
  endpoint-keyed `Way.id`s preserve and refine parent routes on Region maps without
  duplicating them.

- **Regional places** (`civilization/places.rs`, `civilization/works.rs`, declarative
  catalogue `civilization/catalogues/places.rs`) run off `Country::survey` and
  `StationGrid` (both retired along with `network.rs` and `CivilCache`), reading
  continuous terrain, `WaterNetwork`, `Resources`, `Magic`, `Cultures`, `WorldChronicle`,
  `Settlements`, `Economy`, `Realms`, and `RegionalWays`. Landmarks clip strictly to dry
  land. World scale keeps story-bearing and major-seat works (palaces, first temples,
  sanctuaries, pass fortresses from `RegionalWays::passes`, rival battlefields along
  border/road seams, geography-anchored great works, `WorldChronicle` catastrophe ruins
  and overrun-substrate ruins, major craft halls/academies/harbours/mines/dams); Region
  refinement populates ordinary town halls, local workings, ferry landings, and road
  waystations. Quarries and surface placer mines cut elevation earthworks and emit
  `CoverChange` clearings (vein mines stay underground), and dam reservoirs amend
  downstream hydrology, elevation, and cover. Salt-rite burial grounds, battlefields,
  and catastrophe ruins emit `DeathSite` practices into `magic-barrows`; vowed sanctuaries
  and temples feed `magic-hallowed`.

Publication decides what the map shows. Every product offers its records to the
gazetteer in `atlas-generation-v2`, which gives each kind one treatment:

- A **reference** record stays in its product for later processes and is not shown:
  small streams and distributaries, surface cover, resources, hazards, fault traces,
  rock provinces and magic source records.
- A **mapped** record is shown as it is.
- A **place** is shown and named.
- A **describing** record is not shown; what it says is shown on the record it
  describes. A biome region's community lists its living things on the region and on
  the place it joins into; a town's trade and the realm it holds with are shown on the
  town.

Each product publishes a kind on its subject's layer: a river's plains, mouths and falls
on Rivers, a basin's flats and old shores on Lakes, ice and its relicts
on Ice, coastlines and shore forms on Land and coasts, currents on Oceans and seas. The
feature-kind catalogue (`FEATURE_KINDS`, read from `atlas-publication/src/catalogue.json`)
keys every kind by its layer and kind and gives it a group, a label and, for a kind drawn
at its true size, that size; a reader finds it under layer, then group. A generated map
that publishes a kind the catalogue does not deliver fails. The layer catalogue
(`LAYERS` in `atlas-publication/src/layers.rs`) declares the layers in the order readers
meet them.

Places of a joining class (ranges, forests, deserts, marshes, fungal canopies) that lie
within the class's distance of each other join into one named place. A record with none
to join is itself the place, and it keeps its identity and any name an author gave it.
Landmasses are continents or islands by their size. On the wildlife layer, herd grounds,
breeding colonies, lairs and groves are places; other ranges and migration routes are
mapped.

Beside its treatment, every kind has a prominence (`prominence.rs`,
[ADR 0022](adr/0022-prominence-everyday-rare-and-individuals.md)), and every shown record
carries its tier. The `PROMINENCE` catalogue lists the kinds that are rare or can stand
out; a kind it does not list is everyday. Everyday kinds fill the world: mountains, forests, towns, drakes.
Rare kinds are instances as many as their process makes: volcanoes, craters, sanctuaries,
observatories, lairs. A kind whose instances can stand out declares a neighbourhood and a
margin (with per-seat selection for city landmarks so multiple wonders in one metropolis
promote their foremost work instead of cancelling each other). The notables process, last
of the civilization stage, collects the instances of every domain with the salience their
processes own: a summit's height, a settlement's people, a temple's, palace's, academy's,
fortress's, battlefield's, ruin's, or prestige-weighted great work's measure, and a
lair's holder's size, age and ground. An instance is an individual when it exceeds every
other of its kind and class within the neighbourhood by the margin, or, with none that
near, is at least its kind's middle instance. A refined map compares at a quarter of the
world neighbourhood, keeps its parent's individuals that it holds, and authors can raise
or lower an instance. Publication shows an individual on its instance as a named place.

Each place is named in the language of its ground (host `geology/naming`). Rivers,
ranges, seas and other places of the land take the culture of the family that first
spoke over them. Settlements, realms, peoples and landmarks take the language of the
people living there, a daughter of its family's speaking with its family's culture. A
great work, a seat of power or a burial ground is called by what it is (the Ice Library,
the Council Hall, the Burning Ground). Each family and living
language draws its own names from that culture. The class adds its term: River,
Mountains, Lake and so on. An authored name comes first, and no two places share a name.
Living things are named from their tree. A lineage takes a word in the culture of the
family whose ground it arose on, with a word for its kind; a bestiary creature keeps
the name readers know. Below it, a species on one of several kinds of ground adds that
ground (Plains, Wood, Marsh), a form adds its climate (Boreal, Tropical), a population
long apart adds a word of its own land's speech, and a bestiary species adds its own
name (Red Dragon). Every record that lists a living thing gives its name and its chain,
lineage first. Every creature or plant of legend has a name of its own with its kind
(Ystad the Gold Dragon) and its lair or grove is named after it (Ystad's Lair). Herd
grounds and rookeries take the name of their first species; a second ground or rookery
of a kind is unnamed. A great mountain is
known by its word alone; other individuals keep their place's name. A refined map speaks
its parent's language families, so its places keep their names. The world's living kinds
and the wildlife places it fixes (its lairs, groves and ranges, carried whole to every
refined map) are named first, each among all of the world's others, so a clash between
two names settles the same way on every map.

### Urban and street composition

Settlements below the city/district threshold (hamlets, villages and small towns) skip Urban composition unless pinned and refine directly in Street view; cities above threshold refine in two levels (`City -> Street`) with hole-free child framing (`atlas-generation-v2/src/draft.rs`) that retains countryside margins around cities and coasts/ocean when framing coastal selections.

- **City program** (`urban/character.rs`, `urban/program.rs`) derives an orthogonal `CivicOrder` and `OrderPosture` from cultural governance plus an optional practised `CityCraft` across all seven magic systems, sites distinct district centres by physical catchment rather than a fixed count, draws economic role, social character and evidenced `DistrictTrait`s, classifies regional and authored destinations into `MajorWork`, `Hotspot` and `Park` records, and composes spatial `Demand` responses without type-ID branching.
- **City layout** (`urban/layout.rs`, `urban/ways.rs`, `urban/partition.rs`) forms an organic non-circular built body and outskirts via `forming::form`, walks multi-era enclosures and gates (unwalled, partial, single, or nested/ruined walls) against terrain/water barriers and fortification posture, routes two-stage curved, terrain-graded principal ways and interior collectors, sites non-circular interior parks and scaled major-work compounds, and partitions the built body into terrain-, ecology- and climate-responsive districts and tracts.
- **Street layout** (`street/access.rs`, `street/network.rs`, `street/grower.rs`, `street/catalogue.rs`) selects one of eight declarative `StreetStyle`s from civic order, posture, social character, traits, craft and site slope/water/wind, then grows a curved, planarized, terrain-graded street graph (`thoroughfare` -> `street` -> `lane` -> back-lane -> `alley`/stairs -> `track`) with convergence `OpenSquare`s, automatic feasible bridges/fords and bounded grading, and a district-boundary collar so boundaries never act as walls.
- **Local holdings** (`street/holdings.rs`, `street/parcels.rs`) extracts developable faces via batched GEOS overlays, subdivides closed dense urban blocks 100% with frontage-seeded clipped Voronoi cells, sliver merging, flat-backed open-rim bands and interior courts/gardens, spaces low-intensity rural/estate homesteads with noise-modulated green yards, partitions working-land tracts into field strips/pastures/orchards with a sited `Farmstead`, and records measured frontage, depth, corner, `square_facing`, `court_access` and spatial standing.
- **Premises** (`street/premises.rs`, `street/siting.rs`, `street/catalogue.rs`) walks holdings in priority order using declarative `PremisesKind` (19) and `TradeSpecialty` (22, including 7 magic-craft) catalogues and flat `Vec` link standing and trade-clustering fields with 1-hop junction propagation. Dense urban wards achieve ~85–97% buildable lot occupancy with lot-extent GEOS attached rows, shopfronts, tenements and courtyard halls; rural villages and hamlets pace compact detached cottages/farmhouses (plus optional rear outbuildings on large farmsteads/estates) against census. Shops and workshops carry mixed-use upper-floor occupancy, foundations grade and clear woodland automatically up to physical slope feasibility, and every building receives a deterministic odd/even street address per `published_way`.
- **Local works** (`street/services.rs`, `street/millrace.rs`, `street/catalogue.rs`) ranks local service sites against the `SERVICES` catalogue's per-kind catchments, population thresholds, spacing and civic/social/premises affinities, siting communal dug wells, downhill urban sanitation, square-anchored markets, wall/gate watchhouses, shrines, schools, public workshops, evidenced `CraftWard` sites and automatic gravity-feasible smoothed millraces. It suppresses duplicates of `RegionalPlaces`, `CityProgram` destinations and `CityLayout` parks, builds non-circular lot-aligned outdoor footprints, and publishes point references on `landmarks` when housed inside an authoritative `premises` building. Empty ground can remain unoccupied.

Later works can revise earlier geography within their footprint. Ice, then running water,
solution and weathering, reshape the terrain in one pass each, with no feedback loop. The
drainage station lattice (`hydrology::Mesh` and `StationGrid`) is strictly private to
`hydrology`; no later stage lays or reads it. Each hydrological pass works on its stations
at `1×` watershed spacing to conserve catchment water balance and lake fills: it wears
ground by its work and the rock's erodibility, carries the material down its flow, and lays
it where that flow slackens or ends, as fans, plains, filled basins, till and outwash. What
it carries is conserved. Material either settles on land, or leaves at the coast, where
some of it builds deltas. Relict ice presses the land down. When adaptive detail (`M > 1×`)
is active, rivers then run `1..=log₂ M` telescoping curvilinear valley-ribbon passes over
the post-ice fine terrain so channels thread sub-cell gorges and saddles and re-anchor
tributary streams while preserving `1×` discharge, attach localized `FinePatch` valley
incision and alluvium overlays to the `Reshaping` displacement field, and append
`SurfaceChange::Detail` triggers for later stages. The terrain reads `Reshaping` (station
field, sub-station fractal texture, and feather-blended fine valley patches) at any
resolution, so a refined region sees the same reshaped ground. The fields also publish
landforms and deposit kinds. Ground worn below sea level where it opens to the sea becomes
sea. Ground an author protects, or that lies outside a confined footprint, keeps its
height. Ice reshapes the ground before water routes over it.
Working land and building foundations clear vegetation automatically where physically
feasible. A permitted dam can impound water, and a gravity-feasible millrace diverts
part of a stream and returns it downstream. The finished map records the causing product
and the revised features.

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

What a map shows follows from its extent and quality alone (`ScaleContext`): a Standard map of any extent places features down to about 1/300 of its size, Draft twice that and Fine half. Features keep their own size on every map and read nothing from a solver's mesh.

Draft, Standard and Fine also set the mesh step solvers work at (`Measures::step_m`) and default dyadic adaptive detail (`Scale.adaptive`: `M ∈ {1, 2, 4, 8, 16, 32}`, defaulting to `Draft = 4×`, `Standard = 8×`, `Fine = 16×` on World, Region and City maps, and `1×` on hex Street and Ground maps unless overridden in setup or `--adaptive`). Setup estimates base cell area, finest adaptive spacing and active sample budget for the selected extent. A region inherits the parent's quality unless the creator chooses another. Its scale level advances with selection depth and area. On small continental maps, the elevation grid retains enough samples across the extent to describe bays and mountain flanks. The setup estimate includes this adjustment. Street and ground derive sampling distance from the chosen hex size.

`Terrain::detail` builds a `2:1`-balanced quadtree `DetailMap` over the frame (`depth 0..=log₂ M ≤ 5`) whose octave trigger bands narrow proportionally to `base_m / 2^k`, keeping feature refinement `O(M)` along 1D coasts, straits, terrane sutures, fault traces, scarps, crater rims, glacier margins and river channels:

- **Continents and structure** separate straits in physical metres and refine island rims and `2:1`-graded terrane contacts across `1..=log₂ M` dyadic passes while locking macro block ownership so continent and province layout remain coherent across quality tiers.
- **Elevation and surface tiles** unlock fine `Evaluator` octaves down to `detail.at(p)` inside trigger bands (covering coastlines, terrane contacts, tectonic belts, all topographic landforms, glaciers and rivers) while keeping quiet interiors textured down to `base_m / min(M, 4)` so background hills stay natural on upscaled rasters. Published uniform World and Region GeoTIFF rasters upscale by `M×` up to a `≤ 3,400 px` long-side cap while vector features, `Surface` queries, hydrology, `forming` and regional captures retain full `M×` precision.
- **Place forming** (`forming::Edge::of_detail`, `FieldTracer`, `level`/`band`, and `form`/`form_by_seed`) subdivides crossed contour and tolled interface squares dyadically inside `DetailMap` trigger bands with canonical shared-edge profiles, so language families, magical crafts, ecology and civilization processes pass `&Terrain` / `&DetailMap` and manage zero resolution scalars.

### How a world is constructed

1. **Plan and grow land.** Continents budgets dry area after pinned outlines and
   grows competing fronts on a jittered Voronoi partition. Growth uses the full
   pole-to-pole frame and reserves a ragged margin at open east–west edges. The
   chosen north and south limits clip the result, and the cuts produce no
   coastline. World dimensions determine the number of sites,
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
   Regional variation in metres adds embayments and promontories. The coast's
   finer character comes from its reaches' forms (step 3).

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
   Island chains rise off a mainland's shelf or over a plume in open water. Each
   draws a chain form (`atlas-chance/src/forms/chain_form.rs`) for its setting, the cold of its
   latitude and its size: a volcanic arc, a barrier chain or a drowned-coast
   archipelago off a shelf, a hotspot track or, in a warm sea, an atoll ring over a
   plume. The form runs the chain's course, shapes its wander and lays its islands
   along it ([shape profiles](shape-profiles.md#chain-forms)). A shared
   broad meander bends the whole coast, then the polygon components, holes and
   neighbours are checked.

   Each coastline is then cut into reaches from its first point, and each reach
   draws a form from the coast-form catalogue (`atlas-chance/src/forms/coast_form.rs`) for the
   cold its shore knew and its margin's origin. That cold is the sea-level air of the
   world's last great cold at the reach's latitude, from the authored past and
   temperature controls that ice's relict glaciation also reads: fjord coasts where
   the great cold was severe, barrier coasts where it was mild, headland-and-bay
   coasts between. A severer great cold carves fjords nearer the equator. The reach is shaped by its form's
   organisation from the world's finest length up to two growth cells, below which
   the flood does not organise the shore: inlets, capes and detached islands, each by
   physical size ([process noise](process-noise.md)). Straits and pinned land stay as
   they are. Reaches are recorded on their landmass and published as coast-reach
   features with their form and cause. Elevation reads the nearest reach's form for
   how far the shore's lowland reaches inland, so a fjord coast rises close behind
   the water and a barrier coast lies before a plain.

   A refined region cuts its parent's coastlines into reaches the same way, draws
   each among the finer forms of the parent reach it lies on, weighed also by the
   relief behind the shore and by how far the parent's rock grain runs along it
   (ridges along the shore drown into a Dalmatian coast, across it into rias), and
   shapes it inside a fence along the region's edge between its own finest length
   and the parent's. The coast leaves the region where the parent's did, and
   neighbouring landmasses never meet. Where the parent's crafts remake a shore the
   region's reach takes that wonder's form whatever the parent reach was: steam
   where Fire meets Pressure on the coast makes a steam-fractured coast, Aurora
   meeting Pressure a breached coast, Aurora's charged ice on the shore a
   crystalline coast; the earth's forms give way as the wonder strengthens. A world's
   coasts are drawn before its crafts, so these forms appear only in regions.

   The catalogue holds eight Earth forms (fjord, skerry, ria, Dalmatian,
   headland-and-bay, cliffed, barrier-and-lagoon, reef-fringed), each fitted to a real
   coastline at regional and whole-coast extent, and three wonder forms fitted to
   synthetic teachers built from their causes. Steam-fractured and crystalline coasts
   are drawn along fixed facet bearings from the rock grain at every length.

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
   Plateaus and basins have a connected interior, edge grade and tilt, and an
   outline shaped by a rim form ([shape profiles](shape-profiles.md)): canyon-cut,
   mesa-and-butte, lobate flow front or sag-basin rim.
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
The local atlas client can keep candidates unpublished in the LAN workspace
and accept one later. The Python publisher writes the effective features and
terrain raster to the same finished-map format on both servers. The host retains
the generator checkpoint separately for later authoring.

A child candidate references its living `parent_map_id` and selected polygon
([ADR 0034](adr/0034-living-parent-boundary-and-multiscale-refinement.md)). During child
Geology, `Terrain::capture_parent` samples the immediate (`depth = 1`) parent's effective
terrain — including parent river/glacial reshaping and height anchors — into a child-owned
adaptive `f64` `.parent-surface` sidecar so runtime terrain evaluation needs no ancestor
packs in memory (`Terrain.parent = None`). Both Regional (`Country`, `Province`, `Local`)
and Local (`City`, `Street`, `Ground`) maps use this captured parent surface as their
macro baseline across the entire interior, adapting smoothly across the `0 m` shore datum
where regional coastlines refined, adding zero-mean centered band-pass relief residuals,
synthesizing finer feature-owned dendritic ridges, canyons, and volcanic barrancos on
overlapping and off-screen `Landforms`, and composing child `Reshaping` as residual height
deltas so inherited trunk valleys never double-carve. An authored world or region can also
supply the initial land polygons; those coasts become pinned inputs in a new map.

Publication measures summit height and prominence on the terrain's adaptive
detail cells. The descending contour sweep joins neighbouring cells across
detail levels and across wrapping world seams. Outcrop and ledge heights
come from the same terrain evaluator. The display grid controls only the
output raster.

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
make ENGINE=v2 local-up
time scripts/local-atlas.sh --v2 world --name Timing-42 --seed 42 --width 6000000 --height 3000000
```

## Features across map scales

A waterfall, a volcano and any later feature that must stay itself from the world map
down to a street or ground map is resolved by
[`crates/atlas-generation-v2/src/resolution`](../crates/atlas-generation-v2/src/resolution/mod.rs)
([ADR 0031](adr/0031-library-owned-scale-resolution.md)).

- **What is stored.** Each feature is one `Subject<D>` in a `SubjectSet<D>` stored beside
  the product of the process that owns it. A record expresses its epistemic commitment:
  either an aggregate **`Distribution`** over a `Course`, `Network`, or `Region` support
  with a physical `budget` and characteristic `spacing_m`, or an **`Established`**
  occurrence carrying distinct Radius Test extents (`Radii`: body `extent_m`, system
  `localize_m`, and optional `constituent_m`), positional `Locus.uncertainty_m`,
  `articulated` and `decomposed` flags, occupied `Body`, and cross-process `Effect`s.
- **The scale step (`resolve`).** On every map the library inherits parent subjects
  (including off-map bodies and effects reaching into the frame), opens aggregate
  `Distribution`s discounted against inherited distributions and established occurrences,
  localizes occurrences whose `localize_m` spans `ScaleContext.resolve_m` (skipping any
  `Id` already recorded in the parent's pack-header `id_index` via `contains_id` with zero
  off-map chunk reads), settles coarse loci within `uncertainty_m` onto finer carrier
  sites, articulates `Body` and typed physical `Ground` **once** when `extent_m` spans
  `ScaleContext.detail_m`, recursively decomposes complexes into `PartOf` constituents
  when `constituent_m` spans `ScaleContext.resolve_m`, and shapes `Effect` footprints when
  `reach_m` spans `ScaleContext.detail_m`. Articulated waterfalls/mouths and road
  bridges/passes co-lock as fixed corridor waypoints during child river and road
  refinement.
- **Rank-ordered occurrence streams.** A distribution's support holds about one occurrence
  per `spacing_m`, so a river twice as long holds twice as many falls rather than falls
  twice as tall. Occurrences draw deterministically in rank order (largest first) from the
  distribution's own lineage `Id`, so neighboring crops and direct scale jumps localize
  the exact same features and spend the budget once.
- **Families (`FAMILIES`).** A domain implements `Family`, defining only how its kind
  behaves and what typed `Ground` work `articulate` emits.
  - **Cascades** (`hydrology/waterfalls.rs`). Super-grade perennial river intervals open
    steep-stretch descent `Distribution`s via `organize_along_course`. Localized
    occurrences draw `CASCADE_FORMS` (`Waterfall`, `Cataract`, `Rapids`) from local rock
    and hydraulic context. Cascade resolution runs before `reach_forms` so articulated
    plunges (`BRINK_PLANFORMS × FLOW_SPLITS × INCISION_MODES × TOE_RESPONSES`) cut their
    scarp/gorge earthworks once and modulate `channel-surface` widths, plunge pools, and
    mid-brink islands in one pass. Finer maps decompose cataracts into `PartOf` ledges
    and island-split brinks into `PartOf` divided arms. Plunges and cataracts emit
    downstream-drifting `EffectMedium::Spray`.
  - **Volcanics** (`landforms/volcanics.rs`). Active volcanic and rifted provinces open
    edifice-area `Distribution`s; macro centers count against the budget first, and
    further centers localize along fracture networks (`organize_on_network`) into
    `EDIFICES`, raising `Arc<Form>` relief once on first articulation, decomposing into
    `PartOf` summit craters/cones and flank fissure vents, and emitting fracture-aligned
    `EffectMedium::Heat`.
- **Ground is built once.** `Family::articulate` emits physical `Ground` work on the first
  map whose fine mesh resolves `extent_m`. Metric maps inherit vector cuts as
  amendments and apply them once, separately from the parent's reshaping and grading.
- **What other processes read (`Presences`).** Downstream processes query occupied bodies
  and environmental media (`MEDIA`: `Heat`, `Spray`) through `resolution::Presences`:
  Hydrology (thermal springs), Magic (Fire anchors), and Ecology (off-map volcanic aprons
  plus waterfall `Spray` mist drip and fog in `ecology/regions/conditions.rs`).

## Spatial representations

Generation asks the same spatial questions millions of times, so each is answered from a
structure built once rather than by the geometry engine per point:

- **Which rock is here.** `structure::ProvinceLocator` finds the province holding a
  point through an index of province envelopes and each outline prepared once. Terrain
  height, drainage stations, ecology and Fire use it for the province's crust;
  `structure::Lithology` adds the rock its arrangement lays at the point.
- **The outline of a field.** Inside `hydrology`, lakes, glaciers, hydrological landforms
  and old shores trace their boundary directly from the private station lattice's faces.
  Downstream, `forming::FieldTracer` (range feet, shelf edges, climate contours) and
  `forming`'s `level`, `band` and `form` tracers subdivide crossed coarse quads dyadically
  down to `DetailMap` (`2..=64` shared-edge intervals) where a contour or tolled border
  runs: edges two inside faces share cancel, and the rest chain into rings, split where a
  ring passes a vertex twice. A hole belongs to the smallest shell holding a point of its
  own edge. No union of cell pieces.
- **The land a process sees.** The land after ice, water and the crafts changed its
  coasts is derived once per set of revisions it depends on and kept on the checkpoint
  (`stage::Derived`), so every later process and every reply reads the same land. Each
  landmass is cut once by all the drowned ground that reaches it and joined once with
  all the shore that emerged beside it.
- **Ecology at a point.** Soils, biomes, cover and species arenas keep one value per
  place, so a query finds the place holding the point through an index of the places'
  shapes — a body before the region around it — and reads its value; a soil at a known
  height reads the catena level that height stands at. Authored areas, scars and later
  cover changes are searched as shapes.
- **Reach of a line.** Magic forcing and terrain earthworks keep their lines as segments
  in `spatial::LineIndex`, searched at their own reach, with supports prepared once.
- **Land as one area.** Landmasses are gathered as they are; only pieces that meet,
  such as copies across a wrapping seam, are dissolved (`spatial::gather`).
- **Shapes inside a mask.** Charting, publication and dry-land cuts keep a shape whole
  when its mask covers it, and cut only the shapes that cross it.

## Libraries and checks

| Need                                | Where                                                               |
| ----------------------------------- | ------------------------------------------------------------------- |
| Chance, noise, fractals, walks      | [Process sampling guide](process-noise.md)                          |
| Features that persist across scales | [`resolution`](../crates/atlas-generation-v2/src/resolution/mod.rs) |
| Packed collections and work buffers | [`crates/atlas-hpc/src/lib.rs`](../crates/atlas-hpc/src/lib.rs)     |
| Fast tests on explicit inputs       | `cargo +stable test -p atlas-chance -p atlas-generation-v2`         |
| Benchmarks                          | `make ENGINE=v2 test-perf`                                                    |
| A generated map to look at          | [Local atlas](local-atlas.md)                                       |
