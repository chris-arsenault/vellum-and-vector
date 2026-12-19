# Architecture

The React and OpenLayers editor uses the same HTTP map operations on the
LAN and hosted deployments. Each backend keeps published maps separate from
private generation inputs. A viewer can inspect or export a published map
even when the generation inputs are unavailable.

| Responsibility | Implementation                                                                                                  |
| -------------- | --------------------------------------------------------------------------------------------------------------- |
| Editor         | TypeScript renders maps, manages interaction and calls the server.                                              |
| Application    | Python validates requests, handles HTTP and MCP, and manages jobs and edits.                                    |
| Generation     | Python selects processes and schedules batches. Rust executes the selected operations through PyO3.             |
| Publication    | Rust encodes generated features and rasters. Python validates batches, writes assets and commits revisions.     |
| Storage        | PostGIS holds map records. LAN files or private S3 objects hold published assets and separate generation packs. |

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
[ADR 0033](adr/0033-server-execution.md) defines the current execution hosts
and the division between Python, Rust and the editor.
Diagrams are in the [architecture canvas](architecture/subsystems.arconis).

## Components

| Component                     | Owns                                                                          |
| ----------------------------- | ----------------------------------------------------------------------------- |
| `crates/atlas-map`            | The finished-map contract: published-map values and spatial contracts         |
| `crates/atlas-spatial`        | GEOS, spatial indexes and geometry for editing                                |
| `crates/atlas-raster`         | Decoding and sampling of published rasters                                    |
| `crates/atlas-catalogue`      | The catalogue contract every authored catalogue is declared in                |
| `crates/atlas-publication`    | Feature records, the kind and layer catalogues, the raster writer and lineage |
| `crates/atlas-generation-v2`  | The V2 generator, kept for comparison. It is neither tested nor linted        |
| `crates/atlas-chance`         | Chance and noise                                                              |
| `crates/atlas-hpc`            | Packed collections and reusable numerical work buffers                        |
| `crates/atlas-materials`      | Craft, commodity, setting, deposit and soil catalogues, native bedrock inputs |
| `crates/atlas-names`          | Naming                                                                        |
| `python/src/atlas/generation` | Rock and crust, drafts, edits, schedules, manifests and publication           |
| `python/src/atlas/hosts`      | LAN, hosted API, job submission, the stage worker and MCP transports          |
| `python/src/atlas/maps`       | Descriptions of a published map: geometry, layers, features and revisions     |
| `python/src/atlas/gis`        | Published reads, authoring, PostGIS transactions and asset storage            |
| `python/native`               | PyO3 bindings for geometry, editing, rasters, chance and packed computations  |
| `packages/map`                | Map and generation contracts generated from Python and Rust                   |
| `packages/atlas-context`      | Host context contracts and the architecture suite                             |
| `packages/transport`          | HTTP GIS and context facades                                                  |
| `frontend/src`                | The editor and backend client                                                 |

## Map requests and edits

The editor uses the HTTP clients in `packages/transport`. The Python application
routes CBOR map commands to `atlas.gis` and serves published assets through
HTTP GET and HEAD, including byte ranges. The MCP adapters expose the same
map operations. The GIS package can use the native extension without importing
the host or generation packages.

For a vector edit, Python checks the map revision and supplies indexed feature queries
to the native geometry routines. Python applies the resulting changes in a
PostGIS transaction, stages asset writes and records undo history. Vector edits
and terrain patches have separate histories. Both authored maps and generated
maps use the same Python publisher.

