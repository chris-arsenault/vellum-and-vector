# Python Noise & Feature Prototyping Lab (`docs/design/noise_lab/`)

Run `make science` to prepare Copperhead. The launcher also prepares it on
first use. `scripts/science test` runs the production Copperhead tests and
shared field and image checks. Pass `-k` to select a subset.
`scripts/science --help` lists available commands. Python changes do not rebuild the wheel.

Coast and chain profile fitting, incision studies and draft inspection require an explicit
`scripts/science --v2` command. That environment lives in `.artifacts/v2`.
Use `make ENGINE=v2 science` after native V2 changes and `scripts/science --v2 test`
for the full lab suite.

## Discrete magical geography

Run the five [magical geography](../copperhead-magical-geography.md) studies on
flat ground with no elevation, climate or ecology inputs.

```sh
scripts/science magic
scripts/science magic --system fire --stages 2 1
scripts/science magic --system veil --scales-only
scripts/science magic --seed 17 --overview-only
```

[Noise Lab](magic.py) supplies one occurrence per study and physical window.
The [family](../../../python/src/atlas/generation/copperhead/families/magic.py)
resolves it, retains the body and influence footprint, and passes its identity,
causes and immediate parent data into finer windows. The
[catalogues](../../../python/src/atlas/generation/copperhead/catalogues/magic/)
own the shapes and transmission rules. The lab supplies the same Greenwood
and Salt occurrences shown in the overview to the Veil study. Aurora and
Pressure belong to the separate continuous field design.

| Study | Quantity | Reading the diagnostics |
| --- | --- | --- |
| Fire | Energy | Compare core stock and active conduction with the spent network. Arrows follow local vein direction. |
| Greenwood | Vitality | Follow the connections from reservoirs into advancing growth. Compare occupation age, exchange and dormant stock. |
| Salt | Solid residue | Compare early crystallization with remobilized material and the most recent front. |
| Veil | Tear intensity | Trace the two contributing fields through interference, fractures, remaining strain and openings. The last panel displaces a regular grid by the computed offsets. |
| Hallowed | Sanctity | Compare anchor links with the interiors they enclose, then follow a supplied incident force around protected ground. |

The default output is `.artifacts/noise-lab/out/magic/`. Use `--out` to change
the destination. The overview shows the middle case of each study. Under
each system directory, the plan sheet varies three controls in nine cases.
The stages sheet shows eight diagnostics for the middle case or the
zero-based `--stages ROW COL` selection. The scales sheet follows the three
diagonal cases through 32 km, 6.4 km and 1.28 km windows, each 192 cells
across. Boxes mark the next window. Use `--no-scales` to skip this sheet.

Each colour scale starts at zero and brightens with the quantity. Corner
numbers show the upper display limit. Compare brightness across a plan or
within one scales row. Diagnostics have independent scales. Quantities
are relative to their system. Veil displacement is in metres.

The middle case has raw NPZ arrays and JSON geometry at each rendered
scale. A selected noncentral diagnostic case also exports its own root.
Rows increase northward. Coordinates are local metres. JSON records the
source, cause IDs, controls, cell centres, body, influence footprint and
any vector courses with their parent IDs. These are inspection files.
The lab does not place a global population or publish GIS layers.

## World inspection

Use `scripts/science inspect` to query a point in map metres, explain a
quantity, or draw the same contributions across a map. Supply checkpoints
parent first. The last checkpoint sets the inspection area.

```sh
scripts/science inspect --terrain .artifacts/noise-lab/out/ocean/{world,region,nested}.chg \
  --at 1450108 2170630 --explain ocean.temperature_c thermal.mean_c \
  --delta pressure.warming ocean.upwelling \
  --without pressure --observe ocean.surface.speed ocean.temperature_c thermal.mean_c
```

- `--at` returns physical values and intersecting feature IDs. Ocean values
  are null on land. `--explain` breaks down `terrain`, `wind.speed`,
  `ocean.temperature_c` or `thermal.mean_c`. Wind reports circulation and
  the net surface change.
