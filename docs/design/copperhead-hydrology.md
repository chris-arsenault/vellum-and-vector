# Copperhead hydrology

Keep the two outcomes in the [existing process plan](../../python/src/atlas/generation/processes.py).
**Ice** supplies the worked bed, ice cover, deposits and sources of meltwater.
**Water** drains that bed, establishes standing and flowing water, and works
the ground along its network. Each returns the terrain the next process
will actually read. Water landforms belong to their causes. There is no
third pass to find them on the finished map.

## Implementation order

Ice and Water through tributaries and groundwater are implemented.
Slices 4 and 5 describe proposed work.

| Slice | Working result | What to demonstrate |
| --- | --- | --- |
| 1. Ice and glacial landscapes | Present and past ice, connected glaciers, worked ground, effective coast and meltwater | Follow a glacier from an off-map source through a child valley. Show the bed, deposits and where its water goes. |
| 2. Drainage, lakes and main rivers | Seat inherited courses on the bed before delineating catchments. Route to marine, inland, closed or external outlets. Accumulate runoff, solve lakes, then route what passes their outlets. | Changing inflow fills a hollow, raises its lake to the spill and feeds a downstream river. A closed basin can retain a saline lake. |
| 3. Tributaries and groundwater | Refine the connected network with tributaries, intermittent flow, losing streams, karst and springs. Resolve authored courses and keep downstream references. | A child receives upstream discharge, adds local flow and carries it out. A losing reach can feed a spring elsewhere. |
| 4. River work and falls | Grade and incise beds, build valleys and floodplains, deposit sediment and develop rapids and waterfalls at controls along reaches. | A fall stays at the resistant rock contact when its host reach moves. Fine channel sections replace coarse carving over their support. |
| 5. Mouths, shores and water history | Resolve deltas, estuaries, lake margins and wetland potential. Develop former pluvial beds and raised or drowned shores from history. | Trace a trunk into a receiving body. Vary supply and exposure to change the mouth. A former shore can survive away from today's water. |

Keep the [V2 drainage solve](../../crates/atlas-generation-v2/src/hydrology/water.rs)
intact across slices 2 and 3. Include the Turc–Pike water balance,
substrate losses, inherited flow and ice in the first
solve. Lake bed, stage, evaporation and sill determine the losses used in
the second accumulation. Both passes evaluate the same inputs. Only the
second supplies downstream discharge. Keep catchment area, discharge,
gradient, dimensions and connectivity on the network. Give later forms
their host reach, lake or mouth directly.

## Ice in Copperhead

[Ice](../../python/src/atlas/generation/copperhead/processes/ice/) runs after
Moisture. The pre-ice ground remains available for climate sampling and for
refining a child's geology. The ground on the finished World includes the
work of Ice. Rewinding Ice removes its products and its changes to the bed,
including changes diverted by Hallowed ground.

### What authors can see

One [glacier family](../../python/src/atlas/generation/copperhead/families/glaciers.py)
uses two [catalogue entries](../../python/src/atlas/generation/copperhead/catalogues/glaciers.py).

| Body | What distinguishes it |
| --- | --- |
| Ice cap | Connected accumulation covers enough ground to support a dome. Ice thickens away from the margins. Several tongues can drain the same cap. |
| Glacier | Flow gathers into a tongue. A confined tongue widens into a piedmont lobe when the valley opens. |

Both forms can change the bed. The mountain and coastal catalogues still
own their existing relief. Ice adds a broad scour under moving sheets and
a deeper, wide trough beneath a tongue. Drift, exposed troughs and the
extent of former ice stay on the ground or in the
[product](../../python/src/atlas/generation/copperhead/products/ice.py).
Cirques and moraines have no independent generation or publication step.

An author can set extent, persistence, marine cover, density and tongue
reach through the existing ice controls. Density affects tongue width.
A pinned polygon fixes a cap outline. A pinned line fixes a glacier route
and its vertices must descend. Pins supply local ice along their footprint.
The shaping footprint limits bed work. Protected areas, height anchors,
graded ground and pinned formations keep their bed.

### From climate to flow

The World resolves snow temperature on the terrain grid. It corrects only
the elevation difference between the ground and the interpolated weather
stations. On high ground, crystal holding Aurora charge cools the snow
further. A wet equatorial summit can keep ice while its foothills stay warm.
Dark crystal supplies no cooling. Authored temperatures apply last.

Summer temperature and the snow fraction of annual rain determine how much
snow survives. Former mountain ice needs elevation and snowfall. The glacial
maximum cools ground with persistent snow more strongly than warm lowlands.
A cold glacial maximum can also put a sheet on dry plains.
The two climates route separately. Seasonal and perennial sea ice use
winter and summer margins with marine exposure. Both remain water.

