# Agent Guide

Vellum & Vector is a web atlas for generating and authoring fictional worlds: a server engine behind a React and OpenLayers frontend.

Keep this file to critical rules and pointers. Product direction, architecture and
mechanisms live in the documents below.

## Read first

| Topic                                                       | Link                                                                                                                                                                                                        |
| ----------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Workspace overview and quickstart                           | [README.md](README.md)                                                                                                                                                                                      |
| Every document, current and historical                      | [docs/README.md](docs/README.md)                                                                                                                                                                            |
| Required product behavior                                   | [docs/product-spec.md](docs/product-spec.md)                                                                                                                                                                |
| Architecture: components, storage, hosts                    | [docs/architecture.md](docs/architecture.md)                                                                                                                                                                |
| Architecture decisions                                      | [docs/adr/README.md](docs/adr/README.md)                                                                                                                                                                    |
| Current generator: architecture                             | [ADR 0020](docs/adr/0020-current-generation-outcome-owning-processes.md)                                                                                                                                    |
| Current generator: stage, candidates, refinement            | [docs/generation.md](docs/generation.md)                                                                                                                                                                    |
| Generator design authority: processes, strategies, products | [docs/design/generation-v2/](docs/design/generation-v2/)                                                                                                                                                    |
| Features across map scales: families and the scale step     | [ADR 0031](docs/adr/0031-library-owned-scale-resolution.md), [docs/generation.md](docs/generation.md#features-across-map-scales)                                                                            |
| Chance, noise and sampling                                  | [docs/process-noise.md](docs/process-noise.md)                                                                                                                                                              |
| Packed numerical collections                                | [crates/atlas-hpc/src/lib.rs](crates/atlas-hpc/src/lib.rs)                                                                                                                                                  |
| Coordinates and spatial identity                            | [ADR 0001](docs/adr/0001-spatial-authority.md)                                                                                                                                                              |
| Finished maps, storage and execution hosts                  | [ADR 0015](docs/adr/0015-finished-maps-and-execution-hosts.md), [ADR 0017](docs/adr/0017-gis-native-storage-and-rust-native-data.md), [ADR 0026](docs/adr/0026-curated-persistent-generation-containers.md) |
| Real-scale maps, authored maps and the MCP command set      | [ADR 0016](docs/adr/0016-real-scale-maps.md), [ADR 0019](docs/adr/0019-authored-maps.md)                                                                                                                    |
| Setup, toolchains and checks                                | [docs/development.md](docs/development.md)                                                                                                                                                                  |
| Generated-map checks on the kept world                      | [docs/local-atlas.md](docs/local-atlas.md)                                                                                                                                                                  |
| Browser scenarios and fixtures                              | [frontend/tests/README.md](frontend/tests/README.md)                                                                                                                                                        |
| Deployment and the LAN backend                              | [docs/deployment.md](docs/deployment.md), [docs/lan-backend.md](docs/lan-backend.md)                                                                                                                        |
| Using the atlas                                             | [docs/using-the-atlas.md](docs/using-the-atlas.md)                                                                                                                                                          |
| Magic lore                                                  | [docs/lore/magic.md](docs/lore/magic.md)                                                                                                                                                                    |
| Architecture diagrams                                       | [docs/architecture/subsystems.arconis](docs/architecture/subsystems.arconis)                                                                                                                                |
| Backlog                                                     | [docs/backlog.md](docs/backlog.md)                                                                                                                                                                          |
| Changelog                                                   | [CHANGELOG.md](CHANGELOG.md)                                                                                                                                                                                |

## Critical rules

### Choosing Python or Rust

**Finish the science harness before resuming the production generation port.**
Consolidate the [shape workflow](docs/shape-profiles.md#tools) and dynamics
under `scripts/science`. Verify reference shapes, descriptors, fitting, galleries,
island chains, rerolls and dynamics through the Python entry point. Finish by
removing the `shape_forms`, `coast_descriptors` and `dynamics` Rust examples
and their Cargo invocations. Leave naming alone.

**Typed Python owns the domain model.** Decide by the work an operation does.
An existing Rust caller alone never justifies keeping a rule in Rust.
See [ADR 0035](docs/adr/0035-generation-domain-ownership.md).
Share one implementation across both servers and their editor and MCP clients.
TypeScript owns the UI, drawing and HTTP clients.

| When changing | Python owns | Rust owns |
| --- | --- | --- |
| Generation | Physical models, catalogue facts and functions, process rules, composition and scheduling | Batched numerical and spatial operations, packed buffers, chance and noise |
| GIS and editing | Permissions, revision checks, indexed PostGIS queries, transactions and undo | In-memory geometry, spatial indexes and computing edit results |
| Publication | Validating batches, writing assets and committing map and job state | Extracting features from native products and encoding rasters and packs |

- Keep catalogue facts, relationships and behavior together. Pass derived
  values to native code in batches. Use Pydantic and strict Pyright.
- A Python scheduler or binding alone leaves the domain port open. Trace the
  real callers, verify the replacement and delete the superseded path before
  moving on. When speed motivates a native implementation, measure the
  bottleneck and move just the expensive operation.
- Keep native kernels in their crates and use `python/native` for bindings.
  Expose a whole operation or batch through PyO3,
  update `python/native/atlas_native.pyi` and test it through its Python caller.
  Keep packed state in Rust. Avoid a language crossing per cell or feature.
- For example, select intersecting stored features in PostGIS from Python.
  To reshape them, pass the edit to the Rust geometry kernel and commit the
  result in Python. See [map requests and edits](docs/architecture.md#map-requests-and-edits).

### Generation

- Generation plans and controls live in `python/src/atlas/generation`. Native product algorithms live
  in `crates/atlas-generation-v2`. The design authority is the three
  catalogues in `docs/design/generation-v2/`; read rows with `sulion dataset read <path>`.
  Code, builds and tests never read them.
- The historical generator (`crates/atlas-generation`) is retired; [ADR 0021](docs/adr/0021-historical-generator-removed.md)
  names commit `4ed62500` for its code and full ADR texts. Take no requirement for current
  generation from it.
- Take every draw and noise value from `crates/atlas-chance`. The architecture suite
  rejects a generation file that draws for itself.
- Chance is deterministic from the seed and the map's lineage
  (`crates/atlas-publication/src/identity.rs`). The identity a map is stored under is
  random: it locates records and never keys a draw, a name or an order.
- A feature that must stay itself across map scales is a family of
  `crates/atlas-generation-v2/src/resolution`: add its row to `FAMILIES`, fill in `Family`
  and call `resolve`. Process code never scans terrain for finished features, tests the
  map's scale, or spends a budget itself. Other processes read such features through
  `Presences`.
- Numerical loops use the packed collections in `crates/atlas-hpc`.
- Do not introduce arbitrary hard caps, fixed floors, or scale-specific magic clamps in
  generation processes; derive dimensions, amplitudes, counts, and thresholds continuously
  from physical extent (`ScaleContext`) and domain parameters.
- In-memory geometry questions such as nearest, clipping, containment and distance go through the
  spatial contracts in `atlas-map`, implemented with GEOS and R-trees in `atlas-spatial`.

### Boundaries

- Keep HTTP, MCP, job coordination and storage adapters in `python/src/atlas`.
  `atlas.generation.drafts.Session` shares draft operations between the LAN workspace, hosted worker and harness.
- Viewing, inspection and export read published GIS storage only and work with
  generation resources absent.
- Python GIS, `atlas-map`, `atlas-spatial` and `atlas-raster` stay independent of generation and host code.
  Crate dependencies are an allow-list in
  `packages/atlas-context/src/rustFoundations.architecture.ts`.
- A map runs on the LAN or hosted backend. The browser only uses server APIs.
  See [ADR 0033](docs/adr/0033-server-execution.md) for the migration boundary.
- Read and write the current map and configuration formats only. A format change
  replaces the old format.
- Python and Rust contracts generate the TypeScript types. Run `make contracts` after changing one.

### Tests

- Routine tests are unit tests of functions, data structures and contracts on explicit
  inputs, and UI interaction tests.
- Prove a change to a generation process with a unit test that runs the real process on
  small constructed inputs in seconds and asserts a direction or a clear margin.
- Numerical accuracy is outside the product's goals. Leave out fingerprints, exact
  replay, byte comparison and closed-total checks.
- Judge generated geography on a real map from the local atlas, and reuse the kept world.
- Browser scenarios check UI behavior on supplied maps. Tag `@generation` or `@rendering`
  only when the scenario asserts that boundary.
- Match the check to the change: unit tests for an algorithm; browser scenarios for
  changed controls, rendering, editing or publication.
- Lint is a CI gate on every `.ts` file: complexity, function length and file length.
  Lint the touched directory before testing.

### Documentation

- Durable documents describe current mechanisms. Parameter values live in code, one
  labelled declaration per control.
- When code and a document disagree, delete the document's claim.
- A `docs/*-PLAN.md` file is the working copy of an open plan. Closing the plan moves its
  durable content into a durable document, an ADR or the backlog and deletes the file.
- A decision with real alternatives goes in a new ADR. An ADR that is superseded,
  overtaken by events or replaced becomes a tombstone: its title and one line naming
  what replaced it and the commit to read the full text at.
- Diagram items and their `// Arconis: <diagram>#item=<id>` source comments change
  together.

### Environment

- Local development needs no credentials. In Sulion, run a secret-backed command through
  `with-cred --`.

## Code map

| Path                                     | Purpose                                                               |
| ---------------------------------------- | --------------------------------------------------------------------- |
| `frontend/src`                           | React and OpenLayers editor, server workspace client                  |
| `frontend/tests`                         | Browser scenarios on supplied maps                                    |
| `packages/map`, `packages/atlas-context` | Map and generation contracts for the frontend                         |
| `packages/transport`                     | HTTP GIS and generation facades                           |
| `crates/atlas-generation-v2`             | Packed drafts, native product algorithms, adaptive terrain and feature extraction      |
| `crates/atlas-chance`                    | Chance, noise, fractals, branching and walks                          |
| `crates/atlas-hpc`                       | Packed collections and numerical work buffers                         |
| `crates/atlas-publication`               | Feature records, kind catalogue, raster writer, lineage               |
| `crates/atlas-map`                       | Published-map values and spatial contracts                            |
| `crates/atlas-spatial`                   | GEOS, spatial indexes and geometry for edits                          |
| `crates/atlas-raster`                    | Published raster decoding and sampling                               |
| `python/src/atlas`                       | HTTP, MCP, jobs, process plans, editing, publication and GIS                         |
| `python/native`                          | Typed Rust bindings for numerical and spatial kernels                 |
| `crates/atlas-names`                     | Name generation (PolyForm Noncommercial license)                      |
| `crates/atlas-materials`                 | Craft, commodity, rock, crust, deposit and soil catalogues            |
| `crates/atlas-catalogue`                 | The catalogue contract every authored catalogue is declared in        |
| `infrastructure/terraform`               | Frontend and serverless hosting                                       |

## Commands

| Command                                                     | Purpose                                                           |
| ----------------------------------------------------------- | ----------------------------------------------------------------- |
| `pnpm dev`                                                  | Frontend dev server                                               |
| `make ci`                                                   | Lint, format, typecheck, unit tests, architecture and Rust checks |
| `make check-python`                                         | Native wheel, Python static checks, contracts and pytest         |
| `make test-postgis`                                         | Published map and editing checks on disposable PostGIS           |
| `make build`                                                | Production frontend build                                         |
| `make test-unit`                                            | Fast `--lib` Rust unit tests (skips slow integration tests)       |
| `cargo +stable test -p atlas-chance -p atlas-generation-v2` | Fast generation tests on explicit inputs                          |
| `pnpm --dir frontend test <file>`                           | One frontend unit test file                                       |
| `make test-architecture`                                    | Boundary, chance and numeric-structure checks                     |
| `make test-browser`                                         | Browser scenarios                                                 |
| `make contracts`                                            | Regenerate TypeScript contracts from Python and Rust              |
| `make test-perf`                                            | Collection and geology benchmarks                                 |
| `make local-up`, `make local-world`, `make local-region`    | Native host, kept world and a refined selection                   |
| `make local-rerun`                                          | Re-run a stage in place (auto-refreshes updated parent)           |
| `make local-sql`                                            | Query the local map database                                      |
