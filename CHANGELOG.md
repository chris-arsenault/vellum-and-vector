# Changelog

All notable user-visible changes are recorded here.

## Unreleased

- World settlements in Copperhead are now **sited and sized jointly with shared physical travel
  and multi-commodity trade** (`copperhead.processes.markets`). Towns compete for productive
  hinterland over real terrain, navigable river barges, lakes, sea sailing and Veil doors,
  exchange scarce resources and synergies, and earn transit and break-of-bulk value at harbors,
  river mouths, lake shores and mountain passes—replacing static cell-score and straight-line
  exclusion siting while preserving site reasons, regional refinement and the civilization field.

- Great rivers through dry country now draw **cities** on the world map, because
  they water the fields along their banks and carry the traffic of the desert.

- Copperhead regions now inherit a **civilization field** built over the world's
  towns, roads, realms, climate and ecology. Finer maps found lesser places for
  a stated reason, such as a mine a distant city wants or a landing on a lake.
- Copperhead **roads** share one network that follows the ground. Boats use
  rivers as far as they are deep enough, cross wide lakes between harbours, and
  meet ships at river mouths. Sea lanes sail between ports of call. No new road
  crosses an ice sheet.
- A river that outruns its delta now ends there instead of continuing out to sea.

- Copperhead now generates **Ways, Trade & Realms** (`M3`) via a 4-pass
  co-evolutionary pipeline over physical terrain, rivers, glaciers, ocean
  currents, winds, resources, ecosystems, hazards, and magic — with UI-visible
  `wayKinds` and `polityForms` catalogues, directed anisotropic multimodal
  routing with mask-safe sea lanes and Veil shortcuts, 4-round empirical-scarcity
  spatial trade equilibrium, 5-era Turchin polity dynamics with live
  institutional physics and unclaimed frontier outposts, cross-border faith and
  cultural diffusion decoupling polity/culture/faith, and non-circular
  geomorphic borders.

- Copperhead now places **Settlements** (`M2`) on the full high-resolution
  terrain, water, resource, magic, and ecosystem layers — with a UI-visible
  `settlementRoles` catalogue (including desert **Oases** and giant-mushroom
  **Spore Havens**), continuous density-driven hierarchical clustering without
  hard caps, uncapped Zipf populations with derived tiers and the `10,000`
  urban-capable gate, land-checked pre-road corridors, regionally coherent
  Age-of-Discovery cultural/faith mixes, and unique NameForge names.

- Copperhead now generates a non-geolocated **Peoples and Faiths** roster via
  substantive pre-history (9-stage DAG, correlated noise, anisotropic memetic
  diffusion, emergent habitat affinity without racial stat blocks, first-class
  independent faiths, NameForge voice evolution, 8 high-contrast Major Pillars,
  lineages and named substrates), ready for downstream settlement and polity
  stages. [Peoples and culture](docs/design/copperhead-cultures.md)

