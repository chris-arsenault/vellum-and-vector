# Copperhead hydrology

Keep the two outcomes in the [existing process plan](../../python/src/atlas/generation/processes.py).
**Ice** supplies the worked bed, ice cover, deposits and sources of meltwater.
**Water** drains that bed, establishes standing and flowing water, and works
the ground along its network. Each returns the terrain the next process
will actually read. Water landforms belong to their causes. There is no
third pass to find them on the finished map.

## Implementation order

Ice and Water run through [mouths, shores and water history](#mouths-shores-and-water-history).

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
This wash estimate decides which hollows survive. The later valley pass
transports only material it actually excavates.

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
the revised basins. The final terrain includes these openings and the work along the
resulting channels.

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
channel-forming flow, losses and destination. River work uses the forming dimensions even where no water flows today.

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

### River work and falls

After the last lake balance, Water measures distance and elevation along
the shaped courses. A child first seats inherited bends on low ground
inside their corridor. An inherited outlet level participates in the flood
that finds local basins. Water shares a height at each junction and holds
lake stages, sea contacts, protected stations and boundary crossings.
Between them, a distance-weighted downhill fit keeps the water surface
separate from the bed. A plunge pool can deepen and recover downstream.
An incompatible pair of locked heights stops generation with both levels.

The [cascade family](../../python/src/atlas/generation/copperhead/families/cascades.py)
uses the ordinary scale step. Net descent above a background slope supplies
a finite budget. An uphill bend contributes nothing. Steep stretches
compete for that budget and can hold several drops. Channel width, ledge
strength and drop determine when a site becomes visible. The rock at a
candidate station comes from the exposed mosaic. Only an ordered bed in
the local crust catalogue can supply the rock underneath. Resistant
caprock over a weaker bed favours an undercut horseshoe. Jointing, bedding
and Fire hardening also influence the choice of curtain, staircase or
ledge. Each resolved drop takes its height out of the background descent.

The crest spreads beyond the feeding channel as the available drop grows.
The GIS width records this span. The mapped crest and the cut share a
transverse profile keyed to the fall. The centre stays on the river while
the wings of a horseshoe project downstream. Local joints can leave ribs
standing in a curtain or stagger the shelves in rapids.

A waterfall spends its descent in one main plunge and up to two smaller
drops where bedding leaves lower benches. The sequence shortens near a
downstream junction. Cataracts and rapids distribute the available height
unevenly over a longer series of shelves. The river profile samples the
start, centre and end of each drop. The plunge pool sits below the last
ledge. Its width responds to the height of the fall, channel width, form
and rock weathering. The banks recede in uneven shelves around the pool.
Sediment capacity falls near the jet and respects the lowered rock rim
so deposition cannot rebuild a wall up to the upstream water level.

A child keeps established brinks on their host course, including when
new confluences split it. Water reserves their descent before fitting the
junctions. Each piece receives a share of the remaining potential by
length. New crossings carry the parent's grade and an estimate of the
sediment passing that station. Rewinding Water removes its terrain change.
The next solve starts on the Ice surface and blends the replacement
section into the parent's river work at the crop edge.

Channel-forming flow sizes the active bed. Gradient, confinement and
local material select the valley form. Noise varies the banks, shelves and
rock ribs. Dry walls retreat, shed material by slope failure and collect
debris according to the surface wind across the bed.

In a canyon, the height of the incoming ground above the fitted river
serves as a record of incision. Deeper cuts can leave wider floors where
rock weathers readily or weak layers undercut resistant beds. The length
of the reach limits how far an old bend can sweep. Coherent noise along
the surveyed course shifts that space from bank to bank. The river can
run against one wall with a broad dry shelf opposite while keeping its
course, confluences and falls. Below a plunge pool the flow narrows into
the active bed. Bedded walls rise in terraces, including where the cut
meets protected ground. High terraces lie outside the mapped floodplain.

Overlapping sections contribute one
excavation per cell. The network carries this volume downstream, settling
some on low-gradient floors with room and retaining the load at each exit.
Water applies the signed change through the world's Hallowed diversion,
protects held pools and channels and checks the final longitudinal grades.

The river record carries its valley form, floodplain outline where resolved,
grade endpoints, remaining descent and sediment volumes. Wide wet channels
have surface polygons. Distinct gorges, waterfalls, cataracts and rapids
link to their rivers. A fall carries its spray radius and pool depth. A
dry bed has no water surface or spray. The [Noise Lab](noise_lab/README.md#river-valleys-and-cascades)
compares the incoming and finished terrain with those GIS contacts.

The existing Rivers and Lakes controls accept `incision`, `floodplains`
and polygonal `shaping.footprint` and `shaping.protected`. Each waterfall
in `requirements` needs a unique `id`, `kind` of `waterfall`, a map
`point` and a positive `dropM`. Supply `river` to specify a host and
`toleranceM` to allow the point to move onto a nearby channel. Without
tolerance the point must already be on the course. A request with too
little available descent fails.

## Mouths, shores and water history

Water finishes the shore after routing sediment and before the single terrain
deformation. Natural Wonders surveys the resulting lake outlines. Rewinding
Water exposes the Ice coast again.

### From trunk to receiver

[Contact](../../python/src/atlas/generation/copperhead/processes/water/mouths.py)
takes the first intersection of the measured course with its ocean, enclosed
sea or lake. It can bridge a gap within one routing cell. It uses the
incoming tangent and directions open to water to orient the fan. Marine
exposure and signed drift come from water-side samples of the ocean.
Lake exposure uses local wind and the square root of lake area as a fetch
estimate. Neither calculation simulates tides.

The [mouth catalogue](../../python/src/atlas/generation/copperhead/catalogues/mouths.py)
and the [Noise Lab studies](noise_lab/README.md#river-mouths-and-former-shores)
share sediment retention, fork geometry, bank growth and the allocation
of sediment across the bed. The input is bulk volume remaining after
upstream deposition. Rock resistance, channel depth, shelf slope and
the editor's `deltas` control affect the mobile share. Exposure and drift
carry some of it away. The control creates no new material.

The [terminal layout](../../python/src/atlas/generation/copperhead/families/mouths.py)
reserves the channel before building banks. A river needs both adequate
width and space on the shelf to divide. Each fork reduces the flow in
the continuing trunk. The first breakout can develop into a second
principal pass. Smaller outlets draw on the residual flow. Each segment
keeps its identity, share, width and depth. Noise bends the channels and
breaks up the banks. A broad base narrows along each levee. Waves round
the front and signed drift favours a ridge on one side.
A pass that runs out of built land ends there, and no fork planned beyond it forms.

A local patch samples the actual bed and connected receiving polygon.
The solver ranks sites by transport distance, wave action, proximity to
the channels and substrate. It integrates fill from the bed up to the
proposed surface against the retained volume. The signed height above
receiving stage supplies the bank surface. Finer grids sample the inherited
relief and resolve narrow levees and low backwaters with seeded variation.
Subcell channels keep vector banks. Where the terrain resolves the bed,
the section slopes into a deep central channel. Deposits lift a deep
seafloor to the channel grade and excavation lowers a shallow one.

The retained volume covers the larger of the patch estimate and the actual
grid fill. If grid fill exceeds total delivery, the proposal fails.
Clipping the fan preserves the full sediment commitment. Only residual
sediment passes downstream into a child map.

Where a lobe fails, a low valley open to the ocean can admit an estuary.
The flooded footprint follows connected low ground and tapers upstream.
A simple mouth keeps the original river and downstream link. Pinned rivers
skip optional mouth work.

### Present shore and refinement

[Shore composition](../../python/src/atlas/generation/copperhead/processes/water/shores.py)
reserves inherited mouths first, then larger deliveries in stable order.
A competing footprint is skipped if it overlaps accepted work. The solver
opens passages through bars that would trap water or drops the proposal
if the pieces cannot be reconnected. A second check closes all the
approaches to distinguish independent exits from pools that drain only
back upstream. An arm can extend through its own deposit to the connected
receiver. If that would cut a headland or cross another arm, Water drops
the proposal. It checks locks, the lake spill and available sediment
before applying the edits. Mobile banks away from the
mouth exchange material with adjacent shallows under wave action. Steep
resistant slopes give up less material. This exchange preserves the
waterline. Only accepted mouths move it.

Water carries the gain and loss polygons, marine mask, worked cells and
deposit depths. Lake outlines, cell membership and depths change together
at fixed stage. [World](../../python/src/atlas/generation/copperhead/processes/world.py)
applies the changes after Ice and preserves sea identities. The effective
coastline, exposed terrain, sea ice and lake island survey consume the
finished geometry or mask.

The upstream drainage graph remains single-valued. The mouth family
owns the terminal branches. A refinement follows the inherited reach
through new confluences to its receiving piece. It reuses the complete
layout and clips deposits to the receiving water. A crop beyond the fork
can inherit just the crossing arm. [Boundary](../../python/src/atlas/generation/copperhead/processes/water/routing.py)
replaces the superseded terminal edge with the approach and arm crossings,
partitioning discharge, forming flow, catchment and residual sediment.
The receiver sets the terminal level.

[GIS publication](../../python/src/atlas/generation/geology_features.py)
uses the existing `delta` and `estuary` kinds at addressable scales.
Ordinary drawn courses end at the shoreline. The drainage graph retains
the receiving wet cell. A resolved delta shows its approach and branches. Channel surfaces link
to the mouth and carry flow share, width, depth and discharge. A mouth
records its host, receiver, stage, form, exposure, drift and delivered
and retained volumes. Historical traces and wetland potential remain
fields on Water.

### Seasonal and older water

[Water.margin(x, y)](../../python/src/atlas/generation/copperhead/products/water.py)
reports saturation potential, salinity influence, deposit depth, intermittent
coverage and surviving historical evidence. Wetland potential combines
height above nearby water, flood access, springs, permeability, drying
and deposits. Within a delta, low ground near a distributary also receives
a saturation contribution based on channel dimensions and physical
distance. Ecology can use these fields to decide the biome.

[Waterline comparison](../../python/src/atlas/generation/copperhead/processes/water/history.py)
reuses the basin terraces and loss calculation. Seasonal low and high
footprints use ordinary supply and storm inflow. Their difference marks
intermittent ground. The annual channel regime assigns no calendar months.

A separate balance uses the planetary pluvial rain and cooling. A crop
receives historical inflow separately and matches overlapping basins to
parent identities. Continuing basins inherit the earlier stage at the rim.
Exposed bed beyond today's high footprint can retain that basin identity,
stage and episode age even without a present lake.

The high sea stand reaches only marine-connected lows. Surviving inland
edges mark raised shores. A possible drowned valley follows a descending path from an ocean
outlet over the shelf toward the glacial low stand. It needs consecutive
sections with higher bed elevations on both sides relative to the
downstream fall. This identifies terrain consistent with a past channel. Historical
discharge remains unknown.
These traces neither supply today's rivers nor trigger another erosion pass.
