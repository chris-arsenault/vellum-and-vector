import { defineConfig } from "vitest/config";

export default defineConfig({
  test: { include: ["packages/transport/src/python.integration.test.ts"] },
});
