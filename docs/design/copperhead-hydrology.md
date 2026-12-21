# Copperhead hydrology

Keep the two outcomes in the [existing process plan](../../python/src/atlas/generation/processes.py).
**Ice** supplies the worked bed, ice cover, deposits and sources of meltwater.
**Water** drains that bed, establishes standing and flowing water, and works
the ground along its network. Each returns the terrain the next process
will actually read. Water landforms belong to their causes. There is no
third pass to find them on the finished map.

## Implementation order

Ice and Water through river work and falls are implemented.
[Slice 5](#mouths-shores-and-water-history) describes proposed work.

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

**Proposed for slice 5.**

Follow a trunk to the place where it meets standing water. From a distance
the shape of the coast should tell you whether the river is building land,
the sea is entering the valley, or the river simply ends there. Up close,
you should be able to follow any wet arm out to the same receiving body.
Ordinary outlets should be common.

Finish this inside Water, with **one new family for river mouths**. Use the
existing `delta` and `estuary` GIS kinds. An ordinary contact needs only
the river's outlet and downstream link. Keep beaches, spits, abandoned
arms and former waterlines on the geography that produced them. Natural
Wonders stays last.

### Start in Noise Lab

The [constructed studies](noise_lab/README.md#river-mouths-and-former-shores)
are ready for review. During integration use the same typed Python
catalogue and composition functions in the lab
and in Water. Start with one trunk and vary one condition at a time. Include
several seeds per form so the examples show a range of silhouettes.

| Study | What should change on the map |
| --- | --- |
| Sediment supply on a sheltered shelf | Low delivery leaves one channel. With enough sediment, broad roots taper into unequal fingers. Flooded hollows, islands and fragments of former channels break up the intervening ground. |
| Same delivery, different shelf slope or river width | A steep shelf swallows more material. A narrow river can build a broad lobe while keeping a single channel. A wide trunk on a sheltered shallow shelf can sustain several passes. |
| The same supply under stronger cross-shore and alongshore forcing | Broad, wave-worked fronts replace fingers. Alongshore transport bends the outlets and builds a spit on the receiving side. Reverse the drift and the bias reverses. |
| A low valley open to the sea | A flared inlet tapers upstream. Flooded side valleys follow actual lows. A resistant headland can pinch the opening. A steep exposed coast with no room stays a simple outlet. |
| The same trunk at a lake | A compact fan can enter the lake. Across the lake, sheltered shallows can stay wet while a steep rocky margin stays dry. Retain the spill, connected water and high islands. |
| A retreating lake and a changing sea | Compare present and former extents on the same relief. Show the exposed bed, gaps in a former shoreline, a raised strand and a submerged continuation of a valley. |

Show plan views with water ink on and off, oblique relief, and sections
through dry land, channels and the receiving bed at a shared datum. Include
a plain outlet beside the dramatic examples. Review the forms before wiring
them into the full solve.

### Build the mouth from the outlet

1. In [the Water solve](../../python/src/atlas/generation/copperhead/processes/water/__init__.py),
   use the terminal reaches after [river work](../../python/src/atlas/generation/copperhead/processes/water/earthwork.py).
   Follow the last channel segment to its first contact with its receiving
   polygon. Keep the reach, receiver, stage, incoming tangent and upstream
   limit of movable ground. Resolve an ambiguous marine cell against the
   connected sea first. A confluence, closed sink or crop exit cannot seed a
   mouth. A dry course can leave deposits without a permanent water surface.
2. Measure space in front of the outlet along connected shallows. For each
   proposed lobe, integrate the height needed to bring the bed up to the
   proposed bank across its footprint. Compare that volume with retained
   sediment. `Earthwork.sediment` measures the remaining bulk volume in
   cubic metres after upstream deposition. It carries no grain fractions
   or delivery rate. Spend it once across the lobe, bars and shore drift.
   Leave excess underwater or carry it out. The earlier lake wash estimate
   supplies no second load. Deep water can swallow a large delivery.
3. Sample exposure and surface drift on the **water side** of the contact
   from `World.ocean`. Resolve local shelter against real headlands, including
   those outside the crop. Project drift along the shore. On lakes use wind
   fetch over connected water and the lake's own stage. Use exposure as a
   proxy for wave action. This slice needs no tide simulation. An enclosed
   sea keeps its marine identity. Marine access to a low valley favours an estuary.
   A shortfall of sediment alone cannot produce one.
4. Let the mouth catalogue weigh the feasible forms using retained volume,
   forming flow, confinement, rock and exposure. Build along the incoming
   course and the local shore. For an estuary, expand upstream from the sea
   through connected low ground within the movable reach. Taper the inlet at
   the fitted river stage and keep the deepest path on the channel.
   Use coherent `atlas-chance` noise to displace
   lobe fronts, favour one branch and break up bars. Follow low routes around
   deposits. In a mature bird’s-foot delta, split the river around a bar.
   Keep both principal passes wide and deep to open water, with one carrying
   more flow. Smaller passes can draw from the remaining flow farther down.
   Compare the span of buildable ground with local bar
   spacing and channel width before allowing a split. Leave low ground
   between the levees and taper their reach towards each outlet. The number
   of arms follows available space, flow and physical resolution. Preserve the main
   channel when a secondary path would climb, cross a lock or terminate on land.

Keep the upstream drainage solve single-valued. A mouth owns a directed
set of terminal arms from the last common station to the receiver. The
trunk's existing downstream link remains the aggregate destination.
Detailed traversal replaces the terminal part with the arms and counts
discharge once. Give the mouth its own stable identity, a host link, a
receiver link and an extent. Publish resolved arms as parts of that mouth
using existing channel geometry. Never draw the superseded tail through a bar.
Expose delivered and retained volume, exposure, form and receiving stage
on the mouth readout so an author can tell why it looks that way.

Pass the existing `RiversLakes.deltas` through
[water_controls](../../python/src/atlas/generation/geology_editor.py) into
Water. It biases retention among feasible outcomes. It cannot create
sediment or turn off mouths. Reuse ocean exposure controls, authored courses,
the shaping footprint and protected ground. Keep exact stations fixed.

### Shape the present shore once

Use the existing coastal reaches and lake margins as supports. Rework loose
material into beaches and spits where drift loses strength. Exposure on a
steep resistant margin can leave a cliff. Keep untouched reaches intact.
Where mouths overlap, combine delivery on shared ground and reserve both
outlet paths before spending material. Resolve competing proposals in
stable order. Reduce or discard optional work that would seal a strait,
merge receivers, strand an outlet or violate a pin.

Store local changes to the bed, deposits, land gained or lost and lake
coverage on [Water](../../python/src/atlas/generation/copperhead/products/water.py).
The present carving mask excludes standing water. Give shore work explicit
permission within its accepted footprint on both sides of the waterline.
Keep ice, protected ground and held stages fixed. Compose with river work
before the single [World deformation](../../python/src/atlas/generation/copperhead/processes/stages.py).
Check the actual diverted ground, including Hallowed rims, before accepting
the footprint. If it fails, retain the feasible river and unmodified shore.
Report a conflict when a required connection itself is impossible.

Extend [World.land and World.coast](../../python/src/atlas/generation/copperhead/processes/world.py)
to apply Water after Ice. Update affected coastal reaches and derive
sea polygons and the marine mask from that same boundary. Carry the
receiver's ID through the edit instead of assigning it by polygon order.
For a lake update outline, affected depths and basin membership
together. Keep the stage, spill and flow balance fixed. Limit deposition
to the margin where those commitments hold. Use the finished masks in
[GIS vectors](../../python/src/atlas/generation/geology_features.py),
[terrain and ice rasters](../../python/src/atlas/generation/geology_rasters.py)
and the lake island survey. Rewinding Water restores the Ice coast.

Derive wetland potential from height above connected water, flood access,
spring supply, drainage through the substrate and drying conditions.
Distinguish a wet backwater from a well-drained bar at the same height.
Expose it as a spatial query with salinity and deposit context for soils
and ecology. A wetland biome remains an ecological decision.

### Leave evidence of earlier water

Extend the existing distinction between the bed and the water covering
it. For rivers retain the forming channel through dry periods. For lakes
compare the connected low and high footprints on that bed. Their difference
is the intermittently exposed margin. Keep the annual river regime separate
from any claim about the month a channel runs dry.

Use the same footprint comparison for older water. A former lake leaves
exposed bed only beyond today's high footprint, excluding the active
channel. A shoreline can survive there even if the lake dries out entirely.
The sea uses the same comparison with marine connectivity. Only the forcing
and the survival of the trace depend on history. Keep this work with the
living river, basin or shore, without another process or feature family.

Use `World.atmosphere.past` and retain the episode, elevation and surviving
extent with the host basin, river or coastal reach. Give a dry basin a
stable key at its spill or closed low point. Inherit that key across crops
even if no lake resolves. Expose the evidence through a location query and a Noise Lab
overlay. Keep the historical GIS kinds retired.

- **Pluvial lakes.** Before [the balance](../../python/src/atlas/generation/copperhead/processes/water/balance.py)
  discards dry hollows, retain the basin geometry and spill. Evaluate the
  same runoff, losses and terrace fill under the pluvial rain and cooling.
  Use a separate historical supply and carry its boundary inflow into crops.
  Compare the result with present water. Only exposed ground below the old
  stage can be former bed. Trace the old edge along connected contours.
  A child inherits the former stage of a basin continuing outside its frame.
- **Raised shores.** Trace low open coast accessible to the high sea stand.
  Leave broken benches where material survives. Exclude isolated depressions
  behind ridges and ground since reworked by ice or rivers.
- **Drowned valleys.** Continue an open-sea trunk across the submerged shelf
  along a descending trough toward the glacial low stand. Stop at a divide
  or the shelf edge. This trace carries no present flow.

Keep the history comparison separate from current supply. It cannot add
discharge, raise a present lake or start a second erosion cycle.

### Check the finished slice

Use [family resolution](../../python/src/atlas/generation/copperhead/families/resolution.py)
to retain the mouth and its broad form, then articulate channels and banks
as their spans resolve. A crop through one arm inherits its share of flow
and sediment, its grade and receiver even when the fork is outside. A finer
composition replaces the parent work within its support. Extend
[Boundary.read](../../python/src/atlas/generation/copperhead/processes/water/routing.py)
to take crossings from the resolved arms in place of the superseded trunk
edges. Partition both ordinary and channel-forming flow. Preserve branch
identities from the full layout before clipping, including across longitude
wrap. A local tributary splitting the host must leave the mouth attached
to the piece that still meets the receiver.

1. Construct a sheltered shelf, exposed inlet and spilling lake. Vary load,
   depth, drift and rock independently. Check emerged area, open branches,
   dry beds, protected shores and wetland contrast. Lower a former lake to
   expose a bed without changing today's outflow.
2. Split a trunk upstream, crop through its fork and rerun Water. Check
   inherited identity and continuous crossings. Inspect published geometry
   against the elevation and marine mask. A removed mouth must leave no
   phantom coastline or duplicate deposit.
3. On seed 7 inspect actual plain, branching and swept outlets, an inland
   sea and a lake from world to local scale. Count outcomes by receiver
   and show the distribution of delivered and retained sediment. Compare
   the old and present waterlines. Separate naturally generated examples
   from the controlled Noise Lab studies.
