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
drainage use that climate and terrain. Soils, biomes, species, cover, fauna and resources
then supply settlement, land use, trade, affiliation, territory, routes and regional
works.

Ecology works on the drainage stations. Soils sample them once into a landscape that
every later ecology owner reads: each station's height, slope, hollowness, upslope area,
the water its drainage reaches, how far above that water it stands, the rock under it
and what water, ice or the sea laid on it. Routing fills hollows to their spill, so
closed basins are known.

- **Soils** derive each property on its own: depth from weathering, erosion and creep
  gathering at the foot of a slope; texture from rock and deposit; drainage from texture,
  slope, height above water and how much water gathers; salt in dry closed hollows and
  around salt lakes; nutrients, organic matter and how fast fungi and microbes decay
  what falls. Ground that stays wet is a river's gley, a groundwater fen or a rain-fed
  bog by the water that keeps it wet. Alluvium above the flood stage is a terrace; below
  it, floodplain. The soil kind is read from these properties.
- **Biomes** admit, at each station, the regimes its limits allow. Each limit holds on its
  own: summer warmth and season length, winter cold, water against demand with the soil's
  store and a reachable water table, the dry season, flooding and airless ground, salt
  and rooting depth. Fungal canopies are possible where organic, moist ground decays.
  Seeded fronts of each admitted regime compete over the land. They move faster where a
  regime suits the ground and where its region leans to it. The same terrain can
  therefore hold closed forest or open woodland, marsh or fungal mire. Crafts give their
  ground the lore habitats of their media. Sheltered floors and footslopes favour the
  regimes the great cold or the pluvial favoured. Water stations hold shallows, shelf,
  deep sea or lake water.
- **Biogeography** keeps the world's living things as one tree: a lineage (a kind a
  reader learns once), optional groups, a species for each kind of ground it lives on,
  and a form of a species for each climate it spans. Land and sea divide into arenas,
  each a connected body of land or water. Each kind of member a community needs (a
  canopy tree, a herd grazer, a hunting flyer) arises once as a lineage in one arena.
  It spreads as far as its dispersal carried it over the land's history: across the
  water that stayed open when the glacial sea was low, and between blocks that rifted
  apart. A population long apart across a wide crossing or a rift is a group of its own
  species. A large arena no lineage of a kind reached grows its own. A lineage combines
  independent choices: body plan, feeding role, dispersal, how it lives with its kind,
  and traits of its body. Each species adds the habits and traits its ground calls for.
  An arena's style weights giant, luminous and armoured forms and the prominence of
  fungi.
  - **The bestiary** (`ecology/bestiary.rs`) holds the creatures readers expect:
    dragons with their chromatic and metallic species, gryphons, giant spiders, sea
    serpents, unicorns, treants, mandrakes and glowcaps. Each entry fixes its body
    plan, powers, rarity and, for each species, the ground it needs, such as fire
    country, high rock, swamp, coast or deep sea. The familiar control sets how many a
    world holds, and authors can include or exclude one by name. A world places each
    creature where its ground is, in the arenas it could spread to, kept to that
    ground. Common and uncommon creatures fill their ground beside everyday kinds. Rare
    and legendary ones are counted one by one: each entry states the territory one of
    its kind holds, and its rarity the share of the territories its ground offers that
    its kind fills. Adding an entry is all a new creature needs.
  - **Signature species** belong to one distinctive landscape: land apart across wide
    water, ground a craft made its own, fungal and salt country, heights, a desert's
    heart, a great wetland. Each holds several, across the kingdoms, in number by its
    size and the diversity control. Each signature leans further from the ordinary than
    the staples, bears its ground's mark, and carries a trait a game can turn on.
  - A refined map keeps its parent's tree and adds signatures for distinctive
    landscapes too small for its parent to see.
- **Flora, fungi and natural cover** fill each regime's tallest growth, ground layer and
  fungi from the species of its arena that live there. A dominant species of each layer
  grows out on competing fronts. Fires, windthrow and floods are a finite set of dated
  scars grown across the ground each can cross, so recovering ground stands in grass,
  shrubs and young growth among old canopy. Street and ground maps hold trees,
  mushrooms, shrubs, reeds and boulders sized by their species.
