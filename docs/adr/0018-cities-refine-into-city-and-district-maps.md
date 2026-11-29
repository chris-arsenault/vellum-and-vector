# 0018 — Cities refine into city maps and district maps

The owner's 2026-11-19 and 2026-11-20 direction: a large city is refined the way every other
layer is, from larger to smaller. A city map comes first and is coarser than streets and
buildings; its districts are refined afterwards as their own maps, over organic outlines.
City generation is a hybrid of regional refinement and city growth, interleaved. Walls have
their own phase. Hot spots place prominent places from the catalogue; major works follow
the population-band expectation. Each settlement template guides both the city and the
district level with similar layouts.

## Organic outlines

A refined child is its selected outline. Capture stores the outline as the child's
footprint and the outline with a context band (a tenth of its extent) as `map.extent`; the
child generates over the extent as captured, so an organic region has no rectangular edge,
and publication clips fields, samples, features and hexes to the outline. The band stays
within the parent map: past the parent's edge only coarser ancestry holds fields, and a
child one level down takes up its parent alone. A child's processes place things inside
its outline; the band is context (`Scope.outline`). A real-scale map opened at a point keeps
its frame of hexes; one opened over a region covers that region.

## The city map

A city map is a regional refinement opened at a settlement (`RefinementRequest.city`) and
reads that settlement by its captured record's identity: its centre, built radius and
census. It uses the settlement's published footprint when one exists. Otherwise its edge
follows the connected concentration of residents and built ground around the settlement,
accounting for slope and standing water on the parent map. The map covers that settled
extent and a margin round it for the outskirts and natural ground. It opens at the
regional level whose cells give that extent a region's triangle count. It runs the
regional sequence. The society rounds refine population and built stock on the shared field.
A City map settles in turns inside each round of land development. In a turn the
households settle on what the city's steps last left; then the district programs, land
claims, walls and works, principal roads and built ground answer where the households now
stand. A round holds several turns, so the city's people and its fabric meet more often
than its land is developed. A turn follows the methodology of every repeated interaction:
the same steps run again on what the last turn left, and what cannot be done twice, the
siting of the city's major works, is done once in the map's first turn. No step shares a
round's amounts among its turns; what another turn adds is tuned in the processes.
Walls and commissioned works develop during those rounds.

A City's households move from where they stand. The parent map hands the City its people
spread evenly over each coarse cell, and households carry their identities with them. In
a pass they move one step at a time, a crowd from each cell together, on one of two
errands. The people a cell cannot hold even fully built spill to a less crowded
neighbouring cell; people only spill from more crowded ground to less, so a crowded
quarter presses outward along its ways and nothing piles up. Townspeople on ground with
room to spare gather toward the town: to a neighbouring cell with more of the map's
people within reach and room to take them. A cell takes arrivals only up to its room, so
the town grows at its edge and the thin settlement round it drains into it, while the
households a cell's own land feeds stay on it. Which neighbour a crowd steps to is drawn
by ticket, weighted by what that ground would take, how easily the way is passed, and
how well the ground suits a city this turn. Ground suits better on a principal road,
beside a prominent place, where the template favours building, and where the turn's
favour lies; ground the template reserves suits no one.

Builders then add a share of the ground people still lack, and ground beyond what its
people need returns to the fields. Built ground holds more people where many live within
a short walk, fewer where trade fills its households' purse, and more inside a wall by
the share of the circuit that stands: a wall begun protects little and a ruined one less
each time more of it falls out of use. A landmark that needs a wall counts any circuit
that has been begun. A district does not change how many people its ground holds: its
character is drawn from how crowded, wealthy and built its ground already is, so crowded
quarters become tenement districts and spacious ones estates. The City passes its walls,
road access and template weight to the society rounds.
District centres are founded on built ground and stand as far apart
as that ground warrants in each turn, so a city that gathers onto less ground founds
more of them where it has come to stand. Districts cover ground that is built on; the
rest of the map is its countryside and neighbouring villages. No step fills an outline
or sets a coverage. A city usually comes out with about five to twelve districts, a
number a player can use, on ground that is almost entirely built. Both are results the
processes are judged by: the city's ground and its social processes set the count, and
how far a district centre serves is the declared control that is tuned, never the count.

