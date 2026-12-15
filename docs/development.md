# Development

## Setup

Use the Node version in `.node-version`, the pinned pnpm version in
`frontend/package.json`, and the
[Ahara TypeScript standards](https://github.com/chris-arsenault/ahara-standards/blob/main/standards/typescript.md).
From the repository root:

```sh
pnpm install --frozen-lockfile
ATLAS_LOCAL_HOST=127.0.0.1 ATLAS_LOCAL_PORT=44138 make local-up
pnpm dev
```

Vite serves the frontend on its printed local URL. The local atlas uses Docker and a native server. Vite proxies /api to 127.0.0.1 on port 44138 by default. Set ATLAS_DEV_SERVER to use a different running backend.

## Toolchains

Native development needs a C/C++ toolchain and CMake for bundled GEOS. `make rust-check`
uses upstream stable Rust and Clippy for the native gates.

## Checks

```sh
make ci
make build
pnpm --dir frontend exec playwright install chromium
make test-browser
```

The production build is `frontend/dist/` and contains only the server-backed editor and assets.

| Check                                                       | Covers                                                                       |
| ----------------------------------------------------------- | ---------------------------------------------------------------------------- |
| `make ci`                                                   | Lint, format, typecheck, unit tests, architecture suite, Rust and Terraform  |
| `pnpm --dir frontend test <file>`                           | One Vitest file: functions, data structures, contracts and publication rules |
| `cargo +stable test -p atlas-chance -p atlas-generation-v2` | Chance, noise and current-generator processes on explicit inputs             |
| `make test-rust`                                            | Native explicit-input contracts and compile-fail architecture examples       |
| `make test-architecture`                                    | Dependency boundaries, chance sources and numeric structures                 |
| `make test-perf`                                            | Collection and geology benchmarks                                            |
| `make test-browser`                                         | Browser scenarios on supplied maps                                           |

The unit suite generates no world. The unit test setup, ESLint restricted imports and
`frontend/src/testPolicy.test.ts` keep generator workloads out of routine tests.
The [process sampling guide](process-noise.md) covers noise, chance, input conditioning
and the local comparison gallery.

Checks that need a generated map use the [local atlas](local-atlas.md): the native
server and its database, with a kept world and regional selections. Run `make local-up`,
`make local-world`, then `make local-region AT=3000000,1500000 WIDTH=600000 NAME=Interior`.

## Browser scenarios

The [browser scenarios](../frontend/tests/README.md) start a native loopback fixture
server for the built web client. They use supplied maps over HTTP.
CI runs the unit, architecture and Rust checks; run browser scenarios locally.

The standard Playwright configuration excludes scenarios tagged `@deferred-authoring`.

Use `BROWSER=firefox pnpm --dir frontend test:browser` to run Firefox. On Linux, the
command uses headed Firefox under Xvfb because headless Firefox cannot create the WebGL
context required for raster layers. Install `xvfb` and `xauth` for local Linux runs.
Chromium and WebKit keep their default headless execution.

Browser tests own `test-results/`; local diagnostic output from node tests belongs in
ignored `.artifacts/`.

## Python backend

Use uv 0.13.9 and CPython 3.12. Run `make check-python` from the repository
root. It synchronizes the locked environment in `python/.venv`. The shared CI
workflow waits for this check before building release artifacts.

- Strict Pyright checks the package, tools and tests, including stub coverage,
  swapped IDs, unknown types and incomplete matches. Basedpyright also checks
  inferred and explicit `Any`, including values returned by dynamic decoders.
- Ruff requires annotations and rejects casts. The boundary check rejects
  inline checker overrides, bypassed validation and forbidden imports.
- Pydantic validates incoming JSON and decoded CBOR separately. The tests
  include malformed messages and programs that must fail static checking.
- `make contracts` updates TypeScript. Python owns the argument tuples for
  all map reader methods. The generated type checks the shared Rust `MapRef` in
  both directions. The Python check fails on stale output.

### Native operations

`make native-wheel` builds and installs the CPython extension into the same
environment. `make check-python` runs it before type checking. Cargo tracks the
native sources separately. Use `uv run --no-sync` from `python/` after the
build so uv keeps the installed wheel. The noise and profile kernels accept flat,
contiguous, finite native doubles via `memoryview(array("d", ...))`. Inputs
are copied before releasing the interpreter lock. The returned bytes own
their storage. Read them with `memoryview(result).cast("d")`. Grid rows
follow the y axis, columns the x axis. Profile queries use start/end pairs.

The native extension shares the GEOS kernel, terrain codec and editing
geometry with the Rust hosts. Terrain encoding takes a packed float32 grid.
The wheel carries the PolyForm Noncommercial license for `atlas-names`.
Linux builds use the locked Zig compiler to target glibc 2.34.

Run `bash python/tools/check-wheel.sh` for offline execution inside Linux
and Lambda Python images after Docker obtains them. Compare the same
512-by-512 terrain field with these commands from `python/`.

```sh
cargo +stable run --manifest-path native/Cargo.toml --release --example grid
uv run --no-sync python tools/grid.py
```

### Published map protocol

`make test-python-gis` starts a disposable loopback PostGIS database and
loads published tables and fixtures without generation storage. It uses the
existing TypeScript facades over HTTP. The Python service handles raw CBOR
directly so the test exercises the same bytes a LAN or Lambda adapter receives.
The test host injects a fixture subject. `make test-python-hosts` exercises the
LAN client, hosted gateway, MCP tools, private workspace and job control with
a disposable PostGIS instance. It does not contact a hosted atlas.

`make build-hosts` uses cargo-lambda, Zig and zip on Linux. Run
`bash python/tools/check-package.sh` to exercise the assembled package in
both Python runtime images. The generation process uses an internal pipe to
retain numerical drafts on LAN. The API Lambda uses it for catalogue lookups.
Python validates job requests, supplies generation defaults, selects eligible
stages and manages LAN candidate lifetimes. The Step Functions worker claims a job attempt and reads
the last published manifest before running one native stage. Rust still
publishes its outputs and advances the map head with the matching job attempt
in one transaction. Run `make test-python-stages` for disposable PostGIS
checks of publication, retry, refinement and the LAN workspace.

Edit the ordered process catalogue in `python/src/atlas/generation/processes.py`.
Run `cd python && uv run --no-sync python -m tools.processes` to regenerate
the temporary Rust table used by native stages. The Python check rejects drift.

The PostGIS checks exercise versioned saves, incremental publication, stale
and interrupted writers, job ownership, raster access and edit history.
Run `make test-python-browser` for the real-scale authoring scenarios in
Chromium. The Rust fixture builder exports the same supplied maps and assets
used by the other browser tests. The Python host publishes them to disposable
PostGIS and rolls back changes between scenarios. It serves only loopback.
