# ADR 0026: Curated persistent containers and range-readable pack storage for generation products

[ADR 0033](0033-server-execution.md) replaces the browser storage adapter and
host assignments below. Python supplies LAN file and hosted S3 range reads
to the Rust pack readers. [ADR 0034](0034-living-parent-boundary-and-multiscale-refinement.md)
replaces immutable `Manifest.parent` revision pinning with living `parent_map_id`
(`<map_id>/head.avpk`), per-owner `parent_inputs` watermarks, and bounded garbage
collection retaining the active head plus 3 prior undo revisions. The container
formats remain in use.

**Status:** Accepted  
**Date:** 2026-12-10  
**Governs:** Generation (`atlas-generation-v2`), Host storage (`atlas-host`)

## Context

[ADR 0020](0020-current-generation-outcome-owning-processes.md) established that V2 processes own independent semantic products and envisioned indexed geometry/graphs, adaptively sampled storage, and revision-aware reuse of unchanged spatial chunks. In the current implementation, only part of that architecture exists:

- `crates/atlas-hpc` provides zero-dependency, ephemeral in-memory numerical scratch structures (`BitSet`, `Worklist`, `UnionFind`, `MultiKeyHeap`, `RadixScratch`) and explicitly stays out of persistent products.
- Inside `crates/atlas-generation-v2`, 4 geology products and 39 post-geology `Outcome` variants are plain `serde` Rust structs with no shared persistence, spatial partitioning, or slicing contract.
- Persistence is bolted on outside the generator in `crates/atlas-host/src/geology/storage.rs` as loose, uncompressed CBOR files keyed by `<map_id>/<block_id>`.

Measured across the kept local atlas (157 map directories, ~7.8 GiB, 318,173 files):

- A single full world directory (`267c4843-...`, 214 MB) contains **17,017 files**, of which **16,858 (99%) are under 4 KB** (mostly loose adaptive `Surface` tiles).
- Individual `Outcome` blobs reach **35.7 MB** (`Resources`), **30.0 MB** (`Cultures`), **29.0 MB** (`Drainage`), **15.3 MB** (`Regions`), and **9–12 MB** (`Families`, `Biomes`, `Cover`, `Settlements`), inflated by 36-byte ASCII UUID strings and GeoJSON-shaped `serde` `Geometry` maps.
- Every child map duplicates its parent's entire `Geology` into a single **93–100 MB** uncompressed `ancestor` block instead of referencing `Manifest.parent`.
- `storage::read` eagerly deserializes every product in the map, every `Surface` tile, every `prior` undo snapshot, and the full `ancestor` before doing any work — ignoring `ProcessSpec.reads`, `Change::Local(Bounds)`, and child refinement footprints.

