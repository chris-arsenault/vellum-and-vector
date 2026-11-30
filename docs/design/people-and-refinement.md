# People, towns, ways and refinement

This file is the design foundation for people in the generator: people and society on
World and Region maps, what a town is as population, ways and roads between places, people
on refined maps, how a child map relates to its parent, and how a process is declared. It
holds the requirements, the causes of defects found, and the designs settled and not yet
built. Open work is in [docs/backlog.md](../backlog.md). The companion files are
[docs/design/generation-findings.md](generation-findings.md) for land, water, climate,
life, magic and places,
[docs/design/settlements-and-cities.md](settlements-and-cities.md) for the inside of a
settlement, and
[docs/design/maps-authoring-and-platform.md](maps-authoring-and-platform.md) for map
kinds, authoring, the viewer and storage.

The durable statements stay where they are:
[ADR 0012](../adr/0012-people-live-on-the-lands-layers.md) for the people model, the
Society section of the [generation guide](../generation-workflows.md#society),
[ADR 0008](../adr/0008-regional-refinement-is-conditioned-amplification.md) and
[ADR 0009](../adr/0009-named-entities-persist-and-cells-are-shares.md) for refinement, and
[AGENTS.md](../../AGENTS.md) for how a process is declared. This file points to them and
adds what they do not say. A mechanism described as part of the society model is written
in the code. It runs only where its
process group is registered, and most groups are not ([backlog](../backlog.md) entry 37).
A cause is "proven" when it was read in the code or shown by a measurement or a trial, and
"suspected" when neither was done.

## People and society on the world

### What the map must show

- People are amounts on the land's layers. Settlements, cultures, realms and events are
  read from those layers and published by the place catalogue. A model that places
  catchments and collects people into them does not return (ADR 0012).
- A country's count of people rises and falls under several forces at once: food, trade,
  culture, security and magic. The forces act on the people's layers, and towns are read
  from the result afterwards.
- The fundamental rule covers society, climate, magic and ecology as it covers rock. Each
  is made by several processes that repeat over epochs and eras and feed one another.
- A people process is judged by a map of people that differs from place to place. The
  number of people a process moved is not evidence that it works.

### How the generator does it

ADR 0012 and the Society section of the generation guide describe the society model: the
layers and the identity column, the pass, shared questions, draw toward what places offer,
journeys beyond the next cell, ground that refuses people, flight, the living land through
the human eras, goods, crafts that seek their medium, graded ways, realms, second tongues,
temples and academies. Of these, only the people's meeting with the ground and their pass
on the land are registered today. The rest keeps its code and does not run.

The model was restored after the move to layers dropped much of it. The restoration
brought no old code back. Each lost behaviour returned as a field, a shared question or a
slot in the place catalogue. Places, magic and terrain contribute answers; the pass and
the realm, identity and event steps only ask; a new force is a new responder. When the
people's work needs something the place catalogue cannot say, the catalogue's contract
gains a slot for it. No helper is written beside the catalogue.

What those two documents leave out:

- **Draw.** A place's pull is the people there plus what its ruins left, scaled for each
  benefit in turn by the need for it times the offer of it. Offers multiply; they do not
  add. Capitals offer rule. Temples and academies offer learning. The offers of the places
  on the map are read again at the start of every era.
- **Small works count.** Harbours, shrines, forges, mills, fords, bridges, mines,
  archives, irrigation, clearance and dams add to offers on a World map that is too coarse
  to draw them.
- **Markets order ahead.** A market orders food for the people its place draws, not only
  for the crowd already there.
- **Ruins call settlers back.** A ruin's remains add to draw, and where a realm holds the
  ground, founders return to it.
- **Ground that refuses people.** Fire and Aurora take ground from people as their medium
  strengthens. Ice is left out of this question, because harvests already shrink under
  ice. Where Pressure is strong along a shore, boats keep only part of the catch. A
  place's own catalogue threats raise its need for defence and strike nothing.
- **Realms.** Health moves toward the share of a realm's people that its land feeds,
  counted cell by cell, so plenty in one province does not hide hunger in another.
  Crowding and ruin weaken the hold where they lie. Health settles within one era, so a
  successor realm's weaker start lasts less than an era. A seat moves to the largest town
  of its allegiance that is much larger than it. A runner-up close to the holder is
  recorded on the town as contesting it. Each realm carries a status: active, fragmented
  or collapsed.
- **Regional capitals and districts.** A town with other towns of its realm close by,
  none of them larger and none of them a seat, is a regional capital. Each held town's
  administration district is published and named after its town.
- **Sieges.** An ended realm's towns pass to another realm without a fight, and a town
  that rises to seat a realm of its own is not besieged. A siege wears the town's
  standing works. Walls count once, through what standing resists.
- **Tongues.** When the identity column merges two layers of people, the merged layer
  keeps a second tongue with a chance equal to the share who knew it. Speakers of a
  tongue are counted before learners of it, and no layer is taught the tongue it speaks.
- **Goods.** The kinds are materials, wares and one kind for each craft. Nothing keeps a
  price, a stock between eras or a record per commodity; turnover is worked out again
  each pass from the land as it stands. What passes through a door is conserved.
- **Livelihood.** Crafts seek their medium, and a share of a people that keeps no craft
  is indifferent. The older seeking of a livelihood is carried by the draw of food. A
  Fire core's heat serves the Fire craft as power and a sealed core offers nothing, so
  Fire's people leave sealed veins.

Several of these rules decide by a level or by taking the largest: a seat moves to the
largest town, a temple stands where most of its faith lives, ground is refused once a
medium passes a level. Under the fundamental rule (2026-11-27) those are constructed, so
as written they do not meet it.

### What went wrong and why

Each item is a finding from building the model above. Where a remedy is named, it is the
remedy the model holds; whether it runs follows from registration.

- **Place pull is weak at world scale (cause stated from traces; open).** Places pull
  people and the pull reaches the food supply, yet towns shift size modestly and keep
  their rank. A world cell holds a city as a share of a large area, and the arrivals a
  market orders stay bounded by the country around it.
- **Offers that add let common offers swamp rare ones (proven by measurement).** The
  summed draw runs many times the people, and a rare offer no longer matters. The remedy
  multiplies offers per benefit.
- **Pull cannot grow a seat (cause stated).** When a market orders food only for the
  crowd already there, arrivals are bounded by that order. The remedy orders for the
  people the place draws.
- **The eras never see small works (proven by code reading).** The rule that keeps works
  too small for a World map off that map also hides them from people's offers. The remedy
  counts them everywhere.
- **A capital can lose most of its people to a seat founded elsewhere (observed; no
  remedy).** Once rule is a benefit, the seat that takes the rule takes the people.
- **The living land stands still through the human eras (proven by code reading).** The
  ecology's step for human time is written and never called, so cover, game and fish do
  not answer to what people do in those eras. The remedy runs it in each era.
- **Clearing counts twice (proven by measurement).** The ecology's cover falls with the
  fields while people's food reads cover over the whole cell, so clearing feeds itself
  until cells are fully farmed. The remedy reads cover per share of wild ground.
- **Forest regions shrink sharply once the living land answers to people (observed; no
  remedy).** Dense countryside on a World map is nearly fully farmed, and the ecology now
  honours that. More than half of a world's forest regions go.
- **Places struck by their own threats count danger twice (proven by trial).** Striking
  a place with its own catalogue threats counts its dangers a second time, and the
  strikes feed back each era: events multiply about twentyfold and a fifth of the
  settlements are lost. The remedy lets a threat raise only the need for defence.
- **A cut to the shore catch under every sea place's hazard is too broad (proven by
  trial).** Settlements are lost. The remedy reads the strength of Pressure itself.
