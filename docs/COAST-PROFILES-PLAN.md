# Coast noise profiles: working plan

This is the working copy of the Sulion plan "Coast noise profiles: framework, integration
and 8–12 coast profiles", a branch of "Feature-conditioned noise profiles and morphological
distillation". The plan's contract and milestone acceptance live in Sulion. This file holds
findings, the taxonomy and the evidence. When the plan closes, the durable content moves to
`docs/process-noise.md`, a coast-profile document and an ADR, and this file is deleted.

## M0 survey: how coasts were made

This records the coasts that M0 measured. M2 and M3 replaced `Body.coast`, the jagged
outline, `refine_ring`, `CoastProfile` and `coastal_islands` with coast reaches shaped by
their forms; `docs/generation.md` describes the current mechanism.

**World scale.** `Continents::at_scale` → `growth::assemble`:

- A mesh flood grows each continent from a `Body` score field. The field combines limbs, a
  warp, a broad form and `Body.coast`. `Coast` ranks patches as jagged or smooth and adds
  fBm `detail` in metres.
- `outline` unions the front's cells and rounds them by buffering. When adaptive detail is
  active, `refine_jagged_outline` traces the signed coast distance plus `fine_shore_shift`
  on jagged reaches.
- `breakup::embayment` cuts one marine depression from walked lobes, and `breakup::rift`
  drifts blocks.
- `breakup::islands` places shelf chains and oceanic-island tracks.
- `growth::finish` does the final refinement.

**Region scale.** `Geology::continents` → `Continents::region`:

- The input is the parent's land in chart, the child `ScaleContext` and the parent's finest
  spacing in the frame.
- `refine_ring` subdivides and displaces with `CoastProfile::displacement` in the band
  [child finest, parent finest].
- `coastal_islands` adds skerry clusters or barrier islands by hand-set odds.
- Validity comes from `canonical`, `encroaches_neighbor` and border-anchored vertices.

**Coastal authorities after continents.**
`GeographyAmendments::land_before` composes the land each consumer sees:

- It starts from continents' land.
- It subtracts ice `drowned-ground` (fjord troughs and pressed-down lowland).
- It subtracts magic crafts' `WorldChange::Coast`.
- It adds ground that water left above the sea.
- Hydrology marks `delta` and `estuary` mouths at river reaches.
- Elevation drops the removed ground below sea level.

## Question 13: context available at each scale

| Scale | Readable when continents runs | Not readable |
| --- | --- | --- |
| World | The world frame, including latitude when the chart has geography; each mass's `LandOrigin` (continental, rifted with axis and opening, shelf chain, oceanic island with track); body limbs (arms, bridges, blocks); `CoastControls`; authored pins | Structure, landforms, terrain, climate, ice, hydrology, magic: all run later |
| Region | Everything above, plus the parent's `Geology`: land (and reach records once persisted), rock (provinces with `crust` and structural `bearing`, corridors), landforms, terrain (heights near the coast) | The parent's climate, ice, hydrology and magic are not passed today. The parent map holds them, so they can be wired in when a profile's cause needs them (M3/M5) |

**Decision.** At world scale, a reach's form is weighed from causes continents already
holds:

- **Latitude:** the cold of the last great cold, which ice also uses for relict glaciation,
  so fjord and skerry reaches and later ice troughs share one cause.
- **Margin origin:** a rifted margin gives cliffed or drowned-ridge reaches; a shelf chain
  gives skerry or barrier reaches; an oceanic island gives reef reaches.
- **Body form:** an arm or a block.
- **Authored favour.**

At region scale, sub-reaches are weighed from the parent reach's child-form weights,
re-conditioned by the parent's rock bearing and crust and by relief near the coast. Each
reach records the causes that weighed it.

## Question 14: which coast a profile shapes

A profile shapes **continents' land**, the base outline. Ice keeps its troughs, and it
drowns ground on that outline. In a fjord reach, the profile supplies the incised,
branching outline and outer skerry belt that glacial valleys leave. Ice's own `drowned-ground`
then deepens and extends troughs where its mesh finds them. M3 aligns the two: ice troughs
favour the reach's incisions, and both read the same cold-latitude cause. Delta mouths stay
with hydrology. Deltas are therefore not a coast profile; a river mouth on any reach becomes
a delta or estuary under hydrology's rule.

## Taxonomy

