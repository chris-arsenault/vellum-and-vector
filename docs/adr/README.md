# Architecture Decision Records

A tombstone is a record reduced to its title and a pointer to the commit that holds its
full text. [ADR 0021](0021-historical-generator-removed.md) names the commit for the
removed historical generator.

| #                                                                 | Title                                                                             | Status                                           | Date       | Governs              |
| ----------------------------------------------------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------ | ---------- | -------------------- |
| [0001](0001-spatial-authority.md)                                 | One spatial model for progressive world authoring                                 | Accepted; regional consistency rules superseded  | 2026-10-18 | Platform             |
| [0002](0002-relational-spatial-storage.md)                        | TypeScript generation, relational storage and Ahara integration                   | Superseded by ADR 0003 and 0015 (tombstone)      | 2026-10-18 | Platform             |
| [0003](0003-frontend-session.md)                                  | Build the atlas in the browser first                                              | Accepted; browser-only rule superseded by 0015   | 2026-10-18 | Platform             |
| [0004](0004-coupling-through-each-systems-medium.md)              | Couple the pillars through each system's own medium                               | Overtaken by events (tombstone)                  | 2026-10-24 | Removed generator    |
| [0005](0005-scale-contract.md)                                    | Realized, latent and absent: what each profile generates                          | Overtaken by events (tombstone)                  | 2026-10-24 | Removed generator    |
| [0006](0006-landmarks-are-injected-causes.md)                     | Major landmarks are sited by the generator as injected causes                     | Overtaken by events (tombstone)                  | 2026-10-26 | Removed generator    |
| [0007](0007-magic-systems-are-materials.md)                       | Magic systems are materials the world carries                                     | Overtaken by events (tombstone)                  | 2026-10-25 | Removed generator    |
| [0008](0008-regional-refinement-is-conditioned-amplification.md)  | Independent regional development through shared process owners                    | Overtaken by events (tombstone)                  | 2026-10-31 | Removed generator    |
| [0009](0009-named-entities-persist-and-cells-are-shares.md)       | Refinement resolves named entities; it does not review them                       | Overtaken by events (tombstone)                  | 2026-11-05 | Removed generator    |
| [0010](0010-processes-and-materials-meet-through-modes.md)        | Processes and materials meet through modes, down a cell's stack                   | Overtaken by events (tombstone)                  | 2026-11-06 | Removed generator    |
| [0011](0011-processes-couple-through-keys-and-a-ledger.md)        | Processes couple through shared questions and ground operations                   | Overtaken by events (tombstone)                  | 2026-11-07 | Removed generator    |
| [0012](0012-people-live-on-the-lands-layers.md)                   | People live on the land's layers, and their magic breaks a rule                   | Overtaken by events (tombstone)                  | 2026-11-11 | Removed generator    |
| [0013](0013-plates-travel-far-apart-from-strength.md)             | Plates travel far, apart from tectonic strength                                   | Overtaken by events (tombstone)                  | 2026-11-12 | Removed generator    |
| [0014](0014-water-is-a-column-and-a-lasting-network.md)           | Water is a column on every cell and a network that lasts                          | Overtaken by events (tombstone)                  | 2026-11-12 | Removed generator    |
| [0015](0015-finished-maps-and-execution-hosts.md)                 | Finished maps and two execution hosts                                             | Accepted                                         | 2026-11-13 | Platform             |
| [0016](0016-real-scale-maps.md)                                   | Real-scale maps: hexes from triangles, generated land, GIS authoring              | Accepted                                         | 2026-11-16 | Map kinds, authoring |
| [0017](0017-gis-native-storage-and-rust-native-data.md)           | GIS-native storage and Rust-native data                                           | Accepted                                         | 2026-11-19 | Platform             |
| [0018](0018-cities-refine-into-city-and-district-maps.md)         | Cities refine into city maps and district maps                                    | Overtaken by events (tombstone)                  | 2026-11-20 | Removed generator    |
| [0019](0019-authored-maps.md)                                     | Authored maps: blank ocean, GIS authority, one command set for UI and agents      | Accepted                                         | 2026-11-21 | Authoring            |
| [0020](0020-current-generation-outcome-owning-processes.md)       | Current generation: outcome-owning processes on revisioned products               | Accepted                                         | 2026-11-30 | Generation           |
| [0021](0021-historical-generator-removed.md)                      | The historical generator is removed and read from commit 4ed62500                 | Accepted                                         | 2026-12-01 | Generation           |