- `--delta` takes the contribution names from an explanation. For example,
  `fire.warming` measures direct air warming in °C and `hallowed.diversion`
  measures the redirected terrain change in metres. Registered scalar
  responses can also be inspected directly. `pressure.resistance` is a
  mobility factor. Use `--without pressure --observe wind.speed` for
  the resulting change in wind speed.
- `--without` removes one climate input across the supplied lineage and
  solves climate once per level, keeping geology fixed. Each observed layer
  shows the changed value minus the original, including transport and
  inherited effects. The default observation is `thermal.mean_c`. Choose
  `fire`, `aurora`, `greenwood`, `hallowed`, `pressure` or `salt`. Veil
  moves terrain and has no independent climate input.

Completed candidates supply their saved climate. Terrain-only lab files
need one baseline climate solve per level with default controls. A completed
child alone supports point queries and groups local air adjustments together.
Supply the full lineage for detailed air terms and regional comparisons.

The command writes `inspection.json` and a PNG and NPZ for each requested
layer under `.artifacts/noise-lab/out/inspect/` or `--out`. NPZ files hold
`x`, `y`, `delta` and `unit` on the native grid. These diagnostics stay
local to the harness.

In Python, reuse one world for multiple queries and one comparison for
multiple observed outputs.

```python
from pathlib import Path
from atlas.generation.copperhead.catalogues.interactions import SEA_HEAT
from docs.design.noise_lab.impact.world import Inspection

study = Inspection.load(Path(".artifacts/noise-lab/out/ocean/world.chg"))
world = study.world
x, y = 1450108, 2170630
point = world.state_at(x, y)
fields = world.sample([(x, y), (x + 1000, y)], SEA_HEAT)
terms = study.explain("ocean.temperature_c", x, y)
direct = study.delta("pressure.warming").at(x, y)
comparison = study.without("pressure")
change = comparison.delta("ocean.temperature_c").at(x, y)
```

## Downstream impact checks

List direct physical interventions for a process without generating terrain.

```sh
scripts/science impact --inputs thermal
```