- New Copperhead maps show everyday supplies under **Common materials** and
  individual deposits, groves and shell banks under **Resources**. Select a
  source to see what it yields, how accessible it is and where else to find
  the material. Regions keep the same sources and can reveal smaller ones.
  [Resource geography](docs/design/copperhead.md#resources)
- New Copperhead worlds have about eighteen animal populations, on land, in the air and at sea.
  Each is scattered or massed, rooted or roaming, shy or bold, and has two or three traits that
  make it matter. Many change the world: herds that dig wells across a desert, eat a pass through
  a range, dam a river, bring winter with them, eat magic or carry it to another country. Terrain,
  soil and living cover change where they live. Others matter for what people will do about them.
  Each animal lists what is true of it and what is at stake. Regions keep the world's animals and
  what they did, and add smaller ones. A few landscapes have no animals at all. The layers
  Animals, Places animals use and Silent country start hidden, and a new surface shows the ground
  animals have changed. Copperhead maps made before this change stay viewable but cannot be
  refined or rerun, so generate a new world.
  [Biogeography](docs/design/copperhead-biogeography.md)
- New Copperhead maps publish undergrowth and the years since each stand was last cleared, so
  the parts inside a landscape show: moss floors and fungus floors, young stands at its edges and
  an old heart.
- Regions and finer maps of new Copperhead worlds show detail of their own scale. Soil thins on
  crests and gathers in hollows, great rivers water broad banks, and fire, wind and slips leave
  younger stands and clearings, most at the edges of great places.
- Refining some Copperhead regions failed in the rivers step. Water an inland sea spills now
  leaves from the shore beyond its sill, and a hollow beside a river inherited from the world
  fills to the river's level before it drains into it.

- Salt lies in more places in new Copperhead worlds. Dry rift floors hold salt pans as well as
  closed basins, so each world has a few great pans with smaller ones around them, and the
  growth around them takes up Salt.

- Magic changes what grows in new Copperhead worlds. Forest, grass, scrub, moss, reeds, mushrooms
  and desert each take up Fire, Aurora, Pressure, Salt, Greenwood or Hallowed ground in their own
  way, and ten pairs of magics make something new where they meet. Jungle can stand in frost
  beside hot stone, and growth from one end of a Veil tear takes hold at the other. The new
  surface Magic in living cover shows where. Copperhead maps made before this change stay
  viewable but cannot be refined or rerun, so generate a new world.
  [Magic in ecosystems](docs/design/copperhead-ecosystems.md#magic)

- Some Copperhead worlds never finished generating, because a storm circled over Fire without
  end. A storm now uses up the heat it crosses.

- New Copperhead worlds have living landscapes. Each family of forest, jungle, swamp, desert,
  grassland, moor and mushroom country has a few great places and some lesser ones, and every
  place has something its relatives lack: a mushroom forest where the rain gathers, a steppe
  over Greenwood roots. Real country lies between them, and nearly half the land stays quiet.
  Biomes and Soils list the landscapes and rare ground. New surfaces show living cover, soil,
  fertility, standing water and dead matter. Regions keep the landscapes of their world.
  Rain no longer changes in blocks near coasts. Copperhead maps made before this change stay
  viewable but cannot be refined or rerun, so generate a new world.
  [Ecosystems](docs/design/copperhead-ecosystems.md)

- Copperhead rivers now cut valleys, spread sediment on floodplains and
  leave weathered dry beds. Follow waterfalls, cataracts and rapids into
  finer maps, or require a waterfall on a river with enough descent.
  [River work and falls](docs/design/copperhead-hydrology.md#river-work-and-falls)

- The Catalogues page shows what Copperhead worlds are made from: tectonic settings, continent
  plans, coasts, islands, island chains, the feet and rims of mountains, plateaus, volcanoes
  and craters, and the seven magics. Set the climate, relief and other causes of a coast,
  island or landform to see its odds. Towns, map layers, feature kinds and naming cultures
  are listed on every server. Copperhead maps made before this change stay viewable but
  cannot be refined or rerun, so generate a new world.
  [Using the atlas](docs/using-the-atlas.md)

- New worlds order the rocks of a metamorphic belt by how deeply each was buried. In new
  Copperhead worlds, coasts, mountain fronts and island chains answer temperature, relief
  and size a little differently, so a seed draws somewhat different land than before.
  [Copperhead](docs/design/copperhead.md)

- Continents split by rifting are named as landmasses in Copperhead worlds. They were listed
  as islands. A region also regrows the crests of a mountain range when the range is given a
  new course, size or style. Copperhead maps made before this change stay viewable but cannot
  be refined or rerun, so generate a new world.
  [Copperhead](docs/design/copperhead.md#continental-products)

- In new Copperhead worlds, sanctuaries turn aside eruptions, impacts and the ground changes
  of every other magic as well as mountain building. Heat and cold pile up at their edges the
  same way. Wind and currents part around them, speeding along their sides and leaving a
  calm lee. Pressure fronts chill the shelves they climb, leave warm water behind them and
  raise storms where that water lies under cold air. Storms grow over Fire and stall under
  Aurora. Aurora stills the wind, charged ground stays cold, and Salt flats are windy with
  hard seasons. Paired Veil doors carry sea air between the places they join. Copperhead maps made
  before this change stay viewable but cannot be refined or rerun, so generate a new world.
  [Copperhead](docs/design/copperhead.md#world-state-and-interactions)

- New Copperhead worlds have rain. The **Annual precipitation** layer shows wet windward coasts,
  rain shadows, subtropical deserts and an equatorial rain belt. Fire country draws rain,
  Aurora ground is dry, living Greenwood wets the land downwind and Salt dries it. The
  Generation sidebar's moisture controls apply to the world map.
  [Moisture](docs/design/copperhead.md#moisture)

- A refined map's Generation sidebar names what its parent map has changed or gained since
  the map was drawn, and **Refresh from parent** takes it up while keeping the map's pins,
  instructions and settings. [Using the atlas](docs/using-the-atlas.md#working-through-stages-on-the-lan)

- What a map shows now follows from its size and quality alone, so a province reached
  straight from the world shows what one reached through a country does, and features keep
  their own size from map to map. Worlds smaller than 6,000 km across show finer coasts and
  features than before; larger worlds show coarser ones.
  [Generation](docs/generation.md#world-frame-and-detail)

- A refined map keeps more of what its parent shows. It is as wet as its parent on the same
  ground, where it used to get about half the rain. Biomes the parent drew keep their ground
  wherever the finer terrain still allows them, and a forest, desert or range keeps its name.
  Estuaries, ox-bow lakes and valley glaciers keep their own width instead of spreading far
  beyond their rivers. Hydrology and ecology are much faster on country-sized maps.

- The editor now uses the hosted service or a LAN server for generation and
  storage. Existing server maps remain available. Earlier browser-only saves
  stay in their original browser profile. The editor can no longer open them
  and does not upload, convert or delete them. Hosted sign-in and LAN access
  are unchanged. [Saving and jobs](docs/using-the-atlas.md#saving-the-library-and-jobs)

- Waterfalls, cataracts and rapids are made where a river spends descent beyond grade,
  instead of being picked out of breaks in its bed. A steep stretch of a coarse river
  holds an aggregate budget of descent; a map localizes a fall, cataract or run of rapids
  once its grade anomaly resolves at that map's sampling spacing, and finer maps of the
  same river localize further cascades while keeping each established fall on its own
  descent. Rock and channel emergence decide the form: caprock over weak beds favours a
  single plunge, bedded and jointed rock a stepped cataract, and shallow or weak-bed drops
  a run of rapids. On finer maps a cataract breaks into individual waterfall plunges
  (`partOf`), an island-split brink breaks into divided channel arms, articulated brinks
  carve escarpments, recession gorges and plunge pools into the terrain and river channel
  once, and downstream mist spray feeds local fog and precipitation in ecology. Volcanic
  provinces localize further centres along their fractures by the same multi-scale
  contract, counting the great volcanoes already standing, decomposing summit craters and
  flank vents as finer maps resolve them, and warming nearby springs and ground.
  Maps generated before this change are regenerated to pick it up.
  [Generation](docs/generation.md#features-across-map-scales)

- The hosted API and MCP server at `api.maps.ahara.io` accept an Ahara API key for
  Vellum & Vector, created in the account app at `account.ahara.io`, so agents and scripts
  can work with your maps without signing in.

- **Catalogues** on the welcome screen and in the map header opens every catalogue the
  atlas draws from, grouped as ground, generation, life, peoples, cities, streets, towns
  and maps. Each item shows its facts with their meaning and unit, links to the items it
  refers to, and lists what refers back to it. A weighed catalogue shows its odds for
  inputs you set, starting from a typical case. What draws each item (a rite's craft, a
  street service's favoured premises, a building tradition's ground) is shown as the
  item's own named rule.
  [Using the atlas](docs/using-the-atlas.md#catalogues)

- A city or street region near a fire vein finishes instead of running without end: a
  corridor wider than the bends of its line, such as fire's warm ground along a vein's
  fractures, is drawn along the line's larger course, with samples closing in only where
  its width changes. Every corridor's edge now takes the world's warp where the edge
  lies, as an area's contour does, rather than the noise under its middle line.
  [Generation](docs/generation.md)

- Every set of kinds the atlas knows, from rocks and soils through peoples' ways,
  town quarters and street trades to map layers, feature kinds and naming cultures, is
  one catalogue of the same shape, and the engine lists all 47 for a coming catalogue
  explorer. Choices among a catalogue's kinds (building traditions, rites, devotions on
  open ground, great works, governance, urban works, hotspots, street styles, holding
  uses, signature trades and base voices) are weighted draws by each kind's own weight,
  and bestiary draws are keyed by kind, so a seed gives different peoples, towns and
  wildlife than before while the likely kinds stay likely.
  [Architecture](docs/architecture.md#catalogues)

- Magic landscapes take the shape their power gives them instead of blobs traced on a
  grid: Fire's warm ground runs along its fractures and out along faults, Aurora's charge
  holds in the ice itself and rimes the colder ground beside it, Pressure's beams crush
  open coasts and fog the coasts behind shelves, Salt seeps downhill and blows downwind
  from its pans, Greenwood grows over the ground that roots it, Veil tears along the
  fronts where crafts meet, and Hallowed wards follow their roads.
  [Generation guide](docs/generation.md#stages-after-geology)
- Treelines cross ranges along their heights, trees line rivers through dry country, and
  heath and salt marsh fringe coasts, where the land's own regime is another.

- The resources and hazards a reader plans around are now placed where their cause
  lies and shaped as it shapes them: ore belts along volcanic arcs, fold belts and
  faults, iron and gem fields in old cores, coal on basin floors, salt on dry pans,
  goldfield gravels down the rivers that drain them, fishing banks where cold water
  wells up over the shelf, volcanic fields about stirring volcanoes, flood country on
  plains that flood, avalanche country above hard winters, storm coasts under storm
  tracks and blights about the Veil. Most settings come to nothing and a few are rich.
  Region maps add the mines, pits, bogs and slide ground inside them. Each district
  records the setting that made it.
  [Generation guide](docs/generation.md#stages-after-geology)

- Natural regions, loess sheets, wildlife ranges, lair territories and dangerous country
  are now grown the way continents are: from seeds an earlier feature set, over the
  ground the process favours, held back at boundaries crossing them costs, their edges
  shaped by the world's own noise. Range feet and rock contacts stay where geography put
  them, climate lines bend, loess sheets run downwind, ranges and dangerous country
  gather where the kind is thickest, and territories follow their holder's food instead
  of being circles. River plains are no longer regions as well as bodies, and remote
  islands stay lands of their own.
  [Generation guide](docs/generation.md#stages-after-geology)

- Ecology now works on places rather than on a grid. Each natural region, and each lake,
  river plain, salt pan, volcano, craft landscape and sea, measures its own ground and
  climate. Every ecology process reads those places and the links between them: soils
  run from thin crests to deep feet, biomes, species histories, plant cover,
  wildlife, danger and resources. A mountain range's region ends where the terrain falls
  to its foot. Loess sheets follow the wind downwind of their dust. Only biomes
  something makes are drawn: desert, tundra, alpine, wetland, crafted, fungal and
  authored, leaving ordinary woods and grassland unpainted. Great fire and storm scars
  are placed and dated, drawn out along the wind. Dragons need room for their own
  territory, and lairs keep their distance. Migrations run from valley to pass to
  valley. The soil variety, soil patch scale and cover stand scale settings are gone.
  [Generation guide](docs/generation.md#stages-after-geology)

- A new Natural regions layer divides the land into a few large regions edged by
  geography: where the rock changes, a range's body, a plateau or basin, an ice cap, a
  great river's plain, and smooth climate lines such as the treeline and the dry
  margin. Biomes, soil lands, wildlife ranges and dangerous country are now placed on
  these regions or on the body that caused them, so they are large, whole and follow the
  land, instead of patches traced from a grid. Ground a craft remade takes whole
  regions. Black earth lies on its loess sheet, salt flats on dry basins, ashlands on
  volcanoes. The fauna concentration setting is gone.
  [Generation guide](docs/generation.md#stages-after-geology)

- Forests carry their history. Fires come often where dry seasons are long, storms on
  exposed coasts and slopes, floods on floodplains, and each leaves a dated scar that
  grows back through grass and shrubs to young canopy. Stands of one age are bounded by
  the scar that reset them. The cover age setting is gone: the disturbance setting
  decides how young the land's woods are.
  [Generation guide](docs/generation.md#stages-after-geology)

- Legendary creatures and their lairs keep one name on every map of a world, and lairs
  move on a reroll with their danger. Every species says what people take from it and
  whether it can be ridden or herded.
  [Generation guide](docs/generation.md#stages-after-geology)
- Wildlife follows a food web from the ground up. Rich grassland shows great herd
  grounds and thin tundra shows none. Rare kinds show fewer, smaller ranges than common
  ones, and the abundance control widens or narrows what the map shows. Dragons and
  other creatures of rare standing hold as many territories as their prey can feed,
  and herds, game and lesser hunters fall back around their lairs. An author's
  favoured creature fills most of the room its prey gives it. Migrants summer where
  winters freeze and winter where they do not.
  [Generation guide](docs/generation.md#stages-after-geology)
- Living things follow a continent's own heights: high ranges part its walkers and
  ground-bound plants into related species on either side, while flyers and wind-borne
  kinds cross. Only large lands grow lineages of their own; smaller islands keep what
  reached them, and islets hold endemic species only in proportion to their size.
  Authors can favour a creature over an area — a dragon-infested continent — and each
  world realises it differently, on the ground each kind of the creature needs.
  [Generation guide](docs/generation.md#stages-after-geology)

- Biome regions say why they are there — trees grow; too cold, too dry, too salt or too
  thin a soil for trees; open ground holding against trees; waterlogged ground; a
  craft's medium, an author's favour — with their mean summer and winter warmth, rain
  and dry season. World maps show great biome regions some 340 km across instead of a
  scatter of small ones; refined maps show the finer regions within them, their breadth
  set by the diversity control. Authors can favour a biome over an area, such as a
  fungal continent, and each world realises it differently. A craft's ground always
  takes its habitat. The biome transition control is gone; it changed nothing on the
  map.
  [Generation guide](docs/generation.md#stages-after-geology)

- Ground is made of real rock and soils. Provinces lay their rocks as a basin, a fold
  belt, a shield or a lava field holds them — sandstone, limestone and shale, slate,
  schist, marble and quartzite, gneiss and granite, basalt and tuff — and wind lays
  loess downwind of outwash and desert. Each place's soil follows from its rock or what
  was laid on it, and its climate. A new Soils layer shows soil landscapes and named
  soil lands: black earth, bottomlands, ashlands, moors, salt flats, heaths and red
  earth.
  [Generation guide](docs/generation.md#stages-after-geology)

- Language families have a history. A few families expanded over older speech, so a
  world's languages are uneven: some large, most where they began. Older speech
  survives as pockets in highlands, deserts, cold country and on islands where an
  expansion stalled, and every family parts into dialects set apart by straits, ranges,
  refuges or distance. The Peoples layer shows dialects with what set each apart, and a
  language region shows its family's homeland, expansion and how much of its first land
  it still holds. Rivers, ranges and seas keep the names of the oldest speech of their
  ground even where an expansion's towns speak another. An expansions setting controls
  how many families expanded.
  [Generation guide](docs/generation.md#stages-after-geology)

- Civilization is rebuilt on the land every earlier stage made. Peoples come first:
  each language family's folk belong to an ancestry (humans, and dwarves, elves,
  halflings, orcs, gnomes and goblins where the land is plainly theirs) and part into
  peoples and regional traditions with their own ways of living, settling, governing,
  building, burying and practising the crafts. Faiths spread across peoples, and
  peoples that once overran their neighbours left minorities, claims and ruins.
  Worlds hold hundreds of cities and towns where people live and sites offer something:
  harbours, river crossings, passes, mines, holy places and the crafts' media. Working
  land shows fields, irrigated and terraced fields, orchards, fungal beds, pasture and
  herding range, with crops and herds tamed from each homeland's own species. Towns
  make, need and trade goods along real roads, rivers, sea lanes and Veil doors, and
  show what they send and bring in. Realms are kingdoms, confederacies, city-states and
  leagues, temple domains, khanates and chiefdoms, with claims, contested places,
  rivals, allies and tributaries. Routes run from busy highways to trails, with
  bridges, fords, ferries and passes, and regional places include temples, academies,
  the crafts' halls, palaces, fortresses, battlefields, ruins and great works.
  Maps saved before this change no longer open.
  [Generation guide](docs/generation.md#civilization)

- Layers and features follow the map's subjects. The Features panel lists Land and
  coasts, Landforms, Rivers, Lakes, Ice, Oceans and seas, Biomes, Wildlife, Magic,
  Settlements, Routes, Landmarks, Buildings, Plots and land use, Structures, Realms and
  Peoples, each with its own groups and plainly labelled types. A river's plains,
  mouths, falls and drowned valleys sit with its rivers; ice and sea ice have their own
  layer; magic groups by craft. Nothing falls under Custom, and the old generator's
  empty types are gone from new maps. Authored maps place the same kinds: fords,
  bridges and passes are routes; harbors, mills, dams and battlefields are landmarks;
  ruins are settlements. Maps saved before this change no longer open.

- Every kind of thing on a map is everyday, rare or an individual. Rare things are as
  many as their process makes: dragons, sea serpents and treants hold territories counted
  from their ground and are shown by their lairs and groves. Across every domain, the
  thing that stands far above its kind around it becomes a named individual: the great
  mountain of a range known by its name alone, the first city of a wide country, the
  greatest haven, a named dragon in its lair. Refined regions keep the world's
  individuals and add their own, and now keep the world's place names. Maps saved
  before this change no longer open.
  [Generation guide](docs/generation.md#stages-after-geology)

- Living things form one tree of lineages, species and forms. A world's everyday kinds
  arise once and spread over the land's history, across ground bared when the glacial
  sea was low and between continents that rifted apart, taking a species for each
  kind of ground and a form for each climate. A bestiary adds the creatures readers
  expect: dragons with their chromatic and metallic kinds, gryphons, giant spiders, sea
  serpents, unicorns, treants, mandrakes and glowcaps, each on its own ground. A new
  control sets how familiar a world's creatures are, and authors can ask for or exclude
  any of them. Distinctive landscapes hold signature species of their own, shown as
  named havens, and the rarest creatures keep named lairs. Biome regions list the
  living things a traveller meets there, and every listed living thing carries its
  name and its place in the tree. Refined regions keep the world's names and add
  signatures of their own. Maps saved before this change no longer open.
  [Generation guide](docs/generation.md#stages-after-geology)

- Ecology now builds living landscapes. Soils follow the hillslope: thin on crests,
  deep at the foot of slopes, terraces above floodplains, and bogs, fens and gleys by the
  water that keeps them wet. Biomes are regimes each limited by its own conditions, and
  they compete over the land, so the same terrain can hold closed forest or open
  woodland, a marsh or a fungal mire. Each world grows its own named species of plants,
  fungi and animals, related across the seas their lineages crossed. Plant and fungal
  communities and recovering disturbance scars form the cover. A new wildlife layer shows
  herd grounds, breeding colonies, seasonal ranges and migration routes. Resources and
  hazards come from mineral systems, the soils, the living cover and the wildlife. Maps
  saved before this change no longer open.
  [Generation guide](docs/generation.md#stages-after-geology)

- The stages after geology take about 40% of their earlier time on a world, and ground
  maps about a tenth. Refining a region whose rivers reach the sea beyond it no longer
  fails.

- Every named place on a generated map now gets a real name in the language of its
  ground. Language families spread over the land after hydrology, each speaking with
  one of the atlas naming cultures. Rivers, ranges and seas keep the names of the
  family that first spoke over them. Settlements, realms and peoples take the living
  language of their region. Layers that hold places show their names by default.
  [Generation guide](docs/generation.md#stages-after-geology)

- Generating a world takes about half as long, and publishing it about a fifth.
  Hydrology runs about eight times faster.

- Publication now shows places rather than every working record. Records kept only
  for later processes stay out of the map: small streams, soils, cover, resources,
  hazards, fault traces and rock provinces among them. Nearby ranges, forests, deserts and marshes
  join into one named place, and land is a continent or an island by its size.
  [Generation guide](docs/generation.md#stages-after-geology)

- Maps now carry evidence of one shared past. A wetter pluvial leaves dry lake beds and
  old shorelines. The glacial low sea leaves drowned valleys off river mouths, and an
  older high sea leaves raised shores. Volcanoes are active, dormant or extinct, and
  the old ones are worn down. Fire's veins are spent where their volcano is extinct,
  and biome refugia hold the habitats past climates gave their ground. Ice's relict
  reach is now the past's glaciation control. Maps saved before this change no longer
  open. [Generation guide](docs/generation.md#stages-after-geology)

- Each magical craft is now its own generation process, run where its medium and sources
  exist. Fire, Aurora, Pressure and Salt follow hydrology. Greenwood and Veil come
  before biomes. Barrow heaths and Hallowed follow regional places. Each craft's
  landscapes follow how its stock moves through its medium. Veins run along faults,
  charge gathers in thick ice, Pressure's force crushes exposed coasts and fogs shelf
  coasts, and brine seeps downslope and blows downwind. Greenwood stops at rock and ice,
  and Hallowed wards run along walked roads. Margins are ragged rather than circles and
  bands. Fire melts ice and warms rivers and air, Aurora preserves ice and cools the
  air, and Pressure wears coasts back and fogs them. Veil tears only where two crafts
  strain against each other, and stable tears pair into doors. Maps saved with the
  earlier single magical landscapes process no longer open.
  [Generation guide](docs/generation.md#stages-after-geology)

- Rivers now form continental systems, with main stems winding from source to sea and
  dendritic tributaries. Some rivers die out in deserts. Lakes hold water only where
  inflow beats evaporation, so each basin is open, closed and saline, or dry. Ice and
  running water reshape the terrain. They wear valleys and scour lowlands, lay fans,
  plains, filled basin flats, till and outwash, and build deltas. Fjords and ground
  pressed down by old ice sheets flood. Today's ice and the relict ice of a colder past
  both leave their mark. Maps saved with the earlier glacial and valley earthworks no
  longer open. [Generation guide](docs/generation.md#stages-after-geology)

- Continents are now built from blocks, wandering spines, peninsulas, panhandles and
  isthmuses, with smooth and jagged reaches of coast. Finer resolution adds coastal
  detail. Ocean lanes no longer cut the map into strips: straits open after growth
  where large seas would be enclosed. Some rifted blocks drift apart across an
  opening ocean. Continents spread over latitude instead of lining up along the middle
  of the map. [Generation guide](docs/generation.md#how-a-world-is-constructed)

- Added world and regional magic, climate, hydrology, ecology and civilization processes,
  city district composition, and street and outdoor ground composition. The Generation
  sidebar exposes each active process and publishes edits and rerolls with Undo.

- World setup offers Draft, Standard and Fine with a physical sampling estimate. Worlds can wrap east–west, use a latitude range and projection, and refine a region spanning the longitude seam. [Generation guide](docs/generation.md#world-frame-and-detail)

- Added geographic instructions to the Generation sidebar and the atlas MCP server.
  Authors can request features, mark regions, sketch courses, and place geology in
  relation to other features. [Using the atlas](docs/using-the-atlas.md#creating-a-map)

- World geology now grows and splits continents, places island chains on
  continental shelves and isolated islands in deep water, and opens inland seas.
  Mountain crests can rise above plateau interiors. Offshore, volcanic arcs
  follow active margins alongside trenches, and transform faults connect
  offset spreading ridges. [Generation guide](docs/generation.md#how-a-world-is-constructed)

## v0.1.0 - 2026-11-30

### World generation

- Added a geology stage for new worlds. Continents, geological structure, landforms and
  elevation generate as separate products.
- Added the Generation sidebar: the geology steps in the order they are built, each with
  its settings, a reroll, and tools to keep, redraw or reshape its shapes and to set
  heights. Each change redraws the open map in place and can be undone.
- Added local geology for City, Street and outdoor Ground maps, which inherit the
  parent's coast and provinces.
- Added generation from authored coasts: drawn land polygons become pinned inputs of a
  new map.

### Regions and refinement

- Added region selection by existing boundary, drawn polygon or freehand outline, with
  regions nested to any depth.
- Added regional refinement: a selected region becomes an independent, finer map and
  its parent stays unchanged.
- Added real-scale maps drawn as hexes at a creator-chosen hex size.

### Authoring

- Added hand editing on real-scale maps with GIS drawing tools and undo.
- Added authored maps of any level that start as blank ocean. Coast polygons decide land
  and sea, an elevation brush shapes terrain, rivers are drawn as lines and every
  catalogue kind is placeable.
- Added an MCP server that gives agents the same authoring commands as the editor.

### Viewing and presentation

- Added Surface, Topographic and Relief base maps with adjustable lighting,
  exaggeration and contours.
- Added a layer tree, field overlays with editable palettes and ranges, and advanced
  symbol rules.
- Added the Inspect tool, which lists every feature at a clicked point and explains the
  numerical substrate under it, and a Registry that searches published geography.
- Added drawn maps in ink-and-wash or monochrome with physical, political, cultural and
  infrastructure subjects.
- Added saved map views, map sheets with title, frame, legend, compass and scale, and
  PNG and GIS export.
- Added the magic lore bible, readable in the app.

### Storage and hosts

- Added browser execution: the engine runs as WASM in a worker, and **Save map** keeps
  a map across reloads.
- Added a LAN backend: the same engine runs natively with a PostGIS database, completed
  maps appear on every home device, and jobs continue after a browser disconnects.
- Added a map library that groups worlds, their regions and their generation jobs.
- Added cancelling a running generation and resuming a stopped one from its latest
  checkpoint.

### Documentation

- Reorganized the documentation into an index-style README and agent guide, topic
  documents, an ADR index and a separate guide for the current generator.
