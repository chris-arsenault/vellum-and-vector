# Documentation

## Product and use

| Document                              | Contents                                                                                      |
| ------------------------------------- | --------------------------------------------------------------------------------------------- |
| [Product contract](product-spec.md)   | Required behavior: maps, generation, magic, society, regions, inspection and presentation     |
| [Using the atlas](using-the-atlas.md) | Map setup, the Generation sidebar, regions, appearance, views, sheets, saving and jobs        |
| [Magic lore](lore/magic.md)           | Character, practice, cost and lore of the seven magic systems; one page each in `lore/magic/` |
| [Lore pool](lore-pool/roll.py)        | Script and source pool for rolling adjacent lore for the magic systems                        |

## Current system

| Document                                                              | Contents                                                                          |
| --------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| [Architecture](architecture.md)                                       | Components, storage and execution hosts                                           |
| [Generation](generation.md)                                           | The current generator: design catalogues, the geology stage, libraries, checks    |
| [Generation design catalogues](design/generation-v2/)                 | Processes, strategies and products of the current generator                       |
| [Design directions](design/generation-v2/directions.md)               | How ecology and civilization processes are built: outcomes, chance, catalogues    |
| [Process sampling guide](process-noise.md)                            | Chance, noise, conditioned fields, fractals and path algorithms                   |
| [Numerical collections](../crates/atlas-hpc/src/lib.rs)               | Packed work buffers, queues, membership, grouping, ordering and benchmarks        |
| [Maps, authoring and platform](design/maps-authoring-and-platform.md) | Design notes on map kinds, authoring tools, the agent surface, viewer and storage |
| [Development](development.md)                                         | Setup, toolchains, checks and browser scenarios                                   |
| [Browser scenarios](../frontend/tests/README.md)                      | Fixture maps, tags and rules for browser tests                                    |
| [Local atlas](local-atlas.md)                                         | Native server, database and kept world for checks that need a generated map       |
| [Deployment](deployment.md)                                           | CI, public frontend hosting and the LAN package                                   |
| [LAN backend](lan-backend.md)                                         | Build, database roles, private HTTPS and persistent storage                       |
| [Architecture canvas](architecture/subsystems.arconis)                | Source-linked Arconis diagrams on layers                                          |

## Decisions and change

| Document                                | Contents                                            |
| --------------------------------------- | --------------------------------------------------- |
| [Architecture decisions](adr/README.md) | Every ADR with its status, date and what it governs |
| [Backlog](backlog.md)                   | Planned work that is not built                      |
| [Changelog](../CHANGELOG.md)            | Shipped behavior by version                         |

## Historical generator

These describe `crates/atlas-generation`, opened from **Historical generation** in the
app. [ADR 0021](adr/0021-historical-generator-removed.md) records the pending retirement
and gives the reference commit for the historical implementation and its decisions.

| Document                                                              | Contents                                                                            |
| --------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| [Historical generation workflows](generation-workflows.md)            | Setup wizard, refinement, publication, working state, process contract, epochs      |
| [Generation modules](generation-modules.md)                           | Feature modules, recipes, process contracts, validity ledger and publication        |
| [Process contracts](design/process-contracts/README.md)               | Process requirements, map-scale strategies, society decisions and district types    |
| [Materials and processes](../MATERIALS-AND-PROCESSES-ARCHITECTURE.md) | Method for analysing interactions between materials and processes                   |
| [Generation findings](design/generation-findings.md)                  | Land, water, coasts, climate, places and real-scale ground: defects and designs     |
| [People and refinement](design/people-and-refinement.md)              | Society, towns as population, roads, people on refined maps, child and parent maps  |
| [Settlements and cities](design/settlements-and-cities.md)            | City and Street maps, districts, walls, the town model and its place families       |
| [Settlement feedback design](settlement-feedback-design.md)           | How established places shape settlement growth                                      |
| [Neighborhood effects](settlement-neighborhood-effects-spec.md)       | Resources and verbs through which a place affects its neighbors                     |
| [Founding templates](settlement-template-design.md)                   | Fourteen founding templates and how they pair with major works                      |
| [Major works](settlement-major-works.md)                              | Major-work types and possible instances                                             |
| [Settlement clearing study](design/settlement-clearing-study.md)      | Study of per-pass allocation of goods, shifts and services, with its example script |
| [How settlements grow](settlement-growth-research.md)                 | Research note on settlement growth                                                  |
| [Settlement lore research](settlement-lore-research.md)               | What the seven magic systems permit a settlement to do                              |
| [Settlement reference research](settlement-reference-research.md)     | Fantasy cities, cards and wonders as design references                              |
| [Rust and TypeScript comparison](RUST-TYPESCRIPT-BENCHMARK.md)        | Timing comparison of the historical generator in native Rust and TypeScript         |
