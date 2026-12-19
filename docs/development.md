# Development

## Copperhead

Run `make` from the repository root with uv, CPython 3.12 and stable Rust.
The first run installs the editable Python project and science dependencies
in `python/.venv`. It builds the shared numerical and GIS bindings.
A Python edit takes effect on the next invocation without compiling Rust.

| Command                                            | Scope                                                               |
| -------------------------------------------------- | ------------------------------------------------------------------- |
| `make`, `make ci`, `make check-python`             | All Python checks                                                   |
| `make build`, `make science`, `make native-wheel`  | Prepare the environment and shared kernels                          |
| `make lint`, `make format-check`, `make typecheck` | Boundaries and Ruff, formatting, or both strict type checkers       |
| `make test-science`                                | Tests under `python/tests/copperhead` and the shared science checks |
| `make test-host`                                   | Tests of maps, hosts, editing, contracts and tools                  |
| `make test`, `make test-unit`                      | Both                                                                |
| `scripts/science test -k selection`                | Run a subset by pytest expression                                   |
| `scripts/science --help`                           | List the Copperhead harness commands                                |

The [science harness](design/noise_lab/README.md) runs from the checkout.
Add production code in `python/src/atlas/generation/copperhead` and tests in
`python/tests/copperhead`. Both directories participate in the default checks.
Root Cargo commands default to the shared crates. Use `make ENGINE=v2 local-up` for a host with both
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

## Checks

```sh
pnpm install --frozen-lockfile
pnpm --dir frontend exec playwright install chromium
make ci check-web rust-check
make test-browser
```

| Check                             | Covers                                                                                         |
| --------------------------------- | ---------------------------------------------------------------------------------------------- |
| `make ci`                         | Python lint, boundaries, architecture, format, strict types and tests                          |
| `make check-web`                  | Frontend and package lint, format, types, unit tests, dependency boundaries and contract drift |
| `make rust-check`                 | Tests, format and Clippy for the shared crates                                                 |
| `make test-postgis`               | Map transport, publication, authoring and Copperhead refinement on disposable PostGIS          |
| `make test-python-hosts`          | LAN, hosted API, MCP, account isolation and job control                                        |
| `make test-browser`               | Browser scenarios on supplied maps                                                             |
| `make test-perf`                  | Collection benchmarks                                                                          |
| `pnpm --dir frontend test <file>` | One Vitest file: functions, data structures, contracts and publication rules                   |

## V2

V2 is kept to compare its worlds with Copperhead's. It is neither tested nor linted, and
no shared code depends on it. `make ENGINE=v2` builds and runs it: `native-wheel`,
`build-hosts`, `science`, `processes` and the `local-*` targets. Its wheel and Python
environment live in `.artifacts/v2`. See [V2 comparisons](local-atlas.md#v2-comparisons).

`make ENGINE=v2 processes` regenerates the Rust projection of the process catalogue in
`python/src/atlas/generation/processes.py`.

The unit suite generates no world. The unit test setup, ESLint restricted imports and
`frontend/src/testPolicy.test.ts` keep generator workloads out of routine tests.
The [process sampling guide](process-noise.md) covers noise, chance, input conditioning
and the local comparison gallery.

For checks that need generated geography, reuse the kept world and regional
selections in the [local atlas](local-atlas.md). Run `make local-up`,
`make local-world`, then `make local-region AT=3000000,1500000 WIDTH=600000 NAME=Interior`.

## Browser scenarios

The [browser scenarios](../frontend/tests/README.md) run the built web client against
the Python application on loopback. Docker supplies a temporary PostGIS database.
Run `make test-browser` to build the native extension and run the scenarios.
Run browser scenarios locally.

The standard Playwright configuration excludes scenarios tagged `@deferred-authoring`.

Use `BROWSER=firefox make test-browser` to run Firefox. On Linux, the
command uses headed Firefox under Xvfb because headless Firefox cannot create the WebGL
context required for raster layers. Install `xvfb` and `xauth` for local Linux runs.
Chromium and WebKit keep their default headless execution.

Browser tests own `test-results/`; local diagnostic output from node tests belongs in
ignored `.artifacts/`.

## Python backend

Use uv 0.13.9 and CPython 3.12. Run `pnpm install --frozen-lockfile` once
for the contract formatter, then run `make ci` from the repository
root. It synchronizes the locked environment in `python/.venv`. The shared CI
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
- `make contracts` runs [the Python generator](../python/tools/contracts.py)
  for every TypeScript contract. Pydantic defines catalogue queries and results,
  map reads, new maps and terrain edits. The generated reader types check the shared Rust `MapRef`
  in both directions.
- Register native map, vector editing, structure and geography
  types in [the native binding](../python/native/src/contracts.rs). It returns
  declarations and dependencies from `ts-rs` in one call. Python groups them
  into modules, resolves type imports and includes the structure vocabulary.
  Keep PyO3 signatures in sync with `python/native/atlas_native.pyi`.
- Generation and checking both run the workspace Prettier on temporary files.
  `make check-web` lists missing or outdated contracts without rewriting them.

### Native operations

`make build` builds and installs the CPython extension into `python/.venv` when a
native source changes. The noise and profile kernels accept flat,
contiguous, finite native doubles via `memoryview(array("d", ...))`. Inputs
are copied before releasing the interpreter lock. The returned bytes own
their storage. Read them with `memoryview(result).cast("d")`. Grid rows
follow the y axis, columns the x axis. Profile queries use start/end pairs.

The native extension shares the GEOS kernel, terrain codec and editing
geometry with native tools. Terrain encoding takes a packed float32 grid.
The wheel carries the PolyForm Noncommercial license for `atlas-names`.
Linux builds use the locked Zig compiler to target glibc 2.34.

After `make build`, compare the same
512-by-512 terrain field with these commands from `python/`.

```sh
cargo +stable run --manifest-path native/Cargo.toml --release --example grid
uv run --no-sync python tools/grid.py
```

### Published map protocol

`make test-postgis` runs against disposable PostGIS on loopback. The TypeScript clients send CBOR over HTTP to a Python service
with a fixture identity. The checks cover versioned saves, publication,
interrupted writers, job ownership, raster access and edit history.
The GIS checks and browser scenarios share supplied maps for placement,
feature spacing, floor connections and undo. Neither suite generates a world.

`make test-python-hosts` exercises the LAN client, hosted gateway, MCP tools,
private workspace and job control with a disposable PostGIS instance. It does not contact a hosted atlas.

`make build-hosts` uses uv, the locked Zig package and zip on Linux. Run
`bash python/tools/check-package.sh` to exercise both Lambda handlers and
the LAN imports in offline Python images. The Python worker and LAN server
share `atlas.generation.drafts.Session`. See [architecture](architecture.md#native-boundary).

### Rock and crust

Edit the facts and physical rules in `python/src/atlas/generation/materials/`.
Keep the enum order and serialized keys stable because saved products use them.
Run `make contracts` to regenerate `crates/atlas-materials/src/bedrock_data.rs`
and rebuild the wheel. Commit the generated file with the Python change so
standalone Rust builds use the same values. `make lint` checks for stale
values. Run `make test-host` to check the catalogue service and references.
