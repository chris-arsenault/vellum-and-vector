import { expect, test } from "./uiTest";
import { chooseOutline, exportMap, openFixtureMap, openSavedFixture, pageErrors } from "./harness";

test("server view preferences save without a Save action", async ({ page }) => {
  const reference = await openFixtureMap(page);
  await page.goto("/tests/fixtureMap.html");
  await page.waitForFunction(() => typeof window.openServerSaveFixture === "function");
  await page.evaluate((reference) => window.openServerSaveFixture(reference), reference);
  await expect(page.getByRole("button", { name: "Save map", exact: true })).toHaveCount(0);
  await chooseOutline(page, "Kept on server");
  await expect
    .poll(async () => {
      const saved = await page.evaluate(() => window.savedFixtureView());
      return saved.navigation.regions.map((region) => region.name);
    })
    .toContain("Kept on server");
  await expect(page.locator(".map-storage [role=status]")).toHaveText("Stored on server");
  await page.reload();
  await page.waitForFunction(() => typeof window.openServerSaveFixture === "function");
  await page.evaluate((reference) => window.openServerSaveFixture(reference), reference);
  await expect(page.getByRole("heading", { name: "Kept on server", exact: true })).toBeVisible();
  expect(await page.evaluate(() => window.generationCalls)).toEqual([]);
});

test("server saves retain GIS geography, selected regions and appearance across reload", async ({
  page,
}) => {
  const errors = pageErrors(page);
  await openFixtureMap(page);
  const before = await exportMap(page);
  await chooseOutline(page, "Saved reach");
  await expect(page.locator(".map-storage [role=status]")).toHaveText("Stored on server");
  await page.reload();
  await expect(page.getByRole("heading", { name: "Saved reach", exact: true })).toBeVisible();
  expect(await exportMap(page)).toEqual(before);
  expect(await page.evaluate(() => window.generationCalls)).toEqual([]);
  expect(errors).toEqual([]);
});

test("deleting the open saved map removes it from the library across reload", async ({ page }) => {
  await openFixtureMap(page);
  await page.getByRole("button", { name: "Server maps", exact: true }).click();
  await page.getByRole("button", { name: /^Delete Published island/ }).click();
  const prompt = page.getByRole("alertdialog");
  await expect(prompt).toContainText("Independent children remain accessible");
  await prompt.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByRole("button", { name: /^Published island/ })).toHaveCount(0);
  await page.reload();
  await page.getByRole("button", { name: "Server maps", exact: true }).click();
  const library = page.getByRole("list", { name: "Worlds and regions" });
  for (const child of ["Coastal reach", "Supplied glen", "Supplied village"]) {
    await expect(library.getByRole("button", { name: child, exact: true })).toBeEnabled();
  }
  await expect(library.getByRole("button", { name: /^Published island/ })).toHaveCount(0);
  expect(await page.evaluate(() => window.generationCalls)).not.toContain("start");
});

test("another tab opens saved preferences while views remain independent", async ({
  page,
  context,
}) => {
  await openFixtureMap(page);
  await chooseOutline(page, "Saved reach");
  await expect(page.locator(".map-storage [role=status]")).toHaveText("Stored on server");
  const second = await context.newPage();
  try {
    await second.goto("/");
    await openSavedFixture(second);
    await expect(second.getByRole("heading", { name: "Saved reach", exact: true })).toBeVisible();
    await page
      .getByRole("region", { name: "Map regions", exact: true })
      .getByText("Region details", { exact: true })
      .click();
    await page.getByLabel("Rename region", { exact: true }).fill("This tab only");
    await page.getByRole("button", { name: "Rename", exact: true }).click();
    await expect(page.getByRole("heading", { name: "This tab only", exact: true })).toBeVisible();
    await expect(page.locator(".map-storage [role=status]")).toHaveText("Stored on server");
    await expect(second.getByRole("heading", { name: "Saved reach", exact: true })).toBeVisible();
    await page.reload();
    await expect(page.getByRole("heading", { name: "This tab only", exact: true })).toBeVisible();
  } finally {
    await second.close();
  }
});
