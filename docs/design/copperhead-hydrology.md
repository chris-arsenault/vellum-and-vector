# Copperhead hydrology proposal

Keep the two outcomes in the [existing process plan](../../python/src/atlas/generation/processes.py).
**Ice** supplies the worked bed, ice cover, deposits and sources of meltwater.
**Water** drains that bed, establishes standing and flowing water, and works
the ground along its network. Each returns the terrain the next process
will actually read. Water landforms belong to their causes. There is no
third pass to find them on the finished map.

## Implementation order

These are harness milestones within those two processes. Each should work
on a parent and a refinement before moving on.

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

## What can run first

Ice needs real forcing. [Planet](../../python/src/atlas/generation/copperhead/planet.py)
estimates air temperatures for geology. It cannot tell how much snow a
mountain receives or how exposed a bay is. V2 has temperature, moisture,
ocean circulation and world history upstream of ice.

Start in the harness with a real Copperhead geology result and explicit
fields for mean air temperature and seasonal range in °C, precipitation in
mm/year and marine exposure, plus past glacial cooling in °C. Sample these
through the same interface the upstream products will supply. Use supplied
source identity and potential for aurora associations where available.
Ice owns neither climate generation nor magic source placement. The
[product requirements](../product-spec.md) for Fire-driven basal melt
and Aurora charge transport belong with their eventual physical inputs.
An Aurora association alone does not implement those interactions.

This lets us exercise the complete ice process in isolation. Ordinary
world generation needs the upstream producers connected before we can
claim end-to-end hydrology. Keep the supplied cases in the harness.

## Ice design

### What owns what

Use [finished geology](../../python/src/atlas/generation/copperhead/processes/geology.py)
for the initial bed in metres, connected marine water, coast distance,
substrate, existing landforms and protected sites. Preserve V2's extent,
persistence, tongue reach, density, marine and shaping controls, exact
edge pins and directed downhill routes.

| Representation | Responsibility |
| --- | --- |
| Realized fields | Snow and ice margins, active cover, seasonal and perennial marine cover, relict extent, bed displacement and surface deposits. A cover change can occur without a bed change. |
| Flow graph | Sources, paths, joins, widths, incoming supply and terminal flux. It determines which tongue feeds which outlet. |
| One glacier family | Addressable caps and stems, smaller occurrences in suitable tracts and the parts of established bodies. Retain identity, parentage, location uncertainty and influence. |
| One glacier form catalogue | Carry over [the four V2 entries](../../crates/atlas-generation-v2/src/hydrology/glaciers.rs), their eligibility, weights, proportions, sections, work and decomposition. A cap dome comes from connected ice. Valley glaciers, cirques and terminal moraines respond to supply, history, slope and size. |

Keep balance and ablation as regime functions. Use existing substrate
properties and typed till and outwash amendments. A sea-ice label, a
deposit cell and a flow edge each have a direct representation already.

### 1. Establish where ice can persist

Preserve the [V2 ice calculations](../../crates/atlas-generation-v2/src/hydrology/ice.rs)
on area-bearing, jittered stations with neighbour links, masks and world
wrap. The mesh is temporary. Keep continuous margins so outlines can cross
between stations and a child can refine an edge.

* Present land ice uses a freezing reference of −3 + 8 × extent in °C.
  Summer adds seasonal range × (0.42 − 0.16 × persistence) to mean
  temperature. Convert precipitation to metres per year and multiply by
  the snow fraction (5 − mean temperature) / 12 bounded to [0, 1].
  Subtract 0.075 metres per year per positive degree of summer excess.
  Accumulation requires over 0.06 metres per year remaining and summer
  below the reference plus 4 °C. A flowing tongue can extend beyond it.
* Keep the old mountain test with its altitude, snowfall and summer
  requirements separate from the former sheet. The sheet shifts the
  freezing reference by past cooling and can scar dry lowlands. Preserve
  both histories where present ice covers old work.
* At sea, use the separate summer and winter margins with marine control
  and exposure. Give perennial cover precedence. Sea ice remains water.
* Classify connected land ice by physical area, retaining V2's 2,500 km²
  cap criterion. A crop of a known cap remains part of that cap.

### 2. Route supply and resolve bodies

Route present and former supply separately in descending bed order to
strictly lower neighbours. Start with annual balance times station area.
Subtract destination ablation using area, positive temperature excess and
tongue reach. Carry gross gathered supply for width and surviving supply
for onward flow. Retain the density and spacing response for recognizing
stems while smaller contributions still feed the trunk. The strongest
donor continues the trunk. Keep tributary joins explicit.