A City map decides what a district's street map cannot decide alone: where the city
stands, its districts and their character, the principal roads, the walls and the major
works. Land use inside a district belongs to that district's street map. The City hands
it the district's outline and the road-bounded pieces the district was joined from as
its tracts, each with the people and built share measured on it and the housing, trade
and workshop shares the district's program asks for. The street map divides the tracts
into quarters.

The captured settled outline gives the interior a strong preference for urban development.
The surrounding countryside can support farms, road stops and satellites. The founding
policy and the settlement's existing people, capital, institutions and approaches give
rise to district programs before roads settle. Each program competes for a
site. Local settlement patterns and geography weight the economic, social and trait
draws. Repeated city-wide choices become progressively less likely. Every new district
receives at least one trait. Ordinary stands alone and adds no effect. Other traits
shape the district's street map, with local variation from terrain,
occupation and earlier rounds of development. A home or water source can explain a
district-wide effect. The district retains that origin as detail. POI siting and major
works remain independent. Magical effects depend on the corresponding medium. Each turn
reads the previous turn's occupied ground and access on the shared lattice. Institutions
and major works are destinations of the principal roads.

After these rounds, the City partitions the principal settlement into permanent districts
around the programs that shaped it, preserving geographic obstacles.
The built body nearest the seat is the settlement's own. Each other body near it belongs to
the settlement whose population draws it most strongly for its distance: a city keeps the
quarters that have grown to reach a village, that village becoming one of them, and a
neighbouring town of the city's own size keeps its ground.
The City publishes district types and polygons, their tracts, major roads, walls and
major works.

## Walls

Walls are walked into being, a step at a time, and nothing names a kind of wall. A
circuit, an arc open to one side, an old wall deep inside a later one, a stump, a ruin
and no wall at all are what the walks and the wear leave behind for different towns,
histories and rolls. A wall that rings far more than the built ground is one of those
outcomes and never the usual one. The present era plans its wall against the whole city,
so a present wall that shelters only a sliver of it is exceptional.

Each era the town's record tells of builds against the town as it then was, and each
settlement turn of the present era builds against the city as it stands. The town is the city's built
ground. An earlier era's town stood on the most crowded share of that ground equal to its
share of today's people, and it did not grow evenly: a many-scaled field of the era's own
tilts which ground it favoured, so each era's town leans its own way. Today's town is
tilted a little by the same means.

A season of building begins with the edge the town walls. Each era draws the edges it
weighs for itself, anywhere between nearly all of the town and its core, and takes one,
the more worthwhile the likelier; a civic order that holds a citadel draws every edge in
round more crowded ground. An edge is the rim of one body of the town: the crowded ground
joined to its most crowded place, with whatever gardens, yards and ponds that ground
surrounds. A quarter as crowded that lies apart across open fields is not walled with it.
A wall the present era has begun keeps the line it was begun on through the turns that
follow, though the town grows past it or gathers behind it. The town's site, its standing
as a realm's seat, a contest for it and its civic order weigh how readily it defends
itself, and a draw for the era scales that weight into how threatened the era left it. The
work the season gives is its means by how keenly that threat and the worth of the edge
move it: an earlier era gives from its share of today's standing stock, and the present
era's builders set out in a turn dealt by chance. In that turn and each one after, the
town gives again: the share its keenness comes to of what it can still give, which is the
standing stock it has not yet spent or what its supporters can do in the turn's years. A
wall is so built up turn after turn, each turn reading the town as it has become: its
stock, its people, and the worth of the line as building presses on it. An era that
passes quietly lays a stump or nothing.

