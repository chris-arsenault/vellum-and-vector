# Documentation

| Document                                                              | Contents                                                                                                             |
| --------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| [Product contract](product-spec.md)                                   | Required behavior: maps, generation, magic, society, regions, inspection and presentation                            |
| [Materials and processes](../MATERIALS-AND-PROCESSES-ARCHITECTURE.md) | Working design for materials and processes, and the method for analysing interactions across the system              |
| [Generation workflows](generation-workflows.md)                       | V2 geology setup, viewer controls, refinement and catalogs, followed by historical generation workflows              |
| [Process sampling guide](process-noise.md)                            | Chance, noise, conditioned fields, fractals and path algorithms                                                      |
| [Numerical collections](../crates/atlas-hpc/src/lib.rs)                | Packed work buffers, queues, membership, grouping, ordering and workload benchmarks                                  |
| [Generation modules](generation-modules.md)                           | Feature modules, recipes, process contracts, validity ledger and publication                                         |
| [Historical process contracts](design/process-contracts/README.md)      | V1 process requirements, map-scale strategies, society review decisions and module scopes                            |
| [LAN backend](lan-backend.md)                                         | Build, database roles, private HTTPS and persistent storage                                                          |
| [Local atlas](local-atlas.md)                                         | Native server, database and kept verification world for development checks that need a generated map                 |
| [Architecture canvas](architecture/subsystems.arconis)                | Source-linked Arconis diagrams on layers: platform, jobs, wizard, epochs, people, questions, ground, regions, schema |
| [Backlog](backlog.md)                                                 | Open product and generation work                                                                                     |
| [Generation findings](design/generation-findings.md)                  | Land, water, coasts, climate, places and real-scale ground: what a map must show, causes of defects, unbuilt designs |
| [People and refinement](design/people-and-refinement.md)              | People and society, towns as population, roads, people on refined maps, child and parent maps, process declaration   |
| [Settlements and cities](design/settlements-and-cities.md)            | City and Street maps, districts, walls, the town model and its catalogue of place families                           |
| [Maps, authoring and platform](design/maps-authoring-and-platform.md) | Real-scale map kinds, authoring tools, authored maps, the agent surface, viewer, surface raster, storage and CI      |
| [Magic lore](lore/magic.md)                                           | Character, practice, cost and lore of the seven magic systems; one page per system in `lore/magic/`                  |
| [Lore pool](lore-pool/roll.py)                                        | Script and source pool for rolling adjacent lore for the magic systems                                               |

## Architecture decisions

| ADR                                                                  | Decision                                                                                                                  |
| -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| [0001](adr/0001-spatial-authority.md)                                | One spatial model for progressive world authoring                                                                         |
| [0002](adr/0002-relational-spatial-storage.md)                       | Relational storage and Ahara integration (superseded by 0003)                                                             |
| [0003](adr/0003-frontend-session.md)                                 | Browser-only workspace: catalog, numerical coverage, worker and saves                                                     |
| [0004](adr/0004-coupling-through-each-systems-medium.md)             | Pillars couple through each system's own medium                                                                           |
| [0005](adr/0005-scale-contract.md)                                   | Realized, latent and absent; significance judged at each map's scale                                                      |
| [0006](adr/0006-landmarks-are-injected-causes.md)                    | Major landmarks are injected causes with a guaranteed signature                                                           |
| [0007](adr/0007-magic-systems-are-materials.md)                      | Magic systems are materials the world carries                                                                             |
| [0008](adr/0008-regional-refinement-is-conditioned-amplification.md) | Regional refinement is a bidirectional, multi-pass process on the one lattice                                             |
| [0009](adr/0009-named-entities-persist-and-cells-are-shares.md)      | Refinement resolves where and how big a named entity is, and never its existence                                          |
| [0010](adr/0010-processes-and-materials-meet-through-modes.md)       | Processes and materials meet through modes, down a cell's stack                                                           |
| [0011](adr/0011-processes-couple-through-keys-and-a-ledger.md)       | Land-shaping processes couple through declared keys, quantity kinds and one ledger; caps exist only for numerical reasons |
| [0012](adr/0012-people-live-on-the-lands-layers.md)                  | People are layers on the land read by classifiers; their magic breaks a rule through a shared question                    |
| [0013](adr/0013-plates-travel-far-apart-from-strength.md)            | Plates travel far, as a share of the map, and separately from each epoch's tectonic strength                              |
| [0014](adr/0014-water-is-a-column-and-a-lasting-network.md)          | Water is one owned column on every cell and a river network that lasts; processes are recorded transfers (in progress)    |
| [0015](adr/0015-finished-maps-and-execution-hosts.md)                | Finished maps and private generation schemas; pure browser or LAN backend execution                                       |
| [0016](adr/0016-real-scale-maps.md)                                  | Real-scale maps: hexes built from the shared triangles, generated land, GIS authoring on real scale only                  |
| [0017](adr/0017-gis-native-storage-and-rust-native-data.md)          | GIS-native map storage and Rust-native identities, records, capture, previews and town state                              |
| [0018](adr/0018-cities-refine-into-city-and-district-maps.md)        | Cities refine into city maps and organic district maps; city growth, walls, hot spots and templates at two levels         |
| [0019](adr/0019-authored-maps.md)                                    | Authored maps start blank; GIS is the authority; coasts decide land and sea; one command set for UI and MCP               |

Files named `*-PLAN.md` in this directory are working copies of open plans and
are deleted when their plan closes; see the
[documentation rules](../AGENTS.md#documentation).
