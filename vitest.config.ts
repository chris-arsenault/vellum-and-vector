import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: ["packages/**/*.test.ts"],
    exclude: ["packages/**/*.integration.test.ts"],
    setupFiles: ["./frontend/src/testSetup.ts"],
    testTimeout: 30000,
  },
});