Each cell chooses a strictly downhill neighbour using grade, substrate and
spatially correlated basal roughness. Longitude joins across a cylindrical
world. A Hallowed barrier blocks a route. At each join the process combines
annual volumes from every donor before applying local losses. Gross supply
sets the scale of a tongue. Surviving supply determines its reach.
Active Fire cores and veins melt ice from below. Local heat spends the
available snow and incoming ice before the process sizes a cap or tongue.
A strong flow can cross a weak vein. Where the entire flow melts, the
glacier ends and releases its water. Snow that melts on bare rock supplies
no glacier outlet. Ice transports Aurora charge, which slows
ablation and deepens sliding cuts. Some charge remains on the ground at
a terminus and flushing reduces it.

The larger of former and active scour sets the cut. Debris travels
downhill beneath the ice and settles at low gradients, with deposition
limited by local relief. The ice surface bridges small variations in the
worked bed. A below-sea-level depression becomes marine only when connected
to marine water. The effective land, coast and water mask follow the cut.

### What Water receives

Ice keeps signed bed displacement, deposit depth, current and former
thickness, sea cover, marine connectivity, retained annual snow, charge
and the directed transport graph. An exposed inland terminus supplies its
glacier identity, position and annual volume in cubic metres, including
basal melt. Joins, enclosed lows beneath a cap, marine discharge, crop
crossings and former ice supply no independent inland outlet.

Water removes retained snow from local precipitation before calculating
runoff. It converts glacier outlet volumes to discharge and adds them at
their receiving cells. This keeps snow moving through ice from also
supplying runoff where it fell.

### Refinement and inspection

Refine geology and weather against the parent before Ice. Sample the
parent's signed displacement independently of elevation sign and add only
the finer change on permitted ground. Carry deposits and refine the ice
margin against local supply. A newly resolved hot vein can open a hole in
both the inherited ice cover and the mapped cap. Parent flows crossing into
the child bring
gross supply, surviving volume, basal melt and charge. Local accumulation
enters once. The shared resolver retains identities by overlap and keeps
small patches in the cover until their physical span resolves.

