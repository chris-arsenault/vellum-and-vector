# Copperhead — Generation V3

Copperhead replaces the execution architecture while preserving V2's working
science and authoring behavior as closely as possible. Start fresh where
Python needs control of execution. Start from the existing algorithms,
catalogues, fitted data, tests and production callers everywhere else.
The [Python generation design](generation-v2/python-generation.md) describes
the division of work between Python, scientific libraries and native kernels.

## Two kinds of parity

**Operational parity** means an author can still do the same work. Generate
to a stage, inspect a result, vary a control, reroll a candidate, accept or
reject it, edit or lock a feature, save, reopen, undo and refine a child.
Preserve which products change, what can be reused, what is published
and what later processes can read. Keep the editor, MCP, LAN, hosted worker
and science harness on the same production implementations. Check the
affected workflow through its real entry point.

**Algorithmic parity** means retaining the mechanisms that produce the
outcome. Carry over the physical model, units, parameter meanings, order of
operations, spatial supports, conditioned draws, form weights, fitted curves
and interactions with other products. A plausible picture can hide a lost
mechanism. Check how the same constructed inputs respond to changes in
their causes. Preserve stable identities and references where consumers
depend on them. Floating-point replay and identical raster bytes are outside
the goal.

Separate changes to the science from moving its implementation. Where exact
behavior cannot carry over, identify the difference, the affected callers
and the reason before retiring the old path. Keep known defects and unfinished
design work visible without turning them into required behavior.

## V2 designs to carry forward

When V2 has two implementations of an idea, prefer the shared designs below.
Preserve the behavior still supplied by older paths as they are replaced.

### Processes own outcomes, catalogues own domain knowledge

Keep [outcome-owning processes](../adr/0020-current-generation-outcome-owning-processes.md).
Each process reads declared inputs and instructions, selects the appropriate
strategy and produces typed revisions. Run each affected process once per
candidate. A process can iterate internally. Install declared amendments to
other products together with the originating product. Rejecting the candidate
leaves the accepted checkpoint intact.

Keep the [catalogue contract](../adr/0027-catalogue-contract.md) and
[named facts and draws](../adr/0028-catalogue-facts-and-draws-as-named-data.md).
Items own their properties, transformations, references and weight functions.
Processes assemble the local conditions and use the result. Inspection and
generation use the same keys, schemas, weights and exclusions. A new rock or
form should be expressible in its catalogue whenever the existing mechanisms
can realize it.

### Families share one resolution model

Keep the [family and resolution contract](../adr/0031-library-owned-scale-resolution.md).
The family describes its physical carrier, distribution, occurrence, parts,
ground changes and effects. The shared resolver handles inheritance,
localization, settlement, articulation and decomposition. Preserve the
distinction between an unresolved distribution and an established occurrence.
Keep body size, localization scale, positional uncertainty and effect reach
separate. Respect existing network and mosaic representations where the
product has different semantics.

### Finer maps develop the same geography

At generation time each product takes the context it needs from the
immediate parent. The result must answer its own queries and supply the
next child without walking back through ancestors.

- Features carry established subjects, distributions, bodies and effects.
  A source outside the crop can still affect the child.
- Continuous fields inherit the parent's realized values. Their owning
  models add finer structure. For terrain, follow the [parent surface
  approach](../adr/0034-living-parent-boundary-and-multiscale-refinement.md)
  and apply only the additional reshaping.
- Functions such as noise and planetary temperature use the same physical
  coordinates, parameters and draw identities wherever they are evaluated.

Check both nested refinement and direct jumps against the immediate parent.
Siblings can generate different new detail.

Map extent and the physical carrier govern which features can be resolved
and how large they are. Mesh spacing controls computation. Products can use
different representations and sampling densities on the same map.

### Chance, noise and form catalogues remain shared

Keep [atlas-chance](../process-noise.md) as the source of draws and fields.
Preserve product seeds, named streams, stable subject identities, spatial
correlation, conditioning and physical wavelengths. Storage IDs and iteration
order must not become sources of randomness. Python supplies causes and
parameters and can request whole batches from the existing primitives.

Preserve the [form catalogues and generic shaper](../adr/0032-shape-profiles-generic-shaper-and-feature-catalogues.md)
along with their [teachers, descriptors and fitting workflow](../shape-profiles.md).
The owning catalogue defines the forms, their causes and their traits over
physical length. A trait is a [`BySize`](../../python/src/atlas/generation/copperhead/shapes.py),
stated at named sizes or as a survey of real outlines and read by the same curve
the shaper uses. A cause is a [preference](../../python/src/atlas/generation/copperhead/catalogues/preferences.py),
a weight for each kind of ground it names. The process selects a form in context. The shaper evaluates
it over the requested band. A child adds wavelengths its parent did not
resolve. Keep the calibrated figures and the means to reproduce and inspect
them in the science harness.

## Example of parity across a process boundary

Consider a waterfall on a river crossing resistant beds over softer rock.
The rock catalogue supplies the contact properties. The waterfall form
catalogues weigh the possible responses to those properties, the discharge
and the channel geometry. The family and resolver determine when a reach
with a distribution of falls can support an individual occurrence, settle
its position on the river and articulate its body and ground changes.

The [rock test](../../python/tests/test_materials.py) checks that sandstone
over shale undercuts more readily than the reverse. The
[waterfall test](../../crates/atlas-generation-v2/src/hydrology/waterfalls.rs)
checks that sandstone over shale favors a waterfall more strongly than shale
over shale under the same geometry and forcing. Keep both checks. Then
follow an established fall into a child crop. Its identity survives, the
established ground work is applied
once, and downstream readers can still see its effects. Drawing a similar
cliff in a terrain raster would prove none of those behaviors.

## Two running generators, one editor

V2 stays operational throughout the migration. New world setup uses a
shared [engine registry](../../python/src/atlas/generation/engines.py).
New worlds default to Copperhead. The default native wheel includes the
shared GIS reader, authoring and publication bindings. The explicit V2
build adds the V2 generator. A map always uses its own engine for subsequent
generation. Both builds can read published maps from either engine.

