import { expect, test } from "./uiTest";
import { openFixtureMap } from "./harness";
import type { Page } from "@playwright/test";
import type { MapRef } from "@atlas/map";

async function supplyCandidates(page: Page, result: MapRef) {
  await page.evaluate((result) => {
    const common = {
      bounds: [0, 0, 20, 20],
      width: 2,
      height: 2,
      features: [],
      coverage: null,
      corridors: [],
      lineage: [],
      prior: [],
      seed: 7,
      materialization: { tiles: 1, sharedTiles: 0, sampleBytes: 32 },
      controls: {
        roughness: 0.6,
        coasts: {
          count: 3,
          sizeVariation: 0.4,
          landFraction: 0.4,
          fragmentation: 0.3,
          roughness: 0.3,
        },
        structure: { orientation: 0, diversity: 0.7, spacing: 0.3 },
        landforms: { prominence: 1800, width: 0.4, branching: 2, density: 0.7 },
      },
    };
    window.geologyFixture = {
      first: { ...common, candidate: "original", heights: [10, 20, -100, -200] },
      second: { ...common, candidate: "rerolled", heights: [10, 1800, -100, -200] },
      local: {
        ...common,
        candidate: "rock exposures",
        heights: [120, 121, 126, 125],
        lineage: [
          {
            id: "local revision",
            origin: {
              owner: "elevation",
              producer: "elevation",
              strategy: "local-terrain",
              inputs: [],
            },
          },
        ],
      },
      result,
    };
  }, result);
}
test(
  "compare geology candidates and publish the selected one",
  { tag: "@generation" },
  async ({ page }) => {
    const result = await openFixtureMap(page);
    await page.goto("/");
    await supplyCandidates(page, result);
    await page.getByRole("button", { name: "New world", exact: true }).click();
    const dialog = page.getByRole("dialog", { name: "Continental geology" });
    await dialog.getByRole("button", { name: "Reroll elevation" }).click();
    await dialog.getByLabel("Compare with").selectOption("0");
    const pixel = async (name: string) =>
      dialog
        .getByLabel(name, { exact: true })
        .evaluate((el) =>
          Array.from((el as HTMLCanvasElement).getContext("2d")!.getImageData(1, 0, 1, 1).data)
        );
    expect(await pixel("Candidate geology map")).not.toEqual(await pixel("Comparison geology map"));
    await dialog.getByRole("combobox", { name: "Candidate", exact: true }).selectOption("0");
    await dialog.getByRole("button", { name: "Accept candidate" }).click();
    await expect(dialog).toBeHidden();
    await expect(page.getByRole("application", { name: "World map canvas" })).toBeVisible();
    expect(await page.evaluate(() => window.geologyFixture?.accepted)).toBe("original");
  }
);

test("@generation select City and Street geology for an existing outline", async ({ page }) => {
  const map = await openFixtureMap(page);
  await supplyCandidates(page, map);
  await page.getByRole("button", { name: "Click boundary", exact: true }).click();
  const canvas = page.getByRole("application", { name: "World map canvas" });
  await canvas.click();
  await expect(page.getByRole("heading", { name: "Selected outline", exact: true })).toBeVisible();
  await canvas.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Refine this selection", exact: true }).click();
  for (const kind of ["city", "street"]) {
    await page.getByLabel("Geology level").selectOption(kind);
    const dialog = page.getByRole("dialog", { name: "Local geology" });
    await expect(dialog.getByText(/Elevation 120.0–126.0 m/)).toBeVisible();
    const contrast = await dialog
      .getByLabel("Candidate geology map", { exact: true })
      .evaluate((el) => {
        const pixels = (el as HTMLCanvasElement).getContext("2d")!.getImageData(0, 0, 2, 2).data;
        return pixels[8] - pixels[0]; // 126 m and 120 m on the same miniature plateau
      });
    expect(contrast).toBeGreaterThan(80);
    await expect(dialog.getByRole("button", { name: "Reroll elevation" })).toBeVisible();
    const product = dialog.getByRole("combobox", { name: "Product", exact: true });
    await expect(product.locator("option")).toHaveText(["Landforms", "Elevation"]);
    await product.selectOption("landform-definitions");
    await expect(dialog.getByRole("button", { name: "Reroll landforms" })).toBeVisible();
    expect(await page.evaluate(() => window.geologyFixture?.requestedLevel)).toBe(kind);
  }
  await page.getByRole("button", { name: "Close", exact: true }).click();
});