The [constructed tests](../../python/tests/copperhead/test_ice.py) isolate
joins, crossings, old ice, melt, protection, sea connectivity and pins.
The [Noise Lab](noise_lab/README.md#generated-ice) compares the incoming bed,
worked bed and cover on the same crop, and shows the signed change, former
ice, drift, flow and outlets. The separate controlled glacier study lets an
author compare alternative forms on matched mountain relief.

## Water in Copperhead

[Water](../../python/src/atlas/generation/copperhead/processes/water/) runs
after Ice. It drains the worked ground and present ice surface. The drainage
graph keeps contributing area, discharge, lake depth and basin membership.
Rivers, lakes and springs retain their drainage cells or basin so later
work can use the network directly.

### Drainage and standing water

A child receives discharge, channel-forming flow and contributing area where
a parent edge enters the frame. Buried flow crosses on its own edges.
Water seats inherited bends with known exits, preserving the flow
crossings at the rim. A tributary crossing a fixed trunk joins it.
Lakes that continue off the map retain their stage. The flood starts from
open seas, external exits and anchored courses. Longitude wraps on cylindrical maps. Hallowed ground
blocks flow. Slopes drain downhill. Within a hollow, bed relief and seeded
roughness determine the route to the spillway.

The first accumulation estimates how much water reaches each sill.
Wet-season overflow can breach a weak sill. The tendency for sediment to
fill a broad, shallow floor grows with basin width and water supply per
unit area. Rain also washes material down exposed slopes. Each downhill
step delivers part of that load to the next cell until it reaches the
first hollow. If the estimated deposit fills the space below the sill,
water passes across the floor. Cold or resistant ground supplies less
material, so neighbouring small lakes can survive there. A lake held
open by water outside the map keeps its inherited level.

Deep hollows, resistant rock and traces of glaciation favour
lakes. Active ice can convey runoff but cannot hold a permanent lake.
These rules change where water stands. Permanent bed incision and
sediment deposits belong to slice 4.

An enclosed sea keeps its existing outline. Water routes over its level
surface to the lowest escape and loses the balance of evaporation,
infiltration and direct precipitation before it can flow onwards. An
ice-cut opening can connect an inland sea to the ocean. The solver checks
the original sea polygons as well, so a strait narrower than a grid cell
does not turn an ocean inlet into a closed sea.

Both accumulations use the same precipitation, temperature, rock
permeability, glacier discharge and incoming flow. The second accounts
for direct precipitation, evaporation and seepage over standing water
before passing the remainder downstream. A partial lake floods terraces
from the bottom up. Closed lakes retain salt and dissolved Salt can also
make a through-flowing lake saline.

### When lakes join

After the initial water balance, Water tests nearby shores for a common
passage. A coarse chart allows greater horizontal and vertical movement.
Temperature, the resistance and permeability of the bed and the local
water surplus govern how far the shore can move. Cold, resistant rock
favours groups of small lakes and islands. Poorly drained ground with a
persistent water surplus also tends to keep separate pools.

Two fresh or two saline lakes can join if the entire crossing fits below
the lower water level after allowing for that movement. A ridge, sea,
glacier, Hallowed barrier, third lake, map rim or inherited course can
prevent a crossing. Water lowers qualifying divides on its own drainage
surface, then recalculates drainage, evaporation and overflow once for
the revised basins. The published terrain keeps its elevation until
the later river work.

### What appears on the map

The [water catalogue](../../python/src/atlas/generation/copperhead/catalogues/water.py)
selects confined or meandering rivers from gradient and channel-forming flow.
Contributing area, slope, substrate and storm supply determine which channels
are large enough to trace. Seeded bends taper at junctions and the map
boundary, and shrink where channels would cross. Each reach records discharge, contributing
area, slope, width, depth and its destination. The GIS writer publishes
a size class for the existing stream, river, major and trunk styles.

Flooded extent and depth select a valley or basin lake. To draw a lake,
the family spreads its flooded footprint over nearby low ground. The
reach grows with the lake's span and the distance the map resolves.
Seeded noise shapes broad bays before the family selects a contour
close to the original area. This pulls scattered lobes
together and rounds off thin projections. It protects river contacts,
restores narrow connections and keeps adjacent shorelines on their own
ground. Each form adds seeded detail along the resulting bank. The
drainage cells retain their computed depths for subsequent processes.

A lake links to its outgoing reach when that reach resolves. Smaller
lakes still affect flow. Water accepts drainage density, permanence,
closure and lake prevalence.

The [constructed tests](../../python/tests/copperhead/test_water.py)
exercise water supply, lake cascades, crossings, refinement and geometry.
The [Noise Lab](noise_lab/README.md#generated-water) compares a world
with its refined region and shows the river and lake forms on matched inputs.

### Dry riverbeds, tributaries and groundwater

A river keeps its course when the water disappears. Mean discharge supplies
lakes and springs. Channel-forming flow estimates the strength of storms
that shape the bed. It can sustain a broad bed across dry ground without
supplying extra water downstream. A spilling lake starts a new channel
from its actual outflow.

Rain on arid ground arrives in pulses. Catchment supply, grade and the
permeability of the rock govern where a tributary becomes visible. The
balance between ordinary flow and channel-forming flow distinguishes a
perennial river, a seasonal river and a normally dry bed. A wet trunk can
cross a desert with dry tributaries on both sides. The permanence control
changes the expression of those regimes without manufacturing discharge.

In soluble, jointed beds water can leave a stream, travel beneath the
surface and emerge at lower ground where the conducting rock ends.
Seeded variation in connected fractures concentrates the losses. Greenwood
can extend those paths through otherwise tight rock. Each transfer spends
real water. The two lake accumulations route it independently, and only
the final transfers reach the map. The underground path and the channel
share a downstream ordering so a spring cannot feed its own source.

Karst influences the routes water takes through rock. A dry stretch stays
part of the river network. Each reach retains its course, discharge,
channel-forming flow, losses and destination. Later river work can use
the bed dimensions even where no water flows today.

A normally dry bed may carry a positive annual mean during rare floods.
The atlas uses a dotted line for dry beds and longer dashes for seasonal
water. Noise Lab uses ochre to pick out dry beds. The readout distinguishes
annual discharge, channel-forming flow, and water captured by conduits.
The regime estimates persistence from annual climate and routing. It does
not predict which months a stream runs.

The [aquifer](../../python/src/atlas/generation/copperhead/processes/water/groundwater.py)
follows a descending passage through connected rock. Where a fracture
offers another descent it can lead to a different valley. Local rises on
inherited bends do not force a spring through the valley floor. A drop in
conductivity returns buried water to the surface. Small returns contribute
to river discharge even when they have no separate symbol. Springs with
resolved river sources carry upstream links as resurgences. Seep springs
gather water below the channel mapping threshold. A spring's location is
the head of the receiving reach. The GIS record identifies Greenwood paths.

### Authored river courses

The Water request accepts a list of courses. Each carries an `id` and a
`course` of map coordinates ordered downstream. An exact line holds its
stations. For an approximate line, set `exact` to false and give
`toleranceM` to let intermediate stations seek lower ground. A tributary
can use `joins` to name another course in the request. Water seats the
downstream course first and splits it at the confluence. An inland endpoint
continues along natural drainage. The directed graph carries the actual
catchment yield into these reaches. A pin alone supplies no water.

The course must descend, fit the drainage grid, respect barriers and have
a continuous route to an outlet. Conflicting claims and cycles fail the
request. A child clips the author's line to its own frame and resolves the
local tributaries along it. Ordinary inherited reaches share their identity
with the child section occupying the most common ground.
