# Architecture

React and OpenLayers provide the TypeScript UI and map views. One Rust engine owns
configuration, generation, naming, publication and storage behavior. It runs as WASM in
a browser worker or natively on the LAN backend, with progress and cancellation. Both
modes publish self-contained GIS maps through the same facade. Viewing, inspection and
export read published GIS storage and work with private generation resources absent.

| Responsibility | Direction                                                                                         |
| -------------- | ------------------------------------------------------------------------------------------------- |
| Editor         | React, OpenLayers, geographic selection, refinement and inspection                                |
| Domain         | Rust spatial identity, constraints and operations; generated TypeScript contracts                 |
| Generation     | Rust generators on the chosen host that publish finished maps through one publication contract   |
| Storage        | Published GIS maps in SQLite or PostGIS; private generation inputs in a separate schema and store |

Every area has a geographic parent, footprint and coordinate frame. Features keep their
identity as finer representations are authored. Layer views compose the same geography.
Interior floors retain explicit spatial identity and located entrance connections.

The decisions behind this structure are in the [ADR index](adr/README.md):
[spatial model](adr/0001-spatial-authority.md),
[finished maps and execution hosts](adr/0015-finished-maps-and-execution-hosts.md),
[GIS-native storage](adr/0017-gis-native-storage-and-rust-native-data.md),
[real-scale maps](adr/0016-real-scale-maps.md), [authored maps](adr/0019-authored-maps.md)
and [current generation](adr/0020-current-generation-outcome-owning-processes.md).
Diagrams are in the [architecture canvas](architecture/subsystems.arconis).

## Components

| Component                    | Owns                                                                               |
| ---------------------------- | ---------------------------------------------------------------------------------- |
| `crates/atlas-map`           | The finished-map contract: published-map values and spatial contracts              |
| `crates/atlas-gis`           | GEOS/SQLite and PostgreSQL/PostGIS storage and queries, independent of generation  |
| `crates/atlas-publication`   | Feature records, the kind catalogue, the raster writer and lineage                 |
| `crates/atlas-generation-v2` | The current generator: world, regional and local geology, adaptive terrain samples |
| `crates/atlas-chance`        | Chance and noise                                                                   |
| `crates/atlas-hpc`           | Packed collections and reusable numerical work buffers                             |
| `crates/atlas-materials`     | Rock, crust, deposit and soil catalogues: each kind's facts and functions          |
| `crates/atlas-generation`    | The historical generator                                                           |
| `crates/atlas-names`         | Naming                                                                             |
| `crates/atlas-host`          | Application composition and job lifecycles for both hosts, and the MCP server      |
| `packages/map`               | Map contracts for the frontend, generated from Rust                                |
| `packages/atlas-context`     | Generation service contracts and the architecture suite                            |
| `packages/transport`         | Local and remote GIS and generation facades                                        |
| `packages/engine`            | The WASM artifact and its browser binding                                          |
| `frontend/src`               | The editor, the browser workspace client and the generation worker                 |

The viewer and a generator are separate clients of storage. A generator's publication
step reads its numerical outputs and writes GIS layers and rasters through
`atlas-publication`; the viewer reads those layers through the data-storage facade.
Computational TypeScript values are generated from Rust with `make contracts`.

## Execution hosts

Both hosts link GEOS and SQLite directly. Browser workers mount OPFS at `/atlas`; Rust
reads and writes its separate map and generation stores through WasmFS. Browser hosting
requires cross-origin isolation headers for the filesystem worker. The LAN backend runs
the same engine natively against PostGIS; see the [LAN guide](lan-backend.md).

A job reports progress and can be cancelled. It keeps one checkpoint at completed
boundaries and resumes from it on request. Cancellation discards unpublished output.
Refinement creates an independent child from captured parent context; later parent
changes leave existing children intact.
