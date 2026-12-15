import { defineConfig } from "@playwright/test";
const browser = (process.env.BROWSER ?? "chromium") as "chromium" | "firefox" | "webkit";
const port = Number(process.env.ATLAS_TEST_PORT ?? 26001);
const outDir = `.artifacts/test-${port}`;
export default defineConfig({
  testDir: "./tests",
  // Retained scenarios for the deferred manual authoring work.
  grepInvert: /@deferred-authoring/,
  timeout: 120000,
  expect: { timeout: 30000 },
  workers: 1,
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    browserName: browser,
    viewport: { width: 1500, height: 1000 },
    trace: "retain-on-failure",
  },
  webServer: {
    command: `pnpm exec vite build --outDir ${outDir} --mode browser && cd ../python && exec uv run --no-sync python -m tools.browser ${port}`,
    url: `http://127.0.0.1:${port}`,
    timeout: 120000,
    reuseExistingServer: false,
    gracefulShutdown: { signal: "SIGTERM", timeout: 15000 },
  },
});