Sources opened 2026-12-13: Wikipedia — Fjord, Ria, Concordant coastline, Submergent
coastline, Emergent coastline, Barrier island, Strandflat, Skerry, River delta, Atoll,
Fringing reef, Coast, Coastal geography. The headland-and-bay page was unavailable, so the
discordant coast rests on the Coast and Coastal geography text. The lore source is
`docs/lore/magic.md`, "How the seven touch".

The axes are submergent/emergent, concordant/discordant (structure parallel or across the
coast), depositional/erosional, and wave/tide energy. The tidal ranges are microtidal
under 2 m, mesotidal 2–4 m and macrotidal over 4 m.

### Earth profiles

| Profile | Cause | World-scale look (whole coast, 10²–10³ km) | Regional look (one stretch, 10–50 km) | Finer forms | Reference |
| --- | --- | --- | --- | --- | --- |
| **Fjord** | Glacial troughs drowned; high latitude; hard rock, often fracture-guided | Extremely indented margin. Norway's coast is 29,000 km with fjords against 2,500 km without, about ×12. Broad sounds, big islands and an outer skerry belt | Long, narrow troughs at high angle to the coast, tens to 200 km long. Branches are shallower and side valleys hang. Steep walls; the mouth narrows over a sill | Skerry belt at the outlets; rocky bays inside | Sognefjord, Hardangerfjord, Milford Sound, Lynn Canal |
| **Skerry-strandflat** | Glacially scoured low platform, uplift | A broad low margin fringed by an archipelago belt 1–50 km wide, running along the coast for hundreds of km | "Thousands of island blocks" cut by crossing channels; rauks (residual hills) | Tombolos where land has risen | Bohuslän, Stockholm archipelago, Træna, Lofoten |
| **Ria** | Unglaciated river valleys drowned | A series of parallel funnel inlets separated by ridges | Dendritic, tree-like inlets inherited from drainage, wide for their river. Islands are drowned hilltops | Headland-bay coves on the ridge noses | Rías Baixas, Bantry Bay, Marlborough Sounds, Chesapeake |
| **Dalmatian** | Folded ridges parallel to the coast, submerged | A long, broadly straight coast shadowed by a parallel island belt | Long narrow islands and inlets parallel to the coast, separated by sounds | Coves where hard ridges are breached | Dalmatia; Haff-type lagoons behind spits on the Baltic |
| **Headland-and-bay** | Hard and soft rock across the coast; waves erode the soft | Crenulate coast with bays at a characteristic spacing | Curved bays between resistant headlands. Sediment fills bays while headlands are stripped; stacks and arches | Pocket coves, stacks | Cornwall, Brittany, Isle of Wight (Freshwater Bay) |
| **Barrier-lagoon** | Sand on a low-gradient shelf; wave-dominated; micro to mesotidal; trailing edge | A smooth, gently curving coast. Chains run for hundreds of km on about 13–15% of world coasts | Barrier islands of 20–180 km (Padre 182 km). Continuous under microtidal ranges, short with many inlets under mesotidal. Lagoons behind; drumstick islands at mixed energy | Tidal inlets, washover, spits | Padre Island, Outer Banks, Wadden Islands, Lido di Venezia |
| **Cliffed active margin** | Emergent or uplifting coast, high energy, short shore face | A long, smooth, nearly straight margin with few deep bays | Steep cliff line with small pocket coves; raised terraces; stacks | Coves, stacks | Big Sur, Pacific margins |
| **Reef-fringed** | Tropical (about 30°S–30°N) volcanic islands; reef growth against subsidence | Islands ringed by reef; atolls in chains along hotspot tracks | Reef flat and rim offshore of the beach, a lagoon behind, motu islets on the rim; atoll rings with passes | Motu, passes | Ningaloo (fringing, 260 km), Kiritimati, Maldives atolls |

### Fantastical profiles

These are grounded in the lore's meetings and in exaggerated realism. The cause is
recorded, and each form must be a coherent structure in its own right, not a rescaled
Earth form.

| Profile | Cause | World-scale look | Regional look | Finer forms |
| --- | --- | --- | --- | --- |
| **Steam-fractured** | Fire stone meets Pressure water: "steam fractures and a broken coast" | A coast shattered along two or three fracture families into angular, fractal embayments and block archipelagos | Polygonal fracture-bounded blocks; channels following the fracture families with ragged walls; blast pits | Vent coves, stacks |
| **Breached** | Aurora ice meets Pressure water: "breached coast" | A coast of drowned bowls punched through the margin, enclosed seas joined to the ocean by narrow throats | Chains of rounded breach basins linked by narrow gaps, ice-pushed rims | Rim islets, throats |
| **Crystalline** | A crystalline cleavage crust (exaggerated realism) | A faceted coast whose bays and capes repeat two or three cleavage angles at every scale | Prismatic headlands, stepped embayments, needle islets aligned to cleavage | Facet coves |

