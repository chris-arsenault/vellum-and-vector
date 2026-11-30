import { defineConfig } from "vitest/config";

/** Repository architecture checks run by make test-architecture. */
export default defineConfig({
  test: {
    include: ["packages/**/*.architecture.ts"],
  },
});
