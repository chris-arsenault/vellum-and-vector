import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: ["packages/**/*.test.ts"],
    exclude: ["**/node_modules/**", "packages/**/*.integration.test.ts"],
    testTimeout: 30000,
  },
});
