# 0023 — Civilization stands on the country: peoples first, nearness by travel

- Status: Accepted
- Date: 2026-12-03

## Context

The first V2 civilization processes each sampled their own ground. Settlements were
drawn from a fixed grid of samples, so a world held five to sixteen of them whatever its
size; cultures were circles around a seat; realms were Voronoi cells cut by a buffer;
ways were straight chords between neighbours; regional places were picked by chance.
Climate, biomes, species and most of the crafts never reached them, and magic entered
only as a generic bonus to crafts. None of it read as a world a game master could use.

Civilization needs the same ground every earlier process stands on, a way to measure
how near two places are that respects mountains, rivers, seas and doors, and peoples
whose ways decide how they settle, farm, trade and rule before any town is placed.

## Decision

**Civilization stands on ecology's stations.** A country (`civilization/country.rs`)
reads each station's soil, air, biome, cover, river, ice, resources and craft landscapes
once per process, with what its ground supports for each way of living, and one travel
graph whose links cost what crossing them costs (after ORBIS: road against river and
sea, Tobler's grade, ground that slows walkers, crossings, harbour transfers, Veil
doors). Every civilization owner measures nearness, reach, spacing and catchment in
travel cost on it.

**Peoples come first.** The cultures process runs before settlements and owns the one
identity model: an ancestry catalogue beside humans, a tree of language family, people
and regional tradition, ways on separate axes, faiths with their own spread, and one
evidence layer of the past in which expanding peoples overran their neighbours.
Settlements, working land, economy, realms and places read these ways. Ancestry,
people, language, faith and allegiance stay distinct facts.

**Places are neighbours through the country.** One search from every settlement divides
the country; places whose shares touch are joined by the cheapest way through. Trade,
rule and pilgrimage travel these links, and routes are the links' shared load laid on
the ground they cross.

## Alternatives considered

- **Keep per-process samples and straight-line distance.** Cheapest, and it is what
  produced fixed town counts, circles and chords.
- **Simulate history** (eras of growth, migration, wars). It would explain everything
  and was what the historical generator did; it cost far more and failed in ways
  recorded in `docs/design/people-and-refinement.md`. Outcomes are built directly, with
  bounded spreads where a front explains them.
- **A separate social-history owner before peoples.** The language families already
  hold the origins and first spread; one past layer within peoples covers overrun
  peoples, ruins and claims without another owner.

## Consequences

- Every civilization process reads the climate, biomes and craft landscapes it needs
  and declares them.
- The number of places follows land, people and spacing; a world holds hundreds.
- Refined maps read their parent's peoples, realms and places at each station, so
  identities and holdings carry down.
- Maps saved before this change no longer open.
