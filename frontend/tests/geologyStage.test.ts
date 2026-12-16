import { expect, test } from "./uiTest";
import { fixtureMaps, openFixtureMap, openSavedFixture } from "./preparedMaps";
import type { Locator, Page } from "@playwright/test";
import type { GeologyPreview, MapRef } from "@atlas/map";

const isle = {
  id: "isle",
  owner: "landmass-topology",
  kind: "Landmass",
  pinned: false,
  geometry: {
    type: "Polygon",
    coordinates: [
      [
        [20, 20],
        [80, 20],
        [80, 80],
        [20, 80],
        [20, 20],
      ],
    ],
  },
};
/** A feature the hydrology stage made, inspected on its own from that stage's settings. */
const spring = {
  id: "spring",
  owner: "rivers-lakes",
  kind: "spring",
  pinned: false,
  attributes: { dischargeM3s: 3.25 },
  geometry: { type: "Point", coordinates: [50, 50] },
};
/** The geology every supplied reply shares; the scenario's map spans 0 to 100 each way. */
const geology = {
  processes: [
    {
      owner: "temperature",
      name: "Temperature",
      stage: "Climate",
      strategy: "macro-thermal",
      notices: [],
      controls: { warmthC: 2, anchors: [] },
    },
    {
      owner: "rivers-lakes",
      name: "Rivers and lakes",
      stage: "Hydrology",
      strategy: "macro-drainage",
      notices: [],
      controls: { courses: [] },
    },
  ],
  stages: [
    { name: "Continental geology", owners: [], run: true },
    { name: "Climate", owners: ["temperature"], run: true },
    { name: "Hydrology", owners: ["rivers-lakes"], run: true },
    { name: "Ecology", owners: ["soils"], run: false },
  ],
  published: null,
  bounds: [0, 0, 100, 100],
  width: 2,
  height: 2,
  features: [isle, spring],
  coverage: null,
  corridors: [],
  lineage: [],
  prior: [],
  seed: 7,
  materialization: { tiles: 1, sharedTiles: 0, sampleBytes: 32 },
  controls: {
    roughness: 0.6,
    coasts: { count: 3, sizeVariation: 0.4, landFraction: 0.4, fragmentation: 0.3, roughness: 0.3 },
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
const localTerrain = {
  id: "local revision",
  origin: { owner: "elevation", producer: "elevation", strategy: "local-terrain", inputs: [] },
};
/** Supplies the geology the sidebar opens on and the reply to every change made in it. */
async function supplyGeology(page: Page, result: MapRef, opened: Partial<GeologyPreview> = {}) {
  await page.evaluate(
    ({ geology, localTerrain, result, opened }) => {
      window.geologyFixture = {
        first: { ...geology, ...opened, candidate: "original", heights: [10, 20, -100, -200] },
        second: {
          ...geology,
          candidate: "redrawn",
          published: result,
          prior: ["original"],
          seed: 8,
          heights: [10, 1800, -100, -200],
        },
        local: {
          ...geology,
          stages: [
            { name: "Local geology", owners: [], run: true },
            { name: "Urban composition", owners: ["city-program"], run: false },
          ],
          features: [],
          candidate: "rock exposures",
          heights: [120, 121, 126, 125],
          lineage: [localTerrain],
        },
        result,
      };
    },
    { geology, localTerrain, result, opened }
  );
}
const fixture = (page: Page) => page.evaluate(() => window.geologyFixture);
const lastChange = async (page: Page) => (await fixture(page))?.lastChange;
/** The strip under the sidebar's heading that names the stage or says the map is redrawing. */
const stageStatus = (page: Page) => page.locator(".geology-status [role=status]");
const mapCanvas = (page: Page) => page.getByRole("application", { name: "World map canvas" });
const sidebar = (page: Page) =>
  page.getByRole("complementary", { name: "Generation", exact: true });
/** A step's heading; a step with edited settings says so beside its name. */
const step = (panel: Locator, name: string) =>
  panel.getByRole("button", { name: new RegExp(`^${name}`) });
const action = (panel: Locator, name: string) => panel.getByRole("button", { name, exact: true });
/** Opens a stage's settings from the sidebar's stage list. */
async function stageSettings(page: Page, name: string) {
  await sidebar(page)
    .getByRole("button", { name: `${name} settings`, exact: true })
    .click();
  return page.getByRole("dialog", { name: `${name} settings`, exact: true });
}
/** The status a world in the supplied geology shows once nothing is running. */
const worldStatus = "Hydrology done · Ecology pending";

/** Sets up a world in the wizard; Generate opens its map with the Generation sidebar. */
async function generateWorld(page: Page) {
  const { reference: result } = await fixtureMaps(page);
  await page.goto("/");
  await supplyGeology(page, result);
  await page.getByRole("button", { name: "New world", exact: true }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const generator = page.getByRole("combobox", { name: "Generator", exact: true });
  await expect(generator).toHaveValue("2");
  await generator.selectOption("3");
  await expect(page.getByText("Copperhead cannot generate worlds yet.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Generate", exact: true })).toBeDisabled();
  await generator.selectOption("2");
  await page.getByLabel("Map name").fill("North coast");
  await page.getByLabel("Width · km").fill("1250");
  await page.getByLabel("Generation seed").fill("27");
  await page.getByRole("combobox", { name: "Resolution", exact: true }).selectOption("fine");
  await page.getByLabel("Latitude range").selectOption("poles");
  await page.getByRole("button", { name: /2Geology|2 Geology/ }).click();
  await page.getByLabel("Landmasses", { exact: true }).fill("6");
  expect((await fixture(page))?.submitted).toBeUndefined();
  await page.getByRole("button", { name: "Generate", exact: true }).click();
  await expect(mapCanvas(page)).toBeVisible();
  await expect(stageStatus(page)).toHaveText(worldStatus);
}

test("@generation the sidebar lists the stages and runs the next one on request", async ({
  page,
}) => {
  await generateWorld(page);
  const list = sidebar(page);
  await expect(list.locator(".generation-stage-name")).toHaveText([
    "Continental geology",
    "Climate",
    "Hydrology",
    "Ecology",
  ]);
  await expect(list.locator('[data-state="next"] .generation-stage-name')).toHaveText("Ecology");
  // The sidebar names the stages; their settings open in a dialog.
  await expect(list.locator(".geology-step-title, .generation-process")).toHaveCount(0);
  await action(list, "Run ecology").click();
  await expect.poll(() => lastChange(page)).toEqual({ kind: "advance" });
  await expect(stageStatus(page)).toHaveText(worldStatus);
  await list.getByRole("button", { name: "Reroll", exact: true }).first().click();
  await expect
    .poll(() => lastChange(page))
    .toEqual({ kind: "rerollStage", stage: "Continental geology" });
});

test("@generation a loaded generated map reopens its Generation sidebar", async ({ page }) => {
  const { reference: map } = await fixtureMaps(page);
  await page.goto("/");
  await supplyGeology(page, map);
  await openSavedFixture(page);
  await page.getByRole("button", { name: "Generation", exact: true }).click();
  await expect(stageStatus(page)).toHaveText(worldStatus);
});

test("@generation a map behind its parent names the changes and refreshes on request", async ({
  page,
}) => {
  const { reference: map } = await fixtureMaps(page);
  await page.goto("/");
  await supplyGeology(page, map, {
    parentChanges: [
      { owner: "elevation", name: "Elevation" },
      { owner: "rivers-lakes", name: "Rivers and lakes" },
    ],
  });
  await openSavedFixture(page);
  await page.getByRole("button", { name: "Generation", exact: true }).click();
  const notice = sidebar(page).getByRole("region", { name: "Parent map changes" });
  await expect(notice).toContainText("Elevation, Rivers and lakes");
  await action(notice, "Refresh from parent").click();
  await expect.poll(() => lastChange(page)).toEqual({ kind: "refreshParent" });
  // The refreshed map is up to date, so the notice goes.
  await expect(notice).toHaveCount(0);
});

test("@generation a later stage's process shows its own features for inspection", async ({
  page,
}) => {
  await generateWorld(page);
  const panel = await stageSettings(page, "Hydrology");
  // The stage opens on its first process, whose features are outlined on the map.
  await expect(step(panel, "Rivers and lakes")).toHaveAttribute("aria-expanded", "true");
  await expect(mapCanvas(page).locator(".geology-outlines canvas")).toHaveCount(1);
  const listed = panel.getByRole("button", { name: "Spring 1", exact: true });
  await expect(listed).toHaveAttribute("aria-pressed", "false");
  await mapCanvas(page).click();
  await expect(listed).toHaveAttribute("aria-pressed", "true");
  await expect(panel.locator(".generation-attributes")).toContainText("dischargeM3s");
  await expect(panel.locator(".generation-attributes")).toContainText("3.25");
});

test("@generation apply climate controls from the generation sidebar", async ({ page }) => {
  await generateWorld(page);
  const panel = await stageSettings(page, "Climate");
  await panel.getByText("Temperature", { exact: true }).click();
  await panel.getByLabel("Warmth c", { exact: true }).fill("5");
  await panel.getByRole("button", { name: "Apply settings" }).click();
  await expect
    .poll(() => lastChange(page))
    .toMatchObject({
      kind: "processControls",
      owner: "temperature",
      controls: { warmthC: 5, anchors: [] },
    });
  await expect(sidebar(page).getByRole("button", { name: "Undo last change" })).toBeEnabled();
});

test("@generation sketch a named river in the hydrology step", async ({ page }) => {
  await generateWorld(page);
  const panel = await stageSettings(page, "Hydrology");
  await panel.getByText("Rivers and lakes", { exact: true }).click();
  await panel.getByRole("button", { name: "Add geographic instruction" }).click();
  await panel.getByLabel("Name", { exact: true }).fill("Ashwater");
  await panel.getByRole("combobox", { name: "Placement", exact: true }).selectOption("along");
  const canvas = mapCanvas(page);
  await canvas.click({ position: { x: 150, y: 190 } });
  await canvas.click({ position: { x: 220, y: 225 } });
  await panel.getByRole("button", { name: "Apply instruction" }).click();
  await expect
    .poll(() => lastChange(page))
    .toMatchObject({
      kind: "declare",
      instructions: [
        {
          outcome: "river",
          name: "Ashwater",
          placement: { kind: "along", course: [expect.any(Array), expect.any(Array)] },
        },
      ],
    });
});

test("@generation @rendering set up a world and work through its geology steps", async ({
  page,
}) => {
  await generateWorld(page);
  const canvas = mapCanvas(page);
  const panel = await stageSettings(page, "Continental geology");
  expect(await fixture(page)).toMatchObject({
    publishedAs: "North coast",
    submitted: {
      generatorVersion: 2,
      quality: "fine",
      geography: { south: -90, north: 90, cylindrical: true },
      seed: 27,
      frame: [0, 0, 1250000, 3000000],
      controls: { coasts: { count: 6 } },
    },
  });
  // The map is the only picture of the terrain, and there is nothing to compare it with.
  await expect(canvas.locator(".geology-candidate-layer")).toHaveCount(0);
  await expect(panel.getByText(/Candidate|Compare/)).toHaveCount(0);
  await expect(panel.locator(".geology-step-title")).toHaveText([
    "Continents",
    "Geological structure",
    "Landforms",
    "Elevation",
  ]);

  // Choosing controls leaves the map's drawing surfaces in place.
  await expect(canvas.locator(".geology-outlines canvas")).toHaveCount(1);
  await canvas.evaluate((map) =>
    map.querySelectorAll("canvas").forEach((surface) => (surface.dataset.kept = "yes"))
  );
  const landmass = panel.getByRole("button", { name: /^Landmass 1/ });
  await landmass.click();
  await panel.getByLabel("Coast detail", { exact: true }).fill("0.8");
  await step(panel, "Landforms").click();
  await step(panel, "Elevation").click();
  // Edited settings belong to their step: Continents says so, and Elevation has none to apply.
  await expect(step(panel, "Continents")).toContainText("settings not applied");
  await expect(action(panel, "Apply settings")).toBeDisabled();
  await step(panel, "Continents").click();
  expect(
    await canvas.evaluate((map) =>
      [...map.querySelectorAll("canvas")].map((surface) => surface.dataset.kept)
    )
  ).not.toContain(undefined);

  // A click on the map chooses the shape under it.
  await expect(landmass).toHaveAttribute("aria-pressed", "false");
  await canvas.click();
  await expect(landmass).toHaveAttribute("aria-pressed", "true");
});
test("@generation declare a range and its supporting island together", async ({ page }) => {
  await generateWorld(page);
  const panel = await stageSettings(page, "Continental geology");
  await step(panel, "Landforms").click();
  await action(panel, "Add geographic instruction").click();
  await panel.getByRole("combobox", { name: "Placement", exact: true }).selectOption("newIsland");
  await panel.getByLabel("Name", { exact: true }).fill("North spine");
  await panel.getByLabel("Reach (m)", { exact: true }).fill("10");
  expect(await lastChange(page)).toBeUndefined();
  await action(panel, "Apply instruction").click();
  await expect
    .poll(() => lastChange(page))
    .toMatchObject({
      kind: "declare",
      instructions: [
        { outcome: "island", name: "North spine island" },
        { outcome: "range", name: "North spine", placement: { kind: "inside" } },
      ],
    });
});
test("@generation changes made in the Generation sidebar are published as they are made", async ({
  page,
}) => {
  await generateWorld(page);
  const list = sidebar(page);
  await expect(action(list, "Undo last change")).toBeDisabled();
  const panel = await stageSettings(page, "Continental geology");
  await panel.getByRole("button", { name: /^Landmass 1/ }).click();
  await action(panel, "Keep through rerolls").click();
  // The sidebar takes up the host's reply, and the change went out under the map's own name.
  await expect(panel.getByLabel("Seed", { exact: true })).toHaveValue("8");
  expect(await fixture(page)).toMatchObject({
    lastChange: { kind: "pin", feature: "isle" },
    publishedAs: await page.locator(".app-header > strong").textContent(),
  });
  await expect(action(list, "Undo last change")).toBeEnabled();

  // Edited settings wait for Apply, and a reroll redraws one step.
  await expect(action(panel, "Apply settings")).toBeDisabled();
  await panel.getByLabel("Land", { exact: true }).fill("0.5");
  await panel.getByLabel("Coast detail", { exact: true }).fill("0.8");
  await action(panel, "Apply settings").click();
  await expect
    .poll(() => lastChange(page))
    .toMatchObject({ kind: "controls", coasts: { landFraction: 0.5, roughness: 0.8 } });
  await step(panel, "Elevation").click();
  await action(panel, "Reroll elevation").click();
  await expect.poll(() => lastChange(page)).toEqual({ kind: "reroll", owner: "elevation" });

  await action(list, "Close generation").click();
  await expect(list).toBeHidden();
  await page.getByRole("button", { name: "Generation", exact: true }).click();
  await expect(stageStatus(page)).toHaveText(worldStatus);
  await expect(mapCanvas(page)).toBeVisible();
});
/** In the Elevation step a click on the map chooses where a height is set. */
async function setHeightAtCentre(page: Page, panel: Locator) {
  await step(panel, "Elevation").click();
  await mapCanvas(page).click();
  await action(panel, "Set height").click();
  const change = await lastChange(page);
  if (change?.kind !== "height") throw new Error("Expected a picked height anchor");
  for (const coordinate of change.point) {
    expect(coordinate).toBeGreaterThan(45);
    expect(coordinate).toBeLessThan(55);
  }
}
for (const kind of ["city", "street"]) {
  test(`@generation refine a selected outline at ${kind} scale from setup`, async ({ page }) => {
    const map = await openFixtureMap(page);
    await supplyGeology(page, map);
    await page.getByRole("button", { name: "Click boundary", exact: true }).click();
    const canvas = mapCanvas(page);
    await canvas.click();
    await expect(
      page.getByRole("heading", { name: "Selected outline", exact: true })
    ).toBeVisible();
    await canvas.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Refine this selection", exact: true }).click();
    await page.getByLabel("Map level").selectOption(kind);
    if (kind === "street") await page.getByLabel("Hex size").selectOption("10m");
    await page.getByRole("button", { name: "Generate", exact: true }).click();
    const list = sidebar(page);
    await expect(stageStatus(page)).toHaveText("Local geology done · Urban composition pending");
    const panel = await stageSettings(page, "Local geology");
    // A local map inherits its coasts and rock, so only two steps are its own.
    await expect(panel.locator(".geology-step-title")).toHaveText(["Landforms", "Elevation"]);
    await expect(action(panel, "Reroll landforms")).toBeVisible();
    expect((await fixture(page))?.requestedLevel).toBe(kind);
    await expect(canvas).toBeVisible();
    if (kind === "street") {
      expect((await fixture(page))?.submitted?.local).toEqual({ kind, hexSize: "10m" });
      await setHeightAtCentre(page, panel);
    } else {
      await action(list, "Close generation").click();
      await expect(list).toBeHidden();
      await expect(canvas).toBeVisible();
    }
  });
}
