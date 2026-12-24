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

### Next: settlements, roads and Age-of-Discovery realization

Do not draw cultural territories from 425 coarse survey stations or pre-place proto-capitals
in M1. Next milestones place towns, ports, cities, roads, and sea lanes first on the full
high-resolution physical grid (140k+ dry cells), then populate them from M1's abstract roster:

- Major cities and ports host many/most reachable cosmopolitan and diaspora cultures.
- Most settled provinces and towns carry multi-cultural mixes (local affinity + ruling polity
  + merchant diasporas + historical substrates).
- Only `ISOLATIONIST` cultures hold compact single-culture heartlands.
- Road-building empires project administrative reach along engineered highways and sea lanes.
