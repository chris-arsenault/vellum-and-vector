import { expect, test } from "./uiTest";
import { openFixtureMap } from "./harness";
import type { Page } from "@playwright/test";
import type { MapRef } from "@atlas/map";

async function supplyCandidates(page: Page, result: MapRef) {
  await page.evaluate((result) => {
    const common = {
      bounds: [0, 0, 100, 100],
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
        structure: { orientation: 0, diversity: 0.7, spacing: 0.3, activity: 0.5 },
        landforms: {
          prominence: 1800,
          width: 0.4,
          branching: 2,
          density: 0.7,
          asymmetry: 0.5,
          rarity: 0.4,
        },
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
test("@generation @rendering configure a world and compare geology in the full map viewer", async ({
  page,
}) => {
  const result = await openFixtureMap(page);
  await page.goto("/");
  await supplyCandidates(page, result);
  await page.getByRole("button", { name: "New world", exact: true }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.getByLabel("Map name").fill("North coast");
  await page.getByLabel("Width · km").fill("1250");
  await page.getByLabel("Generation seed").fill("27");
  await page.getByRole("button", { name: /2Geology|2 Geology/ }).click();
  await page.getByLabel("Landmass families").fill("6");
  expect(await page.evaluate(() => window.geologyFixture?.submitted)).toBeUndefined();
  await page.getByRole("button", { name: "Generate", exact: true }).click();
  const canvas = page.getByRole("application", { name: "World map canvas" });
  const panel = page.getByRole("complementary", { name: "Generation", exact: true });
  await expect(canvas).toBeVisible();
  await expect(panel.getByText("Continental geology", { exact: true })).toBeVisible();
  expect(await page.evaluate(() => window.geologyFixture?.submitted)).toMatchObject({
    seed: 27,
    frame: [0, 0, 1250000, 3000000],
    controls: { coasts: { count: 6 } },
  });
  expect(await page.evaluate(() => window.geologyFixture?.acceptedName)).toBe("North coast");
  await panel.getByRole("button", { name: "Reroll elevation" }).click();
  await expect(panel.getByRole("combobox", { name: "Candidate", exact: true })).toHaveValue("1");
  const redPeak = () =>
    canvas.locator(".geology-candidate-layer canvas").evaluate((node) => {
      const c = node as HTMLCanvasElement;
      const { data } = c.getContext("2d")!.getImageData(0, 0, c.width, c.height);
      let max = 0;
      for (let i = 0; i < data.length; i += 4)
        if (data[i + 3] === 255) max = Math.max(max, data[i]);
      return max;
    });
  await expect.poll(redPeak).toBeGreaterThan(195);
  await panel.getByLabel("Compare with").selectOption("0");
  await panel.getByRole("button", { name: "Show comparison on map" }).click();
  await expect.poll(redPeak).toBeLessThan(180);
  await panel.getByRole("button", { name: "Show working candidate" }).click();
  await panel.getByRole("button", { name: "Close generation" }).click();
  await page.getByRole("button", { name: "Generation", exact: true }).click();
  await expect(panel.getByRole("combobox", { name: "Candidate", exact: true })).toHaveValue("1");
  await panel.getByRole("button", { name: "Accept candidate" }).click();
  await expect.poll(() => page.evaluate(() => window.geologyFixture?.accepted)).toBe("rerolled");
  await expect(canvas).toBeVisible();
});
for (const kind of ["city", "street"]) {
  test(`@generation refine a selected outline at ${kind} scale from setup`, async ({ page }) => {
    const map = await openFixtureMap(page);
    await supplyCandidates(page, map);
    await page.getByRole("button", { name: "Click boundary", exact: true }).click();
    const canvas = page.getByRole("application", { name: "World map canvas" });
    await canvas.click();
    await expect(
      page.getByRole("heading", { name: "Selected outline", exact: true })
    ).toBeVisible();
    await canvas.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Refine this selection", exact: true }).click();
    await page.getByLabel("Map level").selectOption(kind);
    if (kind === "street") await page.getByLabel("Hex size").selectOption("10m");
    await page.getByRole("button", { name: "Generate", exact: true }).click();
    const panel = page.getByRole("complementary", { name: "Generation", exact: true });
    await expect(panel.getByText(/Elevation 120.0–126.0 m/)).toBeVisible();
    const product = panel.getByRole("combobox", { name: "Product", exact: true });
    await expect(product.locator("option")).toHaveText(["Landforms", "Elevation"]);
    await product.selectOption("landform-definitions");
    await expect(panel.getByRole("button", { name: "Reroll landforms" })).toBeVisible();
    expect(await page.evaluate(() => window.geologyFixture?.requestedLevel)).toBe(kind);
    await expect(canvas).toBeVisible();
    if (kind === "street") {
      expect(await page.evaluate(() => window.geologyFixture?.submitted?.local)).toEqual({
        kind,
        hexSize: "10m",
      });
      await product.selectOption("elevation");
      await canvas.click();
      await panel.getByRole("button", { name: "Apply height" }).click();
      const change = await page.evaluate(() => window.geologyFixture?.lastChange);
      expect(change?.kind).toBe("height");
      if (change?.kind !== "height") throw new Error("Expected a picked height anchor");
      for (const coordinate of change.point) {
        expect(coordinate).toBeGreaterThan(45);
        expect(coordinate).toBeLessThan(55);
      }
    } else {
      await panel.getByRole("button", { name: "Finish geology" }).click();
      await expect(panel).toBeHidden();
      await expect(canvas).toBeVisible();
    }
  });
}