Meanwhile, the historical V1 PostgreSQL `generation` schema (`vellum_generation`) was removed with V1 ([ADR 0021](0021-historical-generator-removed.md), commit `31a4cc8c`). Preparing the atlas for serverless AWS execution (Lambda workers, private S3 storage, and Ahara's shared `db.t4g.small` RDS instance with 2 GB RAM across 11 projects) makes both the loose-file explosion and whole-map eager loading untenable.

## Decision

Replace the loose CBOR `.geology` persistence layer with a clean-cut, three-layer persistent product architecture shared identically across browser OPFS, LAN filesystem, and AWS S3.

### 1. Host-agnostic `ByteStore` and range-readable indexed packs (`atlas-generation-v2::store`)

- Define a minimal host-agnostic `ByteStore` trait in `crates/atlas-generation-v2` (`put`, `get`, `get_range`, `exists`, `delete_prefix`). `atlas-generation-v2` keeps zero host, filesystem, HTTP, or database crate dependencies; `crates/atlas-hpc` stays zero-dependency numerical scratch; `crates/atlas-map` stays independent of generation.
- `atlas-host` supplies concrete `ByteStore` implementations for local filesystem / OPFS (file seek + read) and AWS S3 (`PutObject` / `GetObject` with HTTP `Range`).
- Every persisted spatial product revision is stored as **one immutable, range-readable indexed pack** (following the Cloud-Optimized GeoTIFF / Parquet pattern):
  - A compact **header** containing the product revision metadata and a spatial or key directory mapping buckets/tiles/keys to `(chunk_offset, chunk_len)`.
  - Contiguous **compressed binary chunks** (fast per-chunk compression such as LZ4 or zstd).
  - Inside chunks, `atlas_map::Id` is encoded as raw 16 bytes and `atlas_map::Geometry` uses compact binary coordinates (WKB or packed `f64` coordinate arrays) rather than self-describing text maps.
- Reading a spatial slice or subset requires one header read plus one or a few coalesced byte-range reads, with the exact same binary format across OPFS, LAN disk, and S3.

### 2. Four curated persistent containers

Every persistent V2 product implements a single `PersistentProduct` trait (`write`, `open_header`, `load`, `slice`) by composing from **four curated containers** rather than ad-hoc per-process serialization:

1. **`SpatialSet<T>`** — Spatially partitioned feature collection (`SpatialItem { id() -> Id, bounds() -> Bounds }`). Header holds a spatial bounds directory (grid/Hilbert buckets or R-tree) and an ID-to-chunk index. Supports `query(bounds)`, `slice(bounds)` (loading only intersecting chunks), `get(id)`, and copy-on-write `amend(bounds, ...)` reusing unchanged chunk payloads across revisions. Covers feature-set products (`Continents`, `Structure`, `Landforms`, `MagicSources`, `NaturalRegions`, `Biomes`, `Cover`, `Fauna`, `Resources`, `Ice`, crafts, `Cultures`, `Settlements`, `Realms`, `WorkingLand`, `RegionalPlaces`, `Holdings`, `Premises`, `LocalWorks`).
2. **`SpatialGraph<N, E>`** — Spatially partitioned network of nodes and geometry-bearing edges with boundary-port links across chunks. Supports `slice(bounds)`, `query_edges(bounds)`, `node(id)`, and incident/upstream-downstream traversal. Covers `WaterNetwork` (`Drainage`), `Currents`, `RegionalWays`, and `AccessNetwork`.
3. **`TiledField<N>` & `AdaptiveSurface`** — Macro-tiled dense grids and adaptive quadtree terrain surfaces packed into compressed spatial blocks with a `(tx, ty) -> (offset, len)` directory and periodic-wrap metadata. Supports `sample(point, fidelity)`, `slice(bounds)`, `window(bounds, grid)`, and copy-on-write `invalidate(bounds)`. Covers `Surface`, climate `Field<N>` (`Wind`, `Ocean`, `Thermal`, `Moisture`), and `DetailMap`.
4. **`KeyedTable<K, V>` & `Document<T>`** — `KeyedTable` maps discrete keys to compressed chunks for selective lookup (e.g., `Soils` catenas looked up by place `Id` during regional refinement). `Document` stores small non-spatial records (`WorldPast`, `WorldChronicle`, `LanguageFamilies` metadata, `Biota`, `Economy`, `Notables`, `CityProgram`, `CityLayout`, `Settings`, `Instructions`) loaded lazily on demand.

### 3. Lazy, dependency-scoped revision graph (`Manifest`, `Geology`, `Upstream`)

- A published revision's `Manifest` stores living `parent: Option<Id>`, `parent_inputs: BTreeMap<OwnerId, String>`, bounded `prior: Vec<MapRef>` (`<= 3`), `settings`, and `products: BTreeMap<OwnerId, ProductRef>`, with `<map_id>/head.avpk` tracking the active head ([ADR 0034](0034-living-parent-boundary-and-multiscale-refinement.md)). It **never** embeds a copy of the parent `Geology` (`ancestor`) or inline `prior` snapshots.
- `Geology` and `Upstream` resolve products lazily from `ByteStore` using `ProcessSpec.reads`, loading only the upstream products required by the stage or edit being run, and opening at most the immediate (`depth = 1`) parent manifest.
- Regional and local refinement slices declared parent products to the child's padded window and captures the immediate parent's effective terrain into a child-owned `.parent-surface` `AdaptiveSurface` sidecar rather than deserializing the entire parent world or walking ancestor chains at runtime.
- Undo (`Action::Earlier`) resolves earlier states within the bounded 3-prior undo window, while `collect_map_garbage` prunes superseded manifests, packs, and sidecars.

### 4. Separation from published GIS storage

- Published GIS tables remain in PostGIS / SQLite (`map` schema, [ADR 0015](0015-finished-maps-and-execution-hosts.md), [ADR 0017](0017-gis-native-storage-and-rust-native-data.md)). No separate SQL `generation` schema is reintroduced.
- Published map assets (`.tiff` rasters, `.geojson` illustrations) remain separate in `MapFiles` (local FS / OPFS, or private S3 with authorized range reads and server-side range-reading support for `MapRasters`).
- Private generation packs live in their own `ByteStore` namespace/prefix with revision and job pointers in PostGIS / SQLite. Viewing, inspection, and export continue to work with generation packs absent.

### 5. Clean-cut format replacement

Per repository format policy, the indexed pack format replaces the loose CBOR `.geology` directory outright. No dual-format readers, format converters, or legacy `.geology` shims are retained once migration completes.

## Alternatives considered

- **Normalize all 43 V2 products into relational PostGIS / SQLite tables.** Rejected. Nothing runs ad-hoc SQL or cross-map relational queries on private generation state (every queryable map fact is already published to `map.*`). Maintaining 43 relational schemas and migrations across both PostGIS and browser SQLite would couple internal generator evolution to database migrations and violate ADR 0020's owner-chosen representations.
- **Store opaque `bytea` blobs in RDS.** Gives single-transaction ACID commits with `map.*`, but pushes tens to hundreds of megabytes of binary writes per stage through WAL, shared-buffer cache, and snapshots on Ahara's shared `db.t4g.small` (2 GB RAM across 11 projects), and still leaves whole-map loads and unindexed blobs unaddressed.
- **Mirror current `storage.rs` loose blocks directly to S3.** Rejected. Writing and reading ~17,000 tiny objects per world invocation causes severe S3 latency and request overhead inside Lambda and cements whole-map eager deserialization.
- **Add persistent containers to `crates/atlas-hpc`.** Rejected. `atlas-hpc` is zero-dependency ephemeral algorithm scratch; persistence, `atlas-map` geometry, and `rstar` indexing belong in `atlas-generation-v2::store`, with host adapters in `atlas-host`.

## Consequences

- Supersedes the V1 private generation storage model described in [ADR 0015](0015-finished-maps-and-execution-hosts.md) (separate PostgreSQL `generation` schema) and [ADR 0017](0017-gis-native-storage-and-rust-native-data.md) (SQLite generation working tables) for V2 generation. Published GIS storage, `map` schema contracts, and viewer/generator separation remain unchanged.
- Precedes the AWS serverless deployment (`Vellum & Vector AWS deployment`): once migrated, hosted generation plugs `S3ByteStore` into `ByteStore` with range-read spatial slicing and no changes to `atlas-generation-v2`.
- Architecture checks (`packages/atlas-context/src/rustFoundations.architecture.ts`) will verify that every V2 `Outcome` persists through the curated containers and that `atlas-generation-v2` retains its crate dependency boundary.
- Existing local `.artifacts/local-atlas/generation-resources/.geology` caches are discarded and regenerated under the new pack format when the cutover lands.