Generated revisions carry the creating engine in
`map.revisions.generator_version`. Authored maps and building interiors leave
it null. The publisher checks that later revisions retain the same engine.
Map listings and descriptors expose this information as `generatorVersion`.
[Generator selection](generation.md#generator-selection) uses it to reopen
private checkpoints. The viewer reads published GIS layers independently of
the engine that produced them.

`make contracts` regenerates TypeScript from the owning schemas. Python supplies
catalogue requests and results, map read arguments, new-map requests and terrain
edits. Rust supplies published map values, vector editing types and geography.
See [development](development.md#python-backend) for the checks.

## Native boundary

The LAN workspace, hosted worker and stage harness share
`atlas.generation.drafts.Session`. Each V2 draft owns its schedule and one
`atlas_native.NativeDraft`. The LAN workspace associates visible candidates with
their drafts. A variation forks the handle so a failed edit leaves the original
candidate available. Closing a candidate releases the workspace's reference.
A hosted invocation opens a fresh handle from the last committed checkpoint.

Python resolves the parent revision, reads the map frame and supplies adopted
coasts in batches. It selects the stages to keep, the products to reroll and
where to resume computation. Rust returns compact planning inputs to the Python selectors and
executes their ordered operations with the GIL released. It resolves dependencies
against the revisions installed so far, including changes to the terrain.

Generation reopens and refines terrain from private native product packs. The
draft handle retains the pack reader for lazy data. Its published-map reads are
limited to the map frame and, for adoption, the authored land polygons.
Previews and published rasters are outputs. Raster inspection belongs to GIS.

`atlas.generation.ports` names what generation asks of published maps: the frame and
authored coasts it starts from, and one new revision to write. `atlas.gis.store` answers
with PostGIS and the asset store, and each host hands it to the session. Both sides
describe maps with the types of `atlas.maps`.

`atlas.generation.publication` receives typed batches over PyO3. Rust encodes
feature geometry and footprints once as binary WKB. Python validates the
metadata and the store writes features, ordered relations and samples to PostGIS with
binary COPY. Geometry never travels through a JSON document on this path.
Python writes the final display assets to disk or S3 and commits the map and
job state. If publication fails or loses the job guard, Python discards the
pending revision, its staged assets and its private manifest. After a successful
commit it promotes the private checkpoint and requests pack collection.
GIS-only requests can run without the private store.

The [generation ownership table](generation.md#process-ownership) lists the
retained domain algorithms. `atlas-spatial` provides GEOS geometry and
`atlas-raster` decodes tiled rasters. The [Python atlas harness](local-atlas.md)
publishes constructed maps through the GIS writer for editing tests and
[browser scenarios](../frontend/tests/README.md). It uses the native layer
catalogue, hex coverage and raster encoders in batches. The same reports read
published maps through HTTP on the LAN or directly through the GIS service
in disposable PostGIS.

## Catalogues

The [process catalogue](../python/src/atlas/generation/processes.py) is authored
in Python and [projected into Rust](development.md#process-catalogue).
[Rock and crust](../python/src/atlas/generation/materials/) use Pydantic models
for their facts, item schemas and physical rules. [The build](development.md#rock-and-crust)
exports the keys and computed values needed by native generation in stored key order.
[ADR 0035](adr/0035-generation-domain-ownership.md) defines how to separate
domain rules from the computations that consume them.

Native catalogues currently use `Catalogue` from `atlas-catalogue`
([ADR 0027](adr/0027-catalogue-contract.md)). The native tables live in five crates.

- `atlas-materials` exposes crafts, commodities, geological settings, deposits and soils.
- `atlas-generation-v2` exposes processes, climate bands, the bestiary, prominence,
  base voices and the civilization, urban and street catalogues.
- `atlas-publication` exposes feature kinds, landmarks, layers, view presets,
  map profiles and hex sizes.
- `atlas-map` exposes settlement sizes, street classes and building uses.
- `atlas-names` exposes naming cultures.

Rust stores these tables as statics. It loads feature kinds and landmarks from
the embedded `catalogue.json` and cultures from `vocabulary.json` on first use.
A closed key reads its item with `key.item()`. Text keys use `get` or `find`.
Draws over a catalogue go through `atlas-chance`.

An item's facts are named fields described by its JSON schema, which `schemars` derives
from the Rust declarations and their doc comments
([ADR 0028](adr/0028-catalogue-facts-and-draws-as-named-data.md)). `Catalogue::check`
rejects any number held by position. A weighed catalogue's draw is item data, a typed
record per catalogue such as `RiteDraw`, which its `Weighed` implementation interprets.
Its inputs are an owned `Inputs` value with a typical case.

[The native registry](../python/native/src/catalogues.rs) binds each shared Rust catalogue
once with its group and the input types it accepts. The same registration provides
item schemas, example inputs and access to the catalogue's weight function.
A V2 build adds that generator's own tables from `python/native/src/v2`.
[The Python service](../python/src/atlas/generation/catalogues.py) owns the request
and result types. It lists rock and crust directly, appends the native listings
and caches the combined definitions. It delegates odds requests to the native
weight functions. Both backends serve `POST /api/catalogues`. The frontend
reads it as `ContextServices.catalogues` on the Catalogues page. `make contracts` exports
the listing types to `packages/map`. The registry tests check every catalogue's contract,
that no two catalogues share an id or a key type name, and that every weighing takes
named inputs and gives odds.
The architecture suite rejects a free `*_spec` lookup or an unwrapped row scan in a
module that declares a catalogue.

## Execution hosts

The LAN editor sends interactive generation commands to `/api/maps/editing`.
The Python LAN service uses PostGIS and local files. On AWS the authenticated
API accepts generation requests at `POST /api/jobs` and uses PostGIS and
private S3 storage.
Step Functions invokes the Python worker once per generation stage group.
Each request names the previous published revision. Python claims the attempt
and selects the next eligible group. The Python publisher commits the map head
and job progress together after checking ownership, status and attempt. See
[ADR 0033](adr/0033-server-execution.md).

Refinement links each child map to its living `parent_map_id` resolved against `map.heads`
and `<parent_map_id>/head.avpk` ([ADR 0034](adr/0034-living-parent-boundary-and-multiscale-refinement.md)).
Advancing a parent map immediately unlocks dependent child stages; editing or regenerating
an upstream parent stage leaves existing children viewable from their own self-contained
packs. The child records which version of each parent product it was made from
(`parent_inputs`), the Generation sidebar names what has changed since, and a requested
refresh redraws what depends on it while preserving child-authored pins, locks, and controls.
Superseded revisions outside the active head plus 3 prior undo revisions are garbage-collected
in both PostGIS and `ByteStore`.