- **Ice in the question of livable ground starves icy margins twice (cause stated).**
  Harvests already shrink under ice. The remedy leaves ice to the harvests.
- **A language frontier forgets its neighbour's tongue within one era (proven from a
  world's trace).** This follows when use of a tongue is judged on the learner's own
  cell. The remedy judges it over the cell and its neighbours, as the guide describes.
- **Learning counts people twice (found by test).** When the step that teaches a tongue
  runs before the step that makes speakers, the second draws from the people just taught.
  The remedy takes speakers first.
- **Second tongues vanish in merging (proven by trace and test).** A full identity column
  merges its thinnest pair of like layers. Likeness is judged on tongue, faith, custom
  and allegiance only, and learners are thin layers, so almost every second tongue is
  merged away within four ages. The remedy is the chance rule above.
- **Survivors barely leave town (cause stated).** A flight that reaches about one world
  cell moves no one far. The remedy widens the reach.
- **Old ruins weaken a realm for ever (cause stated).** This follows when health carries
  a term for how far a realm's towns have fallen from their peak. The remedy removes the
  term.
- **Walls count twice in a siege (cause stated).** They count once through the defence
  offer and once through what standing resists. The remedy removes the first.
- **Institutions as a meeting house in every large town (replaced).** The rule needs a
  workaround that skips the seat's cell. One temple per living faith and one academy per
  living tongue replace it.
