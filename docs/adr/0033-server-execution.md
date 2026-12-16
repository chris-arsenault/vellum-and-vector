# 0033 — Server execution and a typed Python backend

Accepted 2026-12-15. This decision replaces the browser workspace, execution
and save model in [ADR 0003](0003-frontend-session.md), the host choices in
[ADR 0015](0015-finished-maps-and-execution-hosts.md) and the browser storage
adapters in [ADR 0017](0017-gis-native-storage-and-rust-native-data.md) and
[ADR 0026](0026-curated-persistent-generation-containers.md). The distinction
between published geography and private generation data still applies.

## Decision

The browser runs the React and OpenLayers editor. Generation, map storage
and editing run on the hosted service or the LAN server. The hosted service
keeps its existing sign-in, API key and account boundaries. The LAN service
keeps its existing network boundary. A connection failure is visible to the
user. It cannot start a local generator.

Both deployments use the same Python application and native Rust extension.
Python owns transport, request validation, PostGIS queries and transactions,
editing history, job coordination, process selection and publication.
[ADR 0035](0035-generation-domain-ownership.md) clarifies ownership of generation
rules and catalogues. Rust supplies spatial and numerical algorithms, packed
draft operations, naming and raster codecs. PyO3 exposes these operations through
`atlas_native`. The [architecture guide](../architecture.md#native-boundary)
describes the calls and the lifetime of a draft.

## Rationale

Running the generator in a browser required a WASM build and a second
storage implementation. Moving application code to Python while keeping
that mode would require a browser Python runtime or two implementations of
the same rules. A single server implementation lets the editor and MCP
clients use the same operations while Rust retains the computational work.

## Consequences

- Existing server maps keep their revisions and storage formats. Browser-only
  saves remain in their original profile. The editor no longer reads them
  and performs no automatic upload, conversion or deletion.
- PostGIS holds published map records. LAN files and private S3 objects
  hold the corresponding assets and separate generation packs. Viewing
  and export require only the published records and assets.
- The LAN process holds interactive candidates. Hosted workers resume at
  completed, published stage groups with retained inputs. A worker commits
  the map head and job progress in one transaction after checking ownership
  and the current attempt.
- Each client contract has one schema owner. Pydantic validates Python
  requests. The [development checks](../development.md#python-backend)
  enforce strict typing, native signatures and generated contract freshness.
  Browser and GIS integration tests use the Python service and disposable
  PostGIS.
