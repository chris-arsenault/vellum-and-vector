# Browser scenarios

Import `test` and `expect` from `./uiTest`. Ordinary scenarios start from a
completed, supplied map:

```ts
import { test, expect } from "./uiTest";
import { openFixtureMap } from "./harness";

test("finds a named place in the registry", async ({ page }) => {
  await openFixtureMap(page);
  // Open the registry and assert the user-visible result.
});
```

Run `make ENGINE=v2 test-browser` with Docker available. Playwright builds the client and
starts the Python application on loopback. The [local atlas harness](../../docs/local-atlas.md#inspect-supplied-maps)
publishes the same maps used by GIS editing tests to disposable PostGIS.
Each scenario rolls back the previous transaction and restores the workspace
files from the fixture. One worker uses the ordinary HTTP facades.
`openFixtureMap` returns the published map reference. Extend the
[supplied scenes](../../python/tools/local_atlas/scenarios.py) when a UI assertion
needs additional geography. Keep generation out of setup.

Playwright still gives each test an independent context, including WebKit. Reuse immutable map data, not live pages, writable
contexts or another test's output. A retry or different test order must work.

## Rendering and generation

- Add `@rendering` to a scenario only when it asserts pixels, rendered geometry,
  canvas changes or visual continuity. Numerical metadata and form controls are
  insufficient. The test-build alias bypasses raster drawing in other scenarios.
  GIS metadata, overlay controls and map reads remain real. Production builds use
  the ordinary drawing modules.
- Add `@generation` only when the scenario observes configuration submission,
  progress, cancellation or publication. A dedicated configuration-test file can
  instead declare `test.use({ generationLifecycle: "the boundary being tested" })`.
  Undeclared generation fixture requests fail. Real generation remains blocked
  even with this declaration. Reuse a completed parent for regional jobs and
  supply geology candidates in `geologyFixture`.
- Keep supplied lifecycle responses in `scenarioBoundary.ts`. Do not add sleeps,
  larger worlds, timeout increases or parameter matrices to establish setup.
- Scenarios tagged `@deferred-authoring` are excluded from routine runs.

For each new assertion, identify the smallest relevant UI boundary and check
whether an existing scenario can share its map. Domain algorithms, numerical
perturbations and geometry variants belong in explicit-input Rust tests. Full
generation workloads run separately from the UI suite.

Run focused cases with `pnpm --dir frontend exec playwright test tests/<file>`.
Compare affected scenario timings after fixture changes. A passing small-grid
check alone does not establish that a scenario avoids unnecessary renderer or
publication work. Do not solve a slowdown by raising timeouts or deleting required
UI assertions.