Put new contributions beside their producers in the
[world interaction model](../copperhead.md#world-state-and-interactions).
A direct probe in `impact/geology.py` or `impact/climate.py` changes one
input and measures the response on eligible cells. To see indirect effects
through the complete climate sequence, use `inspect --without`.

`make test` runs small physical and GIS tests, including adding a heat
provider and sending a new signed force through a sanctuary.
Use the science harness for direct measurements on the full set of fixtures
or on saved maps. The full command builds one geology world. Each intervention
exercises only its consumer, with other inputs fixed.

```sh
make check-impact
scripts/science impact --climate --at 3200000 1900000 --out .artifacts/impact-coast
scripts/science impact --climate --terrain .artifacts/noise-lab/out/ocean/{world,region}.chg --out .artifacts/impact-real
```

Supply checkpoints parent first. Each child keeps its parent fixed.
Weak responses and absent sources both return a nonzero status. The
`impact.json` file records direct measurements and GIS projection
issues before storage. Each NPZ contains the grid, deltas and eligible cells.
`--at X Y` samples public fields, feature IDs, diagnostics and the separate
climate deltas at a point in map metres on the last map. The point uses
the same inspection path as `inspect`. Marine outputs and their deltas
are null on land. A land temperature response to an ocean input remains
measurable there.

## Atmospheric circulation

```sh
scripts/science wind --seed 7
scripts/science wind --reuse --repeat 31
scripts/science wind --reuse --bearing 90
```

The first command saves finished world, regional and nested terrain under
`.artifacts/noise-lab/out/wind/`. The default selection looks for a ridge
in the region and a sheltered site downwind of high ground beyond the
nested crop. Pass `--focus X_M Y_M` to follow a specific site instead.
Use `--out` to keep different sets of maps. With `--reuse`, the three
saved checkpoints determine the seed, quality and windows. Bearings point
downwind in degrees counterclockwise from east.

`circulation.png` shows world pressure, wind speed and seasonal reversal.
`forcing.png` shows each registered planetary pressure contribution. `region.png` and
`nested.png` show each crop in its parent, local flow, speed and shelter.
`pressure.npz` contains the component fields. `wind.json` records the shared
past and median timings in milliseconds. The per-map wind time includes
station preparation and excludes rendering and GIS publication. The
separate world comparison uses prepared stations and includes tracing
the short GIS streamlines. These timings overlap.

## Ocean circulation

```sh
scripts/science ocean --seed 7
scripts/science ocean --reuse --repeat 7
```

The default crop follows a shore with strong Pressure, then a finer
coastal selection. Supply `--focus X_M Y_M` to choose the location.
The world, region and nested sheets in `.artifacts/noise-lab/out/ocean/`
show sea temperature with published current paths, marine exposure,
upwelling and storminess with storm tracks. The internal fields are
available here for diagnosis. Only temperature becomes an ocean raster.
`ocean.json` reports separate median times for wind, ocean generation
and building current features. They exclude image rendering and storage.
`--reuse` reads the three terrain checkpoints from the output directory.

## Air temperature

```sh
scripts/science temperature --seed 7
scripts/science temperature --reuse --repeat 7
```

To inspect inland Fire and incident Aurora on the same world, centre the
two sets of refinements on their respective sources. Keep their terrain
checkpoints separate so either study can be reopened with `--reuse` and
the corresponding `--out`.

```sh
scripts/science temperature --seed 19 --focus 1628975.2650176678 2273851.590106007 --out .artifacts/noise-lab/out/temperature/s19/fire
scripts/science temperature --seed 19 --focus 4568904.593639576 726148.4098939929 --out .artifacts/noise-lab/out/temperature/s19/aurora
```

The default selections follow high ground beside a coast. Use
`--focus X_M Y_M` to centre both refinements on one place. The sheets in
`.artifacts/noise-lab/out/temperature/` show mean air temperature,
seasonal range, marine influence with surface wind, and the combined
local adjustment. Each level also has an `-effects.png` sheet separating
elevation, microclimate and every registered air heating response in
degrees Celsius. The NPZ uses the response names, including
`fire.warming`, `aurora.cooling` and `salt.albedo`.
Each panel uses the same colour scale across levels. The NPZ holds station
coordinates, background, maritime cost, the realized adjustment and each
contribution, including separate arrays for slope aspect, cold pooling
and lee warming. The magic panels show direct temperature effects. They
exclude indirect effects through terrain, wind or sea temperature.

`--reuse` reads the three saved terrain checkpoints. `temperature.json`
reports median thermal solve time with wind, ocean and magic samples ready.
The separately timed maritime traversal is included in that solve.
Rendering, diagnostics and GIS publication are excluded.

## Geology

Run `scripts/science geology --seed 7` for a world, a region around the
largest range and a nested crop. Use `--focus X_M Y_M` to select a
different location. `--roll` changes the landform draw.

The [geology sheet](geology.py) shows coastal ground, the rock and
bathymetry grade, the result of landform construction and the reconciled
surface on a shared colour scale. White rectangles show the next crop.
Triangles mark the highest measured summits associated with formations.
The PNG and JSON under `.artifacts/noise-lab/out/geology/` share the
seed in their filenames. The JSON includes elapsed time, CPU time, stage timings, physical
bounds, sampling distance, extrema, summit counts and shoreline conflicts.

All seven systems run in ordinary generation. Compare them on the same
ground with the [magic comparison](magic_atlas.py).

```sh
scripts/science geology --magic --seed 19 --focus 1657243 2266784
scripts/science geology --magic --seed 7 --focus 3028268 33568
```

Each level gets a presence sheet over the relief before Veil and a signed
height change sheet. The `-materials.png` sheet compares Salt deposits,
Fire hardening and Aurora crystal on the displaced terrain. White lines
trace the original contours. The JSON under each level's `magic` key records
occurrence IDs, overlaps, contour levels, height ranges and timings.
Presence uses each family's own body contour. Aurora and Pressure use
a fixed display contour for the two continuous fields. Compare coverage
across scales within each system. The measures have different units.

Fire and Hallowed each get a matched construction replay with that one
influence removed. This adds inspection time, reported separately as
`review_seconds`. The other panels compare adjacent stages. Veil shows
the change at a location as terrain moves through it. Read the effects
individually since they depend on earlier stages. Use `--before-coherence`
to stop the entire chain at raw construction.

To follow a naturally generated Greenwood and Salt contact across three
scales, use the existing landform roll and centre the cut on the contact.
Both calls leave the magic catalogues and their placement rules unchanged.

```sh
scripts/science geology --magic --seed 7 --roll 224 --focus 823321.55477 1376325.08834 --out .artifacts/noise-lab/out/geology/contact-224
scripts/science geology --magic --seed 7 --roll 57 --focus 5501766.78445 280918.72792 --out .artifacts/noise-lab/out/geology/contact-57
```

To follow Aurora through the three maps, run

```sh
scripts/science geology --seed 7 --aurora
scripts/science geology --seed 7 --aurora --before-coherence
```

The automatic crops favour visible cleavage near contrasts in stored
charge. Use `--focus X_M Y_M` to hold the same location across runs.
The `-aurora.png` sheet separates incident light, retained charge, crystal
growth, signed displacement and terrain. Gold rectangles locate the next
crop. The field colour scales stay fixed across maps. The displacement
scale uses the local 99.5th percentile of nonzero magnitudes. The JSON
records the full extremes. The `-aurora-terrain.png` sheet shows the
same grade immediately before and after Aurora, then after later processes.

Greenwood runs on the weathered grade after Aurora. Inspect the most
extensive dissolution on that map or supply `--focus X_M Y_M` to follow
the nearest spring.

```sh
scripts/science geology --seed 7 --greenwood --before-coherence
```

The `-greenwood-overlay.png` map shows vitality in green, connections in
yellow and dormant stock in violet. The comparison sheet follows the same
colony through all three maps. Dissolution potential is local to the colony.
The signed change shows the actual terrain edit for all colonies in the
window, including finer detail on the inherited grade. The JSON and NPZ
exports retain the host, active and dormant footprints, exchange, front,
age and reservoirs.

To inspect Hallowed on real terrain, run

```sh
scripts/science geology --seed 7 --hallowed --before-coherence
```

The automatic view follows the sanctuary window with the most redirected
movement. The nested cut follows a section of its boundary with the source
outside the frame. Use `--focus X_M Y_M` to follow a chosen location.
The overlay shows gold anchors, blue links and violet protected ground.
The comparison sheet separates anchor strength, circuit integrity and
enclosed ground from the signed incident displacement and local change.
Red means higher and blue means lower. For a subsiding fault, protection
raises the interior relative to the unprotected ground. The JSON records
the source and host IDs, the peak incident displacement and both extremes
of the change. Omit `--before-coherence` to see the finished topography.

Salt follows Greenwood. To inspect the crystalline beds and the terrain
change before reconciliation, run

```sh
scripts/science geology --seed 7 --salt --before-coherence
```

The automatic view follows a deposit with extensive remobilization. The
region frames the deposit and the nested crop follows an active margin
with the source outside the cut. Supply `--focus X_M Y_M` to use the usual
map windows around a chosen point. The overlay shows mobile brine in blue,
solid residue in ivory, early crust in gold and recent fronts in red.
The comparison sheet separates first precipitation, dissolved stock, solid
residue and the latest front from the signed terrain edit. The JSON records
the deposit and basin IDs and whether the source lies inside each selection.
The NPZ files include the unspent reserve, released material and bed expansion.

To inspect Pressure on the constructed seabed and the finished map, run

```sh
scripts/science geology --seed 7 --pressure --before-coherence
scripts/science geology --seed 7 --pressure
```

The automatic view follows a receiving coast at each refinement.
Use `--focus X_M Y_M` to centre both cuts on one point. The
`-pressure.png` sheet shows intensity with travel arrows, opposition,
absorption, signed bed change and terrain. Gold dots locate sources.
Each panel labels its own colour limit. Blue indicates a deeper cut
and red a shallower correction to inherited terrain. The JSON lists
source positions, bearings, arriving source IDs and stage timings.
The `-pressure-shelf.png` sheet isolates an island shadow, opposing
fronts and a narrowing strait on an otherwise flat shelf.

To inspect the last geological edit, run

```sh
scripts/science geology --seed 7 --veil --before-coherence
scripts/science geology --seed 7 --veil
```

The automatic view follows the strongest local change in height from
horizontal movement. Supply `--focus X_M Y_M` to inspect another contact.
The `-veil.png` sheet shows the ruptures, paired openings, moving grid,
reference terrain, result and signed height difference caused by Veil
alone. The last column excludes coherence in both runs. The
`-veil-contacts.png` sheet follows opposing influences, strain, residual
load and openings. The `-veil-ridge.png` study isolates the effect of
a tear on a slanting ridge. The JSON records tear identities, causes,
partner links, movement in metres and the time spent in the stage.

Fire runs during normal geological construction. To follow a source
through both refinements, run the comparison on a specific mountain belt.

```sh
scripts/science geology --seed 7 --fire --focus 4741224.5 2054891.5
```

Without a focus, `--fire` chooses a source on prominent relief when available.
The `-fire-overlay.png` map places Fire energy (red), conducting veins
(gold) and stored cores (ivory) over shaded terrain. The main map shows
the selected source at the finest available resolution. The two locator
maps include all Fire sources in their respective windows. White boxes
mark the next view. Colour and opacity use the same intensity curves
across maps.

When the world has linked Fire systems, `-fire-systems.png` shows their
districts together with a scale bar for each view. Length follows the
mineralized trunk, including spent reaches. The geology JSON lists each
system's ID, tectonic host, total length and the district IDs resolved
at each level. To follow a district of the north–south system on seed 7,
run `scripts/science geology --seed 7 --fire --focus 3464946 626185`.

The first four columns of the `-fire.png` comparison show the occurrence on its own
physical grid. The fifth shows the signed change in raw terrain height
from Fire hardening in that window. Red means higher and blue means lower.
The last column shows the resulting terrain. Each row uses the same
source identity. Its JSON and NPZ files include host identity, path
lineage, influence footprint and the resolved quantities.

The comparison repeats landform construction with ordinary resistance
on the same foundation, keeping inherited terrain in both samples. It
measures the contribution at that level. It includes any overlapping
Fire sources in the window. This extra diagnostic work runs outside
the reported generation timings.

Run `scripts/science geology --seed 7 --before-coherence` to draw the
constructed heights with the topo renderer. The world, region and nested
crop all stop before reconciliation. Each child reads its parent's raw
construction. The `-raw.png` overview and `-raw.json` report are separate
from the finished run. The report counts shoreline conflicts after each
construction stage. Summit measurements require the finished run.

## Landforms

```sh
scripts/science landforms --seed 7
scripts/science landforms --seed 7 --roll 1 --focus 4500000 2850000
```

The [landforms harness](landforms.py) builds continents and geological
structure, then follows formations through two child maps. The default
focus is the largest mountain system. Supply a point in map metres with
`--focus` or change `--quality` from `draft` to `standard` or `fine`.
Use a different `--out` directory to keep multiple crops for one seed and roll.

Under `.artifacts/noise-lab/out/landforms/`, the first sheet overlays
formation footprints and pale constituents on the coast and tectonic
paths. White boxes show the child extents. The relief sheet samples
individual hosts, with a separate height range per panel. Its last row
follows a shared range or vent when one intersects the smallest crop.
The JSON records population counts, inherited hosts, geological sources,
sampled heights, timings and crest segment counts by generation.

The four individual galleries below use the same physical catalogues
as the process. They also accept `--stages ROW COL` for a single example.

### Calibrate a landform margin

The lab uses the Python landform catalogues and the same packed shaper as
production. Teacher files include the catalogue description of the reference.
Use the same directory for both extents.

```sh
scripts/science profiles teach alpine
scripts/science profiles describe .artifacts/landform-teachers
scripts/science profiles fit alpine --sweeps 1
scripts/science profiles gallery alpine
```

Omitting the name on `teach` builds all twenty pairs of world and regional
references. The peak-ring example combines a terraced rim with a broken
inner collar. Fitting writes trial curves and scores under
`.artifacts/noise-lab/out/profiles/lines/`. The gallery shows the installed
catalogue. Fitting leaves its coefficients unchanged.

## Geological structure

```sh
scripts/science provinces
scripts/science provinces --seed 7 --roll 1 --activity 0.8
scripts/science provinces --seed 7 --compare-v2
```

The [production process](../../../python/src/atlas/generation/copperhead/processes/provinces/)
runs on accepted continents. Change `--roll` to reroll just the structure.
Controls are `--orientation` (radians), `--activity`, `--diversity` and
`--spacing`. The PNG and JSON go under `.artifacts/noise-lab/out/provinces/`.
Choose a separate `--out` when comparing controls for the same seed and roll.

The left column shows crust, contacts and tectonic paths. The right shows
the rocks sampled at the same locations. White rectangles identify the
next crop. Each child refines the coast using parent grain before the
geological process develops the local partition and network.

`--compare-v2` invokes a separate [release example](../../../crates/atlas-generation-v2/examples/provinces.rs).
Both implementations receive the same land outlines, origin data, regional
extent, controls and sample sites. Timers cover world structure, the first
regional structure and the first material query including index construction.
They exclude builds, land generation, serialization and drawing. Each engine
refines its own parent geology. The JSON reports V2 belts and Copperhead
path roles separately because one Copperhead system can span several paths.

## Continental formation

```sh
scripts/science continents
scripts/science continents --seed 7 --compare-v2
scripts/science continents --seed 11 --quality draft --land-fraction 0.35 --fragmentation 0.6
```

The PNG and JSON go under `.artifacts/noise-lab/out/continents/`. Use
`--out` to keep separate runs with the same seed and quality. The sheet shows
the continental skeletons and growth fronts, rifts and offshore tracks,
island subjects, a refined coast and the final topology. The default sheet
distinguishes open from enclosed water. `--compare-v2` uses that last panel
for V2 at the same extent.

The child view favours sites too narrow to draw at world detail, then other
pending sites, established bodies or a point along the coast. Gold
marks inherited identities and blue marks new ones. Hollow circles mark
sites still awaiting an outline in the child. The JSON `family` and
`child.family` sections report the placement and outline scales in metres,
shelf distributions, established subjects, newly outlined inherited sites,
offshore chains, their members and satellite parts.

Only `--compare-v2` builds and invokes the release-mode [V2 reference](../../../crates/atlas-generation-v2/examples/continents.rs).
Both paths use the same process seed, frame, projection, quality and coast
controls. Each timer covers one world landmass process. Build time, process
startup, reference serialization, measurement, child refinement and plotting
are outside the timers. The report includes Copperhead stage timings, form
counts, connected areas in square kilometres and coast length in kilometres.
Both measurements join longitude neighbours and exclude chart edges. The
coastline simplification tolerance is the shared physical detail in metres.

## Coasts and coastal systems

```sh
scripts/science coasts
scripts/science coasts --stages 2 1
scripts/science systems
scripts/science continents --seed 7 --focus-coast bottleneck_bay
```

The coast sheet samples 16 combinations of relief, sea level, land fabric
and marine reworking. The systems sheet combines three settings with
gated bays, sound-enclosing islands and cape chains. Both use the
[production coastal models](../copperhead.md#coastal-terrain) with a
synthetic starting shoreline. The 5× and 25× panels inherit the preceding
panel's waterline and sample the same terrain. Use `--no-scales` to skip
those panels. Output goes to `.artifacts/noise-lab/out/coasts/` and
`.artifacts/noise-lab/out/systems/`.

On generated geography, `--focus-coast` selects the largest visible site
of kind `margin`, `bottleneck_bay`, `sound_island` or `key_arc`. The option
changes the inspection window only. The continents JSON includes the form,
setting, centre and span of each site in `coastal_sites` and
`child.coastal_sites`. Match the reach keys to follow an inherited field.

## Islands

```sh
scripts/science islands
scripts/science islands --stages 1 1
scripts/science continents --focus-island
```

The gallery and continental formation call the same
[bank evaluator](../../../python/src/atlas/generation/copperhead/catalogues/island_bank.py).
The gallery supplies example layouts and calls the catalogue's
[relief and erosion](../../../python/src/atlas/generation/copperhead/catalogues/island_relief.py)
on the resulting bank. Each multiscale panel refines the preceding panel's
shore with the same layout and seed, using the same refinement as a real
regional crop. The plan, perspective, sections, stage and multiscale sheets go under
`.artifacts/noise-lab/out/islands/`. Use `--stages` to choose the row and column
for the stage sheet.

Continental formation supplies the resolved shelf sites and offshore chain
members and takes the land contours at water level. `--focus-island` centres
the child on the largest resolved bank by land area when one is available.
The continental sheet and JSON report use the `-island` suffix.

## Fields

The field gallery uses atlas-chance for Gaussian conditioning. Its random streams change seeded draws relative to the original prototype. Zero uncertainty now means an exact constraint. The native solver combines observation weights once before evaluating points.

## Core Design Rule: Physically Motivated Compositions Over 3-Axis Style Spaces

A feature profile is **never** just a fractal with tuned octave parameters, and a 3D landform is **never** a 2D shoreline cookie-cutter filled with noise. Every feature module follows the 5-stage physical pattern proven in `mountains`:

1. **Base field (`B`):** Coarse physical potential (uplift, dipping strata, magma supply, shelf depth).
2. **Draped structure (`K`):** Structural skeleton, rim, fracture set, lava channel, or chain **guided by `B`** (DLA, lane-draped branching walkers, headward sapping fronts, slump rings).
3. **Discrete landmarks:** Multiple summits + sagging cols, mesa/butte caps, vents + collapse pits, barrier islands + passes.
4. **Material resistance (`R`) vs. Weathering (`W`):** Structure sets hard vs. soft rock `R(x, y)` (e.g., crests hard, cols softer; caprock hard, shale soft) resisting an independent warped weathering field `W(x, y)`.
5. **Coupled transport / erosion (`h2`):** Stream-power channel incision `A^m · S · (1 − cR)` + hillslope diffusion `D` (plus angle-of-repose talus relaxation where cliffs collapse).

Each feature spans **3 orthogonal physical style axes**, reviewed as a **9-type (`3 × 3`) Latin square** on a shared absolute elevation scale across five standardized views:

- `*_plan_s<seed>.png` — Plan-view shaded relief + minor/major topographic contour lines on shared height/bathymetry scale
- `*_persp_s<seed>.png` — 3D oblique surface grid
- `*_sections_s<seed>.png` — Perpendicular cross-section ensembles + mean curve
- `*_stages_r<i>c<j>_s<seed>.png` — 6-panel intermediate causal breakdown (`B -> K -> R -> h1 -> h2 -> drainage`)
- `*_multiscale_s<seed>.png` — `1× World -> 5× Country -> 25× Province` zoom handoff proof
- `.artifacts/local-atlas/topo/*.png` — Published main-product topography sheets (unclipped hillshade + minor & labeled index contours in metres + 3D meshes + metric cross-sections)

## Quick Commands

```bash
# 0. Published main-product topography sheets from exported local-atlas maps (prints repo-relative paths)
make local-topo
# or: scripts/local-atlas.sh topo --maps geo-world geo-country geo-province geo-city

# 1. Individual landform galleries
scripts/science mountains --seed 7
scripts/science plateaus --seed 7
scripts/science volcanics --seed 7
scripts/science impacts --seed 7

# 2. Spatial field, spectral, Worley, Gabor & pathwise GP conditioning sheets
scripts/science fields --seed 42
scripts/science conditioning --terrain .artifacts/local-atlas/maps/geo-world/terrain.tif
# Compare fixed input fields through the installed wheel
scripts/science dynamics

# 3. Preview six catalogue shorelines and their Richardson dimensions
scripts/science --v2 curves --seed 7

# 4. Generate a reference, measure its shape and fit a profile
scripts/science --v2 profiles teach horseshoe-gorge
scripts/science --v2 profiles describe .artifacts/coast-teachers
scripts/science --v2 profiles fit horseshoe-gorge
scripts/science --v2 profiles gallery horseshoe-gorge
```

See the [shape profile tools](../../shape-profiles.md#tools) for measured coastlines,
island chains, plots and reroll timings. The lab uses the same native catalogue
and shaper for previews, experiments and measurements.

The nine-case mountain gallery writes `types9_heights_s7.npz` for seed 7 alongside the sheets. Each key follows `r{row}c{column}_{plan}` with zero-based indices. For example, `r0c0_spine` holds the final height grid in the gallery's relative height units, before shading. The gallery evaluates ridge shape and hardness from the same weighted segments and summits used for the zoom views.

Use `scripts/science mountains --seed 7 --cube` to add the full style cube. Use `scripts/science mountains --seed 7 --stages 0 0` to render just one stage sheet. Shared fractal, cellular, Gabor and branching operations use atlas-chance. Branch spawn arrays contain weights. Native trees supply positions, junctions and hierarchy.

For a computed local candidate, `native.heights(draft, xy, fidelity_m)` accepts ordered coordinate pairs in metres and returns heights in metres in that order. This reads the held terrain without publishing, reloading or closing it.

## Local inspection

Run `scripts/science image .artifacts/local-atlas/maps/geo-world/map.png --crop 100 100 480 340 --compare .artifacts/local-atlas/maps/geo-world/layer-geology.png` for an annotated PNG and JSON in `.artifacts/noise-lab/out`. Supply already registered renders of equal dimensions. Crops use top-left x, y, width, height after orientation. Select luminance or a channel with `--channel luma|r|g|b|a` and an inclusive `--threshold` between 0 and 1. Transparent pixels are excluded. Amber outlines and cyan skeletons describe the threshold mask. Measurements use source pixels, eight-connected regions and zero-based pixel centers. The change panel measures the largest absolute change across opacity and premultiplied RGB at each pixel. The curve averages that change after successive reductions. Labels and shading can affect measurements.

Use `scripts/science topo --maps geo-world --window geo-world:Ridge:3000,1500,250` to read a terrain window centered at 3000 km east and 1500 km north with a half-width of 250 km. Rasterio reads elevation from band 1 of north-up exports. Native experiments never read these images.

## Physical experiments

The galleries call the generation library for vector ridge resistance, multidirectional drainage, incision with diffusion, and talus. Pass matching 2D arrays with uniform cell spacing. Heights, incision coefficient and talus height per cell use the same vertical units. Resistance is dimensionless. Contributing area counts cells. The incision result reports drainage after the last erosion iteration, before subsequent talus or display smoothing.

Stream power now uses the native sampled percentile over active cells and native boundary conditions. A flat margin can still affect drainage. Compare sections from the same inputs when interpreting changes across revisions.

## Controlled studies

Run `scripts/science --v2 study --revision "$(git rev-parse --short HEAD)" --seeds 7 42 73 --samples 12 --out .artifacts/science/study`. The design seed controls Latin hypercube sampling only. Each formation uses the same design points. Adjust the intervals with `--hardness 0 1 --diffusion 0 .08 --incision-m 1 8`. Use a separate output directory and revision label for each comparison.

The JSON includes run settings, the mean and maximum height loss, relief, the strongest along-ridge wavelength and Spearman associations for each seed. Matched pairs vary hardness while holding incision and diffusion at their midpoints. The reported effect is mean loss on soft rock minus mean loss on hard rock. The first seed supplies a section and aligned loss panels. These are diagnostics for a constructed ridge.

From Python, call `docs.design.noise_lab.study.products(draft, xy, fidelity_m)` on a held candidate. Supply an ordered N by 2 array of metre coordinates and a fidelity in metres. The report includes the terrain profile, native temperature and annual rainfall samples, reach connectivity, and a profile along the longest continuous part of the original hydrology network. River elevations describe the effective ground under the path. An unavailable product returns `None`. A computed network with no lines reports zero reaches. The call neither invokes a generation step nor reads published assets.