- **A seat moves to the first larger town found (replaced).** It now moves to the
  largest.
- **The first goods trade has six faults (found by review; all remedied).** Traffic
  spreads as a disk round each maker and overstates what moves. Buyers gain as much as
  makers. A city over a thin vein out-makes a mining village. Materials and power draw
  twice. All crafts are one kind of good. Door links make travel unequal in its two
  directions, so goods and food are not conserved through doors.
- **Journeys through doors and by craft have two more faults (found by review;
  remedied).** A door's two ends pass on more than an open cell does. Seeking is reckoned
  from the residents of a place, not from the crafts of the people who move.
- **Trade is small (cause stated; open).** About a hundredth of all wants are met by
  trade, and one town carries most of it. Only cells where places offer materials or
  power, or where a craft is practised on its medium, make goods.

Most of these mechanisms were proven on small fields and on one or two worlds read as a
whole. Few of their outcomes were followed on a map: a moved seat taking people with it, a
ruin resettled, an emptied island settled again, forest returning on an abandoned field, a
realm breaking up, crafts gathering on their medium, a cut pass changing the roads and
towns on both its sides.

### Settled but not built

- **A reach on each offer.** A place's offer is felt over a stated reach: a harbour's
  trade over its hinterland, not on the cell where it stands. Left unbuilt on purpose,
  because gathering already spreads pull over the travel reach.
- **Harm modes on threats.** A threat names the ways it harms (shake, burn, scour, drown)
  so the question of harm can apply it. It waits for a reader that needs to tell the
  modes apart.
- **Threats that strike.** A threat spread over its reach adds to harm, and defence
  offers scale it down. Withdrawn after the trial above, because harm also deepens
  hunger.
- **An intercept for an unusual place.** A place whose pull is unlike its benefits answers
  the question of draw at one named point, in place of a slot every catalogue entry must
  fill. No place uses it.
- **Realms that break up.** A realm that falls below its own reach fragments into
  successors. The status is carried; no break-up was seen on a world.
- **Sieges that damage works on the ground.** A siege calls the catalogue's event command
  for the works it wrecks. As built, a siege changes no ground: its damage is wear on the
  standing layer.
- **Soil water and Greenwood under clearance.** Cleared ground returns groundwater to the
  soil and draws Greenwood sap by the cleared share. Neither is rebuilt. No water step
  runs during the present eras, so soil water follows only in the next epoch.
- **Held with no design.** Traits carried by each people, a creator's drawn records acting
  on generation, and music as part of culture ([backlog](../backlog.md) entry 28).

## Towns and where they stand

### What the map must show

- A surplus of people is not what makes a town (2026-11-28 and 2026-11-29). "More people
  than their own land feeds" and "a bump of people above the country around" are both too
  simple. The product contract and the generation guide still give the first as the
  definition.
- Towns stand where land and travel favour people. They do not cluster on a barren massif
  with empty lowland round it.
- A town shows on a World or Region map as more than a point. It has a footprint, and it
  levels the ground it stands on.
- A named point and a census are evidence that a town exists. They are not its footprint.
- Mills and other small works do not reach prominence on a World map or the first Region
  map. Farm country shows there as shares of land under crops, herds and buildings
  ([ADR 0005](../adr/0005-scale-contract.md)).

### What went wrong and why

Reading towns off the people's layers belongs to a process group that is not registered.
A remedy named here is what the code holds, not what a map shows today.