Builders work one after another while the season has work to give. A builder takes the
wall up where its line was left loose, in this turn or an earlier one, and carries it on
the way it was going. Where no end is loose it sets out anew, on a stretch of the edge
with none of its town's wall in sight, toward the side the era's threat came from, with
chance in the choosing, and carries a wall both ways from there. It keeps to a ribbon of
ground along the edge and judges each step by where it leads a few steps on: toward the
era's own line, which sways inside the edge here and outside it there, toward wall that
already lies near, standing or fallen, so it closes on old lines and on its fellows'
work, and by how far along the ribbon it can see that way, so it turns with the edge
round the tip of a finger of town. It lays a section where it treads and spends work for
it: more through built and busy ground today, several times more over a stream or a steep
bank it can step across, little along an earlier era's wall that still stands, and the
work of plain wall along an earlier town's open edge. Coming within a few cells of its
town's own wall it lays a last length straight to it and stops, so stretches join and a
circuit closes. Where water too wide to step across lies ahead it carries the wall to the
bank, which completes the line. Where its work is spent, or it can find no way on, the
end is left loose for a later builder. A builder that finds it has turned back on itself
pulls down what it laid since it went wrong.

Wall falls in patches that shift from era to era: a little everywhere, more where built
ground presses on it and its stone is taken, more where the quarter about it lies in ruin.
An era's wear follows each earlier era's building. As the present era passes, turn by
turn, the walls of earlier eras lose what the era's patches have come to cover. The
present era keeps up the wall it is building.

A wall shelters the ground it makes someone coming from outside the city go a long way
round to reach, or keeps them from altogether: all the ground inside a closed circuit,
the ground close behind a long arc, none behind a stump. Water and ground too steep for a
wall are crossed many times more slowly than firm ground: a stream hinders, and a broad
river or a cliff holds an approach off as a wall does and completes a side. Sheltered
ground is worth more to households and to investment by the share of the wall that
stands, so people and works gather behind what stands before the next turn's builders
read the city. An earlier era's wall that shelters too small a share of today's people is
outgrown, and districts that hold it carry it as a trait. Principal roads crossing
standing wall establish gates. Every wall with a stretch still standing is on the
finished map, whether or not it shelters any ground: an arc, a stump and a ruin as much
as a circuit.

## The catalogue's large-scale slot

Every place in the settlement catalogue states how it appears on a city map: shown, with its
symbol, rough ground, the reading that raises it and the uses it seeds on a district map; or
hidden, with the reason. The City places prominent catalogue landmarks according to local use and site conditions.

Major works compete for suitable sites across the settled outline early in development.
Each family describes the land it needs and how far its influence extends along and across
its approach. Its commissioned design supplies the physical grounds. Principal journeys
connect incoming ways, works and economic destinations. Later journeys reuse those routes
and connect emerging districts where the existing journey is too indirect. Regional approaches
and district journeys converge on centres supported by trade, work and civic activity.
Routes that carry several journeys gain width and improve access in the next turn.
A later journey that would run a few metres beside an existing principal road shares its
corridor. Read by themselves, the principal roads show where journeys gather, where they
cross the city and where they continue.
The reach of a district centre scales with the settled area and the local quarter size.
The road process selects pairs of endpoints and their trip demand before routing. The router
can serve a pair over existing streets or survey a new connection between the same destinations.
It compares passages on both sides of a direct alignment and surveys the resulting profile
for traverses on steep ground and bridge decks between bearing banks. Journeys can join
an existing hillside ascent at two accessible elevations. A new ascent follows successive
ground contours and evaluates the grade on each leg of a turn. The grade along the
road, occupied ground and local passage costs shape bends between junctions. Planned
ground favours straighter runs, while rough ground favours curved approaches.

## District maps

A district opens as a real-scale map over its outline. The Street map inherits the district identity, boundary, major roads, landmarks, open spaces and developed ground. The district's selected programs respond to local ground, access and the mix of uses the City resolved. The district catalogue is the one definition of each district type: the City shapes a district from its entry and the Street map responds from the same entry, so a district's streets reflect what the City resolved. A district's trade and working ground follow its program's mix of uses wherever they take hold, away from the principal roads as well as along them. The same development rounds serve district maps and standalone settlements. Local routes create opportunities for frontage and premises, and the places that take hold generate demand for more access. A district's principal roads keep their City identities, including where they continue into neighboring districts.