- **Fauna** occupies each animal species' stations as its food there feeds it: grass for
  grazers, woody edges for browsers, fungal growth for fungus-eaters, the shallows for
  filter-feeders. Hunters and scavengers occupy ground by the animals they take there,
  and one with nothing to take has no range. Herds hold broad grounds, territorial
  animals spread over good ground, and solitary animals keep their best ground.
  Colonies hold a few breeding grounds. Migrants have summer and winter ranges joined by
  the easiest route for their kind. Fauna also records what a reader meets where. Each
  distinctive landscape is a haven listing its signature species and the bestiary
  creatures that keep to it. A creature counted one by one divides its ground into as
  many territories as it has room for, spread evenly over it, and holds each as often as
  its rarity allows; each held territory is a lair (a grove for a plant) instead of a
  range. A refined map keeps its parent's lairs. Each biome region has a community of
  its dominant plants and fungi and the animals that range it.
- **Resources and hazards** keep their source. A few mineralised fault systems yield a
  commodity from their rock. Precious ones wash into placers down their rivers. Stone,
  clay, gravel, salt and peat lie where the soils hold them. Timber, forage, fungal
  harvests, game and fish come from cover and fauna. Hazards keep their cause: floods,
  slides and avalanches down their runout, live volcanoes, storms, the tears of magic
  and venomous species.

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
- **Biomes** favour, on sheltered floors and footslopes, the regimes the great cold or
  the pluvial favoured.

Language families follow hydrology and come before the crafts (`languages.rs`). They
are a short history of the ground in three layers:

- **Old families.** A world has about one for every 700,000 km² of land, more as the
  diversity control rises; when homelands find no room apart, fewer are made and the
  count asked for is kept beside them. Homelands are drawn on livable ground (mild,
  watered, low, best by a river) and keep that ground. Each family's speech spreads on a
  rough front: fastest along rivers and over lowland, slowed by height, drought and cold,
  slowest across the sea. The first family to arrive owns the ground.
- **Expansions.** As many families as the expansions control asks (two by default)
  later overran older speech, where families can reach one another's ground. Before
  each, the family with the most livable ground of other families within its reach is
  likeliest to expand next. An expansion carries its speech about one and a half
  homeland-widths over easy ground from all the ground it holds. Heights, drylands, cold
  and sea slow it far more than they slowed the first spread. Each expansion keeps its
  order, its age, and the share of each family's ground it overran; each family keeps
  the share of its first land it still holds. Most families never expand, so a few grow
  large while the rest stay where they began.
- **Pockets and branches.** Where an expansion stalled, the older family survives as a
  relict, kept by its refuge: highland, desert, cold, an island, or only the end of the
  expansion's reach. A pocket smaller than 15,000 km² is absorbed into the speech
  around it. Each family parts into about one branch (dialect) for every 210,000 km²
  of its ground at diversity one, more as diversity rises, and one more for each piece
  of its ground cut off from the rest. Branches part where travel between them is
  longest, across water and heights. Each branch keeps what set it apart: the homeland's core, a strait, a
  range, a refuge, or distance alone (on ground an expansion took, the speech it
  replaced).

Each sea takes the family and branch of its nearest shore. Each family speaks with one
of the five atlas naming cultures in `atlas-names`, each built on a corpus of real place
names, and neighbouring families use different cultures where possible. The ground keeps
the old family that first spoke there beside the one that speaks there now, so rivers,
ranges, seas and living things keep their oldest names under an expansion while its
towns take the newer speech.

### Civilization

Civilization stands on ecology's stations ([ADR 0023](adr/0023-civilization-on-the-country.md)).
The country (`civilization/country.rs`) reads each station's soil, air, biome, cover,
river, ice, resources and craft landscapes, and what its ground supports for each way of
living: fields, herds, fish, foraging and fungal beds. Its travel graph costs each link
in metres of level road: slope (Tobler), marsh, deep forest, desert, ice and the Veil's
shifting ground slow walkers; a river too large to wade adds a crossing; navigable rivers
carry boats at a tenth of a road's cost downstream and a fifth upstream; the sea costs a
twentieth once a cargo is aboard a harbour; a Veil door joins its pair for the keepers'
toll. Every civilization owner measures nearness on this graph.

