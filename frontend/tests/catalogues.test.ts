import { expect, test } from "./uiTest";
import { pageErrors } from "./harness";

test("catalogues show each fact's meaning, follow references and give odds for set inputs", async ({
  page,
}) => {
  const errors = pageErrors(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Catalogues", exact: true }).click();
  const nav = page.getByRole("navigation", { name: "Catalogues", exact: true });
  await nav.getByRole("button", { name: /^Building uses/ }).click();
  const uses = page.getByRole("article", { name: "Building uses" });

  // A fact with parts reads as named data, never as bare numbers.
  await expect(uses.getByText("wide", { exact: true }).first()).toBeVisible();
  await expect(uses.getByText("deep", { exact: true }).first()).toBeVisible();

  // A reference reaches its item, which lists what refers back to it.
  await nav.getByRole("button", { name: /^Rocks/ }).click();
  await page
    .getByRole("article", { name: "Rocks" })
    .getByRole("region", { name: "Salt glass", exact: true })
    .getByRole("button", { name: "Salt", exact: true })
    .click();
  const crafts = page.getByRole("article", { name: "Magical crafts" });
  const salt = crafts.getByRole("region", { name: "Salt", exact: true });
  await expect(salt.getByRole("button", { name: "Salt glass", exact: true })).toBeVisible();

  // Odds follow the inputs a reader sets: a craft the city is opened to can be drawn.
  await nav.getByRole("button", { name: /^Magical crafts/ }).click();
  const odds = crafts.getByRole("region", { name: "Odds", exact: true });
  const veil = odds
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "Veil", exact: true }) })
    .locator(".catalogue-number");
  await expect(veil).toHaveText("0.0%");
  await odds.getByRole("spinbutton", { name: "veil", exact: true }).fill("9");
  await expect.poll(async () => parseFloat((await veil.textContent()) ?? "0")).toBeGreaterThan(40);
  expect(errors).toEqual([]);
});
