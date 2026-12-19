# Development

## Copperhead

Run `make` from the repository root with uv, CPython 3.12 and stable Rust.
The first run installs the editable Python project and science dependencies
in `python/.venv`. It builds the shared numerical and GIS bindings.
A Python edit takes effect on the next invocation without compiling Rust.

| Command | Scope |
| --- | --- |
| `make`, `make ci`, `make check-python` | All Copperhead checks |
| `make build`, `make science`, `make native-wheel` | Prepare the environment and shared kernels |
| `make lint`, `make format-check`, `make typecheck` | Boundaries and Ruff, formatting, or both strict type checkers |
| `make test`, `make test-unit`, `make test-science` | Tests under `python/tests/copperhead` and the shared science checks |
| `scripts/science test -k selection` | Run a subset by pytest expression |
| `scripts/science --help` | List the Copperhead harness commands |

The [science harness](design/noise_lab/README.md) runs from the checkout.
Add production code in `python/src/atlas/generation/copperhead` and tests in
`python/tests/copperhead`. Both directories participate in the default checks.
Root Cargo commands default to the shared crates. Use `make test-postgis`
for the Copperhead publication and refinement workflow, `make test-python-hosts`
for LAN, hosted job and MCP checks, and `make test-browser` for editor
scenarios. Use `make ENGINE=v2 local-up` for a host with both
engines and select V2 explicitly when creating a comparison world.

## Host and editor setup

