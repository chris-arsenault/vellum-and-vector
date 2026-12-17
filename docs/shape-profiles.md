# Shape profiles

A shape profile gives an edge, such as a coast or a plateau rim, the organisation its kind
shows at every length: a fjord coast's long branching troughs, a canyon-cut scarp's
narrowing canyons, a lava plateau's rounded lobes. [ADR 0032](adr/0032-shape-profiles-generic-shaper-and-feature-catalogues.md)
records the decision. This document describes the workflow, the tools and the form
catalogues.

## The parts

- **The shaper and the descriptors** (`atlas_chance::profile`) are generic. A `Character`
  holds roughness, inlets, capes, detached bodies and variation. Each figure is a
  `ScaleCurve` over physical length. `shape` shapes lines inside a band of lengths, and
  `describe` measures lines per ruler length. [The process sampling guide](process-noise.md#profiles-shaping-a-line-by-its-organisation-across-scales)
  describes each part.
- **Figures** (`atlas-chance/src/figures.rs`) are the named curves a catalogue item
  writes its character in. An item implements `Figured`, which turns its figures into a
  `Character` at a given strength.
- **A form catalogue** belongs to the process that owns the edge (ADR 0027). Each item holds
  its figures, the causes that favour it, and its teachers. The process draws a form per
  stretch of edge from those causes and passes the forms' characters to `shape`.

## Workflow for a new feature

1. **Taxonomy.** List the kinds of edge the feature has on Earth, and the kinds its causes
   could make that Earth does not show. For each, write its cause, its look over the whole
   feature and over one region, and the finer forms it holds.
2. **Catalogue.** Give each form a stable key and initial curves from the taxonomy.
   The lab reads the current forms from the shared catalogue. Follow
   [ADR 0035](adr/0035-generation-domain-ownership.md) for ownership. For a new
   profile family, connect its catalogue and native shape operation to the lab.
3. **Teachers.** For an earthly kind, take a real line at regional extent (about 50 km)
   and at whole-feature extent. For other kinds, model the physical cause with
   independent spatial operations in [teachers.py](design/noise_lab/profiles/teachers.py).
   Run `scripts/science --v2 profiles teach` to build the synthetic references.
4. **Descriptors.** Measure the teachers with `scripts/science --v2 profiles describe`
   at the rulers of each extent.
5. **Figures.** Fit the levels and slopes of the inlet, cape, roughness and body
   curves with `scripts/science --v2 profiles fit`. Keep a fit only when it lowers the
   misfit and the curves remain plausible for that kind of edge.
6. **Integration.** Where the process makes the edge, draw a form for each stretch with
   `Chance::item` and shape the edge with `shape`, between the map's finest length and the
   longest length the process leaves unorganised. A refined map shapes the band below its
   parent's finest length, and only near its frame.
7. **Look.** `scripts/science --v2 profiles gallery` draws each form across seeds, at half
   and one and a half strength, with its grain turned and blended into a neighbour
   at each applicable extent.
   Then generate a world and a region on the local atlas and judge the result there.

## Tools

For Copperhead landforms follow the [Noise Lab calibration workflow](design/noise_lab/README.md#calibrate-a-landform-margin).
The default harness reads the Python profiles, packs them for the shared
shaper and measures each course with the native descriptor.

### V2 profiles

Run `make ENGINE=v2 science` once and after native changes. The Python lab manages references,
experiments, scoring and plots. The installed wheel supplies catalogue curves, chance,
polygon overlays, shaping, island placement and measurements. Each command has `--help`.

To build a synthetic gorge, measure it, fit it and inspect the current catalogue form,
run these commands from the repository root.

```bash
refs=.artifacts/coast-teachers
scripts/science --v2 profiles teach horseshoe-gorge
scripts/science --v2 profiles describe "$refs"
scripts/science --v2 profiles fit horseshoe-gorge
scripts/science --v2 profiles gallery horseshoe-gorge
scripts/science --v2 profiles plot "$refs/falls-descriptors.jsonl" --label falls
```

Omit the form names to build every synthetic reference or to fit all forms with complete
inputs. Use `--out DIR` to choose where a command writes files, and `--references DIR`
to point fitting or chain galleries at another reference directory.

| Command after `scripts/science --v2 profiles` | Inputs and results |
| --- | --- |
| `teach [forms…]` | Build synthetic teachers from their causes in `.artifacts/coast-teachers/`. |
| `earth [--only fjord ria]` | Cut real world and regional shores into the same directory. |
| `earth --generated MAP.geojsonl world` | Import local Polygon or MultiPolygon geometries in metres, one per line. Use `region` to remove the map frame. |
| `describe DIR` | Measure shore JSON files and write one descriptors JSONL file per extent beside them. Pass individual files to update only their profiles. |
| `earth --chains [--only hotspot]` | Cut whole island chains into `.artifacts/chain-teachers/`. |
| `fit [--chains] [forms…]` | Fit line profiles to descriptors or chain profiles to island rings. |
| `gallery [--chains] [forms…]` | Write current catalogue panels as JSON and render a contact sheet for each form. Chain sheets include their teachers. |
| `plot FILE.jsonl --label region` | Plot measured bands and tabulate detached bodies. Pass a list of shore JSON files instead to compare outlines. |
| `reroll REACHES.json FINEST COARSEST` | Time the full set and then change the longest reach's form, seed and blend, keeping nearby reaches as fences. |

Only `earth` without `--generated` fetches public data. It uses Natural Earth land
polygons and OpenStreetMap coastlines and reefs via Overpass. Keep the local extracts
under `.artifacts/`.

Measurements use doubling ruler lengths for each extent. Coasts and rims need both
`region` and `world`. Cascade brinks and gorges use `falls`, a 4 km course measured
from 8 m to 1 km. Use `--extent` for unlabelled files and `--rulers FINEST COARSEST`
for a custom range in metres. Fitting requires all the default bands.

Fits, galleries, plots and timing reports default to
`.artifacts/noise-lab/out/profiles/`. Each fit writes
`lines/FORM-fit.json` or `chains/FORM-fit.json` with the proposed knots, adjustments,
trial scores and per-measure comparisons. Each trial uses two common seeds. The
reported before and after scores use three seeds. The default is six sweeps for lines
and twelve for chains. Use `--sweeps N` for a shorter study. Fitting leaves the
production catalogue untouched.

Reroll input is a JSON array of reaches such as
`[{"form":"cliffed","course":[[0,0],[5000,0],[11000,550]]}]`.
Use the published coast form ID and coordinates in metres. `reroll.json` records
elapsed time including transfer through the wheel, point counts and fractions of
the full run.

## Coast forms

`atlas-chance/src/forms/coast_form.rs` holds the coast forms. Continents shapes every coast by them:
a world from its finest length up to two growth cells, and a refined region below its
parent's finest length. Continents runs before structure, relief, ice and the crafts, so a
world's reaches are weighed only from what it holds: the air of the last great cold at the
reach's latitude, the same cold ice reads for its relict troughs, and the margin the land
rose on (continental, rifted, shelf chain or oceanic island). A region's reaches take the
forms their parent reach names as children, weighed again by what the parent map holds:
how far its rock's grain runs along the shore, the relief behind the shore, and the
wonders its crafts work there. Each reach records the causes that weighed it, and is
published as a `coast-reach` line with its form, cause and parent reach.

Coast forms shape continents' land, the base outline. Ice drowns its troughs and pressed
ground on that outline, and crafts wear their coast changes into it, so a fjord reach's
incisions and ice's troughs share the cold that made both. River mouths stay with
hydrology.

Reference reaches for the Earth forms: Sognefjord, Hardangerfjord and Milford Sound;
Bohuslän, the Stockholm archipelago and Lofoten; the Rías Baixas, Bantry Bay and the
Marlborough Sounds; Dalmatia; Cornwall and Brittany; Big Sur; Padre Island, the Outer Banks
and the Wadden Islands; Ningaloo and the Maldives atolls.

Earth forms. Sources opened 2026-12-13: Wikipedia's Fjord, Ria, Concordant coastline,
Submergent and Emergent coastline, Barrier island, Strandflat, Skerry, Atoll, Fringing reef,
Coast and Coastal geography.

| Form | Cause | Whole coast | One region |
| --- | --- | --- | --- |
| Fjord | Glacial troughs drowned; high latitude, hard rock | Extremely indented, with broad sounds, big islands and an outer skerry belt | Long narrow troughs at a high angle to the coast, branching, with a sill at the mouth |
| Skerry-strandflat | A low platform scoured by ice and risen | A low margin fringed by an archipelago belt 1–50 km wide | Thousands of rocky islets cut by crossing channels |
| Ria | Unglaciated river valleys drowned | Parallel funnel inlets between ridges | Dendritic inlets inherited from drainage; drowned hilltops as islands |
| Dalmatian | Folded ridges along the coast, submerged | A long straight coast shadowed by a parallel island belt | Long narrow islands and sounds parallel to the coast |
| Headland-and-bay | Hard and soft rock across the coast, eroded by waves | Crenulate coast with bays at a spacing | Curved bays between resistant headlands; stacks |
| Cliffed | An emergent or uplifting high-energy margin | Long, smooth, nearly straight | A cliff line with small pocket coves |
| Barrier-lagoon | Sand on a low shelf under small tides | Smooth, gently curving, with island chains for hundreds of km | Barrier islands with tidal inlets and lagoons behind |
| Reef-fringed | Tropical volcanic islands, reef against subsidence | Islands ringed by reef; atolls along hotspot tracks | A reef rim offshore with islets, a lagoon behind, passes through it |

Wonder forms, made by the parent map's crafts (`docs/lore/magic.md`, "How the seven touch").
They appear only in refined regions, because a world's coasts are drawn before its crafts:

| Form | Cause | Whole coast | One region |
| --- | --- | --- | --- |
| Steam-fractured | Fire meets Pressure on a coast | A coast shattered along two or three fracture families | Fracture-bounded blocks, straight channels, blast pits |
| Breached | Aurora meets Pressure | Drowned bowls punched through the margin | Chains of round basins linked by narrow throats, rims of islets |
| Crystalline | Aurora's charged ice on the shore | A faceted coast repeating two cleavage angles at every length | Prismatic headlands, stepped bays, needle islets |

Deltas are not a coast form. Hydrology marks a river mouth as a delta or an estuary on any
reach.

## Rim forms

`landforms/rim_form.rs` holds the edges of plateaus and basins. Landforms grows a platform's
outline back from a core, which leaves it round below the growth's radius. Each platform
draws a rim form from its kind and relief, and the rim form shapes every length below that
radius. A refined region shapes the rim near its frame below its parent's finest length.
Elevation grades the platform by inward distance from the shaped outline, so canyons and
lobes appear in the terrain too.

| Form | Cause | Look |
| --- | --- | --- |
| Canyon-cut escarpment | Streams cutting headward into a high plateau | Long narrowing branching canyons, sharp spurs, a few buttes |
| Mesa-and-butte breakaway | A cap-rock scarp retreating unevenly | Broad amphitheatres and blunt promontories, mesas standing apart |
| Lobate flow front | A lava plateau ending where its last flows stopped | Rounded lobes swollen at the tip, narrow re-entrants |
| Sag-basin rim | A basin sunk under its own load | A gently curving rim crossed by inflowing valleys |

All four teachers are synthetic. Their constructions follow these causes, and their
figures were written after the Colorado Plateau, Monument Valley, the Columbia River
basalts and the Paris basin.

## Chain forms

`atlas-chance/src/forms/chain_form.rs` holds the arrangements of island chains. A chain is a course
with islands laid along it, not an edge, so it uses two generic parts beside the shaper:
`atlas_chance::profile::lay` sets bodies along a course by a `Chain` (the form's island
figures, how evenly they are spaced, how their sizes spread and how they shrink along
the course), and `describe_chain` measures a set of bodies without its course: count,
spacing and its evenness in body lengths, bow, width, ring-ness, taper, size spread,
elongation and how far bodies lie along their neighbours.

Continents raises chains where islands rise (`continents/breakup.rs`): off a mainland's
shelf, and over plumes in open water. Each chain draws its form for its setting, the
cold of its latitude and its size. The form runs the course: off a shelf it follows the
shore or bows out to sea between its ends at a standoff; over a plume it runs off down
the plate's track or rings the plume. The shaper gives the course its wander below its
own length, the islands are laid along it, and each island's coast is then shaped by
the coast forms like any coast.

| Form | Cause | Arrangement |
| --- | --- | --- |
| Volcanic arc | Volcanoes behind a trench, off a margin that never rifted | A long line of islands bowed out to sea, standing off the mainland, with satellite islets |
| Hotspot track | A plume under a moving plate | A nearly straight line, the largest island at its head and each behind it smaller |
| Barrier chain | Sand heaped off a low shelf free of ice | Long thin islands end to end along the shore with narrow gaps |
| Atoll ring | A reef on a sunk volcano in a warm sea | A ring of small islets elongated along the reef, with passes |
| Drowned-coast archipelago | A hilly or ice-scoured coast drowned | A dense crowd of islands of every size hugging the shore |

Teachers are real: the Lesser Antilles and the Kuril Islands, the Hawaiian chain to Kure
and the Society Islands, the Frisian Islands and the Outer Banks, the Archipelago Sea and
the Mergui Archipelago from Natural Earth 10 m land, and Huvadhu and North Malé atolls
from OpenStreetMap. The fit holds a figure the teachers cannot speak to as written: the
taper of a form whose cause does not age its islands, and the bow and wander of a course
that follows its mainland's shore. Barrier islands keep their fitted lie along the shore
where later sweeps traded it for count.

No craft meeting makes a chain: the world's chains are raised before its crafts exist.

## Cascade forms

`hydrology/cascade_form.rs` holds the kinds of waterfall, cataract and rapids. A cascade is a
point on its river at most scales; where a map resolves it, it owns two lines. Hydrology
bows the brink across the channel, splits it at the channel's islands and lays the gorge as
a corridor along the river's course. Each cascade draws a form from its kind, drop, width
and rock competence. The form sets how far the brink bows, and shapes the brink below its
own length and the gorge walls below twice the gorge's width (`hydrology/cascade_lines.rs`).
The brink keeps the lip upstream on its left and its ends on the banks, and stays inside the
channel. The gorge walls keep the plateau on their left, so islets stand in the gorge as
holes. A cataract's steps draw their own forms, which their kind favours towards the stepped
cataract.

| Form | Cause | Brink | Gorge |
| --- | --- | --- | --- |
| Horseshoe | A hard cap over soft beds, undercut where the flow is deepest | A deep horseshoe with notches at its head; blocks broken on square joints | Straight walls, a rare broad alcove |
| Curtain | A wide river over a jointed lava flow | A nearly straight lip stepped on two joint sets, notched by narrow chutes | Walls notched and toothed between two joint sets, side slots |
| Stepped cataract | Bars of crystalline rock across the river | Ragged ribs and chutes at every length | Ragged bays and spurs, islets in the gorge |
| Ledge rapids | A low step in weak or thin-bedded rock | Nearly straight across, crowded with ribs and chutes at short lengths | Shallow and ragged; rarely cut |

All the teachers are synthetic. Their constructions follow these causes, and their figures
were written after Niagara's Horseshoe Falls and Gorge, Victoria Falls and the Batoka Gorge,
Iguazu, Shoshone Falls, the Nile cataracts, Khone Phapheng, the Lachine Rapids and the
fall-line rapids of the Potomac. Ledge rapids' gorge figures are written, not fitted.

## Edifice forms

`landforms/edifice_form.rs` holds the footprints of volcanoes. Volcanics draws an
edifice's footprint as an oval about its vent, or as the landform's own outline, round
below its lesser radius. Each footprint draws an edifice form from what erupted there, how
long the footprint is against its width, and how long ago the vent last erupted. The form
shapes every length below the lesser radius, down to the map's finest. The outline keeps
what stands on its left: the edifice, or for a summit crater or pit the ground around the
hollow. A pit's slump blocks become holes in its footprint, and an edifice's outliers
become parts of it. These footprints are the bodies volcanics records for its vents and
edifices. An authored edifice keeps its outline.

| Form | Cause | Look |
| --- | --- | --- |
| Lobate flow-fed shield | Fluid basalt flows spilling from a shield's rifts and summit | A fringe of long, wandering flow tongues lobed at their fronts, narrow re-entrants between |
| Radially gullied cone | A steep cone of lava, ash and lahars, worn by time | Narrowing gullies, low lahar fans at their mouths, debris-avalanche hummocks beyond |
| Collapse-scalloped rim | Ground collapsing into a caldera or pit, or an old flank sliding away | Arcuate scallops meeting at sharp spurs, slump blocks below the wall |
| Fissure row | An edifice fed along a fissure | A long outline beaded by ramparts, short flows across it, en-echelon segments along its trend |
| Breached scoria cone | A small cone of loose scoria at its angle of repose | A smooth round foot broken by a long lobed flow tongue |

All five teachers are synthetic. Their figures were written after the flow fields of Mauna
Loa, Kilauea and Piton de la Fournaise; Taranaki, Mayon, Fuji and Mount St Helens;
Kilauea's caldera, Crater Lake, Aso and El Hierro's landslide embayments; Laki, Eldgjá and
Krafla; and Parícutin, Sunset Crater and the Chaîne des Puys.

## Continent plans

Before a coast form touches a continental shore, a continental body (`CONTINENT_PLANS` in
`crates/atlas-chance/src/forms/body_form.rs`) chooses a macro body plan weighed
on area share, fragmentation and latitude, including compact craton, peninsular sea,
cordilleran ribbon, isthmus-linked blocks, or rifted archipelago. Both mainland coasts and
articulated offshore islands (`Islands`) are then shaped by `COAST_FORMS` across scales,
and satellite islets decompose by `CHAIN_FORMS`.

## Mountain and belt forms

An orogenic range, fold belt, fault-block range, upland dome, submarine spreading ridge, or
subduction trench (`MOUNTAIN_FORMS` in
`crates/atlas-generation-v2/src/landforms/mountain_form.rs`) is drawn from its structural
axis corridor or dome oval and shaped at every length below its half-width by a mountain
form weighed on belt kind, relief, compression, extension, bedding, and alpine cold. Its 3D
relief is evaluated inside that shaped footprint from `atlas-chance` spatial fields
(`Fractal`, `Gabor`, `Cellular`, and `Warp`).

| Form | Cause | Look |
| --- | --- | --- |
| Glaciated alpine massif | High or cold collision massif carved by valley and cirque glaciers | Deep amphitheatre cirques and trough mouths between sharp cusped arête spurs, bastion knolls beyond |
| Fluvially dissected cordillera | Temperate or humid collision spine cut by dendritic rivers | Deep branching V-valley re-entrants alternating with tapering lateral ridge spurs |
| Fault-block range | Extensional normal-fault horst block | Straight faceted triangular spur fronts along strike broken by narrow steep canyon notches |
| Fold-and-thrust belt | Compressional deformation of bedded sedimentary strata | Elongated strike-parallel plunging anticline noses, breached water gaps, and strike-aligned `Gabor` folds |
| Worn massif | Ancient eroded shield or crystalline dome | Broad rounded swells, gentle valley embayments, and isolated residual tor or monadnock outliers |
| Mid-ocean spreading ridge | Divergent submarine plate boundary | Segmented axial ridge flanks stepped by orthogonal transform-fault offsets |
| Subduction trench | Convergent submarine slab foredeep | Long arcuate abyssal depression with scalloped inner accretionary-prism slump embayments |

## Impact crater forms

Bolide impact scars (`CRATER_FORMS` in
`crates/atlas-generation-v2/src/landforms/crater_form.rs`, resolved by the `Impacts` family
with ancient cratonic shield crust preserving far higher crater survival than resurfaced
volcanic or active crust) shape their rim and ejecta or remnant-ring footprint below the
crater radius and evaluate 3D bowl, slump-terrace, central-peak, and ejecta relief from
`atlas-chance` spatial fields.

| Form | Cause | Look |
| --- | --- | --- |
| Fresh ejecta-blanketed crater | Young bowl crater with intact raised rim and ejecta apron | Crisp polygonal-scalloped rim, radial hummocky ejecta lobes, and secondary-crater outlier rings |
| Terraced complex crater | Large gravity-collapsed crater above the simple-to-complex threshold | Scalloped multi-arcuate slump-terrace walls around a flat melt floor and central rebound peak |
| Eroded astrobleme | Ancient deeply weathered cratonic impact structure | Breached discontinuous ring segments cut by radial drainage gaps, leaving arcuate outlier hills |