- **Towns cluster on mountain tops (proven by code reading; the remedy is unit-tested and
  not seen on a generated map).** When a cell's townspeople are its people minus what its
  own land supports, a mountain cell with almost no support counts nearly everyone as
  townspeople and a well-fed lowland cell counts almost no one. The definition ranks poor
  ground above good. Imported food also counts as town. Slope lowers the yield of crops
  only, not of herds or wild food. The remedy reads townspeople as the people above the
  average density within travel reach, joins neighbouring peaks under one rise of that
  average into one town, and lets herd yield fall with slope. Wild yield is left alone
  on purpose. This remedy is the "bump of people above the country around", written
  before both definitions were rejected; it mends the mountain tops and is not the
  definition of a town.
- **What a town does follows from its head count (proven by code reading; no remedy).**
  A town is a bump read off the people's layer after each pass. Its market, defence, seat
  and temple are then set from how many people it holds, never the reverse.
- **A census is not a compact city's head count (proven by measurement).** A town's
  census sums the people of its gathering zone, which on a World map spreads over several
  cells. Round one large city the people within ten kilometres of the centre are about a
  quarter of those within twenty-five.
- **Big cities grow wider, never denser (proven by measurement).** When built ground
  holds a fixed number of people per square kilometre, a larger crowd can only cover more
  ground. ADR 0012 now makes built ground a field its own processes build, and reads how
  tightly households live from the neighbours within a walk and the households' purse.
- **Towns do not show on the map and no longer level their ground (suspected).** After
  people became layers, town footprints, graded seats and town marks stopped appearing.
  The loss is suspected to lie in that rewrite. It was not traced.
- **Slope reads gentler on a coarse map (read from code; untested).** Slope is the
  difference between neighbouring cells, so the same hillside is gentler on a coarse
  lattice and every yield that falls with slope reads higher there. This touches every
  reader of slope, not towns alone.
- **Settlement placement on refined regions "does not make sense" (undiagnosed).** An
  early review found it so. No cause was diagnosed, and the people model of ADR 0012
  replaced the rules it was said of.

### Settled but not built

- **A town is what it does.** This is the definition written to replace the rejected
  one, and the only replacement on record. A town is its functions (market,
  harbour, crossing, seat, shrine, stronghold, works) and the people who live by them.
  Processes found and lose functions each pass, and the functions feed back on where
  people gather. A town's rank follows its functions. A finer map sites the same functions
  as quarters.
- **Farm country as a stand-in for works (leaning, not designed).** An area of the map
  says that a share of its land is farming, mining or harvesting magic. Single mills and
  works appear only on finer maps.

## Ways and roads

### What the map must show

- Roads on a World map form a network. Chains of road run from town to town, and few
  towns stand without one. Short pieces near settlements and a few long straight lines
  are a defect.
- Roads wind through valleys and over passes. They do not run as straight shots.
- A road's line carries no regular wiggle.

### How the generator does it

The Society section of the generation guide says where a way runs, how travellers make it
a road, a track or a lane, how travel wears it, which ways a realm keeps up, where fords
and bridges stand and how a busy way is graded. The recording of ways belongs to a process
group that is not registered. What the guide leaves out or states differently:

- **Travellers are summed along routes.** Each pair of places within reach exchanges
  travellers in proportion to the smaller town and to how cheap the route between them is
  through the network of ways. Those travellers pass over every leg of that route. A leg
  through a small place carries the journeys between the larger places beyond it, and a
  direct way that no route uses carries no one. The guide and the product contract still
  describe travellers counted per pair of neighbours.
- **A Region's roads scale with its towns.** The traffic that makes a road on a Region
  map follows the Region's town size, not the World's.
- **Declared costs are paid once.** Travel on land reads the costs that places declare as
  one layer. A cost the ground already charges, for wetland, wear or a col, is declared
  as not applying.
- **The line is averaged before it is smoothed.** A neighbour average along the chain of
  cell centres cancels the lattice's zigzag and keeps the route's larger bends.

Routes are found as cheapest paths. Under the fundamental rule (2026-11-27) a cheapest
path used as the rule is constructed, so as written the way-finding does not meet it. The
outcomes wanted are the three under "What the map must show".