V2 builds feature records and then reconstructs family inputs from them.
Pass the established caps, stems, pins and inherited subjects directly to
the [shared resolver](../../python/src/atlas/generation/copperhead/families/resolution.py).
Claim their footprints once against suitable tract area in km². Localize
smaller occurrences from the remainder with the existing concentration,
spacing, uncertainty and settlement rules. A new active tongue needs a
source in the supply graph. Decompose established bodies into outlet
tongues, headwall cirques and moraines where the terrain supports them.
Keep historical troughs distinct from still-active stems.

### 3. Work the ground once

Keep the broad sheet response to accumulated area, slope and permeability,
including lowland scour, knobs, drumlins, steep dissection and flexure
from current and former loads. Retain [downslope transport](../../crates/atlas-generation-v2/src/hydrology/work.rs)
with free carriage under the sheet, slope-dependent capacity beyond it
and limited room to deposit till at the margin and outwash below it.

Use the routed axis and varying width for overdeepened U-shaped floors,
steep walls, hanging tributaries, cirques, lateral ridges and terminal
arcs. Respect shaping controls and protected peaks and valleys. Express
the fine trough as the difference between its target section and the
already worked broad bed. Apply that correction over its footprint through
[Surface](../../python/src/atlas/generation/copperhead/products/terrain.py).
Retain the net displacement for refinement and expose the resulting bed.

The [alpine profiles](../../python/src/atlas/generation/copperhead/catalogues/landforms/profiles.py)
and [coastal systems](../../python/src/atlas/generation/copperhead/catalogues/coastal_systems.py)
already supply glaciated terrain from Noise Lab. Use that relief and its
feature references as starting conditions. Reuse the shared path frame
and form operations for sections. A pre-existing sound or cirque alone
provides no evidence of current ice.

### 4. Hand off a usable bed and water sources

Allow ice to cut through sea level. Recompute marine connectivity through
opened troughs from known marine water, including inherited connections
outside the crop. A connected trough can become a fjord. An isolated
negative basin stays available for the lake solve. Sample displacement
independently of elevation sign. Refresh the affected coast, cover and
outlet classifications without rerunning geology's shoreline constraints.

Emit one inland melt source per actual active terminus with stem identity,
position and annual volume in m³/year. Water converts this to m³/s. A join,
crop crossing or former tongue supplies no separate melt. Marine discharge
belongs to the ocean. Reserve ice storage and sea-level exchange for the
world calculation. A child never moves global sea level.

One accounting decision belongs in slice 2. V2 computes runoff from
total station precipitation and then adds terminus melt. Keep retained
snow available as a field so we can compare that baseline with excluding
the water already routed through ice. Make any change to river discharge
explicit in the water comparison.

### 5. Refine a reach of ice

Refine the parent's geology first. Transfer the parent's ice displacement
over the refined geology with support-aware interpolation, then apply
only the finer difference. Carry deposits and cover as realized fields.
Select family members by influence, including bodies centred outside the
child. Preserve established controls and recompute local margins and paths.

For example, a crop may exclude both the cap and the glacier's toe.
Bring in the stem identity, direction, width and gross and surviving
external supply at the crossing. Add local accumulation and tributaries
once. Pass the remaining supply out. The crop gets a worked valley with
neither a new terminal moraine nor a melt source at its edge. A refinement
containing the toe instead gets the outlet even if the cap is off-screen.
Only the immediate parent is needed.

## Implementation boundaries and inspection

Python owns physical rules, controls, identities, classifications,
catalogue choices, family resolution and composition. Use array operations
and existing Rust chance, noise, forms, spatial and packed numerical
operations. If routing or transport needs a native loop, pass packed
neighbours, order, sources, losses and capacities into a reusable batch.
Keep glacier policy and callbacks out of Rust.

Start with the [existing ice cases](../../crates/atlas-generation-v2/src/hydrology/ice_tests.rs).
Compare wet and dry cold slopes, a warm former sheet, a tributary join,
and a coastal cut paired with an enclosed depression. Check the direction
of change in cover, valley depth, deposits and delivered water.

Then inspect a real alpine coast and child with verified ice and shoreline
in frame. Show the incoming bed, bare worked bed, signed height change,
cover, deposits, flow and outlets separately. Time ice alone on retained
inputs, separating routing, resolution and ground work. Compare with V2
on equivalent forcing and physical extent where possible. Report any
input differences. No full-world rebuild or UI work is needed for this
first inspection.
