# Architecture

React and OpenLayers provide the TypeScript UI and map views. The LAN and hosted backends own
configuration, generation, naming, publication and storage. Both publish self-contained GIS maps through the same facade. Viewing, inspection and
export read published GIS storage and work with private generation resources absent.

| Responsibility | Direction                                                                                      |
| -------------- | ---------------------------------------------------------------------------------------------- |
| Editor         | React, OpenLayers, geographic selection, refinement and inspection                             |
| Domain         | Rust spatial identity, constraints and operations; generated TypeScript contracts              |
| Generation     | Python plans and publishes each batch. Rust computes the products through PyO3. |
| Storage        | PostGIS and assets on both hosts, separate generation packs      |

Every area has a geographic parent, footprint and coordinate frame. Features keep their
identity as finer representations are authored. Layer views compose the same geography.
Interior floors retain explicit spatial identity and located entrance connections.

The decisions behind this structure are in the [ADR index](adr/README.md):
[spatial model](adr/0001-spatial-authority.md),
[finished maps and execution hosts](adr/0015-finished-maps-and-execution-hosts.md),
[GIS-native storage](adr/0017-gis-native-storage-and-rust-native-data.md),
[real-scale maps](adr/0016-real-scale-maps.md), [authored maps](adr/0019-authored-maps.md),
[current generation](adr/0020-current-generation-outcome-owning-processes.md) and
[persistent generation containers](adr/0026-curated-persistent-generation-containers.md).
Diagrams are in the [architecture canvas](architecture/subsystems.arconis).

## Components

| Component                    | Owns                                                                               |
| ---------------------------- | ---------------------------------------------------------------------------------- |
| `crates/atlas-map`           | The finished-map contract: published-map values and spatial contracts              |
| `crates/atlas-spatial`       | GEOS, spatial indexes and geometry for editing                                    |
| `crates/atlas-raster`        | Decoding and sampling of published rasters                                        |
| `crates/atlas-catalogue`     | The catalogue contract every authored catalogue is declared in                     |
| `crates/atlas-publication`   | Feature records, the kind and layer catalogues, the raster writer and lineage      |
| `crates/atlas-generation-v2` | The current generator: world, regional and local geology, adaptive terrain samples |
| `crates/atlas-chance`        | Chance and noise                                                                   |
| `crates/atlas-hpc`           | Packed collections and reusable numerical work buffers                             |
| `crates/atlas-materials`     | Craft, commodity, rock, crust, deposit and soil catalogues                         |
| `crates/atlas-names`         | Naming                                                                             |
| `crates/atlas-host`          | Packed draft operations, catalogue functions and batch encoding                        |
| `python/src/atlas/generation` | Process catalogue, LAN candidates, private manifests, stage selection and worker   |
| `python/src/atlas/hosts`     | LAN, hosted API, job submission and MCP transports                                 |
| `python/src/atlas/gis`       | Published reads, authoring, PostGIS transactions and asset storage                 |
| `python/native`              | PyO3 bindings for geometry, editing, rasters, chance and packed computations       |
| `packages/map`               | Map and generation contracts generated from Python and Rust                 |
| `packages/atlas-context`     | Host context contracts and the architecture suite                                  |
| `packages/transport`         | HTTP GIS and context facades                                                       |
| `frontend/src`               | The editor and backend client                                                      |

The viewer and a generator are separate clients of storage. A generator's publication
step reads its numerical outputs and writes GIS layers and rasters through
`atlas-publication`; the viewer reads those layers through the data-storage facade.
Computational TypeScript values are generated from Rust and Python with `make contracts`.

## Native boundary

Both hosts import `atlas_native` from the same locked wheel. A LAN session keeps
draft handles between edits. A hosted invocation opens a new handle from the
last committed checkpoint. Python calls start, compute, vary and publish
separately. Rust returns compact planning inputs to the Python selectors and
executes their ordered operations with the GIL released. It resolves dependencies
against the revisions installed so far, including changes to the terrain.

`atlas.generation.publication` adapts the map reader and writer to each call.
The handle keeps only the pack reader for lazy data. Python sends individual
assets to disk or S3 and validates batches of layers, features and history before
writing them to PostGIS. GIS-only requests can run without the private store.

The [generation ownership table](generation.md#process-ownership) lists the
retained domain algorithms. `atlas-spatial` provides GEOS geometry and
`atlas-raster` decodes tiled rasters. The native GIS stores and fixture tools
remain available for Rust tests, supplied browser scenarios and local rendering.

## Catalogues

Every authored set of kinds is a `Catalogue` from `atlas-catalogue`
([ADR 0027](adr/0027-catalogue-contract.md)), declared in the crate that owns its
domain: materials and crafts in `atlas-materials`; processes, climate bands, the
bestiary, prominence, base voices and the civilization, urban and street catalogues in
`atlas-generation-v2`; feature kinds, landmarks, layers, view presets, map profiles and
hex sizes in `atlas-publication`; settlement sizes, street classes and building uses in
`atlas-map`; naming cultures in `atlas-names`. A catalogue authored in Rust is a static
table. One read from an embedded file (feature kinds and landmarks from
`catalogue.json`, cultures from `vocabulary.json`) is a lazily loaded static of the
same type. A closed key reads its item with `key.item()`; a text-keyed catalogue is
read with `get` or `find`. Draws over a catalogue go through `atlas-chance`.

An item's facts are named fields described by its JSON schema, which `schemars` derives
from the Rust declarations and their doc comments
([ADR 0028](adr/0028-catalogue-facts-and-draws-as-named-data.md)). `Catalogue::check`
rejects any number held by position. A weighed catalogue's draw is item data, a typed
record per catalogue such as `RiteDraw`, which its `Weighed` implementation interprets.
Its inputs are an owned `Inputs` value with a typical case.

`atlas-host` holds the one registry of every catalogue: `catalogues::catalogues()`
returns each as a `CatalogueListing` (id, name, about, group, key type name, item schema,
items and the inputs it is weighed by), and `catalogues::odds` weighs a catalogue for
inputs a reader sets. Both backends serve `POST /api/catalogues`. The frontend
reads it as `ContextServices.catalogues` on the Catalogues page. `make contracts` exports
the listing types to `packages/map`. The registry tests check every catalogue's contract,
that no two catalogues share an id or a key type name, and that every weighing takes
named inputs and gives odds.
The architecture suite rejects a free `*_spec` lookup or an unwrapped row scan in a
module that declares a catalogue.

## Execution hosts

The web client uses HTTP for both deployments. The LAN server uses PostGIS and
local files. On AWS the authenticated API uses PostGIS and private S3 storage.
Step Functions invokes the Python worker once per generation stage group.
Each request names the previous published revision. Python claims the attempt
and selects the next eligible group. The Python publisher commits the map head
and job progress together after checking ownership, status and attempt. See
[ADR 0033](adr/0033-server-execution.md).

Refinement creates an independent child from the parent's published geography and retained
checkpoint; later parent changes leave existing children intact.