### What went wrong and why

- **Roads are disconnected fragments (proven by code reading; the remedy is unit-tested
  and not seen on a generated map).** A way between two places is dropped whenever a
  third place is cheaper from both. Traffic is counted per pair of places and never added
  to the legs that replace a dropped way. A way under a share of the road-traffic setting
  is an undrawn path. A place with no visible way gets only its single cheapest way
  promoted. On a Region the town threshold falls far while the road-traffic setting keeps
  its World value, so nearly every regional way is a hidden path. Traffic also uses the
  inverted town figure of the mountain-top defect. The remedy is the summing along routes
  above. Roads that follow rivers are left as they are on purpose.
- **Three further causes of fragments and straight lines (suspected; never checked).**
  Land ways that follow rivers may be hidden under the river lines. Sea cells cost the
  same as river cells, so pairs of coastal places may be joined by straight sea lanes. On
  a Region, places taken from the parent may not count as the ends of a way.
- **Roads wiggle at a constant wavelength (proven by code reading).** A route joins the
  centres of triangle cells, which alternate between two offset rows, so every route
  zigzags with a period of one cell. Smoothing turns the zigzag into a sine wave and does
  not remove it.
- **Roads are straight shots (suspected).** The cause was assumed, not measured: a tree of
  cheapest paths over a slope cost that is the same in every direction on a coarse
  neighbourhood. The recorded remedy gives a way a steepest grade it accepts and a cost
  for wet ground, lays the busiest ways first so later ways share them, draws lines at
  any angle, and draws a shared road alike for every way that uses it.
- **A straight road runs down a ridge between mountain towns (suspected; never
  checked).** Fire's hearth-keeping lets no climb cost a way, which would remove the
  climbing cost there.
- **Declared road costs count twice (found by review; remedied).** When travel reads
  every cost a place declares, wetland, wear and cols are paid once from the ground and
  once from the declaration.

## People on a refined map

### What the map must show

- On a refined map the people's refinement processes run, and its people roughly match
  its parent's because those processes produce roughly equal counts, as the refinement
  processes of other domains do (2026-11-21, ADR 0012). Nothing copies, conserves or fits
  the parent's number. The product contract still says the inherited people "grow, starve
  and move".
- No human era is lived again on a refined map, as no plate moves again (ADR 0008).
- Forcing the match is not a remedy. Widening market reach, watering rivers or adding
  trade so that the count comes out right are patches.
- Density on a Region follows the finer land. It does not show the parent's cells as
  squares.
- Count and form are judged apart. Keeping the parent's count is not forming a town, and
  a spike of density in one cell or a census on a label is not a town.
- A map's edge is not wilderness. Food, trade, roads, people and water cross it, and a
  town near the edge is fed and visited from beyond it.

### How the generator does it

The generation guide's paragraph on refined maps and the society decisions in the
[process catalogue](process-contracts/README.md) record it. On Region and City maps each
of the people's processes runs an algorithm that spends no years. Trade, provisioning,
household placement, building and upkeep repeat, each on what the step before left. No one
is born and no one starves; births, deaths, road wear and decay belong to World history.
Households and built stock cross the boundaries of parent cells, and markets draw on
customers and farms beyond the map. This pass is registered and runs. The recording of
places is not, so a refined map carries its parent's places and records none of its own.

### What went wrong and why

The failure that shaped this work is that inherited people starve on a refined map. Its
chain, in order:

1. **Each level lives growth and starvation again (proven by code reading and one
   measurement).** The remedy for mountain-top towns lets a Region's passes run as
   ordinary settled passes in which people grow, starve and move, with no total kept.
   Every level of refinement then lives such a pass. A city map reached through several
   levels inherits fewer than a hundred people where the parent's census holds several
   hundred thousand.
2. **One placement and no pass (built; never run; replaced the same day).** The first
   remedy treats people's history as captured, like geology. Each parent cell's people
   are placed once over its child cells by what the land supports and by built housing,
   people over water move to dry ground under the same parent cell, and no pass follows.
   It assumes that placement inside each parent cell gives towns their shape without
   movement. Step 5 refutes that.
