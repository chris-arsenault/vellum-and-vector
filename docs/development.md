# Development

## Setup

Use the Node version in `.node-version`, the pinned pnpm version in
`frontend/package.json`, and the
[Ahara TypeScript standards](https://github.com/chris-arsenault/ahara-standards/blob/main/standards/typescript.md).
From the repository root:

```sh
pnpm install --frozen-lockfile
make wasm-engine
pnpm dev
```

Vite serves the frontend on its printed local URL. Local development needs no
environment file, runtime configuration script, credential or container.

## Toolchains

Native development needs a C/C++ toolchain and CMake for bundled GEOS. `make rust-check`
uses upstream stable Rust and Clippy for the native gates.

The browser build uses the Emscripten SDK, Ninja, the nightly Rust toolchain pinned in
the `Makefile` with `rust-src`, and the `wasm-bindgen` CLI matching `Cargo.lock`.
Sulion's toolset supplies them. On other workbenches, activate the Emscripten SDK and
put the matching CLI on `PATH` before building. The browser build compiles the Rust
standard library with shared-memory support for WasmFS's OPFS worker.

Run `make wasm-engine` before direct frontend development or focused TypeScript tests.
It builds the optimized browser engine and its bindings into `packages/engine/dist`.
`make typecheck`, `make test` and the workspace build include that build; CI builds it
before its TypeScript checks. Rebuild after changing the Rust browser boundary.

## Checks

```sh
make ci
make build
pnpm --dir frontend exec playwright install chromium
make test-browser
```

The production build is `frontend/dist/` and includes its generation worker.

| Check                                                       | Covers                                                                          |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------- |
| `make ci`                                                   | Lint, format, typecheck, unit tests, architecture suite, Rust and Terraform     |
| `pnpm --dir frontend test <file>`                           | One Vitest file: functions, data structures, contracts and publication rules    |
| `cargo +stable test -p atlas-chance -p atlas-generation-v2` | Chance, noise and current-generator processes on explicit inputs                |
| `make test-rust`                                            | Native explicit-input contracts and compile-fail architecture examples          |
| `make test-architecture`                                    | Dependency boundaries, chance sources and numeric structures                    |
| `make test-perf`                                            | Collection and geology benchmarks                                               |
| `make test-browser`                                         | Browser scenarios on supplied maps                                              |

The unit suite generates no world. The unit test setup, ESLint restricted imports and
`frontend/src/testPolicy.test.ts` keep generator workloads out of routine tests.
The [process sampling guide](process-noise.md) covers noise, chance, input conditioning
and the local comparison gallery.

Checks that need a generated map use the [local atlas](local-atlas.md): the native
server and its database, with a kept world and regional selections. Run `make local-up`,
`make local-world`, then `make local-region AT=3000000,1500000 WIDTH=600000 NAME=Interior`.

## Browser scenarios

The scenarios exercise the production WASM engine on supplied GIS maps; their rules are
in the [browser scenario guide](../frontend/tests/README.md). The browser tests start
and stop their own Vite server, and `make browser-fixture` prepares the supplied maps.
CI runs the unit, architecture and Rust checks; run browser scenarios locally.

The standard Playwright configuration excludes scenarios tagged `@deferred-authoring`.

Use `BROWSER=firefox pnpm --dir frontend test:browser` to run Firefox. On Linux, the
command uses headed Firefox under Xvfb because headless Firefox cannot create the WebGL
context required for raster layers. Install `xvfb` and `xauth` for local Linux runs.
Chromium and WebKit keep their default headless execution.

Browser tests own `test-results/`; local diagnostic output from node tests belongs in
ignored `.artifacts/`.
