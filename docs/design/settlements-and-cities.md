# Settlements and cities

This file is the design foundation for the inside of a settlement: City maps with their
districts, walls, hot spots, major works and templates; Street (town) maps with their
streets, plots, buildings and farms; the town catalogue of place families; and generated
settlements on real-scale maps. It points to the documents that already hold settlement
design and writes only what none of them holds: requirements, the causes of defects found,
and designs settled and not yet built. The companion files are
[the backlog](../backlog.md) (open work), [generation findings](generation-findings.md)
(land and what is on it apart from people),
[people and refinement](people-and-refinement.md) (people on World and Region maps, what a
town is, child maps) and [maps, authoring and platform](maps-authoring-and-platform.md)
(map kinds, tools, viewer and storage).

## Where the design is written

These documents hold settlement design and stay.

| Document | What it holds |
| --- | --- |
| [ADR 0018](../adr/0018-cities-refine-into-city-and-district-maps.md) | City maps: the settlement turn, how households move, built ground, district founding and partition, tracts, walls walked era by era, principal roads, the catalogue's large-scale slot. District maps: founding from tracts, the town's order record, the three loops that grow an early difference, civic order, the craft a settlement practises everywhere. |
| [Generation guide, "Towns and street maps"](../generation-workflows.md#towns-and-street-maps) | Street maps: founding, templates in use, major works, the eighteen rounds, crossings that lead out to the country, worn paths, approaches and addresses, byways, purposes and projects, place ownership, squares and attached housing, publication. Its Society part holds the people's pass a City map repeats. |
| [Founding templates](../settlement-template-design.md) | The fourteen templates, the eight ranking axes, the ticket draw, the handoff to growth. |
| [Major works](../settlement-major-works.md) | Major-work types, example instances, the expectation by settlement size, selection at founding and during growth. |
| [Neighborhood effects](../settlement-neighborhood-effects-spec.md) | The five town media, the eleven verbs and how each composes, gather, space and keep apart, the seven magic systems in a town, each place family's clauses. |
| [Settlement feedback](../settlement-feedback-design.md) | How effects close into loops over the rounds; productive traditions and the districts they leave; reading the result on the map. |
| [Growth research](../settlement-growth-research.md) | Why a town grows from an inhabited kernel: what city builders leave to the player and what survives in medieval towns. |
| [Reference research](../settlement-reference-research.md), [lore research](../settlement-lore-research.md) | Fantasy cities, card games and wonders; what the seven systems permit a settlement to do. |
| [District types](process-contracts/district-types.dataset.json) | The list of district types with their eligibility and effects. It is design documentation; no code reads it. |

Two sets of names are in use and do not conflict. Generation has four map types: World,
Region, City and Street. A creator opens real-scale map kinds: ground, cave, settlement and
structure ([ADR 0016](../adr/0016-real-scale-maps.md)). A Street map is a real-scale ground
map that carries the settlement layers. Opened over a district of a City map it is a
district map; opened at a standalone settlement it is a town map. The same rounds make both.

## City maps

### What the map must show

ADR 0018 states what a City map is, what it decides and what it hands to its districts. The
closed plans add these points.

- **The chain before the city.** A large city is reached by the ordinary chain of region
  refinements, level by level, and the City map opens from the finest of them. Nothing
  separate is built for that chain.
- **Four different grounds.** The map's frame, the settled outline, the districts and the
  walls are four different things. The frame includes countryside. The settled outline is
  a strong preference for continuous building inside it. It is not the map's edge, a mask
  that forbids building outside, a wall or the district partition. Outside it building
  thins sharply, yet farms, gate suburbs, road markets, hamlets, waystations, inns and
  guard posts stand where something supports them. The edge of the frame is never
  wilderness: food, imports, roads, people, trade and hazards cross it.
- **Coarser than streets.** A City map shows principal roads, districts, tracts with their
  mix of uses, walls, major works and prominent places at rough location. It draws no
  ordinary blocks, local streets or buildings.
- **Readable without labels.** A City map succeeds when its geography is strongly typed and
  reads as a city with the labels off. A count of blocks, a market landmark in every
  district, small civic markings round one building, or districts told apart only as
  central and outer are not evidence of that.
- **District ground is almost all urban.** Developed strips and separated pockets across
  open land do not read as city districts.
- **Coupled, not only interleaved.** What the city's steps build changes the people's
  fields (population, built ground, ways), and the next round of refinement works from
  the changed fields.
- **Rough agreement.** A City map and its district maps need only roughly agree, and so do
  two neighbouring district maps.
- **No further level without a reason.** A refinement level finer than the district map
  needs a stated reason. A sparse district map is not evidence that the city needs one.
- **Local history without extra time.** World and Region maps never resolve the history of
  a particular wall, park or precinct. A City map may run a bounded local history, from
  founding to the present, for those works alone, while the inherited present and the
  people's stocks stay fixed. This is not a span of time added by opening a child map.
  ADR 0018 records it for walls.

### How the generator does it

ADR 0018 holds the settlement turn and each thing it builds. The city plan adds how the
work is shared. A City adds no new process; each is an existing town process run at City
scale, beside the people's pass.

- The founding template carries the site, its history and its policy into every turn. It
  weights candidates. It stamps no map and invents no wealth, rulers, magic, species or
  named persons.
- District programs are chosen early, held, and expose their effects from then on.
- Land claims share ground among uses. A market identity does not justify turning nearly
  all the frontage of an artisan or crowded district over to trade.
- Collective investment sponsors civic precincts, parks, commons, defences and major
  works. Commons follow the adjoining land and the terrain.
- Principal routes join the roads from outside, places inside, major works, parks, gates
  and destinations at the edge. Their curves and uneven hierarchy come from terrain,
  rights, history and real destinations, never from added jagged noise. Local block roads
  are left to Street maps.
- Built ground resolves broad building intensity, differing form, catalogue places, civic
  and park space, walls and other works, and the sparser settlement outside. The people's
  numbers keep their one owner.
- The district partition runs last and fixes permanent polygons.

Each chosen economic type, social type and trait adds its own consequences for access,
places, land use, public works, hazards, civic life, defence and history to those steps.
The effects combine without being averaged and without a written case for every
combination. A tract's land use on the City map is its dominant mix.

An earlier build ran the Street map's town model on the City map at a coarser scale. Every
length in the town model reads one scale setting, so the same processes run at street
fidelity or at city fidelity: blocks, widths and ground are enlarged, and travel and
service reaches keep their real distances. At hot spots it founded small towns under the
city's template. After each round a coupling step moved people toward the new housing, laid
built cover and kept the thoroughfares. Thoroughfares and city blocks were published as
feature kinds. Street fidelity leaves town and district maps unchanged in kind. This build
was checked on small supplied cases only and never judged on a City map. The design in ADR
0018, which draws no blocks, came after it. Whether the scale setting is still read was not
traced.

### What went wrong and why

- **Parent cells show as blocks.** When a City map opens in one step from a map whose cells
  are kilometres across, the built city comes from about a dozen parent cells, and the
  people fields show those cells as blocks with the population in a few of them. The cause
  follows from the cell sizes. The map also held far fewer people than the city's census;
  whether the jump caused that was not established. The remedy is to refine level by level
  first.
- **A City map opened from the finer level inherited almost no people.** Each refinement
  level re-ran growth and starvation on the inherited people. This stopped the first city
  build from being judged; [people and refinement](people-and-refinement.md) holds the
  finding.
- **City blocks did not read as a city.** When the City map drew blocks, it produced
  thousands of block rectangles, most of them default housing, a few civic blocks round
  one library and a market landmark in every district. The cause recorded is order: types
  and labels given after streets and blocks exist cannot create civic districts, defences,
  broad rich and poor form or a rural transition. The remedy is the one in ADR 0018:
  programs arise before the roads settle, the partition comes last, and land use inside a
  district belongs to its Street map.
- **The old six-role selector.** The old selector gave a district one of six roles:
  tenements, estates, exchange, workshops, civic, fortified. Its trade-first allocation of
  uses, its civic radius and its fortification shortcuts left a city with too few places
  of interest in its interior, unrelated places and major works stacked on one spot, too
  few large works with real support, parks and commons without meaning, no old, inner,
  outgrown or crumbling walls and gates, no reuse of old material, and trade taking
  nearly all the frontage of artisan and crowded districts. The selector was removed, not
  reconciled; the district-type list replaced it.
- **Roads bent by small added curvature.** This approach was dropped. Bends come from the
  grade, occupied ground and passage costs between junctions, as ADR 0018 describes.
- **A survey cross and unequal districts.** One city's map showed a survey cross, and
  another's districts ranged from a few hundred people to well over a hundred thousand.
  Both were gone after the district work. No cause was recorded for either.
- **Wealth had no source.** The first build read wealth from standing ground and nearness
  to the heart, because the people's layers hold no measure of means.
- **A resumed City job fails** with a message that its existing output belongs to a
  different scope. The cause is unverified; the outline frame is suspected.

### Settled but not built

- **Three City steps are deferred.** Siting varied places of interest inside populated
  districts as a step of its own; commissioning major works as a step of its own; and the
  ageing of parks, commons, precincts and monuments (built for walls only). The rule that
  deferred them: improve the existing steps first, and add a separately scheduled step
  only when a distinct algorithm, clock or binding requires it. A commission step is not
  added merely to raise the number of major works.
- **City quarters as a coupling.** How the people's layers and the town's detail meet inside
  a city is left as a later coupling between the two, not a process of its own.
- **One more level for a metropolis.** The city plan proposed that a metropolis larger than
  one city refinement gets one more level, where its districts are themselves cities. It
  is not built, and it stands under the rule that a finer level needs a stated reason.
- **Absorbed villages.** An absorbed village is meant to show as its own centre and
  district. ADR 0018 has the rule by which a village the city has grown to reach becomes
  one of its quarters; whether it then reads as its own centre is not recorded.

The research the city design drew on is listed under
[Sources](#sources).

## Districts

### What the map must show

- **Types are common nouns.** A district type is a reusable type, like "grand bazaar",
  "tenement warrens" or "former walled quarter", in the way a major-work type is a library
  or a shipyard. It is not a uniquely named district, a titled landmark or an invented
  story location, and a type may recur across cities and districts. Each type keeps its
  fantasy geometry and its real rules of eligibility and interaction; the list is not a
  municipal taxonomy. A proper name is given only to a generated district, from the
  settlement's naming culture, and never stands in for the type's name.
- **Three independent choices.** A district has one economic type, one social type and its
  traits. The economic types are grand bazaar, artificer quarter, caravanserai and quays,
  granary quarter, inn quarter, and scribe and apothecary quarter. The social types are
  tenement warrens, noble estates, guild commons, outlander enclave and freehold commons.
  The traits are ordinary, Veil-frayed streets, Greenwood encroachment, ancestral burial
  traditions, flood-prone lanes, spring-fed district, built over ruins, former walled
  quarter, patronage of a notable resident and nesting colonies.
- **Each choice is a weighted draw.** Candidates are first limited to those the site
  allows. One economic type and one social type are then each drawn by weighted chance,
  and traits are drawn the same way, so an eligible candidate can win below the highest
  rank and nothing is taken because it scored best. A trait that depends on a real
  medium, threat, animal, named resident or ruined work can be drawn only where that
  thing exists. Conflicting effects are negotiated, never averaged into sameness. ADR
  0018 adds that repeated city-wide choices become less likely.
- **How many.** The city's ground and its social processes set the number of districts, and
  a larger city has more. A fixed six or seven is withdrawn, and so is a target derived
  from the census. The number describes what comes out; no step aims at it and it is not
  a range to hit. A city usually comes out with about five to twelve districts, a number a
  player can use (ADR 0018, 2026-11-27). An earlier figure of up to about fifteen for the
  largest cities is replaced by it.
- **A type owns its responses.** On a Street map every response that belongs to one
  economic type, social type or trait lives with that type. The general street processes
  hold none of it. A type's identity records where a thing came from and never selects
  behaviour. A type's responses change with site conditions and candidate outcomes; they
  are not fixed number adjustments or a preset layout per type. A standalone settlement
  opened from a Region supplies the same kinds of response from its own context, with no
  City districts.
- **A border is not a wall.** No district edge or outline edge becomes a wall by itself.

### Three points where ADR 0018 replaced an earlier statement

ADR 0018 holds the later statement of each, and it stands.

- **Traits.** Every new district receives at least one trait, and the trait "ordinary"
  stands alone and adds no effect. The earlier wording, zero or more traits with none
  forced, gives the same map.
- **When a type takes effect.** Programs arise before the roads settle and compete for
  sites. A district does not change how many people its ground holds: its character is
  drawn from how crowded, wealthy and built its ground already is. The earlier wording had
  each early choice shape the ground and no type assigned afterwards to neutral blocks.
- **Coverage.** Districts cover built ground. No step fills an outline or sets a coverage,
  and a district's ground being almost entirely built is a result the processes are judged
  by. The earlier wording had districts cover the whole urban body with purposeful gaps.

### What went wrong and why

- **One district took most of the map.** When districts are seeded from the first few hot
  spots and labelled across the whole surroundings by the cheapest path past barriers, the
  seed that faces the countryside takes the rural ring. The cause is read from the method.
  What the design wanted is outlines that follow rivers, walls, main roads, fringe belts
  and the boundaries of social character, cut over built ground only, in number that
  grows with the city.
- **A district's town was far smaller than its share of the city.** A district several
  kilometres across opened as a Street map holding a few dozen buildings and a dozen
  streets. No cause was recorded.
- **Strips and pockets.** One city's districts came out as developed strips and separated
  pockets across open land and were rejected. The cause recorded is relief; see
  [the limits](#limits-left-when-city-and-street-formation-closed).

### What a Street map takes from its parent

- **From a City district.** The district's fixed polygon and identity, its people and built
  evidence, the tracts with their mix of uses, major roads, works, reserves, rights, the
  founding policy and the civic order, and every chosen type with its boundary unchanged.
  Where two districts share an edge, both read the same evidence for it; a mismatch is
  reported as unresolved and neither the neighbour nor the parent is changed.
- **From a Region.** A standalone settlement opens from a founded small settlement's
  evidence: its approaches, livelihoods, fields and tenure, with a diffuse fringe. No City
  stage is made up for it and it has no hard district edge.
- **Not recorded as built.** A district map taking the City's walls and gates where they
  cross or bound it, and the City's hot-spot places, as starting conditions. The plan
  assumed a town's own walls and a city's walls are one thing at two scales, so a district
  would take the city's walls and found none of its own; that was never checked.

## Walls, hot spots, major works and templates

### Walls

ADR 0018 holds how walls are walked into being era by era, how they wear, what ground they
shelter and how gates form. The plans add these points.

- **What real cities show.** A citadel or palace wall, an old wall the city has outgrown, a
  newer outer ring, a quarter's own wall, and a wall left partial where the ground
  defends. These are outcomes to expect and never kinds to pick from. Not every city has
  a wall, and a wall is not always at the edge.
- **An outgrown wall stays.** Its ring becomes a fringe belt or a street, and its gates stay
  centres.
- **The order of causes.** An institution funds a wall; the wall is built; routes cross it
  at gates; it ages and is kept up or not; later growth leaves it inside. A wall answers
  to real threat, authority, resources, terrain, walls already inherited and what the
  template and the districts require.
- **The enclosure question.** Any process can ask inside which walls a place stands, how
  many, and through which gate it is reached. The answer conditions density, land value,
  occupations and which places may stand there: noisome trades and burial grounds
  outside, markets at gates, palaces inside the innermost wall. The catalogue's
  large-scale slot states a place's conditions in these terms. The question is recorded
  as built; its individual uses are not.

What went wrong:

- The first build raised one wall where a guarded or seated template, builders and unwalled
  built ground met, with gaps where water or steep ground defends. It opened no gates,
  because its run did not meet the maintained ways strongly enough. That cause was stated
  and not measured.
- Only one city with one wall was seen. The spread the design wanted was not shown: some
  cities with no wall, some with one, some with several; an outgrown wall inside its city
  with its gates as centres; trades and places sorting inside and outside.
- No old, inner, outgrown or crumbling walls appeared under the six-role selector. The
  era-by-era walls of ADR 0018 answer this.

### Hot spots

A hot spot is a place in the city's social fields where people and ways concentrate. There
the city raises prominent ordinary places from the catalogue: great markets, guildhalls,
temple precincts, landings and courts. A hot spot founds what its conditions and the city's
template call for. Hot spots are not major works and never raise one.

- **The large-scale slot.** ADR 0018 holds it. It is filled kind by kind: about a third of
  the catalogue's kinds show on a City map and the rest are hidden, each with a reason.
  Which hidden answers are final and which are stand-ins is not recorded.
- **Only one place was raised.** On the reference city hot spots raised a single place. The
  cause stated is that the readings a place waits for (craft, faith, crossings) rarely
  reach the level that raises it; the readings were not measured. A place that appears
  when a reading passes a level is a field cut at a level, which the fundamental rule
  counts as constructed. What the design wanted is the outcome above.
- **An assumption never checked.** That a few town rounds at a hot spot can place prominent
  places without growing the streets round them.
- **The soft guide.** A well-populated district should hold several distinct places visible
  on the City map. This is not a quota.

### Major works

[Major works](../settlement-major-works.md) holds the types, the expectation by settlement
size and the two routes by which a work arises. ADR 0018 holds how works compete for sites
on a City map. The plans add:

- The expectation is by the settlement's population only. No district has a minimum.
- Works that compete are given real, separate sites and sponsors. Unrelated places and
  major works stacked on one spot were a recorded fault.
- The exact chances and population cut-offs behind the expectation were left open.

### Templates

[Founding templates](../settlement-template-design.md) holds the fourteen templates and
their selection. ADR 0018 holds the civic order and the settlement-wide craft, which are
drawn beside the template. The plans add:

- **Two levels.** Each template guides both the city level and the district level, with
  similar layouts fitted to each size. A large city takes a template for both levels; a
  smaller settlement uses the district level only.
- **What city-level guidance says.** Where centres and gates sit, how main roads align,
  which ground is held and by whom, where enclosures and walls run, how levels or banks
  connect. A surveyors' ring is a ring of main roads on the City map and a ring of
  frontages on a district map. A walled household state is a walled compound and its
  dependent quarters.
- **Not written for all fourteen.** The first build let the template's city level weigh
  every cell. City-level guidance was not written out template by template. A template
  whose rule has no city-scale form, such as a moored flotilla's hulls, was to take the
  nearest city-scale arrangement.

## Street maps: founding, streets and plots

### What the map must show

- **A town that visibly grows.** Across the rounds the town grows from its inhabited kernel
  to its eventual extent: the occupied edge moves, older frontage changes density, and
  the street layout takes shape as places are occupied and connected. Rounds apply
  mechanisms; none declares a finished layout or restores an ideal one.
- **Each round a further stage.** Viewed in sequence, each of the roughly eighteen rounds
  reads as a further stage of settlement, with growth spread roughly evenly across them.
  No growth measure or curve is computed, aimed at or tested. A process may run at a
  regular interval, such as every other round. No round has a quota of placements, and
  how much work a round does was left open.
- **A lived place.** A town of about five thousand people reads as a lived medieval-scale
  place: a civic and commercial focus, recognizably different neighbourhoods, poorer and
  wealthier ones among them, working premises mixed with homes, dense streets and quieter
  spaces, density that falls toward the fringe, an irregular transition to rural land,
  and farms whose buildings, holdings and access belong together. It offers memorable
  places for play. A connected street network is one ingredient. These examples do not
  exhaust what a town holds.
- **Loose where it is loose.** Buildings stand at irregular distances and orientations.
  Early settlements and mature outskirts can be diffuse. Open ground between buildings can
  stay unused through the whole history. A shared court, a gathering place or a connected
  project needs its own reason to occur.
- **Addresses.** Nearly every occupied building ends with a street address. A distant
  holding can reach a named way by a long private approach. The building's entrance, its
  access route and the named way it reaches are three separate things.
- **Main ways.** The main road, its hierarchy of widths and the major crossings that reach
  the countryside are the town's frame.
- **Composition before count.** The people the lattice counts are an approximate census. A
  striking or memorable place is preferred to an exact count, and occupants are never
  reconciled with the lattice's totals.
- **What makes it medieval.** Relationships, depth of property, mixed uses, courts and
  rural continuity. Not crooked streets or added grime.

A city too large for one Street map is first drawn as a City map (ADR 0018), and the same
rounds then make each district.

### Reading a finished town

- Read one system at a time: first the routes into the countryside and the hierarchy of
  streets, then density from centre to fringe, then rural land use. Read building function
  from roof colour: residential, civic or economic.
- Judge building spacing with the road and plot layers hidden: isolated premises, chance
  neighbours and change in the older occupied areas. Then restore the layers.
- Compare founding, early, middle and mature views of one run in the same frame. Look for
  where occupation passed its earlier edge, where frontage grew denser or changed use, and
  which streets, branches and connections came later. If the early and mature views have
  the same occupied limits and street skeleton and differ mainly in labels and roofs, the
  growth mechanism has failed. Quiet intervals and locally blocked directions are
  legitimate. An inherited road that crosses the frame is inherited geography, not growth.
- Compare contrasting sites: an inland market, a site constrained by terrain or water, and
  one where magic matters.
- With district names and overlays hidden, a neighbourhood is recognised from the mix and
  form of its places ([settlement feedback](../settlement-feedback-design.md)).

### How the generator does it

The generation guide's "Towns and street maps" section and ADR 0018's "District maps"
section hold founding, the rounds, crossings, worn paths, approaches and addresses, byways,
projects, the order record and the loops. A Street map's steps are a founding policy,
local circulation, plot claims, premises, local holdings and their cultivation, crossings,
footpaths and publication, with a reading of local pressure, the viability of premises,
and local commons and works. Circulation, plots and premises shape each other within the
present. Publication reads finished geometry, identities and relationships and causes no
development. [The town model](#the-town-model) below is what those steps implement.

### What went wrong and why

- **Round one drew nearly the whole town.** Founding laid a main street along every
  incoming way at its final size and decided the crossroads before the first round. Proven
  by reading the code. A smaller first stamp followed by the same development would
  repeat the failure. The remedy: founding establishes a small inhabited group with
  enough frontage, housing and livelihood to make the first round meaningful; movement
  takes over through connections; a captured through-way, a destination beyond the map
  and a locally built street are told apart; and the settlement ages once a round even
  when nothing is built.
- **A town froze at its founding.** One town kept its two founding buildings for all
  eighteen rounds. Tracing found that most construction candidates came from street
  frontage, so a town with no built street had nowhere to build. Connecting the two
  buildings would have left the failure in place. The remedy: founding and every later
  round also offer individual sites on open land; the use decides whether a site needs
  street access; a new building does not commission a street.
- **Streets enclosed no blocks.** Streets grew as comb branches that stopped short of other
  roads and reserved their frontage independently. Proven by reading the code and by the
  exported map. The remedy is junction constraints and streets that continue, after which
  streets enclose blocks. Perpendicular branching that fills a radius is not where the
  demand for a street comes from.
- **A ribbon with poor housing and no farms.** The first map from coupled processes had a
  few hundred buildings strung along the road, housing dominated by distressed forms, and
  no working fields or farmsteads. Only one interaction existed.
- **Fairgrounds and burial grounds everywhere.** One town came out with about twenty
  fairgrounds and nearly as many burial grounds and was still a ribbon village with
  scattered branches. The causes named by the corrections: the strength of a claim was
  mixed with the ranking of an opportunity; an open-space proposal needed no funded civic
  purpose; the catalogue's audiences acted as quotas to install; and the variation of
  form, of farming and of collective projects all drew on one sample. After the
  corrections public sites fell about tenfold. That count supports the set of
  corrections, not each cause.
- **Too spread along its branches, with no civic focus.** Exchange shared an indoor hall,
  no civic open space formed, and incomes converged across neighbourhoods. The causes
  addressed: a request for opportunity did not say which activity it was for, so
  households treated other households as jobs; every candidate carried one universal
  economic score; housing and civic intentions were swamped by the sum of every source;
  private plots could not fit irregular land; curved streets offered no frontage. Whether
  these were the causes is not shown, because no later map was recorded.
- **No specialist production district.** Trials gave clusters of civic and commercial
  premises with mixed uses. At about eighteen thousand people guilds changed who held
  ground, and districts still stayed mixed. No cause is recorded.
- **Occupied buildings without an address.** From dozens to a few hundred in a town. Some
  original plot entrances lie under a published roof. The cause is not established:
  ground that cannot be reached, a badly sited entrance and a missed route must be told
  apart first.
- **Relationships on a published town map do not resolve.** The town's writer names the
  targets of local relationships by a different rule from the one that named the
  published plots. Stated from the code.
- **Place rules lived in the code that consumes places.** A review traced rules for single
  kinds of place into construction, the economy, land, trail selection, publication, roof
  colours, investment, siting and access; the existing checks allowed them. The remedy
  moves each rule into its place's definition. Whether the checks now catch such a leak
  was not confirmed.
- **Too many trails and practised grounds.** Every magic-practice feature was treated as a
  visited destination, with its first coordinate as its entrance. Proven by reading the
  code. The stated remedy tells a real destination from practised ground and keeps the
  magical geography and its effects; whether it was done is not recorded.
- **Every step prepared everything.** Each town step prepared all frontage, all opportunity
  sources and every source-to-site cost, even for sanitation, upkeep and land competition,
  which read other things, so every step was slow. Proven by reading the code. The remedy
  prepares only what a step reads. The run was not measured again.
- **A Street map does not finish.** On one district the rounds slowed more and more as the
  town grew, and the run was stopped in the fifteenth of eighteen rounds. The movement
  step took longer and used more memory each round, and by the ninth round the town lined
  every road several plots deep. The cause is not established. Sanitation, the one step
  that clears premises, does not run, and whether the slowing is older than the
  registered form was not measured. The backlog's entry on returning process groups
  holds this.
- **Plots repeat.** Recorded as a visible limit with no cause.

What the code was found deciding when the mechanisms were reviewed, with what each should
be instead. The plan labels the mechanisms complete afterwards and marks no row fixed.

- A town's intentions were set from its road count, its guarded and seat flags and a
  constant. They should bind to real approaches, landmarks, institutions and uses.
- Investment chose one anchor, added up need and funding by kind, and dropped a market
  commitment when a hall took a second use. Several interventions should pursue one
  purpose, and compromises should last across rounds.
- A specialist was picked from the whole catalogue by hash and then swapped for a mill,
  landing or craft site; retail and fine-craft variants shared one family's facts. Each
  family should carry its own support, site, access, sharing and effects.
- Elite housing forms were chosen by sample thresholds, an empty second slot in a
  shop-house went to a provision seller, and a neighbourhood's character was labelled
  from one holding. Form and second use should follow means, tenure, access, demand and
  the premises already there, and character should be read across related premises.
- A watch was funded from vulnerability alone. Protection needs a place or a route to
  protect.
- Land competition divided a rear garden and then edited the new plot, its roofs and its
  passage directly. The fabric's owner should apply whole edits and keep occupied
  structures.
- The institutions' offers were reduced to trade demand and capability. A navigable bank
  must be told from a wet sample, and an active destination from practised ground.

Smaller faults, each found by reading the code or by a check, each with its remedy:

- The first movement pass had no candidates because incoming streets were captured after
  it asked; they are captured before.
- A map failed at final publication because shared passages were written as streets with
  no network reach or end points; passages take the same publication path as streets.
- A craft's "building" answer is the share of people who raise premises. It was read as a
  cost multiplier. The consumer changes roofed against open occupation.
- Civic provision counted every clipped claim as a whole site. It reads usable area,
  condition and occupation.
- Waste had more than one authority. One owner keeps it; service access comes from real
  premises and routes; sanitation removes waste through that owner.
- Plot fitting could return an unusable sliver, and an empty access graph exposed a real
  geometry failure. A sliver disappears at output precision, and invalid inputs still
  fail.

### Settled but not built

- **Integration and retirement.** Finish adoption of the town model by every caller,
  cover inspection and export from the GIS store, keep job recovery with the town's state
  included, and remove the old one-step layout while keeping the junction and authoring
  helpers.
- **A usable entrance when the first is blocked.** An occupied holding whose original
  entrance now lies under a roof needs a usable entrance before it takes an address. A
  street number requires a usable route. No mechanism was chosen.
- **A finishing pass for addresses.** A last pass that connects the buildings still
  without an address, once it is seen what ordinary movement connects. Not designed.
  Growing the connections during development is preferred.
- **Customer, worker and delivery access told apart** where a place family needs it, with
  frontage and rear or service access allowed to differ.
- **Security and control as a mechanism.** Protection and perceived risk change through
  real access networks and premises. They concentrate or displace activity and create
  demand for gates, watch premises or enclosure.
- **Upgrade steps by family.** A Raise uses an existing improvement, such as an added
  storey, where that expresses the upgrade. A family gets an upgrade step of its own only
  where the improvement changes built form or function.
- **Specialist production districts.** The cloth, stone, vessel and metal relationships of
  [settlement feedback](../settlement-feedback-design.md) are written beside their places
  and enter siting, occupation, traffic and investment. Switching to a substitute supplier
  was shown on supplied cases. No district of one trade has formed on a map.
- **Street sanitation.** A street-scale response that lays out local service works and
  clears premises. It is proposed only. ADR 0018 records it as deferred and says that
  development at the inherited date does not run the removal of waste over elapsed time.

## The town model

The closed town plan held the model the Street map's steps implement. The generation guide
has the shorter account. This section keeps what the guide lacks.

### Who holds what

| Holder | What it holds |
| --- | --- |
| The people's layers | An approximate census of people and land use, with built ground, standing stock, remains, and cultural and craft context. They suggest scale, concentration, rural or urban character and earlier occupation. |
| Physical and magic fields | Opportunities, hazards, materials, conditions for movement and each system's medium, read through their owners. |
| The town's own fabric | Exact sites, routes, holdings, activities and buildings, and the change they retain. It owns fine placement and local relationships. |
| Derived reads | Access, footfall, crowding, free frontage and exposure. They are recomputed from the current state and never become a second authority. |
| The published map | Finished geometry, uses, estimated occupants, addresses, character and relationships: enough to view and inspect with no generation data. |

The fabric does not simulate a second population. It realises the census as a composition:
it may gather a broad share of people into a compact town, move a market to a stronger
site, and leave gardens or commons where a cell suggested occupation. Occupant estimates
convey scale and close no account. Density is never inferred from a captured point's head
count alone.

The fabric keeps five kinds of fact:

- **Sites and claims.** Civic, religious, commercial, defensive and productive premises,
  shared greens, burial grounds and reserved access, each with its footprint, importance,
  origin and current use.
- **Routes.** Junctions and stretches with their width, mode of use, wear, destination and
  access. A path can become a lane or a market street. Local access does not need another
  full-width through street.
- **Holdings.** Polygons with boundaries, street frontage, rear or service access,
  occupation, approximate means and room to improve or subdivide. A holding can hold
  several households and several buildings; it is not one rectangle per house.
- **Activities and buildings.** Homes, workshops, shops, storage and farming can share a
  holding. Buildings keep their use, approximate occupants and condition, and are distinct
  from their courts and gardens.
- **Standing change.** Established routes and boundaries, reused premises, subdivided
  holdings, vacancy, ruins and displaced activity. Later rounds transform these facts and
  never redraw the town from nothing.

Two broad pressures are kept on the lattice: exchange potential and the burden of waste. A
pressure is kept only when a process needs to remember it; what can be derived from current
routes and activity is derived. Broad pressures cannot resolve an alley, a wall or an
entrance, and the lattice never decides which side of a wall has access. Exact spatial
reads do that.

### Influences on a town decision

Three responsibilities stay apart.

| Responsibility | Who owns it |
| --- | --- |
| The source | The real capability, demand, activity, hazard or restriction, what it requires and whether it is available now. |
| The connection | How the influence reaches a recipient through a concrete relationship: exposure, usable routes, service reach, membership or control. |
| The receiving process | What the composed conditions mean for its own decision, and the changes it then makes to its own state. |

- Each receiving process owns its question and sources contribute to it. A receiving
  process never lists source types or collects special cases for single places,
  environments or magic systems.
- Influences are an open set. Magic, landmarks, and river and road connections are
  examples, not a closed list of reasons a town prospers.
- Nearness is one possible relationship and not the default. A benefit need not reach
  every nearby household. Something being available does not establish access, permission
  or the ability to use it. No source is assumed to act over a circle.
- Demand, access, danger, permission and prestige stay distinct meanings. There is no
  single desirability score and no general magic bonus.
- A contribution can add a burden, change a cost, establish a connection, offer an
  opportunity, restrict a choice or break an ordinary rule. Each question says how its
  contributions compose; they are not assumed to add up.
- Several routes to one source are alternative access, not more demand.
- The test of the design: a new source of an influence already understood is written and
  registered without editing any receiving process. A new meaning may need a new question.
- An opportunity is not prosperity already realised. Business prospects, household means
  and building condition are separate facts.

### Pressure, livelihood and means

- Exchange potential spreads from neighbour to neighbour on the lattice, losing strength
  as it goes. Its sources are occupied trading activity, the approaches captured from
  outside and compatible providers. Travel cost weakens the transfer. A maintained door
  link adds an explicit neighbour. Each step reads the last state and writes the next
  once, so opportunity neither settles inside a read nor reaches everywhere at once. It is
  a pressure on layout, not conserved trade, people or money.
- At each premises, livelihood support comes from the demand it can reach and the
  capabilities it can use, less competition and operating burdens. Premises that compete
  share one source's demand by access and fit; none claims all of it.
- Sustained support, set against what the activity needs, improves or worsens its trading
  state. A support trend is kept, so means and trading state follow sustained support and
  do not flip with each read.
- Household means follow the support of the household's activities or institution, set
  against its living needs. Means bear on building and upkeep. Building condition changes
  only by its own mechanism.
- Starting means vary by the town's role. They are not a ring of rich and poor.
- Noise and similar exposure come from current use. Waste builds up from occupation, moves
  with drainage and service access, and is removed by sanitation. The two are separate, so
  a nuisance that stops can vanish while uncleared waste remains.

### Growth and competing changes

- Each round derives its opportunities from the fabric as it now stands: underused or
  crowded holdings, the ends of built streets, reachable land beyond the inhabited edge,
  premises that can be reused, and outlying livelihoods worth connecting. Extending an
  edge, filling or rebuilding existing frontage, and starting a separate cluster are all
  open.
- Movement and construction make new frontage as well as use it up.
- Routes extend toward real destinations and join at real junctions. Wear and unmet access
  can justify widening or another connection. Widening has to face the claims and
  buildings along the stretch. A main road, a cross street and a local lane are all
  outcomes of repeated investment at different places. An inherited country road can
  cross the whole frame while its inhabited part grows along it over many rounds.
- Holdings grow from a length of frontage into free land, clipped against routes, earlier
  claims, water and neighbours. Existing holdings are reused, split or joined before
  untouched land is asked for. A plot that fits is not permission to fill it.
- An entrance joins one holding or public space to one stretch of street and says what
  access it allows. A new crossing splits a stretch and keeps its street and its
  entrances. A site able to provide work and a household working there are different
  facts.
- A seat can hold several centres of growth, each tied to a real place. Seats captured
  under separate names keep their identities even if development later joins them.
- Changes that compete are prepared against one starting state. Those that do not
  conflict all land. A proposal that loses stays unmet and can be tried in a later round;
  it never overwrites the one that landed. An occupied structure is never silently
  removed to make a candidate fit. A stale claim, a required entrance left unconnected or
  a plot that will not fit declines the project and leaves no orphan geometry and no
  spent effort.

The plan chose among candidates by scoring them and varying the pick, and settled conflicts
by rights, priority and effort. Under the fundamental rule a choice made by weighing options
and taking the best is a constructed result. What the design wanted is kept above: several
plausible outcomes stay possible and the best score is never a mandate. The later form
writes such a choice as many small steps that chance takes part in, with the chance taken
from the engine's one chance library ([AGENTS.md](../../AGENTS.md#the-fundamental-rule)).

### Order within a round

- Cultivation comes first, on the fabric the last round left. Then movement and wear, the
  exchange and waste pressures, livelihood and occupation, sanitation and security, land
  competition, investment and projects, and construction. Upkeep ends the round. A last
  cultivation pass and publication follow the final round.
- A step sees the changes already landed in its round. Proposals that compete at one stage
  share one starting state.
- New buildings become candidates for occupation in the next round, and new destinations
  enter movement and exchange in the next round. Construction cannot manufacture, in the
  same round, the demand that justifies it. These delays are explicit and are not hidden
  inside reads.
- Mechanisms respond at different rates. Activity and occupation can move faster than
  construction, boundaries or institutions. A round does not settle every pressure.
- Development runs for a set exposure judged on real maps. It does not run until every
  place is installed, a numerical balance is reached or a target town is recovered.
- Initial state is sparse. External approaches, rural demand and institutions supply
  opportunity before any trading centre exists, so no shop needs an earlier shop.
- The rounds develop the captured present. They do not replay human eras.

### Intentions, pressures and projects

Three parts work through the same processes and reads. They are not three engines.

| Part | What it does | Example |
| --- | --- | --- |
| Town-scale intentions | Set important relationships, priorities and the direction of composition, from role, history, culture, geography and artistic choice. | A trading town favours reachable gathering space, strong rural approaches and useful commercial frontage. |
| Interacting pressures | Change activity, movement, means, occupation, sanitation, security and competition for land, round after round. | A crossing draws traffic; valuable frontage crowds; waste makes nearby premises less attractive. |
| Local projects | Build or adapt particular places in answer to opportunities, pressures and intentions. | Widen a street into trading space, convert premises, open a service passage, commission a hall. |

An intention names relationships and priorities, not an arrangement. An intention for
trading space can favour links to the main approaches, clear circulation and useful
frontage without naming a square, four entrances or a ring of shops. It can persist while
its realisation changes. A project can be compromised, partly built, superseded or
abandoned. Coherence comes from lasting anchors, access, institutional claims and artistic
priorities. No final pass optimises or repairs the town toward a plan, and an established
site or an old compromise can survive when another arrangement would now be more
convenient.

Six rules keep a project from being a stamp:

1. **Read the fabric.** Entrances, frontage, boundaries, terrain, neighbouring uses and
   access shape the proposal. A project never moves a fixed local layout to an anchor.
2. **Change shared relationships.** A project alters claims, routes, holdings, access and
   structures. It never returns a closed package of finished roads, plots and buildings.
3. **Allow several realisations.** Trading space can be a widened street, a court, an
   existing hall or connected spaces. The form differs because the fabric differs, not
   because a prefab was rotated.
4. **Share premises.** A civic hall can house exchange, and a holding a household and a
   workshop. A project does not reserve its own copy of every supporting function.
5. **Keep later change.** Other processes can extend, subdivide, encroach on, repurpose or
   abandon the result.
6. **Promise no completeness.** A market project need not install every related service or
   finish every frontage.

A reusable building form or a courtyard helper is fine. The line falls between reusing a
component and installing a finished district without regard to its surroundings.

### The eleven mechanisms

Processes describe mechanisms, not finished places. An earlier division into builders of
civic foundation, exchange, production and rural places is withdrawn. Each mechanism reads
the fabric and the composed questions, makes a change fitted to its exposure, and may push
a site in a different direction from another mechanism. Per-mechanism build status was not
recorded.

| Mechanism | Reads | Changes |
| --- | --- | --- |
| Economic diffusion and livelihood | Activity, connections, travel cost, broad population, rural opportunity | Moves exchange potential on; resolves opportunity and competition per activity; updates support, trading state and means. Centres reinforce themselves; rivals and changed access divert them. |
| Movement and route wear | Occupied destinations, trips, obstacles, travel cost | Concentrates movement on useful paths and changes a route's importance. Never lays a whole street plan at once. |
| Occupation and relocation | Premises, livelihoods, means, access, exposure, attachments | Changes where activities and households sit; creates crowding, vacancy and demand to alter premises. |
| Land competition and subdivision | Occupation pressure, holdings, claims, access | Splits, joins or contests holdings; presses on rear gardens and common ground. Claims resist at different strengths. |
| Construction and adaptation | Demand, holdings, means, access, catalogue forms, standing structures | Builds, extends, converts or reuses premises and works. Picks forms that fit the opportunity; fulfils no list of required buildings. |
| Use and externalities | Real activity and occupation, working areas, route use | Produces gathering, noise, smoke, waste and demand for services. Effects follow use, not a type label. |
| Sanitation | Waste, drainage, water, crowding, service access, institutional effort | Builds up, moves or clears waste and changes living and working conditions. Promises no full coverage. |
| Security and control | Vulnerability, valuable activity, protection, access, authority | Changes protection and perceived risk through real access and premises. No combat between individuals. |
| Collective investment and land claims | Institutions, common use, competing demands, means, culture | Holds public-space claims, commissions local works, supports institutions, against encroachment. Sets no final civic layout. |
| Cultivation and land-use change | Suitability, working access, rural occupation, demand, holdings | Changes working land and the demand for farm premises. Construction and occupation make farmsteads; nothing stamps a farmhouse beside each field. |
| Maintenance, decay and abandonment | Use, means, exposure, condition, standing fabric | Repairs some premises and degrades others; keeps alignments; leaves openings for conversion. A changed activity does not erase its earlier geometry. |

A market shows the mechanisms together. A crossing begins with modest exchange. Diffusion
raises trading opportunity there, movement concentrates visits and occupation takes nearby
frontage. Construction houses the activity in stalls, shops, a widened street or a hall.
Use brings gathering, waste and demand for service and security. Investment may protect an
open trading area while land competition presses to build on it. Some households get
valuable frontage and others cheaper rear premises. The result can be a market street, a
court, several trading nodes, or an old market declining beside a stronger new centre. An
inherited named market stays a real entity while its form and condition develop.

### Composition, terrain and magic

- Art direction biases starting opportunities, catalogue choices and the processes'
  responses. It can favour a striking market site, a strong civic relationship, contrast
  of open space or an unusual enclave. It is never a final pass that resets the town.
- A neighbourhood's character is read from overlapping occupation, means, form, condition
  and retained change. Institutions and claims can make sharp boundaries; other
  influences blend. Administrative wards are a different thing from social character. No
  exclusive rich, poor, industrial or magical zone is painted and filled.
- Terrain gives routes, slopes, shore access, water, outcrops and risks. It can make a long
  riverside town, a terraced hillside town or separate occupation gathered at crossings.
  These are influences, not physical optimisation. Smooth numbers do not forbid a
  striking site or a memorable empty space. The town uses the terrain it is given; height
  noise is never added for the town's sake.
- The seven systems are read separately through their own media, effects and practised
  shares. A warm site, a preserved place or an unusual access route changes real activity
  and form, not a label.
- A new town craft rule needs three things first: its motive in the lore, the mechanism
  that implements it, and the ordinary rule it breaks. The response sits beside its
  system. No new magical power is specified by the town model.

### What the model leaves out

The model works with aggregate activity and spatial development. It has no simulation of
individual people, no economic accounts, no second scheduler, no second spatial grid, no
new database and no detailed recovery journal. None is needed for a town.

## Buildings and housing forms

### Residential forms

Form is defined apart from wealth and from current condition. These are characteristic
layouts, not rigid classes.

| Form | Character on the ground |
| --- | --- |
| R01 Cottage or croft | A small detached or loosely grouped dwelling with a garden or working ground behind. Poor and comfortable versions both exist. |
| R02 Street or burgage household | Narrow frontage and a deeper holding with a rear yard, garden or outbuildings. Shared walls or gaps. Can be subdivided or joined. |
| R03 Shop-house | A home over or behind a trading or working frontage. Wealth, size and effect on neighbours follow the activity. |
| R04 Court or lodging cluster | Several homes reached by a passage or a shared court. Dense, and either kept up or run down. |
| R05 Informal cluster | Opportunistic small plots that accrete, with irregular service access and weak tenure. Deprivation is possible, not the identity of its residents. |
| R06 Prosperous courtyard household | Larger buildings, a private court, service access and perhaps a garden. Can be dense within a valuable central block. |
| R07 Elite compound | A main residence, enclosed grounds and service buildings, in town or at its edge, with a strong claim on space. |
| R08 Communal or institutional residence | A dormitory, lodging range or shared court that is part of another place. Its residents are not counted again as separate houses. |

- A farm's dwelling belongs to the farmstead family, not to a rural tier of this list.
- Staff, tenants and workshop households can live in different forms within one holding.
- Low income does not imply detached huts, and prosperity does not imply low density.
- A slum is an overlap of deprivation, crowding, weak services, poor condition and weak
  tenure. It is not another word for low-income housing.
- Poor outskirts against a rich centre is never written in.
- Useful descriptions of character that emerges: mixed commercial frontage, established
  household streets, crowded courts, poor settlement at the edge, prosperous enclaves, and
  a fringe of gardens and farms. Neither these nor ward names replace the facts beneath.
- A business's trading state is struggling, steady, flourishing or inactive. It is
  separate from the building's condition and from the means of whoever runs it. An
  institution or an open space gets no made-up income. Crowding is independent of means
  and of upkeep.
- Floor area is not footprint: two storeys do not need twice the land.
- Under crowding a holding can add a second dwelling, an upper storey or attached
  frontage, or encroach, chosen from real crowding, usable area, means, exposure, claims
  and access. The building keeps the geometry and floor count it adopts.

ADR 0018 holds how a City's finding of how tightly households live sends new households to
crofts, courtyard houses and compounds or to lodging courts. The generation guide holds
attached ranges with shared walls, rear building and added storeys.

### Squares and public ground

- A square is not a special case. Shared construction holds no ranking, forced occupancy or
  width rule for squares. Trading space arises as a widened street, a court, a hall or
  connected spaces, as the fabric allows.
- A public space offers plots on its perimeter. Businesses there face the space and keep
  access to its street. Public grounds carry their materials and focal objects.
- Attached homes and homes of several storeys have built form that reads as such: each
  roof in a range is fitted to its own house.
- Neither the square frontage nor the fitted roofs were inspected on a map.

### Farms at the edge

- A farm's buildings, holdings and access belong together. A farmstead is a house, a
  working yard, barns and sheds, and links to working land; one holding may serve many
  fields. A barn, byre or dovecote is a component of a household or institution.
- Compact and dispersed settlement both occur, with clustered and isolated farms.
- Working land keeps its geometry, who works it and what it supplies. It is extended, kept
  or given up by reachable labour, suitable ground and contested land.
- An outlying cluster of work and households can become another centre, and later
  frontage can join the built areas. Undeveloped and common land is preserved.

### Settled but not built

- **A description of district tendency.** If development ever needs a deliberate tendency
  for a neighbourhood, it is described once as a combination of preferred housing forms,
  a spread of means, a leaning toward mixed use, preferences for access and open space,
  and responses to crowding and nuisance. It is an overlapping influence and never
  exclusive zoning. It is not built until occupation and holdings need a shared
  description.
- **A viewer overlay for building function.** Roof colours for residential, civic and
  economic buildings are fixed in the viewer. An overlay is later work; see
  [maps, authoring and platform](maps-authoring-and-platform.md).

## The town catalogue of place families

The catalogue describes what places can be. The mechanisms describe how conditions change.
The [neighborhood-effects specification](../settlement-neighborhood-effects-spec.md) writes
each family below in its verbs; this section is the inventory those clauses refer to. The
catalogue holds forty-one families and eight residential forms.

### Scope

- The catalogue was drawn from the whole feature set of a settlement, grounded in
  historical literature and medieval city builders, with the breadth a tabletop game
  uses and no deep production chains. Its examples and fields are proposals; family
  boundaries and sizes stay revisable.
- A place may be a room, a building, several buildings or open ground. Activity need not
  match a building one to one: a household lives over a shop, several traders share a
  hall, a monastery holds several activities.
- Places are included for encounters, information, shelter, supplies, authority, belief,
  danger, movement and recognisable daily life. Outdoor spaces, infrastructure and housing
  count as places.
- Production appears where it changes the map or makes a useful place. The catalogue does
  not reproduce commodity chains, one building per intermediate good, worker rosters,
  taxes or balance sheets. No chain of prerequisites is required: a jeweller does not
  need an ore-to-jewellery chain, because trade links, a patron or the town's role can
  support it.
- Not every town holds every family. Common services can be shared or absent, specialised
  institutions need context, and an exceptional site can outweigh a low ordinary chance.
  Occurrence proposes an opportunity; it sets no quota and no minimum population.
- A chosen type is a demand for space, not an order to drop a rectangle into the next free
  slot.
- Places a world or region already records, such as a mill, harbour, forge, archive or
  shrine, are extended or composed in the town and never duplicated. A captured named
  place is kept before another is considered.
- Bridges, walls, streets, paths, household plots, watercourses and natural and magical
  landmarks are first-class geography with their own owners, not rows of this catalogue.
- Vacancy, abandonment, ruin, secrecy and reputation are states of one place, not extra
  families. A concealed meeting place can sit in an ordinary cellar.

### What an entry states

| Field | Meaning |
| --- | --- |
| Identity | A stable kind, its family, its naming term and its variant. Invalid pairs, such as an inn with a goldsmith variant, cannot be written. |
| Prominence | Functional reach, visual salience and cultural importance, kept apart. A small shrine can matter and a large storehouse recede. |
| Spatial envelope | Footprint, total floor area, open or working area, holding area, frontage and depth, storeys and number of parts, each as a range with a preferred region. Outdoor and compound forms are their own alternatives. |
| Means | The usual means of the operator or resident and the range of clientele, with public, institutional and household funding told apart. An ordinal fact for layout, not revenue. |
| Occurrence | How common it is in which settlement roles, traditions, routes and environments; whether it repeats, clusters or goes with an institution. |
| Form | Street edge, passage access, yard, court, compound, detached, open space or linear; attached residence and outbuildings; preferred access and spacing. |
| Relationships | Attraction, avoidance, adjacency, containment, shared premises and access. Requirements are told from preferences, and most adjacency stays soft. |
| Influences | Noise, smoke, smell, gathering, traffic, prestige, shelter and other concrete effects that processes read. |
| Map profile | Geometry and significance, label role, public or concealed access, parts and parent place. Being visible does not decide whether the place exists. |
| Instance state | The realised size and means, trading state, occupancy, upkeep, condition and change of one place. |

- A type and an instance are separate. A prosperous inn can decline without becoming a
  different catalogue entry. A rich but neglected household and a thriving cheap tavern
  can both be written.
- A variant stays in its family when it changes only the name, look, stock or service and
  cultural flavour. It becomes its own subtype or family when access, emissions, working
  area, security or parts change. A jeweller, goldsmith, engraver and instrument maker
  share the fine-craft form. A smithy needs a working yard and heat and smoke. A tannery
  needs water, effluent and an edge. A palette swap must not erase those differences.
- Sizes are artistic envelopes for layout. They are not historical measurements, caps on
  output or obligations to the census.

### The forty-one place families

Each row is a family with its own role in space or in play. Variants are choices within
the family, not separate generators.

| ID | Family and variants | What sets it apart on the ground |
| --- | --- | --- |
| P01 | Market place: street market; square; covered stalls | Public circulation and temporary occupation; traders share the space; it can anchor streets. |
| P02 | Market or exchange hall: general; cloth; merchants' exchange | Enclosed public trade with entrances and service access; can be a civic hall's ground floor. |
| P03 | Provision seller: baker; butcher; fishmonger; grocer | Stall or shop-house; slaughter or heavy ovens need explicit support. |
| P04 | Specialist retailer: clothier; bookseller; outfitter; spice merchant | Trading frontage with optional dwelling or store; rarity follows customers and connections. |
| P05 | Fine craft shop-house: jeweller; goldsmith; engraver; instrument maker | Small workshop and display, valuable stock, security. |
| P06 | Domestic craft premises: tailor; cobbler; weaver; leatherworker | Home and workshop on one holding, with a rear workroom or yard. |
| P07 | Heavy craft yard: carpenter; cooper; mason; cartwright | A larger working and delivery yard, and noise. |
| P08 | Smithy: general smith; armourer; farrier | Heat, smoke and working space; a farrier needs access for animals. |
| P09 | Wet or noxious works: tannery; dyeworks; slaughter yard | Water, effluent and nuisance; an edge site with service access. |
| P10 | Mill: water; wind; animal-powered | Form and access follow the power; a captured mill keeps its identity. |
| P11 | Brewhouse | Working vessels and deliveries; may have a home or a drinking room attached. |
| P12 | Inn: roadside; merchant; pilgrimage | Lodging and gathering with yard and stabling; can be a compound. |
| P13 | Drinking house: alehouse; tavern; wine house | Gathering and noise; from a room in a house to a large venue; no lodging required. |
| P14 | Eating place: cookshop; communal bakehouse; shared cooking yard | Public service with a shared yard or a market tie; ovens and waste. |
| P15 | Stable or carrier yard: livery; carter; pack train | Room to turn animals and carts; links gates, inns and market. |
| P16 | Storehouse: merchant warehouse; communal granary | Storage, security and service frontage; dockside only where relevant. |
| P17 | Landing or quay: ferry landing; fishing quay; cargo wharf | Water-edge access and paths; can be parts of a captured harbour. |
| P18 | Town or assembly hall | Governance and assembly; may hold court, market, treasury or records rooms. |
| P19 | Guild or livery hall: merchant; craft; confraternity | Meeting and patronage; a compound or a reused house, not always a monument. |
| P20 | Court and confinement: courthouse; gaol | Public access with secured parts; can share civic premises. |
| P21 | Watch or garrison premises: watchhouse; barracks | Patrol access and a secure yard; not every settlement needs a barracks. |
| P22 | Gate or toll facility: gatehouse; bridge tollhouse; weigh house | A node on a real route with controlled passage, gathering and deliveries. |
| P23 | Lordly residence: manor; fortified residence; small keep | Household and authority, enclosed yard, service buildings, a conspicuous position. |
| P24 | Worship house: neighbourhood chapel; temple; major sanctuary | Gathering and cultural weight; precinct and buildings by scale and tradition. |
| P25 | Shrine or sacred site: wayside; spring; courtyard | A small building, a marker or an outdoor site; can reuse a recorded shrine. |
| P26 | Religious house: monastery; convent; like communal institution | A compound with residential, ritual, service and productive parts. |
| P27 | Burial or memorial ground: graveyard; ossuary; memorial enclosure | Open land with paths and small structures; can share a worship precinct. |
| P28 | Healer's premises: barber-surgeon; herbalist; apothecary | Consultation and retail with a household or garden; not a modern clinic. |
| P29 | Hospital or almshouse | Care, hospitality or communal residence in a court or compound. |
| P30 | Learned premises: school; scribe or notary; archive or library | Quiet rooms, records and meeting; a modest shop-house or part of an institution. |
| P31 | Public water point: well; cistern; conduit or fountain | A small shared gathering space; the kind of supply affects placement. |
| P32 | Bath or wash premises: bathhouse; wash yard | Water, privacy, drainage and sometimes heat. |
| P33 | Sanitation or service site: public latrine; refuse yard | Service access and nuisance; small and visually recessive. |
| P34 | Green or common: neighbourhood green; grazing common | Shared open ground for circulation, animals and gathering; empty space that is kept. |
| P35 | Enclosed garden or pleasure ground: civic; institutional; private | Ownership and access matter; not a municipal park in every town. |
| P36 | Fair or revel ground: fair; games; performance | Use by episode, booths and open gathering; often near an approach or the edge. |
| P37 | Entertainment or vice premises: gaming house; performance house; bawdy house | Gathering, privacy and neighbours' response; optional by tone and context. |
| P38 | Farmstead: arable; pastoral; market garden | House, working yard, barns and links to working land. |
| P39 | Agricultural or service outbuilding: barn; byre; dovecote; store | Usually a part of a household or institution, not a named place. |
| P40 | Peripheral work site: quarry yard; timber yard; fishing station | A working landscape with its access; the resource must exist there. |
| P41 | Magical practice premises | Hosts an existing craft, activity or institution with its real medium and access needs. No new school of magic, universal mages' guild or seven cosmetic temples. |

### Who owns a place's rules

- Each place owns every rule specific to it: where it can stand, what it offers, how it is
  established and developed, what it can share, its building function, and, for a place
  out in the fields, who visits it and how it is published. Code that consumes places
  holds no special case for one kind. The generation guide states the ownership; the
  absence of any special case in consuming code is the stricter rule recorded here.
- Three things stay apart: presence derived from what occupies the town, the real
  constraints of a site, and the contributions a place is written to make.
- A concept the catalogue lacks is added to the catalogue's contract as a new slot. It is
  not written as a helper beside the catalogue.
- A settlement template can constrain a placement or change a rule. The process that
  receives it keeps the decision.

### Practices of the seven systems

The neighborhood-effects specification holds what each system does in a town, its keeping
places, their costs and what must stand apart. ADR 0018 holds the craft a settlement
practises everywhere. The town model binds a local practice response and an upkeep cost
for each of the seven systems beside that system's craft. The bindings on record:

- Occupied sacred premises build local consecration.
- Door keepers affect the door links that already exist.
- Working heat at a forge draws held Fire cores into the forge's store.
- A healer takes spring water from a Greenwood keeper, and the withdrawal follows the
  aquifer's own rule for overdrawing and collapse.
- A new road severs Greenwood root paths.

One binding is settled and not built. Greens, gardens and orchards that a town plants are
to feed Greenwood's own sources and carriers, so that a town can grow the system it draws
on, as its roads already cut it. It changes Greenwood's own material state, not only the
town.

## Limits left when city and street formation closed

City and street formation in the generator is closed as good enough. Perfection is
not required, the work did not meet every check it had set itself, and which checks went
unmet is not recorded. The limits below stand and are not picked up unless the owner asks.

- **A city cut into strips by relief.** One City map is cut into strips and pockets by its
  relief and does not read as districts. The cause is recorded as relief, without a
  measurement in the plans. A City defect caused by relief is geology: it is recorded and
  left for the refinement of elevation, it is not fixed in city work, and the rule on how
  steep ground may be built is not loosened to get round it.
- **The thinner half of a district Street map fills in pockets.** Undiagnosed.
- **A wall planned early can ring ground the city never fills.** The suspected cause is in
  the statement: the wall is planned before the city's extent is known. Not measured.
- **Street sanitation is only proposed**, and the step that clears premises does not run.
- **A Street map does not run to its end.** Its rounds slow as the town grows; the Street
  maps section holds the record.
- **Size.** The City and Street code is more than twice the size of the geology code.
- **Unseen on a map.** Street maps for contrasting and adjacent districts of one city, a
  standalone settlement opened from a Region, and roads matched across a shared district
  edge were asked for; the plans do not say which were shown.

## Generated settlements on real-scale maps

### What the map must show

A real-scale town or village map starts as generated land with the society features
generated there, and tools build on top of it (ADR 0016). It is a real street map: named
streets, addressed buildings and fields that read as a place. A town's plan differs from
town to town and follows the town's own story. A village is streets and outdoors together.

### How the first settlement step did it

The first real-scale settlement step laid a town in one pass, outside any development
round.

- Size came from the settlement's people, read from a point record with no spread of
  people over the ground and no magic.
- A layout was picked from the settlement's story (its ways, a river or pass site, its role
  as a seat, strategic roads, how many eras it had been a town) or forced by a setting.
  The layouts were organic branching, grid, radial rings, linear back lanes, and a walled
  ring with gates.
- Main streets grew from the ways entering the frame through the seat. Lanes filled
  between them by the layout. Narrow water got bridges.
- A square was reserved, then roads, then rectangular frontage slots. Plots fronted
  streets nearest the centre first until households and trades were housed, one building
  to a plot. Uses went by size and role, and ordinary trades by position in the list of
  households.
- Addresses ran odd on the left and even on the right from the end nearest the centre.
  Wards were angular sectors.
- Fields were laid beyond the built edge until the frame's shares of farmland and pasture
  were met: first as one grid, later as blocks of varied size round scattered seeds with
  strips near a place. They had no farm households.
- A later change grew side lanes while people waited, with no cap on rounds, and published
  the people left over as unhoused.

### What went wrong and why

- **A town of over twenty thousand people got about a hundred buildings.** Main streets
  stopped at the river's trench, so few lanes and homes fitted. Stated from the map and
  the code. Side-lane growth then gave several thousand buildings, in the shape of long
  spokes; no cause is recorded for the spokes. On a supplied case, a town whose incoming
  ways stop short houses about a third of its people without the lane growth and over
  nine tenths with it.
- **Hundreds of identical fields in rigid rows.** One grid was laid over the whole map.
  Proven by reading the code. Blocks of varied size round scattered seeds replaced it.
  The fields then floated as separate patches with gaps; no cause is recorded.
- **With no settlement on the map, fields covered it.** The fields code used the map's
  centre as a town. Proven by reading the code, and remedied.
- **Faults found by review.** A grown lane could run through a building; growth had a cap
  on rounds; a special building with no place took its people out of housing; drawn
  channels, lakes and pools did not count as water for the plan; fields did not keep
  clear of every way; layout controls were declared in more than one place. Each was
  remedied and none was then seen on a map.
- **The method is a constructed result.** A step that picks a named layout and fills it in
  one pass decides the outcome by a setting, and nothing else acts on it. Placing plots
  nearest the centre first is a choice by best score. Laying fields until the parent's
  shares are met fits a parent's amounts, which a child map is never asked to do. What
  the step was for stands: towns of visibly different plan, each following its story.
  Founding templates, the town's order record and the rounds carry that in the town
  model.
- **Nothing shaped a neighbourhood.** Nearness to the centre set the order of allocation,
  not the character of occupation or a fall in density. Sectors and position in a list
  are labels and placement rules, not the forming of a neighbourhood.

The town model's rounds took this step's place as the way a Street map is made. Whether
any of the one-pass step still runs was not traced. No generated real-scale map, with or
without a settlement, was judged acceptable, and none was generated after most of the
remedies went in; [generation findings](generation-findings.md) holds the ground those maps
stood on.

## Sources

For the City design, from the research the large-cities plan opened:

- Real cities nest in parts of a few to tens of square kilometres: the arrondissements of
  Paris run from 2 to 16 km², the community districts of New York from 4 to 59 km², the
  wards of Tokyo from 10 to 60 km². Each level splits into 4 to 18 parts.
- Main roads and centres form one city-wide foreground network (Hillier's space syntax),
  so the City decides them once and districts inherit them.
- Centres grow from seed intersections that reinforce each other.
- District edges form on rivers, walls and main roads. Fringe belts form against walls and
  persist (Conzen, Whitehand).
- Large cities absorb villages that keep their identity (London, Paris).
- Generation runs coarse to fine: Parish and Müller go from population and land maps to
  highways, streets, lots and buildings; Chen and others trace major roads first and fill
  the regions between.

For the town model and its catalogue. English sources are not a mandate to reproduce
England, and game documentation is design inspiration, not historical evidence.

- Historic England,
  [Settlement Sites to 1500](https://historicengland.org.uk/images-books/publications/dssg-settlement-sites-1500/heag253-settlement-sites-to-1500-ssg/),
  pp. 18–19: planned streets, narrow holdings behind frontages, elongated market spaces,
  back access, civic institutions, working waterfronts, craft concentrations, and
  development in succession.
- Historic England,
  [Medieval Settlements](https://historicengland.org.uk/images-books/publications/iha-medieval-settlements/heag210-medieval-settlements/),
  pp. 2–4: compact and dispersed settlement; holdings with houses, farm buildings, yards
  and gardens.
- Historic England,
  [Commercial Sites](https://historicengland.org.uk/images-books/publications/dssg-commercial/heag240-commercial-sites-ssg/),
  pp. 4–5: markets and fairs, shop fronts, cellars, craft concentrations and separation
  by nuisance.
- Helen Clarke,
  [Public buildings in English towns: a preliminary survey](https://www.persee.fr/doc/acsam_0000-0000_1994_act_4_1_1079)
  (1994), pp. 225–226: civic functions span halls, courts, assembly places, gates, quays
  and public services. Not every settlement had a building for each.
- Manor Lords, [buildings](https://wiki.hoodedhorse.com/Manor_Lords/Buildings) and
  [burgage plots](https://wiki.hoodedhorse.com/Manor_Lords/Burgage_plot): a flexible
  holding combines residence, extra living space and backyard activity. Production
  recipes, unlock trees and fixed household counts are left out.
- Foundation, [modular buildings](https://wiki.polymorph.games/foundation/Modular_Building),
  [housing](https://wiki.polymorph.games/foundation/House) and the
  [desirability update](https://www.polymorph.games/foundation/news/2023/09/14/the-1-9-6-desirability-update-is-now-available/):
  compounds of sub-buildings; quality apart from density; nuisance and degradation.
  Service-radius upgrade ladders and beautification scores are left out.
- Parish and Müller's
  [street algorithm](https://people.eecs.berkeley.edu/~sequin/CS285/PAPERS/Parish_Muller01.pdf):
  a reference for local connection constraints, not a model of medieval society.
- Chen's street graph and block pipeline, and Barthelemy and Flammini's loop-forming
  growth, named by the town plan for streets that enclose blocks.
