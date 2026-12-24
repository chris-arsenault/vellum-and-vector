# Documentation

## Product and use

| Document                              | Contents                                                                                      |
| ------------------------------------- | --------------------------------------------------------------------------------------------- |
| [Product contract](product-spec.md)   | Required behavior: maps, generation, magic, society, regions, inspection and presentation     |
| [Using the atlas](using-the-atlas.md) | Map setup, the Generation sidebar, regions, appearance, views, sheets, saving and jobs        |
| [Magic lore](lore/magic.md)           | Character, practice, cost and lore of the seven magic systems; one page each in `lore/magic/` |
| [Lore pool](lore-pool/roll.py)        | Script and source pool for rolling adjacent lore for the magic systems                        |

## Current system

| Document                                                                              | Contents                                                                          |
| ------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| [Architecture](architecture.md)                                                       | Python services, native Rust libraries, storage and execution hosts               |
| [Generation](generation.md)                                                           | The current generator: design catalogues, the geology stage, libraries, checks    |
| [Python generation and native computation](design/generation-v2/python-generation.md) | Target architecture, scientific model ownership and native operations in V2       |
| [Generation design catalogues](design/generation-v2/)                                 | Processes, strategies and products of the current generator                       |
| [Design directions](design/generation-v2/directions.md)                               | How ecology and civilization processes are built: outcomes, chance, catalogues    |
| [City and street directions](design/generation-v2/city-and-street-directions.md)      | Outcome-oriented urban and street composition design and process guidance         |
| [Process sampling guide](process-noise.md)                                            | Chance, noise, conditioned fields, fractals and path algorithms                   |
| [Shape profiles](shape-profiles.md)                                                   | Coast and rim forms: the profile workflow, tools and catalogues                   |
| [Numerical collections](../crates/atlas-hpc/src/lib.rs)                               | Packed work buffers, queues, membership, grouping, ordering and benchmarks        |
| [Maps, authoring and platform](design/maps-authoring-and-platform.md)                 | Design notes on map kinds, authoring tools, the agent surface, viewer and storage |
| [Catalogue census](design/catalogue-census.md)                                        | Role, readers, dead facts and overlaps of every catalogue; deferred restructuring |
| [Development](development.md)                                                         | Setup, toolchains, checks and browser scenarios                                   |
| [Browser scenarios](../frontend/tests/README.md)                                      | Fixture maps, tags and rules for browser tests                                    |
| [Local atlas](local-atlas.md)                                                         | Python LAN service and client, PostGIS and the kept world                         |
| [Deployment](deployment.md)                                                           | CI, hosted API and worker, frontend hosting and the LAN package                   |
| [LAN backend](lan-backend.md)                                                         | Build, database roles, private HTTPS and persistent storage                       |
| [Architecture canvas](architecture/subsystems.arconis)                                | Source-linked Arconis diagrams on layers                                          |

## Decisions and change

| Document                                                        | Contents                                                                               |
| --------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| [Copperhead — Generation V3](design/copperhead.md)              | Operational and algorithmic parity with V2, shared designs and migration criteria      |
| [Biogeography in Copperhead](design/copperhead-biogeography.md) | How animals live, what makes them matter, what they do to the land and where none live |
| [Peoples and culture in Copperhead](design/copperhead-cultures.md) | Substantive pre-history DAG, emergent affinity, first-class faiths and non-geolocated roster |
| [Ecosystems in Copperhead](design/copperhead-ecosystems.md)     | How soil, biome and living cover are settled together, and how landscapes are placed   |
| [Architecture decisions](adr/README.md)                         | Every ADR with its status, date and what it governs                                    |
| [Backlog](backlog.md)                                           | Planned work that is not built                                                         |
| [Changelog](../CHANGELOG.md)                                    | Shipped behavior by version                                                            |

## Historical generator

The historical generator (`crates/atlas-generation`) and its documents have been removed
from the working tree. [ADR 0021](adr/0021-historical-generator-removed.md) names
reference commit `4ed62500` where the historical crate, guides, process catalogue, design
findings and full texts of ADRs 0004–0014 and 0018 are preserved.
