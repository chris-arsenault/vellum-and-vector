# Copperhead civilization

Working design for Sulion plan `eaff17ef-d0d8-4627-b9fd-d9a54e55bec5`.

| Milestone                                    | What it establishes                                                          |
| -------------------------------------------- | ---------------------------------------------------------------------------- |
| 1. Peoples and culture                       | Substantive pre-history producing the non-geolocated roster of cultures & faiths |
| 2. Settlements, ports and connections        | Cities, towns, harbors, roads and sea lanes placed on real high-res terrain  |
| 3. Realms and institutional geography        | Multi-cultural polities, empires extending reach along roads, contested zones |
| 4. Cultural & religious realization on map   | Age-of-Discovery population of cities, provinces, diasporas and isolated enclaves |
| 5. Cities and districts                      | How the people, faiths, magic and history of a place shape its urban layout  |
| 6. Local civilization and historical remains | How people use streets, buildings and the remains of older places            |

Wonders and Hazards stays a separate final survey. V2's city and district designs are kept.

## M1 · Peoples and culture (complete in domain space)

M1 runs substantive pre-history over the planet's sampled environments via a 9-stage per-era
DAG with correlated multi-octave noise, anisotropic graph-Laplacian memetic diffusion, pure
peoples with emergent habitat `Affinity` (no racial stat blocks), and first-class independent
`Faith` entities. Pre-history territories are wiped at the end of M1, handing downstream
stages a curated non-geolocated cast:

- **8 high-contrast Major Pillars** plus room-scaled minor offshoots, regional variations,
  and named historical substrates under clear root lineages.
- **Age-of-Discovery `PresenceRole`** (`cosmopolitan`, `regional`, `diaspora`, `isolationist`)
  and standout `hooks` per culture.
- **Cultural tendencies** (`Authority`, `War`, `Trade`) framed strictly as priors for later
  stages, not sovereign borders.
- Only `ISOLATIONIST` enclaves and authored pins retain a soft ancestral `HearthHint`.

Full mechanism: [Peoples and culture in Copperhead](design/copperhead-cultures.md).

## M2 · Settlements (complete)

M2 places world-scale settlements directly on the full high-resolution physical grid (`424 × 849`
+ discrete rivers, mouths, lakes, springs, resource deposits, Hallowed sanctuaries, Veil doors,
sheltered embayments, fertile basins, mountain saddles, and `Ecosystems.places` polygons):

- **UI-visible `settlementRoles` catalogue:** Declared with the repository's `Table` / `Weighing`
  primitive (`group="towns"` in `atlas.generation.catalogues`) with 9 extensible roles (`harbor`,
  `river-hub`, `market`, `oasis`, `spore-haven`, `mining`, `fortress`, `sanctuary`, `arcane-port`).
- **Continuous physics, zero hard caps:** Smooth logistic thermal/aridity/hinterland curves,
  logarithmic pre-rail transport catchments, uncapped heavy-tailed Zipf/Pareto populations with
  derived `SettlementTier`, and the `10,000` `urban_capable` City-vs-Street gate.
- **Hierarchical clustering & biome realization:** Hub-orbit satellite gravity (`parent_id`),
  land-checked pre-road corridors, warm desert oasis siting around arid lakes/rivers/springs, and
  exotic biome adaptation (`ecosystem` + `built_character` for ember/fog/mire mushroom forests and
  deserts).
- **Regionally coherent Age-of-Discovery population:** Spatial hearth gravity + two-pass
  parent-to-satellite cultural inheritance + continuous population/openness quarter thresholds
  and unique NameForge settlement names.

### Next: M3 · Roads and realms

Route real terrain-cost highways, riverways and sea lanes over M2's settlements and corridors, then
form multi-cultural polities and empires projecting administrative reach along roads and harbors
using M1's cultural governance/martial tendencies (`Authority`, `War`, `Trade`) and M2's regional
cultural coherence.