Each tract the City records as inhabited is founded as a town is: with a kernel of
premises at the place its street survey chose, on an avenue where one serves it. A
tract no avenue touches gets one way in across passable ground. The development rounds
raise the rest of the district from these kernels: an occupied street opens the land
behind it, premises take it up, and streets follow where traffic and frontage call for
them. Founding lays no block streets and fills no tract. A standalone
town can establish a public street at a founding workplace or meeting place even
when no regional road reaches it. Later traffic can turn a well-used walking route
into a street in either kind of settlement.

The City's finding of how tightly households live comes with each tract: the built ground
a resident has there beside a one-storey street household's. Where residents have more,
that share of new households takes crofts, courtyard houses and compounds by their means,
and the district offers them larger plots. Where they have less, that share takes places
in lodging courts, and a crowded household builds upward more readily before it builds
over its garden. A standalone town has no City to say and chooses as it always has.

Every town on a street map carries a record of how it is ordered: the spacing its streets
keep, how far a back lane runs, where a main street's crossings fall, the saving that
earns a shortcut, the street work its residents give and the size of the plots it offers.
Premises take a plot from their own range of sizes, larger or smaller as the town's plots
stand beside an ordinary town's and never under the least their kind works on. A
commissioned work and a place inside another's court keep their own size.
It also says how far apart households' lots lie, how much birth counts beside work, how
strongly standing draws standing, how much the town lays frontage streets ahead of
building against surfacing the ways feet wear, how far trade keeps to busy frontage, how
strongly the template shows, how much like trades draw together and how much a town's
own signature trades outbid the rest. Every term is one part of a rule inside the rounds;
none lays out a result by itself.

Three loops in the rounds grow an early difference. A site is held in regard by the
usual means of the places round it and the dignity great houses and institutions lend
its street; a crowd of poor neighbours does not raise it. Where an order defers to
standing, a share of its households settle by it: the better born take the open sites
held in highest regard and the worst born are left those held in least, so one early
great house can make a great street beside a common one. The lots drawn are the same;
only where they land changes. Premises of one family make their street cheaper
for more of that family, so a street's first smith can make it the smiths' street.
Chance gives each town a few working trades as its own at founding, weighted toward what
its district lives by, and those outbid the rest wherever custom lets them stand.
The causes that vary a town and the rules that build it meet in this record. A cause
writes a term; a rule reads it where it would otherwise hold a number of its own. The
map's settings write first and the settlement's civic order writes over them. Each term
is a declared setting of the map, so one map can be made with different terms and
compared.

A settlement's policy is drawn on independent choices. Its founding template says who
first lives there and on what ground. Its civic order says who holds it and how its
wealth and decisions are spread: a princely seat, an autocracy, a slave-holding city, a
council of elders, a freehold, a democracy or a merchant council. Both are drawn from the
same site evidence, each on a draw of its own, so any template can meet any order. A
record that says households are free rules out holding them. The order is saved with the
policy: a City publishes it and each district's street map inherits it.

A third choice is drawn the same way: the craft the settlement practises everywhere, if
any. Its weight is its medium's presence at the site and the share already practising it,
and often none is drawn. Every site the rounds consider in such a settlement reads that
craft as a little present, and more by the learning that reaches it from those who
already practise and teach nearby, so its premises can take hold on any street where
custom supports them and gather into quarters as the rounds go on. Tending still needs
living roots. A city on a stable tear can become a city of doors and one on quickened
ground a city of hearths, and the rounds decide how far.

At City scale the civic order weighs which resident characters the districts take. An
order adds its own weight to
what moves the town to wall itself, and one that holds a citadel draws its walls' edge
round more crowded ground. It never weighs a district's economic role or its traits.

On a street map a civic order speaks only through the town's order record and adds
nothing to what a district's economy and residents ask for, so it varies a town along
lines the district choices do not.

During Street development, local conditions inform demand, operating premises
compete for reachable customers and services, and funded common works can claim
ground. Accessible clearance already affects nuisance at premises. The separate
sanitation strategy for laying out local service infrastructure is deferred.
Development at the inherited date does not run the elapsed waste-removal operation.