- **Peoples** (the cultures process) run first. Each language family holding land is
  the trunk of a tree, and each people's language descends from the branch spoken
  where it arose: its folk belong to an ancestry (`ancestries.rs`: humans and the
  familiar dwarves, elves, halflings, orcs, gnomes and goblins, each claiming the family
  whose land is plainly its own; a familiarity control and author requests decide which
  appear). As the family spread it parted into peoples, seeds spaced by travel over its
  land, each holding what its front reaches first; where a people's land offers another
  living, the folk there form a regional tradition. A people's ways come from its
  ground and ancestry on separate axes: its livings by how most of its land is lived on,
  settlement pattern, urbanism, governance, kinship, building, rite of the dead, and the
  crafts it practises where their media lie on its land. Each family keeps an ancestral
  faith turned to what its homeland holds, some peoples break from it, and a few faiths
  carried from holy places spread over the peoples they reach. One past is kept: the
  strongest peoples overran their neighbours as far as their reach held, and the
  overrun stay beneath them as minorities with their old land; along every border
  neighbours live among each other.
- **Settlements** spread country folk over every station by the people's livings and
  the ground. Central places are founded order by order, metropolis to market town,
  each in proportion to the folk within a day's reach and what its site offers
  (harbour, navigable river, crossing, col, worked vein, fishing grounds, a craft's
  medium, a holy place, a defensible height over a mixed frontier), where no place of
  its order stands within its spacing and enough folk live within reach. A world founds
  cities and towns; a region adds market towns and the camps of moving peoples. A place
  draws people from the reach of every order it serves, so a few cities stand far above
  the towns around them; its built ground grows as its people to about the
  three-quarter power. A place keeps every function its site offers, its peoples and
  faiths, and why it stands there.
- **Working land** gives each station a use by the people's ways and the travel to
  market (von Thünen): orchards and the best fields close in, wide fields and managed
  woods beyond, pasture, summer grazing and herding range further, foraging grounds
  past that. Led water, flood-sown and flooded fields and terraces need the people
  that makes them. Each family tamed a grain, a pulse, a fruit tree, a cap, herd and
  draught beasts and fowl from the wild species of its homeland. Each place's country
  grows a surplus or falls short against its people.
- **Economy** joins neighbouring places into a network (`network.rs`): one search from
  every place divides the country, and places whose shares touch are joined by the
  cheapest way through. Each place makes staples, bulk goods, ore and stone, wares and
  its crafts' goods (cores, crystals, brine, sap, charges) and wants what it lacks; goods
  go to buyers in proportion to supply and falling with journey cost, each kind its own
  reach. Pressure's charges cannot pass a door. Exchanges, transit and prosperity follow,
  and a town's trade is shown on the town.
- **Realms** take the form the people's governance gives them: kingdoms and temple
  domains hold the ground their seat reaches, confederacies share it among seats,
  merchant cities hold close hinterlands and join leagues along their sea trade,
  khanates hold herding range and not the fields, chiefdoms are many and small. Held
  ground, claimed ground and contested places are separate; overrun peoples' powers claim
  their old land; rivals, allies, tributaries and league members are recorded, and a
  place shows its realm and whether it is its capital.
- **Routes** lay every journey (trade, rule from capital to seats, pilgrims to the
  sanctuaries of their faith, country folk to market) on the links of the ground its way
  crosses. Links many journeys share become highways and roads, the rest tracks and
  trails; river routes, sea lanes, ferries and Veil passages keep their mode. Crossings
  are fords, ferries or bridges on busy roads, and passes where a road tops a col.
- **Regional places** are kept for a purpose: market halls, harbours, mines and
  quarries, waystations a day apart on roads, burial grounds by each people's rite,
  temples at a faith's greatest seat, sanctuaries pilgrims go to, academies, the crafts'
  halls at their media (forge-halls, ice archives, sounding stations, oath courts,
  healing springs, door houses), seats of power, fortresses, battlefields where rivals'
  claims meet, ruins of overrun peoples' towns, and great works whose ground and people
  allow them. A world shows the everyday places of cities, a region those of towns.
  Battlefields and Salt rites' barrows feed Salt's barrow heaths; Hallowed grows only
  where a faith keeps the vow.

