import { defineConfig } from "vitest/config";
export default defineConfig({
  test: {
    include: [
      "src/**/*.test.ts",
      "../packages/*/src/**/*.test.ts",
      "../packages/*/src/**/*.architecture.ts",
    ],
    exclude: [
      "src/**/*.generation.test.ts",
      "src/**/*.scale.test.ts",
      "../packages/**/*.integration.test.ts",
    ],
    setupFiles: ["./src/testSetup.ts"],
    testTimeout: 30000,
  },
});