Build one process at a time. Use the relevant V2
implementation, [design rows](../generation.md#design-catalogues), fitted
data and behavioral tests for that process. Other V2 refactors can remain
unresolved. Keep V2 available as a comparison even after a Copperhead
process works. Retiring V2 is a separate decision.

### First slice — continental formation

Run `scripts/science continents` to inspect the [production process](../../python/src/atlas/generation/copperhead/processes/continents/)
and a finer child coast. The [harness guide](noise_lab/README.md#continental-formation)
covers the matching V2 reference. Neither run needs provinces, landforms,
elevation, publication or a database.

| Owner | Responsibility |
| --- | --- |
| Python process | Controls, area shares, competitive growth, opening seas, rift selection and drift, placement of chains and the causes of each reach |
| Python catalogues | Body plans, bays, coasts, chains and islands, including fitted curves, eligibility, weights, orientation and composition |
| Python scale and identity | Chart and globe coordinates, physical resolution, parent bands, stable feature identities and named draw keys |
| Python families | Shared population and resolution algorithms, with shelf habitat, placement, clearance, outlines and satellites supplied by the island family |
| Rust libraries | Chance, noise, parameterized shape growth, packed numerical kernels and buffers |
| Python spatial adapter | ContourPy for field contours, Shapely and GEOS for triangulation, Voronoi cells, polygon operations and spatial queries |

Every Copperhead Rust operation must be reusable across processes. A switch
on a process, family or catalogue item is a reason to revisit the boundary.
Keep scientific equations in Python, including those evaluated over NumPy
arrays. Move a spatial operation only when measured cost justifies a change.
Rust never calls back into Python.

The [island catalogue](../../python/src/atlas/generation/copperhead/catalogues/islands.py)
chooses a construction from the site's physical setting. Shelf sites and
offshore chains supply real centres, axes and bearings to the same
[island bank](../../python/src/atlas/generation/copperhead/catalogues/island_bank.py)
that the Noise Lab exercises. Overlapping shoals in a chain develop together.
Warp, ridge spines, skerries, straits and reefs influence where the surface
crosses water level. Each site's share of the field yields a shoreline in
metres, including detached parts and lagoon holes. The family retains the
geometry, the original layout of neighbouring sites, the member's slot,
the bank style, seed and physical sampling scale. Temporary grids are
discarded after contouring.

When a child can resolve finer structure, the catalogue samples the same
layout over the visible patch, including the influence of offscreen sites.
The [grid operations](../../python/src/atlas/generation/copperhead/grid.py)
smooth the inherited land coverage at the parent scale. They add the fine
part of the new bank field where that coverage includes both land and
water. This keeps the coast that the parent accepted after warping and
settlement. The normal coastal process then shapes the finer reaches.

The [island relief catalogue](../../python/src/atlas/generation/copperhead/catalogues/island_relief.py)
uses the bank's spines, rock hardness, reef and exposure to develop
crowns, weathering and erosion. Its height field respects the established
waterline. Noise Lab exercises that continuation. Continental formation
stops at land geometry.

Forelands, keys, barrier chains and closed atoll chains keep their fitted
vector constructions. A shelf atoll uses breached arcs when the grid cannot
resolve its rim. The [shape adapter](../../python/src/atlas/generation/copperhead/shapes.py)
packs vector primitives for a single batch. Body plans and course profiles
expose `to_packed()` for the [forms adapter](../../python/src/atlas/generation/copperhead/forms.py).
The [Rust forms library](../../crates/atlas-chance/src/forms/) grows shapes
from geometry, available space, curves and draw streams. V2 retains its
own domain catalogues in the optional V2 crate.

Continental formation runs first. [Planet](../../python/src/atlas/generation/copperhead/planet.py)
estimates sea-level and glacial air temperatures from authored world
conditions and latitude. Children inherit these inputs. No climate process
or generated climate product is needed.

### How a family survives refinement

The [island family](../../python/src/atlas/generation/copperhead/families/islands.py)
interprets a coastline as potential habitat. It chooses a shelf width, an
area budget and spacing tied to that width. A longer shelf at the same
width can support more islands. Once established, the distribution keeps
the full shelf and its identity. A child resumes the [ranked population](../../python/src/atlas/generation/copperhead/families/population.py)
on that original support, even if the parent could place no individual.

The [shared resolver](../../python/src/atlas/generation/copperhead/families/resolution.py)
reserves existing subjects first. A site can move only within its inherited
uncertainty, and its remaining search area must fit inside the old one.
Pinned sites stay fixed. The family supplies only the operations it uses.
An existing body can acquire parts without running a population model or
creating land again. An effect can reach a crop from outside the frame,
independently of the body's extent.

For each new independent occurrence, the resolver looks at nearby members
of the same family on the parent map. Influence fades with distance from
their bodies, or from their centres while outlines are pending. Larger
members and wider parent spacing extend that influence. Several nearby
members reinforce each other. A neighbouring body outside the crop can
influence placement without becoming part of the child.

The rule applies both to ranks becoming visible on an inherited support
and to new supports such as a subdivided province. Away from established
members, a small chance of discovery is shared across the expected ranks
of each support. A dense population can therefore leave quiet ground empty.
The draw belongs to the rank, preserving its identity, size and nominal
position. World placement, inherited features, pins and the development
of existing features' parts bypass this draw.

For a long, narrow island, length determines when `Scale.resolve_m` allows
an independent site. Width determines when `Scale.detail` allows its banks
to be drawn. If an established island extends into the child from outside,
the family draws it at its inherited centre and clips its outline to the
child's footprint. Successful outline construction returns the updated subject
and its land together. Only an established body can reveal satellites, when
their own span reaches the placement scale. Satellites and offshore chain
members inherit their identities from their original layout slots before
clearance and clipping. A chain member retains its course and group identity.
An accepted declaration reserves a pinned body before shelf placement and
requires no inferred geological form.

The coast shaper also detaches small bodies from a shore. These remain
components of the landmass. The coast catalogue requires a glacial
temperature estimate for fjord and skerry profiles. A shared noise field
in physical coordinates models where offshore rock breaks the surface.
The process keeps a proposed body if its rim reaches an exposed patch.
Only new proposals go through this check.

The [shaper](../../crates/atlas-chance/src/profile/shape.rs) lets detached
bodies develop finer banks without shedding bodies of their own. The
landmass carries the detached outlines so the same rule holds through
later crops. They count as occupied ground and real shore, and contribute
no new shelf habitat. The island family still resolves independent islands
and satellites on its own schedule.

### Coastal terrain

The [coast catalogue](../../python/src/atlas/generation/copperhead/catalogues/coasts.py)
associates each natural profile with a terrain model and a coupled system.
A reach carries its parent's form and observations of temperature, relief
and geological grain where available. The profile weights use those
observations. Fragmentation sets the chance of a coupled system and cold
conditions favour its glacial setting. The three wonder profiles keep
their fitted vector shapes.

The [coast family](../../python/src/atlas/generation/copperhead/families/coasts.py)
fits a local frame along a reach whose inlet can be resolved. It samples
signed distance on the actual land and water. The [margin model](../../python/src/atlas/generation/copperhead/catalogues/coastal_margins.py)
uses that field to build relief, carve drainage, drown valleys and rework
the shore. The [coupled systems](../../python/src/atlas/generation/copperhead/catalogues/coastal_systems.py)
develop an inlet and its basin, an island and its sound, or a cape and
its offshore chain together, from the mainland, bay, sound and island
forms of their [setting](../../python/src/atlas/generation/copperhead/catalogues/coastal_settings.py).
Each construction blends back into the surrounding coast. New land clears other
landmasses and protected channels. Detached pieces stay with their source landmass.

Each established reach retains a local terrain grid, orientation and
physical span. A child samples the part of that grid in view, including
fields centred beyond its border. The same coverage rule used by island
banks keeps the accepted waterline authoritative. Newly resolved reaches
can develop within the child using the parent geology. In particular,
fold belts use the supplied strike in the reach's local frame. Narrow
reaches retain the vector profiles.

Noise Lab supplies synthetic starting shores to the same models. Its
relief sheets continue past the waterline with incision and talus.
Continental formation consumes the shoreline and retains the coastal
fields for refinement. The geology run samples those same fields and
island banks to establish the first surface in metres.

### Continental products

`world` grows land over the globe, shapes the coasts, crops to the requested
latitude band, restores pins and resolves the island family. `adopt` uses
supplied outlines. `region` works from the parent product and the child
footprint. It locates reaches on the parent course before clipping and
accepts observations of inland relief, grain and coastal wonders. Each path
checks pinned settings and applies island declarations. The [product](../../python/src/atlas/generation/copperhead/products/continents.py)
exposes land geometry, origins, reaches, island subjects, connected waters
and signed distance in metres, positive inland.

Each landmass carries its [origin](../../python/src/atlas/generation/copperhead/products/origins.py):
a mainland, a rifted continent, a shelf island or an oceanic island. The origin
supplies the land's crust and kind of margin, and describes what making it did to
the sea floor. A rifted continent opens a spreading axis between its blocks. An
oceanic island bows up the floor along its volcanic track. These lines bend with
the land they explain when its coast is refined.

Shore distance is derived from geometry. The child replaces the parent's
coast inside its footprint and carries the exterior shoreline segments that
could be nearest to a point inside. These include shores inherited by its
parent. The [spatial index](../../python/src/atlas/generation/copperhead/spatial.py)
serves both signed distance and island placement. Island clearance is zero
on occupied land. Crop edges contribute no shoreline, and exterior segments
add no visible land to the child.

The Python allocation, rift search, shelf site sampling and placement are
independent implementations. Compare their response to controls, the size
distribution of connected land and coast length at a common resolution.
Matching a seed does not imply matching outlines. A child coast can sample grain from its parent structure.
Other regional observations come from supplied inputs.

### Geological structure

Run [`scripts/science provinces`](noise_lab/README.md#geological-structure)
to follow a world into a region and a second crop. The
[process](../../python/src/atlas/generation/copperhead/processes/provinces/)
takes accepted continents and its own process seed and roll. It builds a
material partition and a network of related paths. No volcanoes, mountains
or heights have been placed at this point.

| Catalogue | Domain knowledge |
| --- | --- |
| [Crusts](../../python/src/atlas/generation/materials/crust.py) | Rock suites, arrangement in bodies or bands, spacing and grain |
| [Rocks](../../python/src/atlas/generation/materials/rock.py) | Properties of the material selected at each site |
| [Tectonic settings](../../python/src/atlas/generation/copperhead/catalogues/tectonics.py) | Faulting, collision, rifting, subduction, spreading and oceanic volcanism. A setting supplies activation, material responses and the roles of its related paths. |

The continental pass cuts variable-width margins and deformation bands
before assigning activity. Curved grain and unequal growth rates shape the
remaining terranes. A competitive flood on a Delaunay mesh reopens contact
cells at finer spacing and holds settled interiors. Rounded neighbours
return unclaimed ground to its original owner. The marine pass joins
shelf banks, covers enclosed seas and deep basins, carries opened rifts
and island tracks, and routes spreading ridges through offset transforms.

The shelf break is the shared boundary of shelf sediment and ocean
basalt. It uses the same segment index and exterior selection as the
shoreline. A child resolves local contacts from its own provinces and
carries nearby exterior segments from its parent. The substrate samples
this boundary on both sides so narrow contacts survive between grid
samples. On broad banks the shelf profile also deepens with distance
offshore, even when no break is present.

The [province family](../../python/src/atlas/generation/copperhead/families/provinces.py)
owns material regions. The [network family](../../python/src/atlas/generation/copperhead/families/systems.py)
owns linked paths. Each path carries a system ID, host, setting, role and
influence width. Read the inland arc once for an active margin. Its offshore
trench has its own axis under the same system ID. Junctions share node IDs.

Both families enter the [shared resolver](../../python/src/atlas/generation/copperhead/families/resolution.py)
with established geometry. A child can intersect a body far from its
centre or just the influence of an exterior axis. Subprovinces carve out
part of their host, keeping its bedding and layout key when the suite is
unchanged. Fault splays join inherited paths. The child retains crossings
and develops parts using the available ground and physical resolution.
This replaces V2's map-class split limits. The trench offset follows the
regional trend of the inset coast to reduce reversals around headlands.

```python
from atlas.generation.copperhead.processes import continents, provinces

land = continents.world(7)
structure = provinces.world(7, land)
context = continents.CoastContext(grain_at=structure.grain)
crop = continents.region(land, land.scale.window((1e6, 1e6, 2e6, 1.6e6)), context=context)
child = provinces.region(structure, crop)
```

The [product](../../python/src/atlas/generation/copperhead/products/provinces.py)
accepts batches of metre coordinates. `locate` returns province indices,
`grain` returns strike in radians and `sample` returns province, crust, rock
and grain columns. Check for missing ground (index `-1`) before indexing
`blocks`, `CRUST_KEYS` or `ROCK_KEYS`. Request `nearest=True` for an
explicit fallback. `influences` returns matching site indices, path indices
and distances in metres. Use `paths` to look up the corresponding system.
The default build adds only generic bounded walks, weighted mesh growth and
batched patch ranks to the native interface.

### Landforms

The [landforms process](../../python/src/atlas/generation/copperhead/processes/landforms/)
takes the accepted land and structure above. The same four
[family rules](../../python/src/atlas/generation/copperhead/families/landforms.py)
resolve large and small formations. Each uses the shared resolver for site
competition, inherited distributions and the point at which parts become
individually addressable. Within a family each formation reserves its oriented
outline, including bends in an established axis. Existing hosts consume the
available ground when a new population opens. A later pin reserves remaining
capacity without renumbering existing members. Supply known formations with `pins=` and use
`roll=` on the world to reroll landforms on the same geology.

| Family | Site and development |
| --- | --- |
| Orogens | Crust and deformation belts guide uplift, branching crests, summits and saddles. |
| Platforms | Bedding and resistance guide caprock, scarps, incision, retreat and structural basins. |
| Volcanics | Volcanic provinces and active paths guide vent locations, emplacement, collapse, cooling and exhumation. |
| Impacts | Ground and disturbance affect preservation. Diameter and wear govern excavation, ejecta and rebound. |

The [catalogues](../../python/src/atlas/generation/copperhead/catalogues/landforms/)
own these decisions, physical models and margin profiles. Trenches, spreading
ridges, rifts and transform troughs take their axes directly from geology.
The product exposes these sections alongside the four populations in
`formations`. Each host carries its source identity, material, physical
dimensions and construction. Each member of `parts` refers to its parent.
A flank spur or outlying butte develops its own relief and also appears in
`formations`. Vent, collapse and rebound geometry is embedded in the host.
Sample each member of `formations` once to include both kinds of relief.
The selected relief form supplies the flanks of a feature when the family
creates it: spurs on both sides of a range, or buttes before a retreating
edge. Refinement reads the flanks from the checkpoint.
Changing a display label leaves the placement of spurs and buttes unchanged.

```python
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import landforms
from atlas.generation.copperhead.products.relief import Relief

world_forms = landforms.place(landforms.unplaced(7, land.scale), land, structure)
local_forms = landforms.place(world_forms, crop, child)
site = max(local_forms.formations, key=lambda s: s.geometry.intersection(crop.domain).area)
grid = Grid.cover(crop.scale.bounds, crop.scale.width / 512)
patch = Relief(site).sample(grid)
```

[Relief](../../python/src/atlas/generation/copperhead/products/relief.py)
samples one host on demand in map metres. It returns signed relief,
hardness, coverage and heat. The formation retains the crest vectors and
physical widths developed by a sample. Opening a child carries those
networks forward. Call `Relief(child_site).sample(grid)` on the new site.
A finer window inherits the covering network, drapes its crests and grows
a narrower generation of spurs. Sampling a site for the first time at
fine scale develops the root network on demand.
Mountains and impacts generate new windows. Local constructions scale
their working grids with the physical width visible at the requested
spacing. Mountain and platform models can work on smaller grids than
cones and craters. The branch spacing and smoothing lengths scale with
the grid. Close views use the full Noise Lab construction. Platforms
and volcanic edifices add finer weathering and incision.

Run `scripts/science landforms` for the
[world, regional and local inspection](noise_lab/README.md#landforms).

### Ordered terrain and geological coherence

The [stage list](../../python/src/atlas/generation/copperhead/processes/stages.py)
runs these steps in order. Use `stages.generate(Run(seed, scale))` and
`stages.region(parent, bounds)` in Python, or inspect the ground between
steps with [`scripts/science geology`](noise_lab/README.md#geology).

1. Continental formation sets the signed shoreline, samples established
   coastal reaches and develops each shared island bank once.
2. Provinces grade the uncovered ground using crust, rock, bedding,
   physical noise spectra, shelf breaks and ocean-floor relief.
3. Landforms apply the [catalogue treatments](../../python/src/atlas/generation/copperhead/catalogues/landforms/terrain.py)
   for tectonic sections, platforms, basins, ranges, volcanic edifices
   and impacts in that order. Each pass starts from the previous ground.
   Overlapping branches share a foundation. A host constructs its embedded
   parts once. Pinned sites take precedence. Fire hardens rock during
   weathering. Hallowed diverts fault movement and uplift as they occur.
   Aurora grows crystal faces on the resulting grade. Greenwood dissolves
   soluble ground, then Salt expands confined beds. Pressure crosses
   the resulting seabed and excavates receiving shelves. Veil shifts
   ground and landform geometry together at strained magical contacts.
   Tectonic sections sample the same breadth field as their deformation
   bands. They taper along the axis at its tips and toward the coast.
   A cut in low ground or a rise in shallow water uses the available
   local relief, preserving variations along a valley floor or ridge.
4. [Coherence](../../python/src/atlas/generation/copperhead/processes/coherence.py)
   reconciles the child edge, the accepted shoreline, graded areas and
   height anchors. It measures summits and prominence by descending the
   connected terrain to the key saddles, then associates summits with
   the sites that supplied relief there.

[Surface](../../python/src/atlas/generation/copperhead/products/terrain.py)
holds one regular grid of cell-centred heights in metres. The grid fits
the map width and follows the requested detail spacing. A process can
apply a batch of bounded displacements, blends, raises and cuts, or
redistribute material with the shared talus kernel. Python chooses the
physical transformations. The Rust kernels operate on packed arrays
without knowing feature types. The final `terrain` is the input for
subsequent processes.

A child samples the immediate parent's finished terrain throughout its
interior. The local substrate and each inherited landform pass contribute
only detail below the parent sampling footprint. Each pass estimates its
background over its own weighted footprint, keeping the residual inside
that footprint. Land and water are sampled separately. New sites contribute
fully. Where the refined coast changes land into sea or vice versa,
the local grade replaces the old one. A new beach can be much closer
than the parent's shore. The inherited grade returns gradually over
that distance. Edge blending uses the same coastal weight so it cannot
restore deep ocean at a newly resolved beach. A child keeps its own realized
fields, with no chain of runtime parent queries.

### Fire in geological construction

After landform selection and before weathering, the
[magic process](../../python/src/atlas/generation/copperhead/processes/magic/__init__.py)
resolves Fire on the geological map. The
[Fire catalogue](../../python/src/atlas/generation/copperhead/catalogues/magic/fire.py)
uses the rock suites of continental provinces, exposure of mineralized
formations and material deposited by impacts. The
[family](../../python/src/atlas/generation/copperhead/families/magic.py)
uses the shared population ranks and resolver to place sources, retain
their geological hosts and develop finer branches from inherited veins.

An independent deposit can also coexist with a longer **Fire system**.
Connected faults, sutures, rifts and arcs can carry a deep supply. The
chance of ignition rises with connected length. Where the host crosses
a province contact, that contrast can trap the deposit. A persistent
supply can follow an entire continental trace. The catalogue bends the
course inside the fracture band before dividing it into districts.
Adjacent districts share a trunk endpoint. Each takes its share of the
remaining supply according to local rock conductance. Spent reaches keep
the mineralized path between active districts.

`world.fire.systems` records the system ID, tectonic host and complete course.
Each district has its own occurrence ID with the system as its parent.
Only districts in reach are carried into a refinement, together with the
system they belong to. A child can follow a trunk back to its origin
even when no core or trace of the original host lies in view.

The same composition engine runs in the flat study and production.
Production supplies real rock conductance, jointing, hardness, fracture
proximity and orientation. Each source has its own physical extent.
Refinement follows the body's reach and incoming paths even when the core
lies outside the child. A local grid carries forward stored stock,
altered rock and radiation while smaller fractures resolve.
The work grid reserves room for both radiation kernels independently of
the body's physical size. If a strand or its influence reaches a numerical
edge, the grid grows at the same spacing. A deliberate cut outside a
child's working margin can still cross the inherited network.

`world.fire` indexes deposits by occurrence ID.
The [product](../../python/src/atlas/generation/copperhead/products/magic.py)
retains core stock, current, spent paths, buried reserves and other
quantities independently of terrain. The baked margins of veins increase
resistance, including after a vein is spent. Landform solvers sample this
material change in their own coordinates before weathering, incision and
talus movement. Rock may carry Fire without a measurable elevation change.
Child construction applies the existing inherited relief detail rule.

### Hallowed in geological construction

The [Hallowed catalogue](../../python/src/atlas/generation/copperhead/catalogues/magic/hallowed.py)
places sanctuaries on continental provinces through the shared resolver.
Competent rock favours anchors. Fractures and jointing weaken connections.
At each link strength, a path to the exterior distinguishes an open corridor
from a protected interior. An inner circuit can survive a breach in the
outer one. No settlement or incident force is needed for sanctity.

`world.hallowed` retains the source and province IDs, links, anchor strength,
boundary, enclosed interior, sanctity and permeability. A child resolves
finer strands and inherits protection from circuits extending beyond its
window. The flat study supplies a passing current for inspection.

Every generated change of dry ground meets the sanctuaries, whether it comes
from faults, uplift, eruptions, impacts or another magical system.
Overlapping sanctuaries intercept it once at the strongest local sanctity.
Each shares the load in proportion to its strength. The same transport
rule as the flat study divides each blocked parcel among reachable outlets.
For vertical motion these are permeable sites beside the actual circuit,
weighted by the open ground around them. A narrow breach takes little.
A rising ridge builds a rim and a subsiding fault cuts a trough. Quiet
ground stays quiet. Pinned formations, Veil displacement,
coherence and the seafloor bypass diversion.

When a child inherits both the change and the sanctuary, the full
change drives diversion. The child adds only the finer detail
of the change and its response. This resolves the perimeter without
repeating the parent’s broad uplift. A newly discovered sanctuary
redirects only movement added at its own scale.

`world.elevation.change("hallowed")` sums the signed adjustments applied at
this resolution. Later stages act on the changed grade.

### Aurora in geological construction

The [Aurora catalogue](../../python/src/atlas/generation/copperhead/catalogues/magic/aurora.py)
uses the world seed and chart to tilt the magnetic axis. A broad pair of
irregular ovals describes long-term exposure. Narrower curtains split,
meet and fade within that geography. Light falls over land and water alike.
The substrate pass supplies the actual rock and grain samples to both
terrain construction and Aurora.

`world.aurora` holds continuous fields on the terrain grid. `incident`
measures incoming light. The bed catches a share, keeps some and releases
the rest to nearby beds. Quartz content, porosity and jointing determine
how much the receiving rock holds as `retained` charge. Long-term
`exposure` and the host rock determine `crystal`, the extent of lattice
growth. A dark bed can still have a strongly developed lattice. The
product retains the rock indices and crystal axis in radians.

On exposed ground, faces grow out from local high points along the two
cleavage directions shared with crystalline coasts. The surrounding relief
sets the slope. Growth draws material from its neighbourhood, so
`world.elevation.change("aurora")` records both rises and cuts in metres. The shoreline
limits the edit. Flat ground can carry charge without acquiring relief.

A child samples the immediate parent's sky and retained charge. Local
magnetic variation concentrates or disperses incoming light. The transfer
kernel also reads draining beds beyond the crop, wrapping longitude on a
cylinder. New rock detail resolves the local share of retention and growth.
The inherited lattice and the local grain contribute to the axis, with
opposite bearings describing the same plane. Only terrain detail below
the parent's sampling footprint is applied again.

### Greenwood in geological construction

After weathering, the [Greenwood catalogue](../../python/src/atlas/generation/copperhead/catalogues/magic/greenwood.py)
places spring colonies on dry ground. The area and permeability of each
province's rock suite determine its aquifer capacity. Low sites on permeable
or fractured rock are favoured. Fire and Greenwood use the same resolver
with separate populations, so a colony can occupy a mineralized district.

The Noise Lab model grows filaments from reservoirs and advances a living
front through neighbouring contacts. Production supplies the real beds,
fractures and marine barriers. Spring spacing and the time available for
growth follow the physical extent of the colony. During refinement the
exploratory skeleton resolves at a coarser spacing than the local exchanges
between roots. Active vitality and dormant reserves each have an independent
footprint. Either can carry the colony into a child without the spring.

`world.greenwood` indexes the resulting fields by colony ID. Only active
exchange through soluble, permeable beds removes rock. The terrain edit
applies after landforms and before coherence. Inherited cuts contribute only
finer detail, while newly resolved colonies contribute their full cut.
`world.elevation.change("greenwood")` records the signed change at the current scale. A positive
residual in a refinement means the inherited depression is locally shallower.

### Salt in geological construction

The [Salt catalogue](../../python/src/atlas/generation/copperhead/catalogues/magic/salt.py)
uses the area and depth of structural basins to supply a finite stock of
ancient residue. A basin can have no deposit. The shared resolver places
independent sources, retaining the basin ID with each occurrence. This
stage needs no modern drainage, rainfall or history of settlement.

The same model runs in Noise Lab and on the geological map. The pool,
scattered pockets or pan follow the basin's bearing. Local relief and pore
space modify the pressure surface. Permeability and fractures guide brine
towards receding margins. Each drying cycle leaves crystals that seed the
next generation. Transport distances follow the physical source and the
scale of local exchange, independent of the work grid's padding.

`world.salt` indexes deposits by occurrence ID. The crystalline body,
dissolved brine and unspent reserve have separate footprints. Even a
crop containing only seepage can retain the deposit without its source
or basin. The child inherits pressure, first precipitation and the three
stocks, then resolves local rewetting along the earlier margins.

Only solid residue exceeding pore capacity expands a buried bed. Bedding
confines that expansion while joints and faults release pressure.
`expansion_m` is the response of one deposit. `world.elevation.change("salt")` is the actual
signed terrain edit across the map. The shared displacement operation
applies the full response for new sources and only finer detail for
inherited ones. Negative detail locally reduces inherited expansion.

### Pressure in geological construction

The [Pressure catalogue](../../python/src/atlas/generation/copperhead/catalogues/magic/pressure.py)
places sources in deep, open water on the world. Each emits broad beams
on several bearings. Depth gradients turn them towards shallower water.
Shelf breaks and vector shorelines reflect part of the incident force,
absorb another part and let the remainder through. Rock hardness controls
how quickly transmitted force dies inland. A narrow island can interrupt
a beam even when both neighbouring samples are water.

Python supplies the medium, interfaces and emissions to the shared
[transport kernel](../../crates/atlas-hpc/src/transport.rs). It traces
the paths and accumulates directional arrivals by source and cell.
`world.pressure` exposes intensity, horizontal and vertical components
of travel in map coordinates, opposition and absorption. Two strong
head-on arrivals have little net movement and high opposition.

A child samples inward flux from its immediate parent along each edge.
Separate bearings survive the crossing. The child traces them through
its own bathymetry and emits any part of an existing source aperture
inside the crop. A beam's flank can therefore cross a map containing
neither the source nor its central axis.

Absorption and opposing fronts concentrate excavation in shallow water.
The process reads the bed once, then applies the response before coherence.
The signed `world.elevation.change("pressure")` records only the edit at this level. As with
Aurora, refinements add fine detail to the inherited grade. A positive
correction leaves a locally shallower cut.

### Veil in geological construction

The [Veil catalogue](../../python/src/atlas/generation/copperhead/catalogues/magic/veil.py)
defines three sources of strain. Fire energy and coastal Pressure each
compete with retained Aurora charge. Greenwood vitality competes with
crystalline Salt. The change of dominance across a shared footprint
drives fracture. Uniform overlap supplies no strain. Contacts on the
same ground add their loads and the strongest supplies the local tangent.
Living ground relaxes strain and Salt helps hold it.

The [process](../../python/src/atlas/generation/copperhead/processes/magic/tears.py)
locates connected fronts on the geological grid. The family resolver
accepts these sites directly. Each local window samples its contributors
at the fracture resolution and runs the Noise Lab fracture walk. Each
rupture discharges its neighbourhood before the next one opens. A quiet
contact can finish without a tear. A realized tear retains occurrence
IDs and references to the continuous fields that contributed.

`world.veil` carries seams, apertures, residual strain and signed offsets
in metres. A child carries the parent's remaining strain plus the change
in interference. Only newly opened paths add movement. The distortion
footprint can carry a tear into a crop beyond its visible seam. On the
world, retained charge and sanctity suppress stable openings. The strongest
qualifying opening of each tear can pair with a distant one. A child
keeps the partner ID even if the other end is outside the map.

The shared [displacement operation](../../python/src/atlas/generation/copperhead/displacement.py)
integrates movement in both directions. Forward coordinates move landform
outlines, centres and axes. Reverse coordinates sample the surface and
identify which cells support a summit. Motion fades near the established
waterline. `world.placed` keeps the landforms in construction coordinates, and
`world.reference()` returns the ground there for refinement. The child brings any final coherence correction
back into that frame, builds finer detail, then applies the combined movement
once. The realized positions are in `world.forms` and `world.terrain`.

### Comparing the seven systems

Query the magical products in construction coordinates. Sample the discrete
layers with `sample(grid, channel)` for Fire energy, Hallowed sanctity, Greenwood
vitality, Salt deposit and Veil tear strength. Aurora retained charge
and Pressure intensity are continuous arrays on the terrain grid. The
[geology comparison](noise_lab/README.md#geology) shows these quantities
separately from their effects. Fire hardens rock during construction and
Hallowed turns aside each change as it happens. Aurora, Greenwood, Salt and
Pressure change the grade in sequence. Veil moves that grade and coherence finishes it.

To see a scalar carried by the rock on the finished ground, pass a field
sampled in construction coordinates to the Veil displacement.

```python
deposit = world.salt.sample(world.terrain.grid, "deposit")
salt_in_ground = world.dislocation.material(deposit)
crystal_in_ground = world.dislocation.material(world.aurora.crystal)
```

The query samples the same reverse displacement that supplied the
surface, including cells held in place at the shoreline. With no movement
it returns the original field. The values describe intensity at each
location. They do not measure total stock. Occurrence IDs and original
fields stay available for refinement. Light, Pressure and sanctity keep
their construction coordinates.

### World state and interactions

A [World](../../python/src/atlas/generation/copperhead/processes/world.py)
is everything known about one map so far. It holds the products of the
stages that have run, plus the ground. It is immutable: a stage returns a new
World with its products added. Reading a product that has not been made yet
raises an error naming it.

The [stage list](../../python/src/atlas/generation/copperhead/processes/stages.py)
is the only place that sets the order. Each `Stage` has a name, a function
from the World and its parent to the next World, and the products it makes.
`generate` runs the list, `region` runs it for a child map, and `rewind`
returns to the state before a named stage. A saved map stores the products.
Shared views such as the climate stations are rebuilt when first read.

Most processes take ordinary arguments and know nothing of the World. The
`make_*` functions in the stage list read what each one needs.

**The ground.** A stage that moves the ground calls
`w.deform(stage, cause, change)`. The elevation records who moved it and why,
so any stage's change can be read back, and the ground can be rebuilt as it
stood before a stage. `w.settle(stage, cause, surface)` records a surface
that magic does not bend, such as pinned landforms, Veil displacement and coherence.

**Magic.** Each magical system is two things. Its matter is a product, such
as veins, crystal or sanctuaries. Its law is the way it changes what the
World answers. Laws are ordinary functions in that system's own catalogue
file, and World calls them by name.

| Ask the World for | Laws applied |
| --- | --- |
| `deform` | Hallowed turns the change aside onto its rim |
| `carry(field)` | Hallowed piles heat and cold up on its rim |
| `parting(parent)` | Wind and currents split around Hallowed ground and leave a calm lee |
| `air_temperature`, `air_changes` | Fire warms, Aurora cools by its light and by the charge left in the ground, Salt reflects sunlight and widens the seasons, brine narrows them |
| `snow_temperature` | Terrain elevation resolves the local snow line. Charged crystal cools summit snow. |
| `ice_laws` | Hallowed ground blocks flow, live Fire melts ice from below, and Aurora charge travels with the ice. |
| `sea_temperature`, `sea_changes` | Pressure leaves a warm wake over the deep, Salt brine cools |
| `pressure_changes` | Fire lowers air pressure, Aurora raises it |
| `marine_force` | Pressure drives currents and lifts cold water onto shelves |
| `storm_ground`, `storminess` | Storms rise under cold air, grow over Fire, are pinned by Aurora and spare Hallowed ground |
| `wind_mobility`, `canopy` | Pressure and Aurora hold wind back, Salt flats let it run, Greenwood adds drag |
| `breath`, `thirst` | Living Greenwood wets the passing air, Salt crust dries it |
| `doors` | Veil joins two distant places |
| `rainfall` | None on reading. The wind, sea, storms, wood and salt that made the rain already held their magic |

The temperature product separates the background from the heat and cold
carried downwind from each magical source type. The World combines the
arriving and local contributions once per type. An authored temperature
still holds over them.

Hallowed ground is calm inside and built up at the edge. Uplift, heat and cold
it turns aside are conserved and land on the open rim. Anything that flows
parts instead: blocked air or water builds pressure upwind, speeds along both
flanks and leaves a lee that closes over a distance set by the sanctuary's own
width. A refined map includes sanctuaries just outside its edge. Because
`deform`, `carry` and `parting` apply this, a new process is diverted without
naming Hallowed.

A Veil door carries sea air from its high-pressure end to its low-pressure
end. The arriving air keeps the temperature of the place it left. A
refined map around one end uses its parent's answer for the other.

To add a process, write it with plain inputs and a typed product, add a
`make_*` function and place it in `STAGES`. To add a magical effect, write
its function in that system's catalogue file and call it from the World
answer it changes.

### World history and atmospheric circulation

Wind-only studies call `climate.atmosphere` with the air inputs from
`stages.air_inputs(world, parent)` and an optional parent atmosphere. Every climate
process has this form: a function over its inputs, the seed where it draws,
the controls and the parent product. They share one set of
[stations](../../python/src/atlas/generation/copperhead/processes/climate/stations.py).
The world draws a warm high stand, a glacial maximum and a pluvial once.
Each records age, summer cooling, rainfall relative to today and sea level.
Geological formation and the glacial maximum share the cooling rule on
`Planet`. Wind has no dependency on the historical episodes.

World pressure combines wandering latitude belts, ocean cells, seeded
swells and magical forcing. Active geothermal Fire lowers pressure on
land. Incident Aurora raises it. Impact stock, spent veins and the crystal
record contribute no direct forcing. A strong geothermal system or bright
curtain also sustains a broader pressure field. The Fire and Aurora catalogues
determine how strongly each source couples to the regional circulation.
Two shared noise fields bend the outer pressure contours while the local
response stays over the source. Continental heat lows and cold highs modify
surface pressure. The deep field describes atmospheric ascent for moisture
transport.

Wind follows gradients in degrees of planetary arc. Rotation steers the
air in opposite directions across the equator and friction draws it toward
lows. Speed responds to the local gradient against a common reference.
The response steepens into a jet and grows more slowly at high speeds.
A powerful gradient can therefore accelerate one current while distant
winds keep their strength. Seasonal reversal measures the propensity for
a monsoon near low-latitude continental margins.

The atmosphere retains the background flow separately from the surface
wind. A child samples pressure, background circulation, seasonal reversal
and terrain shelter from its immediate parent. Canopy drag and its wake
are evaluated once on the receiving grid. Terrain probes beyond the
child read the parent's dry elevations. The strongest upwind obstruction
sets shelter. The child applies land drag, steering, forward blockage and
crest and pass acceleration once to the inherited background. Greenwood
slows wind through the canopy and downwind over adjacent water. Pressure
resists motion, Aurora stills the air under its curtains and Salt flats let
it run. Fire and Aurora draw and push air through planetary pressure on the
world map. A child adds only the pressure detail its parent could not resolve.
Surface flow parts around Hallowed ground, so storms that follow the wind
bend around it too. Local
bearing anchors are evaluated at the new stations in world coordinates.
Wind direction is east and north in the map frame. Speed is relative and
interpolated separately so converging vectors preserve their strength.

### Ocean circulation

Call [climate.ocean](../../python/src/atlas/generation/copperhead/processes/climate/ocean.py)
with the marine inputs from `stages.sea_inputs(world, parent)`. A region also supplies its
immediate parent ocean. The [basin solve](../../python/src/atlas/generation/copperhead/processes/climate/gyres.py)
balances wind curl against friction and rotation on wet stations. The
streamfunction vanishes on land and wraps in longitude on a cylinder.
Rotated local wind drag adds surface drift. Pressure flux drives water
along the wave and currents part around Hallowed water. Following
the resulting flow upstream gives
the temperature carried from other latitudes. Eddies mix it among wet
stations. Offshore transport and diverging equatorial trades bring cold
water up. Poleward currents weaken that cooling. Wind-driven upwelling
also weakens where the mixed layer reaches the seabed. Each station
keeps both components of the same strongest Pressure flux vector.

[Straits](../../python/src/atlas/generation/copperhead/processes/climate/passages.py)
connect broad interiors separated by a passage narrower than the station
grid can resolve. The solver finds the interiors from shore distance and
checks the crossing against the actual land polygons. Authored currents
must also stay in connected water. A travelling Pressure source drives a
current with its source ID. At a crossing, each emitter gets its own share
of the launch cell's power. The weights use the same smoothing width and
shore separation as the wave field. The combined field drives stronger
upwelling on shelves and leaves a warm wake over the deep water behind it.
A wake under much colder air brews storms. Each source raises one storm where
its own waters brew most. The storm follows the wind, fades slowly at sea and
faster on land, loses power to each climb, grows over Fire and is pinned under
Aurora curtains.

The child inherits basin flow and transported temperature before local
adjustments. It fits inherited passages to the finer seabed, discovers
newly resolved straits and re-evaluates wind drift and heat transport.
Sources outside the crop retain their inherited routes. Wind carries the effects of active Fire, incident Aurora
and Greenwood into surface drift. Storm paths retain their world widths and sources even on a crop outside the
source's footprint. The checkpoint keeps marine exposure for coastal
processes, upwelling for fog and fishing banks, and storminess for rainfall.
The stored temperature is natural. World adds Pressure and Salt when it is read.

### Air temperature

[Temperature](../../python/src/atlas/generation/copperhead/processes/climate/thermal.py)
starts with the planet's sea-level temperature curve. Seeded waves bend the
latitude bands most strongly in the middle latitudes. Two
[marine calculations](../../python/src/atlas/generation/copperhead/processes/climate/maritime.py)
determine how the ocean modifies that curve. Tracing upwind finds the sea
temperature anomaly carried by the air. Nearby water supplies the fallback.
A directed least-cost traversal measures how far that influence penetrates.
Downwind travel costs less, climbing costs more, and a pass can admit marine
air behind a ridge. Seasonal range increases inland. Subtropical interiors
warm and high-latitude interiors cool. Broad elevated terrain retains heat
and enclosed basins amplify continental extremes.

The world then traces the air at each station upstream over land and sea.
Fast currents carry temperature differences farther. A slow stretch along
the route lets the air approach the local climate again. Each station
also receives the strongest surviving contribution along that path from
each of Fire, Aurora and Salt. The World uses the stronger of the arriving
and local effects for each type. A circulating wind can carry a plume
around a basin without adding the source to itself on each circuit.

The product keeps this background separate from elevation cooling, slope
aspect, cold-air pooling and lee warming. Geothermal Fire warms with a
quadratic contribution in strong cores and veins. Aurora cools where its light
falls and, less, where the ground still holds its charge. Salt crust reflects
sunlight and widens the seasonal range. Standing brine narrows it. Hallowed
turns the warmth and cold towards its perimeter.

A child inherits the transported background and the incoming plumes,
replaces the marine anomaly where water is resolved and recomputes the
local contribution on its own terrain. It seeds land edges with the parent's realized
maritime travel costs and recalculates routes from the edges and local sea.
Seasonal range changes with the difference in maritime influence and
blends into the parent range at the edges. Every station uses the child's
local terrain and magic, including a source crossing the edge of the map.
Temperature anchors act once at sampling time.

Changing world temperature controls keeps geology, wind and ocean.
The checkpoint retains the background, plumes, marine anomaly, local adjustment,
seasonal range and travel costs. The [temperature harness](noise_lab/README.md#air-temperature)
shows the local contributions separately.

### Moisture

[Moisture](../../python/src/atlas/generation/copperhead/processes/climate/moisture.py)
follows each station's air back along the wind to the sea it came from. Warm
water gives it more to carry. Followed forward again, the air dries slowly
over land, loses water to every new height it climbs and arrives drier still
below a ridge it has crossed. It wets over living Greenwood and dries over
Salt crust. Air leaving a Veil door is as damp as the place it entered.

The air yields rain where it rises, which is into a low, up the slope in its
way or poleward. Under a high it keeps its water. Fire country draws rain
this way and ground under Aurora curtains is dry. Storms and monsoons add
their own rain. Water raised from the deep fogs the facing coast, and
sheltered hollows trap fog on maps fine enough to resolve a valley.

The product holds annual rain in millimetres, the water the air could take
from wet ground, seasonal contrast, fog and the vapour the air still carries.
The sea, wind, storms and air it reads already hold their magic, so it is
stored whole. A child takes its parent's vapour where air enters the map.
It keeps the parent's rain and demand over the same country and lets finer
ground move them about within it. `World.rainfall` answers with annual rain and
aridity, after any rainfall anchor. Seasonal contrast and fog stay on the product.

### Climate publication

The atlas publishes wind speed, sea surface temperature, mean air temperature,
seasonal range and annual precipitation on a coarser display grid. Sea temperature uses the land
polygons to mask dry pixels. The two air temperature rasters and precipitation cover
land and water.
Wind arrows and Pressure storm tracks belong to `vector:climate`.
Surface and Pressure currents belong to `vector:oceans`. The
[science harness](noise_lab/README.md#atmospheric-circulation) shows
the intermediate fields separately.

### Ice

[Ice](copperhead-hydrology.md#ice-in-copperhead) follows Moisture. It supplies
the worked bed, effective shoreline, ice cover and inland meltwater.
Snowfall and charged crystal can sustain a glacier on a hot region's
highest ground. A live Fire vein can cut through a cap where the bed melts
ice faster than snow and upstream flow replace it.
The terrain raster carries bed elevation, marine connectivity and ice
thickness in kilometres. The sea ice raster distinguishes seasonal and
perennial cover. The ice vector layer holds resolved glaciers and caps
and the seasonal sea ice outline. The [Noise Lab](noise_lab/README.md#generated-ice)
can rerun Ice alone against retained climate and ground.

### Water

[Water](copperhead-hydrology.md#water-in-copperhead) follows Ice. It
routes runoff and meltwater, balances lakes and passes their overflow
to downstream reaches. Storms can sustain a dry bed after surface flow
disappears. Water crossing soluble rock or Greenwood passages can emerge
again at a spring. The river and lake layers expose flow regimes, losses,
spring connections, lake levels and salinity. The
[Noise Lab](noise_lab/README.md#generated-water) shows how the two river
forms and two lake forms shape the same inputs.

### Ecosystems

[Ecosystems](copperhead-ecosystems.md) follows Water. It settles living
cover and the soil beneath it together, and places the landscapes people
know the land by. It changes no terrain, climate or drainage.

### Biogeography

[Biogeography](copperhead-biogeography.md) follows Ecosystems. It places
the animal populations of a map and finds the country no animal lives in. What
its animals do can change terrain, soil, water in the ground, weather and magic,
and living cover settles again wherever they have.

### Resources

After Biogeography, **Common materials** shows where ordinary building stone,
timber, clay and peat are available together. The **Resources** layer shows
individual sources. A grove or a shell bank can appear in country with no
named ecosystem feature. Rock, relief, water, soil, temperature, stand age
and Greenwood shape the choices and the extent of each source.

Each material has broad areas of abundance and scarcity that follow the
same coordinates through regional maps and around the longitude seam.
Where local conditions suit the material, sources can occupy more of their
allotted space and are more likely to develop a rich core. Existing woods
favour timber and fungi. Marine banks respond to sea temperature, current
speed and coastal exposure, with a different depth preference for each.

The [catalogue](../../python/src/atlas/generation/copperhead/catalogues/resources/)
owns the materials and the two constructions shared with
[Noise Lab](noise_lab/README.md#resources). A mineral body has a roof and base
at each location, with the proportions of its two materials varying across
the body. Bedding, jointing and nearby tectonic traces influence how far
strands diverge from the regional grain, how continuous they are and how
deeply they lie. A whole deposit can remain buried. The terrain can also
uncover it or cut it away. A living concentration
has a reach, neighbouring stands, gaps and an interior. Most sources have
little emphasis. Toward the exceptional end of the same construction,
strands converge into a thicker, richer run or stands join around a shared
heart. Heartwood depends on maturity.

The [survey](../../python/src/atlas/generation/copperhead/families/resources.py)
uses shared family resolution. Regions keep a source's identity, local
coordinates, grain, height datum, emphasis and chosen heart. They sample the
same form against finer ground and can reveal smaller sources.

Inspect a source for its use, renewal, relative richness and mean depth
below ground or water. Deposits also give mean thickness, the fraction
exposed and the companion share. The map outlines exposed patches,
concentrations of a companion material and rich cores separately. Each links
to its source. Where another mapped source supplies the same material,
a link leads to the nearest one from a point inside the occurrence.

### Peoples and culture

A 9-stage per-era pre-history DAG develops pure peoples (with emergent habitat affinity,
correlated noise, and anisotropic memetic diffusion) alongside first-class independent faiths,
then wipes pre-history territories into a non-geolocated roster of Major Pillars, lineages,
and substrates for later settlement and polity stages.
[Peoples and culture in Copperhead](copperhead-cultures.md) describes them.

### The civilization field

World settlements, their sizes and their trade links are resolved together over the shared
[physical travel network](../../python/src/atlas/generation/copperhead/processes/markets/__init__.py)
(climb, ecosystems, sub-grid roughness, ice, desert thirst, hazards, navigable river barges,
lakes, seas and Veil doors). Over bounded rounds, candidate sites compete for productive
hinterland (including canal-irrigated river valleys, pastures, fisheries, woodland, wildlife
and fungal canopy), exchange staples and scarce extracted or magical goods with empirical
scarcity and industrial synergies, wear in overland trunk corridors, and earn transit and
break-of-bulk income at harbors, river landings, lake shores, mountain passes and Veil doors.
Redundant neighbors consolidate in travel cost while preserving distinctive mines, sanctuaries,
pass fortresses, oases, spore havens, coastal ports and author pins.

The [civilization field](../../python/src/atlas/generation/copperhead/processes/civilization/__init__.py)
is then built over the finished world towns, roads and realms from the ground, climate, water,
ecosystems, animals, magic, roads, borders and peoples. It holds strengths, never head counts,
and no map has to match its parent's totals.

Country people travel to town by the easiest ground. Their paths join like streams, and the
country divides sharply where two towns' journeys meet. The field records which town each
place looks to, the traffic passing by, how surely anyone would come there, how strongly
people live there, how far a realm's word is kept, and which distant town wants each good.

A region inherits its parent's field at its edges: every town and want beyond the map, the
length of the journey there, and the people coming in along each path. It works these out
again over its own finer ground and then places settlements from the result. Market towns
stand where paths meet and take custom from the road beyond them. Once the region has its
own towns, roads and realms, the field is rebuilt with them for the next finer map.

### Roads

All land roads on a map are laid by one [network](../../python/src/atlas/generation/copperhead/processes/roads/__init__.py)
over the ground the civilization field uses, with its slopes, thirst, ice, dangers, rivers,
borders and worn country paths. Trade decides which towns are linked. The greatest road is
laid first. A road halves the work of any later journey along it, so lesser roads turn onto
the ones they find and share them.

A region lays its parent's roads again first, close to where the parent drew them, including
roads that cross the edge toward a town beyond it. Every place that does not hide then joins
its neighbours by the easiest gap between them, the busiest links first. A second way round is
added where the travellers it would save outweigh its upkeep, which costs more in poor country.
Places still cut off are joined by the shortest crossing between harbours. How busy a new road
is comes from the people who would use it to visit one another, and helps decide whether it
is a trade road, a country road or a caravan track.

A carter's ground is dear to climb and has streams to get across, so roads keep to valleys and
passes and cross water where it is worth it. A new road that runs straight on through a village
is one kind of road throughout. It may change at a market town. Making a road costs as much
again as using it, so roads are laid the greatest first and later ones turn onto them early. A
busy road leads to a market or on to a road as busy. Where the easiest way lies beyond the edge
of a map, the road leaves the map there and comes back. Rulers pay for highways inside
their own borders and toward unclaimed country, and never to a rival's town.

[Sea lanes](../../python/src/atlas/generation/copperhead/processes/roads/voyages.py) go from one
port of call to the next. Every stretch of coast and every island offers its best anchorage,
judged by fresh water, shelter and safety, and harbour towns come first. Water and stores make a
long leg cost more than two short ones, so ships go out of their way to an island and pass by a
dry or dangerous one. Ships keep company for whole legs and part only in port. Each leg is drawn
taut, turning at headlands. Goods for an inland town go on from its landing by a trade road.
A finer map keeps the same calls, and someone founds a harbour where ships put in. It may add
local boats between its own harbours. These too are sailed from quay to quay, and put in at a
harbour that lies on their way.

On the world map a river
[waters the fields](../../python/src/atlas/generation/copperhead/processes/settlements/ground.py)
within reach of its canals, as far as its yearly flow stretches. Where rain already waters them it
adds little. In dry country it makes the valley the farmland and the road for everyone around, so
great desert rivers draw cities.

[River boats](../../python/src/atlas/generation/copperhead/processes/roads/rivers.py) use a river
only where the river is deep enough to float them and slow enough to haul one back up. Boatmen
build for their river: a shallow one takes small boats, which cost more for each load. A river that
runs for one season earns only that season's trade. A river deepens as streams join it, so its
upper part may be too shallow. The civilization field spreads people along the same water. Goods
are carried round a waterfall, and the months a river is frozen make it dearer. Roads and rivers
form one network that meets only at landings, where loading costs time. A trade route takes to the
water where that is easier, and a road carries on from its last landing. Barges cross a lagoon and
stop at the open sea, so a river's mouth is the best anchorage on its coast and ships take on what
the barges bring. Towns grow at busy landings. A finer map follows the same river, moves each
landing to the bank it finds there, and adds boats between markets that the river serves better
than the road.

A wide lake founds landings about a day's cart apart, as large as the country round them can
use. Boats join its towns wherever they beat the road round the shore.

No new road crosses an ice sheet. An older one that a finer map finds under ice goes round
wherever it can.

Roads that share a stretch share one drawn line, and a line crossing the world's seam meets
itself there.

### Natural Wonders

The [finder](../../python/src/atlas/generation/copperhead/processes/wonders.py)
runs last. It queries the same clipped geometry that the GIS writer
publishes. Its first discovery is an island inside a lake. An interior
ring has to enclose an exposed terrain sample above lake level. Holes
in the map footprint, ice, sea and submerged samples cannot supply that
evidence. The island follows the existing shore, excluding any lakes
inside it. The highest qualifying sample gives its elevation and rise
above water. Discovery leaves terrain and drainage unchanged.

The survey counts visible lakes, lakes with holes, individual holes and
verified islands. Shared scale resolution determines which islands get
their own GIS records. The reported frequency counts each lake with
mapped islands once, even if it holds an archipelago. Look under **Land
and coasts → Natural Wonders → Lake island**. Lakes link to their islands and
report their count. Refinement checks the new shore and ground before
carrying an overlapping island's identity within the same lake.

An island in a closed saline lake can carry a **Salt mirage** where the
former shoreline appears above the brine. The [Salt catalogue](../../python/src/atlas/generation/copperhead/catalogues/magic/salt.py)
makes this less likely where island lakes are common. A qualifying
inherited island keeps its previous draw. A Hallowed ward prevents the
site. The mirage is a linked point on the Magic layer, with no change
to earlier Salt deposits, climate or flow.

### Editor and publication

The editor presents continents, geological structure, landforms and elevation
within one continental geology stage. Elevation shows the surface after Ice.
Magic participates during construction. The session supports world and
regional candidates, rerolls, controls, pins, shape edits and height anchors.
Local maps, adoption and geographic declarations still require V2.

[Publication](../../python/src/atlas/generation/geology_publication.py)
uses the shared revision writer and staged assets. Addressable features and
their relationships come from the realized products. All rasters share the map
footprint and north-up orientation. Cylindrical maps use the GIS
writer's whole-tile longitude grid. Material classes use nearest samples.
The seven `raster:magic:<system>:coverage` layers measure the original magic.
Hardening, crystal and deposited salt carried by the rock use the reverse
Veil displacement, as do rock and crust classes.

The [private checkpoint](../../python/src/atlas/generation/checkpoint.py)
stores a compressed CBOR graph of the immediate products, instructions and
family state under the revision. A new selection resolves the parent's live
head. A saved region retains its parent revision for later edits. Candidate
undo history lasts for the editing session. Viewing and inspection read
the published GIS alone. Run `make test-postgis` to exercise these paths
with a disposable database.

### Map and job contract

The editor asks the server for the available engines through the geology
`generators` action. Each entry supplies a version, name and optional reason
why generation is unavailable. New world requests carry `generatorVersion`
(2 for V2, 3 for Copperhead). Omitting it on a fresh world selects Copperhead.
Hosted submission resolves the engine before enqueueing and records the
choice in the job request, including when no revision exists yet.

[Migration 005](../../db/migrations/005_generator_version.sql) records the
creating engine on `map.revisions.generator_version`. Maps generated before the migration belong to V2. Authored maps and
building interiors have no generator. Map descriptors and listings report
the revision's value independently of the saved view and revision ID.

Reopening uses the recorded engine. Refinement inherits the immediate parent's
engine. The server rejects conflicting requests and unavailable engines
before loading private checkpoints. Publication preserves the engine across
revisions. Use separate maps for comparisons. Published features, rasters
and assets remain readable through the existing GIS interfaces.

### Where to add the next process

The [Copperhead package](../../python/src/atlas/generation/copperhead/) has
four places for production code. Add each piece when a process first needs it.

- `processes/` owns the decisions and computation that produce an outcome.
  Call the same Python entry point from generation and the science harness.
- `products/` defines the typed results, physical units and spatial queries
  that downstream processes need.
- `catalogues/` owns domain facts, weights, exclusions, transformations and
  form selection rules. Reuse existing shared catalogues and chance primitives.
- `families/` owns feature families and their shared resolution across scales.

Connect a process through the [World and its stage list](#world-state-and-interactions).
Publish its results in the host's geology feature and raster modules, which
read the finished World. Test an interaction by changing one physical input
and measuring the response of its consumer on a small constructed map.

Keep engine selection, job coordination and GIS publication outside this
package. Introduce a native kernel only for a concrete batch operation as
described in the [Python generation design](generation-v2/python-generation.md).