Publication decides what the map shows. Every product offers its records to the
gazetteer in `atlas-generation-v2`, which gives each kind one treatment:

- A **reference** record stays in its product for later processes and is not shown:
  small streams and distributaries, soils, surface cover, resources, hazards, fault
  traces, rock provinces and magic source records.
- A **mapped** record is shown as it is.
- A **place** is shown and named.
- A **describing** record is not shown; what it says is shown on the record it
  describes. A biome region's community lists its living things on the region and on
  the place it joins into; a town's trade and the realm it holds with are shown on the
  town.

Each product publishes a kind on its subject's layer: a river's plains, mouths, falls and
drowned valleys on Rivers, a basin's flats and old shores on Lakes, ice and its relicts
on Ice, coastlines and shore forms on Land and coasts, currents on Oceans and seas. The
publication catalogue (`atlas-publication/src/catalogue.json`) gives every delivered
kind its layer, group and label, and a reader finds it under layer, then group. A
generated map that publishes a kind the catalogue does not deliver fails. The layer
registry (`atlas-publication/src/layers.rs`) declares the delivered layers in the order
readers meet them, and keeps the historical generator's own layers apart, never offered
on a new map.

Places of a joining class (ranges, forests, deserts, marshes, fungal canopies) that lie
within the class's distance of each other join into one named place. A record with none
to join is itself the place, and it keeps its identity and any name an author gave it.
Landmasses are continents or islands by their size. On the wildlife layer, herd grounds,
breeding colonies, havens, lairs and groves are places; other ranges and migration routes
are mapped.

Beside its treatment, every kind has a prominence (`prominence.rs`,
[ADR 0022](adr/0022-prominence-everyday-rare-and-individuals.md)), and every shown record
carries its tier. Everyday kinds fill the world: mountains, forests, towns, drakes.
Rare kinds are instances as many as their process makes: volcanoes, craters, sanctuaries,
observatories, havens, lairs. A kind whose instances can stand out declares a
neighbourhood and a margin. The notables process, last of the civilization stage,
collects the instances of every domain with the salience their processes own: a
summit's height, a settlement's people, a temple's, palace's or great work's town, a
haven's extent, a lair's holder's size, age and ground. An instance is an individual when it exceeds every other
of its kind and class within the neighbourhood by the margin, or, with none that near,
is at least its kind's middle instance. A refined map compares at a quarter of the world
neighbourhood, keeps its parent's individuals that it holds, and authors can raise or
lower an instance. Publication shows an individual on its instance as a named place.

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
lineage first. Herd grounds, rookeries, havens, lairs and groves take the name of their
first species; a second haven, lair or grove of the same kind is named for its ground.
An individual has a name of its own: a great mountain its word alone, a creature of
legend a name with its kind (Ystad the Gold Dragon) and its lair after it (Ystad's
Lair); other individuals keep their place's name. A refined map speaks its parent's
language families, so its places keep their names.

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
  landscapes, old shores, biome regions, stands and wildlife ranges trace their boundary
  from the lattice faces directly: edges two inside faces share cancel, and the rest
  chain into rings, split where a ring passes a vertex twice. A hole belongs to the
  smallest shell holding a point of its own edge. No union of cell pieces.
- **The land a process sees.** The land after ice, water and the crafts changed its
  coasts is derived once per set of revisions it depends on and kept on the checkpoint
  (`stage::Derived`), so every later process and every reply reads the same land. Each
  landmass is cut once by all the drowned ground that reaches it and joined once with
  all the shore that emerged beside it.
- **How far a craft carries.** A craft's rounds stop at the width of its map: on a
  ground map a craft's stock crosses the map in a few hundred rounds, however far its
  reach on a world. Greenwood's vitality from many sources is one front setting out
  from all of them, each source delayed by how much weaker it is.
- **Ecology at a point.** Soils, biomes, cover and species arenas keep one value per
  drainage station, so a query is a station lookup. Only authored areas and later cover
  changes are searched as shapes.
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