3. **The processes run each round from that one placement (built; fails).** With the
   people's meeting with the land and their settled pass run in every round, a refined
   map keeps about an eighth of its inherited people after three rounds, and density near
   its city stays flat. The immediate cause is proven by measurement: the child's land
   answers far less food than the parent's land fed. As farmed it feeds a few percent of
   the inherited people, and with every cell under crops it would feed under a quarter.
   Why the child's land answers so little was not established. The slope finding under
   "Towns and where they stand" bears on the same question and was never tested against
   it.
4. **Forcing the count is rejected.** See "What the map must show".
5. **Two failures, told apart (proven by measurement and code reading).** One is
   provisioning: the child replays starvation. The other is urban form: when each parent
   cell's people are shared out only inside that cell, no town can gather across cell
   boundaries. A run that keeps the whole count still shows slightly less concentration
   round the city, and its densest cell is a spike that holds a couple of hundred people.
6. **The remedy that holds.** It is the pass described above. On the reference chain a
   wide Region then keeps nearly all of its parent's residents on the same area and forms
   a town several cells across before any City map opens, and a City map holds about as
   many people as its parent held on the same footprint. This removes the deaths. It does
   not explain why the child's land answers so little food.

Other findings:

- **Regional density is square-sided (proven by code reading).** When each parent cell's
  head count is shared out only inside that cell's footprint, the parent's cells show as
  squares. Households that exchange across every face wear the step away (generation
  guide). Built ground, remains and farmland far from people still arrive as an even
  share of each parent cell ([backlog](../backlog.md) entry 19).
- **A mountain crowd breaks into many small towns on a Region (proven by code
  reading).** People the World holds on slopes that read gentle stay on the steeper
  relief the Region shows. The Region's town threshold scales with cell area and towns
  are peaks of people, so one crowd becomes many towns. Only seats the parent named are
  checked against terrain.

### Settled but not built

- **A town drawn at its own scale.** The outcome wanted is a town that stands on a refined
  map as a compact built place, not as an even share of the coarse cells its gathering
  zone covered. The method first written, gathering the zone's people into a core at the
  town's anchor, constructs the result and is not carried. Household placement across
  cell boundaries now works toward the same outcome.
- **Founding, the watch on exposure, present population and the era pass.** The catalogue
  holds proposed rows for these. The generator founds people as an even seeding of
  every habitable cell. The proposed founding establishes first peoples once, on an empty
  World, in a few separate catchments with empty habitable country between them. It is
  not a refill after people die out, and a child map founds no one. The other three stop
  being processes of their own: what the ground gained and lost is captured at the
  existing checkpoint and inherited, publication writes the population and food support
  already worked out, and the order of an era's steps is declared by the steps.
- **Identity, realms and places on a refined map (intent only).** Tongues, faiths, customs
  and crafts a child inherits survive refinement and are refined at the same moment, and
  publication invents no culture. Inherited realms and their rights persist on a child,
  including their relations across its edge, and no politics is fabricated. Named sites,
  roads, dams and events keep their origin and their effects across refinement, with one
  writer for each published thing. [Backlog](../backlog.md) entry 19 lists what a Region
  lacks here.

## A child map and its parent

### What the map must show

- A child map starts from its parent's present state and may differ from it freely.
  Nothing is conserved, fitted or reconciled against the parent. A real-scale child owes
  its parent only that major landmarks appear and roughly agree
  ([ADR 0016](../adr/0016-real-scale-maps.md), 2026-11-16). A Region keeps the fuller
  rule that every named thing is found on the finer map, where it may change size and
  place (ADR 0009); the regional rules were kept when the looser rule was given.
- Agreement field by field is neither a goal nor a technique. A child is not fitted to
  its parent's numbers to make the geography cohere.
- Sibling maps need only roughly agree too, neighbouring districts included.
- Parent and child show the same moment. Refinement adds detail in space and no years: no
  extra epoch of erosion, damage to what grows, road wear, migration, death or exhaustion
  per level (ADR 0008).
