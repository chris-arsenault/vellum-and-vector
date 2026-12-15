import { expect, type Page } from "@playwright/test";
import type { FixtureMaps } from "./fixturePublication.worker";
export async function fixtureMaps(page: Page): Promise<FixtureMaps> {
  return (await page.request.get("/fixture/maps")).json();
}
export async function openFixtureMap(page: Page) {
  const archive = await fixtureMaps(page);
  await page.goto("/");
  await openSavedFixture(page);
  return archive.reference;
}
/** The prepared, unsaved child map of "Coastal reach" for supplied Refine replies. */
export async function fixtureChild(page: Page) {
  return (await fixtureMaps(page)).child;
}
export async function openSavedFixture(page: Page) {
  await page.getByRole("button", { name: "Server maps", exact: true }).click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: /^Published island/ })
    .click();
  await expect(page.getByRole("application", { name: "World map canvas" })).toBeVisible();
}