Use the Node version in `.node-version`, the pinned pnpm version in
`frontend/package.json`, and the
[Ahara TypeScript standards](https://github.com/chris-arsenault/ahara-standards/blob/main/standards/typescript.md).
Run these commands from the repository root.

```sh
pnpm install --frozen-lockfile
ATLAS_LOCAL_HOST=127.0.0.1 ATLAS_LOCAL_PORT=44138 make local-up
pnpm dev
```

Vite prints the editor URL and proxies `/api` to `127.0.0.1:44138`.
Set `ATLAS_DEV_SERVER` to use an existing LAN backend instead.

## Toolchains

For a local server, use CPython 3.12, uv 0.13.9, stable Rust, a C/C++ compiler,
CMake for bundled GEOS and Docker for PostGIS. `make local-up` installs the Python
client dependencies and builds the native wheel, then starts the Python LAN
service. See [local atlas](local-atlas.md#local-services) for ports and storage.

The frontend build needs Node and pnpm. It produces the server-backed editor
without a WASM build or a browser generation worker.

## V2 checks

```sh
make ENGINE=v2 ci
make ENGINE=v2 build
pnpm --dir frontend exec playwright install chromium
make ENGINE=v2 test-browser
```

The production build writes the editor and assets to `frontend/dist/`.

| Check                                                       | Covers                                                                                |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| `make ENGINE=v2 ci`                                                   | Python, lint, format, typecheck, unit tests, architecture, Rust and Terraform         |
| `make ENGINE=v2 check-python`                                         | Native wheel, Ruff, Pyright, Basedpyright, boundaries, generated contracts and pytest |
| `make ENGINE=v2 test-postgis`                                         | Map transport, publication and authoring against disposable PostGIS                   |
| `make ENGINE=v2 test-python-hosts`                                    | LAN, hosted API, MCP, account isolation and job control                               |
| `make ENGINE=v2 test-python-stages`                                   | Hosted stage retries and refinement, LAN drafts and reopening                         |
| `pnpm --dir frontend test <file>`                           | One Vitest file: functions, data structures, contracts and publication rules          |
| `cargo +stable test -p atlas-chance -p atlas-generation-v2` | Chance, noise and current-generator processes on explicit inputs                      |
| `make ENGINE=v2 test-rust`                                            | Native explicit-input contracts and compile-fail architecture examples                |
| `make ENGINE=v2 test-architecture`                                    | Dependency boundaries, chance sources and numeric structures                          |
| `make ENGINE=v2 test-perf`                                            | Collection and geology benchmarks                                                     |
| `make ENGINE=v2 test-browser`                                         | Browser scenarios on supplied maps                                                    |

The unit suite generates no world. The unit test setup, ESLint restricted imports and
`frontend/src/testPolicy.test.ts` keep generator workloads out of routine tests.
The [process sampling guide](process-noise.md) covers noise, chance, input conditioning
and the local comparison gallery.

For checks that need generated geography, reuse the kept world and regional
selections in the [local atlas](local-atlas.md). Run `make ENGINE=v2 local-up`,
`make ENGINE=v2 local-world`, then `make ENGINE=v2 local-region AT=3000000,1500000 WIDTH=600000 NAME=Interior`.

## Browser scenarios

The [browser scenarios](../frontend/tests/README.md) run the built web client against
the Python application on loopback. Docker supplies a temporary PostGIS database.
Run `make ENGINE=v2 test-browser` to build the native extension and run the scenarios.
The explicit V2 release workflow runs the host, PostGIS, frontend, architecture and Rust checks.
Run browser scenarios locally.

The standard Playwright configuration excludes scenarios tagged `@deferred-authoring`.

Use `BROWSER=firefox make ENGINE=v2 test-browser` to run Firefox. On Linux, the
command uses headed Firefox under Xvfb because headless Firefox cannot create the WebGL
context required for raster layers. Install `xvfb` and `xauth` for local Linux runs.
Chromium and WebKit keep their default headless execution.

Browser tests own `test-results/`; local diagnostic output from node tests belongs in
ignored `.artifacts/`.

## Python backend

Use uv 0.13.9 and CPython 3.12. Run `pnpm install --frozen-lockfile` once
for the contract formatter, then run `make ENGINE=v2 check-python` from the repository
root. It synchronizes the locked environment in `.artifacts/v2/.venv`. The shared CI
workflow waits for this check before building release artifacts.

- Strict Pyright checks the package, tools and tests, including stub coverage,
  swapped IDs, unknown types and incomplete matches. Basedpyright also checks
  inferred and explicit `Any`, including values returned by dynamic decoders.
- Ruff holds the package, tools and tests to one standard. It requires annotations
  and rejects casts.
- `python -m tools.boundaries` checks which packages may import which, where chance comes
  from, bypassed validation and inline checker overrides. Each finding says why the rule
  exists and what to do instead, and `--rules` lists them all. State a new rule in
  [the policy](../python/tools/boundaries/policy.py). A new kind of rule subclasses `Rule`.
- Pydantic validates incoming JSON and decoded CBOR separately. The tests
  include malformed messages and programs that must fail static checking.
- `make ENGINE=v2 contracts` runs [the Python generator](../python/tools/contracts.py)
  for every TypeScript contract. Pydantic defines catalogue queries and results,
  map reads, new maps and terrain edits. The generated reader types check the shared Rust `MapRef`
  in both directions.
- Register native map, vector editing, structure and geography
  types in [the native binding](../python/native/src/contracts.rs). It returns
  declarations and dependencies from `ts-rs` in one call. Python groups them
  into modules, resolves type imports and includes the structure vocabulary.
  Keep PyO3 signatures in sync with `python/native/atlas_native.pyi`.
- Generation and checking both run the workspace Prettier on temporary files.
  `make ENGINE=v2 check-python` lists missing or outdated contracts without rewriting
  them. It also checks the Rust process catalogue against the Python definitions.

### Native operations

`make ENGINE=v2 native-wheel` builds and installs the CPython extension into the same
environment. `make ENGINE=v2 check-python` runs it before type checking. Cargo tracks the
native sources separately. For direct V2 commands from `python/`,
set `UV_PROJECT_ENVIRONMENT="$PWD/../.artifacts/v2/.venv"` on the individual
`uv run --no-sync` invocation. The noise and profile kernels accept flat,
contiguous, finite native doubles via `memoryview(array("d", ...))`. Inputs
are copied before releasing the interpreter lock. The returned bytes own
their storage. Read them with `memoryview(result).cast("d")`. Grid rows
follow the y axis, columns the x axis. Profile queries use start/end pairs.

The native extension shares the GEOS kernel, terrain codec and editing
geometry with native tools. Terrain encoding takes a packed float32 grid.
The wheel carries the PolyForm Noncommercial license for `atlas-names`.
Linux builds use the locked Zig compiler to target glibc 2.34.

Run `bash python/tools/check-wheel.sh --v2` for offline execution inside Linux
and Lambda Python images after Docker obtains them. After a default `make build`, compare the same
512-by-512 terrain field with these commands from `python/`.

```sh
cargo +stable run --manifest-path native/Cargo.toml --release --example grid
uv run --no-sync python tools/grid.py
```

### Published map protocol

`make ENGINE=v2 test-postgis` runs `make ENGINE=v2 test-python-gis` against disposable PostGIS
on loopback. The TypeScript clients send CBOR over HTTP to a Python service
with a fixture identity. The checks cover versioned saves, publication,
interrupted writers, job ownership, raster access and edit history.
The GIS checks and browser scenarios share supplied maps for placement,
feature spacing, floor connections and undo. Neither suite generates a world.

`make ENGINE=v2 test-python-hosts` exercises the LAN client, hosted gateway, MCP tools,
private workspace and job control with a disposable PostGIS instance. It does not contact a hosted atlas.

`make ENGINE=v2 build-hosts` uses uv, the locked Zig package and zip on Linux. Run
`bash python/tools/check-package.sh --v2` to exercise both Lambda handlers and
the LAN imports in offline Python images. The Python worker and LAN server
share `atlas.generation.drafts.Session` with the stage harness. Each draft
holds its packed products in one `atlas_native.NativeDraft` handle. See [architecture](architecture.md#native-boundary).

Run `make ENGINE=v2 test-python-stages` for disposable PostGIS checks of publication,
retry, refinement and the LAN workspace. From `python/`, run
`UV_PROJECT_ENVIRONMENT="$PWD/../.artifacts/v2/.venv" uv run --no-sync python -m tools.products ../.artifacts/local-atlas climate-world volcano-city`
to inspect saved strategies and input revisions without loading the products.
`UV_PROJECT_ENVIRONMENT="$PWD/../.artifacts/v2/.venv" uv run --no-sync python -m tools.retained ../.artifacts/local-atlas` copies a
kept province into temporary storage and generates a city there.
`UV_PROJECT_ENVIRONMENT="$PWD/../.artifacts/v2/.venv" uv run --no-sync python -m tools.groups` adopts a small island, edits its
source controls and publishes a city and a street selection with 30-metre
hexes. The test checks parent revision links at hydrology and the final
publication, then checks that the street manifest contains all 43 owners.
It reports opening, computation and publication times separately.

### Process catalogue

Edit the ordered process catalogue in `python/src/atlas/generation/processes.py`.
Run `cd python && UV_PROJECT_ENVIRONMENT="$PWD/../.artifacts/v2/.venv" uv run --no-sync python -m tools.processes` to regenerate
the Rust projection used by native kernels. The Python check rejects drift.

### Rock and crust

Edit the facts and physical rules in `python/src/atlas/generation/materials/`.
Keep the enum order and serialized keys stable because saved products use them.
Run `make ENGINE=v2 contracts` to regenerate `crates/atlas-materials/src/bedrock_data.rs`
and rebuild the wheel. Commit the generated file with the Python change so
standalone Rust builds use the same values. The wheel build checks for stale
inputs. Run `make ENGINE=v2 check-python` to check the catalogue service and references.