- A finer map may reveal past things its parent was too coarse to hold, without advancing
  history: a mine, a street, a sewer, an inn. A City may work out the history of its own
  walls, parks and precincts from founding to the present while the inherited present and
  the society's stocks stay fixed
  ([ADR 0018](../adr/0018-cities-refine-into-city-and-district-maps.md) records this for
  walls). Once published or authored, such a thing keeps its identity, and finer detail
  does not dig or build it a second time.
- A child does not replay geology from nothing or try to recover the land as it was before
  erosion. A parent's value is a rough average of what lies beneath it, and sampling gives
  the child a starting state only. The child's own processes make the finer structure
  (ADR 0005, ADR 0009).
- Refinement goes level by level. A deep map is reached through the ordinary chain of
  Region refinements, and nothing separate is built to jump levels.
- A refined map is its selected outline, not a rectangle (2026-11-19, ADR 0018). The
  product contract and the generation guide still describe a rectangular working frame.
- A map has no outside
  ([ADR 0003](../adr/0003-frontend-session.md)). Nothing exists, travels or is published
  beyond its bounds. This is a property of the lattice and the map's representation. No
  process, detector or publisher checks for it.
- No balance is forced to close inside a map. Sediment, people, fire, magic stock and road
  wear each mean something different, and exchange across the map's edge stays possible.
- Refinement writes only the child (AGENTS.md).

### What went wrong and why

- **A child that skips levels shows its parent's cells as blocks (follows from the cell
  sizes).** When a map refines in one step from a parent whose cells are many times
  larger, a built place comes from about a dozen parent cells, and the child's people
  fields show those cells as blocks with the population in a few of them.
- **Towns and roads appear beyond a refined map's edge (proven by code reading; the
  remedy is not seen on a generated map).** When the lattice carries a strip of ordinary
  cells beyond the map, told apart only by a mask, the parent's people are copied into
  the strip. Movement skips it, so its people keep the parent's density. Town detection
  tests only population and finds a town there. Travel has no inside test and runs roads
  through it. Publication clips nothing. Each process then needs a check of its own, and
  most loops visit every cell without one. The remedy numbers only the cells inside the
  map and keeps read-only values beyond the edge for numerical edge conditions. Parts of
  this diagnosis were never checked.
- **Each level may age the land by an epoch (suspected; read from the schedule; not
  measured).** On a refined map the physical steps that work over time ran over each
  round's exposure, and the rounds of one level were read as adding up to about one World
  epoch of weathering, creep, erosion and fire. ADR 0008 calls a round's exposure a
  control on local settling, not elapsed time. No measurement decided between the two
  readings. Those physical groups are not registered today.
- **Place effects apply again at every level (read from code; not measured).** A child
  starts with no memory of which place effects have been applied, so harbours, dams,
  mines, peaks and forge heat act on the ground again on each finer map.

### Settled but not built

- **No elapsed time on a child.** A refined map keeps the steps that read the present or
  settle to a balance and drops the ones that work over time: weathering, solution,
  creep, sediment export, coastal wear, glacial erosion, fire, canopy loss, organic
  release, magic's reaction, transport and leaching, and travel wear. Building it changes
  ADR 0008, which stands as written until then. The declaration form already refuses an algorithm
  that spends World years on a refined map. Whether a physical step works a refined map
  over a span at all is left for each returning group ([backlog](../backlog.md) entry
  37).
- **Place effects apply once across maps.** The memory of which place effects have been
  applied is carried through capture, so a finer map does not apply them again.

## How a process is declared

AGENTS.md, "Only the clean form registers" (2026-11-30), is the durable statement. The
generation guide's "Common process contract" repeats it, and the
[catalogue overview](process-contracts/README.md) describes the process catalogue.
[ADR 0011](../adr/0011-processes-couple-through-keys-and-a-ledger.md) still describes, in
its closing paragraph, the legacy category and the scheduler that this form removed.

### What the registry work settled

- **The catalogue survives the redesign.** Changing how processes are declared keeps the
  generative premise, the meaning of each process and the full intended catalogue. A
  defective architecture is a reason to fix registration and weak implementations. It is
  not a reason to redefine processes or drop them. Every group in
  [backlog](../backlog.md) entry 37 returns.