That makes **11 profiles**: 8 Earth and 3 fantastical. Deltas are excluded and stay with
hydrology (question 14).

## Evidence log

### M0: teachers against current V2 (2026-12-13)

**Inputs.**

- Teachers: `scripts/coast-teachers.py`.
  - Whole-coast windows of about 600–900 km come from Natural Earth 10 m land.
  - Regional windows of about 50 km come from OSM coastline.
  - The 8 Earth types are listed in the taxonomy, each at both extents.
- Current V2: landmass polygons of the published maps on the local atlas, exported
  read-only and converted with `--generated`.
  - Worlds: `climate-world`, `phase2-world`, each 6000 × 3000 km.
  - Regions: `climate-country` (900 km), `climate-province` (180 km), `volcano-province`
    (225 km).
- Measurement: `cargo run --release -p atlas-chance --example coast_descriptors`, then
  `scripts/coast-gallery.py`.
  - Region rulers run from 125 m to 16 km; world rulers from 2 km to 256 km.
  - Sheets are in `.artifacts/coast-gallery/`: `descriptors-{region,world}.png`,
    `shores-{region,world}.png` and `bodies-*.txt`.

**Hypothesis 16 (current V2 coasts share one organisation family): supported.**

- **Regional scale:**
  - At rulers under 1 km, V2 coasts have Richardson dimension 1.00–1.10 and persistence
    0.95–0.98. Every real type is at 1.15–1.75 and 0.6–0.9, except the cliffed coast (1.0–1.06).
  - V2 has 0–0.05 inlets and 0–0.05 capes per km in every band. Real coasts have 0.5–5 inlets
    and 0.4–4.6 capes per km under 1 km.
  - V2 bodies are few and large. Islands run about 0.02–0.04 per km against 0.2–9.7 for real
    coasts, with ln-area 11–16 against 5–10.
  - V2 regional coasts read as smooth curves with rare large blobs. The only V2 coast that
    resembles a real type is the cliffed coast, and only by being smooth.
- **World scale:**
  - Dimension for both V2 worlds is flat at 1.07–1.33 across all rulers. Persistence falls
    smoothly from 0.9 to 0.55.
  - Alignment stays at 0.06–0.2 at every ruler for both harmonics.
  - Nesting, inlets and capes all trace one curve shared by both worlds. Each real type
    departs from it in its own way.

**Hypothesis 21 (types differ in how organisation changes across scale): supported qualitatively.**
No single number was fitted. The cross-scale signatures seen:

- **Dalmatian:** axial alignment rises steadily with ruler, regionally from 0.4 at 125 m to
  0.8 at 16 km and at world extent from 0.45 to 0.98. Four-fold alignment rises to 0.9.
- **Fjord:** nesting rises with scale (0.75 → 1.3 regional), and regional dimension peaks at
  4 km (1.7).
- **Skerry:** the highest fine-scale dimension (1.36–2.8). Inlets and capes per km are 4–5
  under 0.5 km, falling sharply by 2 km.
- **Cliffed:** dimension stays at 1.0 at every regional ruler. Persistence is the highest (0.87–0.96),
  and axial alignment is high and rising (0.55 → 0.87).
- **Barrier:** a spike of inlets at 2 km (tidal inlets between barrier islands). Islands are
  elongated (2.3 regional, 4.9 world) and shore-parallel (0.69 at world extent).
- **Headland-bay:** many capes under 1 km (3.1/km at 125 m). World-extent inlets peak at
  8 km (0.13/km), the bay spacing.
- **Ria:** inlet aspect and nesting rise mid-scale. A single world course without islands.
- **Reef:** rings only. Persistence collapses at 2–4 km because of the ring curvature of the
  atoll rim.

Limits:

- One window per type per extent, so within-type spread is not yet measured.
- The barrier regional window holds one wrongly joined OSM course, a long straight connector.
- `volcano-province` holds a rectangular edge inside its land. It looks like a region
  footprint in the V2 output itself and is noted for M3, not chased here.
