# Copperhead hydrology

Keep the two outcomes in the [existing process plan](../../python/src/atlas/generation/processes.py).
**Ice** supplies the worked bed, ice cover, deposits and sources of meltwater.
**Water** drains that bed, establishes standing and flowing water, and works
the ground along its network. Each returns the terrain the next process
will actually read. Water landforms belong to their causes. There is no
third pass to find them on the finished map.

## Implementation order

Ice is implemented. The remaining slices describe the proposed Water process.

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

Water will convert annual volumes to discharge. Decide in that slice
how to account for precipitation already routed through ice when comparing
with the V2 runoff calculation. Ice does not route rivers, solve lakes or
change global sea level.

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