- **Map type and cell size are separate facts.** World, Region, City and Street are four
  fixed types of map. An algorithm states the types it runs at and, for each, a band of
  cell sizes. The type is never inferred from the cell size: Region and City maps share
  one band. The bands are the cell sizes the atlas already supports at each scale, so
  declaring them adds no new limit. The catalogue overview holds the figures.
- **Time is declared.** An algorithm states whether it spends years, works a round that
  adds none, reads the present or is a single event. The form refuses an algorithm that
  spends the years of World history on a refined map.
- **Inputs are obligations.** Every algorithm states a starting input and a boundary
  input. Each says where the inherited or outside context comes from and what happens
  when it is missing, or says that none applies. A comment that says "respect the parent"
  is not a binding.
- **One phenomenon, one process.** A process has one responsibility. What changes with the
  type of map and the cell size is the algorithm; the process keeps its meaning and its
  visible effect. A process does not hold four map-specific methods or scattered switches
  on the type of map.
- **A process must show.** A process earns its place by an effect a reader can see on the
  map, reached through interaction with other processes. One that moves a few percent of
  a field does not.
- **Each fact has one home.** What a process does on a map, the order of steps, how a
  step is registered and how an output is published are each stated once.
- **The catalogue is design only.** When the build reads the catalogue to choose which
  algorithm runs where and in what order, a design document becomes a build input and its
  unfinished rows become code. No code, build step or test reads it now.

### What the earlier registry got wrong

All of this was proven by reading the code.

- A step could be registered several ways. Most of them put it in a legacy category by
  default, and every physical step, all of ecology, magic and landmarks and most of
  society were registered that way.
- Every domain listed its steps twice: once for the check before a run and once for the
  run.
- A process was described by several overlapping types. One was a copy in code of the
  catalogue's table, with kinds that run nothing and a check that every map type was
  covered. Two lists both said what a process touches.
- Hand-written rules routed founding, craft learning, place offers and food support.
- Steps were wrapped. The watch on exposure was wrapped three times. Each step of the
  people's pass was wrapped by a shared working set, by projection and by registration
  helpers. Founding was bundled with craft learning. Street steps tested inside
  themselves whether they applied.
- A step entered a sequence three ways, by name lists, by catalogue slots and by
  conditions, and its order was stated in those lists and again in its registration.

The registry work built three things and then removed them: a registry category for steps
awaiting migration, a scheduler of named stages, dependencies and feedback groups, and
applicability driven from the catalogue. What stays from that work is in AGENTS.md.

### What the form does not express

Backlog entry 37 lists what the earlier composition did that each returning group decides
again, and what is open in the form itself. Beyond that list:

- **"Does nothing here."** Where a process declares no algorithm for a type of map,
  nothing runs and nothing in code says why. An intended gap and an overlooked one look
  the same. The reason is recorded in the catalogue alone.
- **Coverage.** Nothing checks that a process's algorithms cover every type of map and
  cell size without gaps or overlaps. The check that did so read the catalogue and went
  with it.
- **Dependencies between steps.** The scheduler that held named dependencies between
  steps and refused duplicates and cycles before a run is deleted. Order is each step's
  declared stage and number, and a repeat is a loop in the sequence.
- **Steps not fully in the form.** A few registered steps still decide inside themselves
  which maps they apply to, and orchestration and publication steps do not state where
  they run. These are open work in the backlog.

The list of every earlier registered step and what became of it was kept in a working
file that is deleted. It cannot be recovered from the documents. Backlog entry 37 holds
what survives, and the earlier arrangement is in the repository's history.

### The catalogue as it stands

- It holds a contract for each of the generator's processes, a table of strategies
  by map type and cell size, the society decisions of the population pilot and the
  district types.
- Its list of processes is the generator's list of the phenomena a world needs. The
  registry work judged that list mostly right and found the faults in registration and in
  weak implementations.
- Under a third of its strategy rows are specified. Most rows outside the people's pass,
  City and Street are blank. Blank means not designed, never "does nothing".
- The pilot on population, food and land is the group worked furthest. The overview lists
  the checks it was held to: near-uniform inherited values must become patterned country,
  switching off trade, hazard or built feedback must change the result, and extra rounds
  must add no births, deaths or years.
- What is intended for the physical, ecological and magical groups on refined maps is in
  [generation findings](generation-findings.md).
