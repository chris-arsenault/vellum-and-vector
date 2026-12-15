import { test as base, expect } from "@playwright/test";
import { decode, Encoder } from "cbor-x";
import { installSuppliedReplies, installScenarioBoundary } from "./scenarioBoundary";

export { expect } from "@playwright/test";
export type { Page } from "@playwright/test";

export const test = base.extend<{ generationLifecycle: string | false }>({
  generationLifecycle: [false, { option: true }],
  page: async ({ page, generationLifecycle }, run, testInfo) => {
    const reset = await page.request.post("/fixture/reset");
    expect(reset.ok()).toBe(true);
    await page.context().route("**/api/maps/editing", async (route) => {
      const body = route.request().postDataBuffer();
      if (!body) return route.continue();
      const call = decode(body);
      if (call.method !== "geology") return route.continue();
      const result = await route
        .request()
        .frame()
        .evaluate((action) => window.supplyGeology(action), call.args[0]);
      await route.fulfill({
        contentType: "application/cbor",
        body: Buffer.from(new Encoder({ useRecords: false }).encode(result)),
      });
    });
    const violations: string[] = [];
    page.on("console", (message) => {
      if (message.text().startsWith("Browser scenario policy:")) violations.push(message.text());
    });
    await page.context().addInitScript(installScenarioBoundary, {
      rendering:
        testInfo.tags.includes("@rendering") || testInfo.tags.includes("@deferred-authoring"),
      generation:
        Boolean(generationLifecycle) ||
        testInfo.tags.includes("@generation") ||
        testInfo.tags.includes("@deferred-authoring"),
    });
    await page.context().addInitScript(installSuppliedReplies);
    await run(page);
    await page.context().unrouteAll({ behavior: "wait" });
    expect(violations, "Browser scenario boundaries").toEqual([]);
  },
});
