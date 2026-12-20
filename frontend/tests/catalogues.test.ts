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
  const magic = page.getByRole("article", { name: "Magic systems" });
  const salt = magic.getByRole("region", { name: "Salt", exact: true });
  await expect(salt.getByRole("button", { name: "Salt glass", exact: true })).toBeVisible();

  // A table of weights names the items it weighs, and each leads to its own entry.
  await nav.getByRole("button", { name: /^Coasts/ }).click();
  const coasts = page.getByRole("article", { name: "Coasts" });
  await coasts
    .getByRole("region", { name: "Fjord coast", exact: true })
    .getByRole("button", { name: "Skerry coast", exact: true })
    .first()
    .click();
  await expect(coasts.getByRole("region", { name: /^Skerry/ })).toBeVisible();

  // Odds follow the causes a reader sets, by the rule the generator draws with.
  await nav.getByRole("button", { name: /^Coasts/ }).click();
  const odds = coasts.getByRole("region", { name: "Odds", exact: true });
  const reef = odds
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "Reef-fringed coast", exact: true }) })
    .locator(".catalogue-number");
  await expect(reef).toHaveText("0.0%");
  await odds.getByRole("spinbutton", { name: /^cold/ }).fill("16");
  await expect.poll(async () => parseFloat((await reef.textContent()) ?? "0")).toBeGreaterThan(10);
  expect(errors).toEqual([]);
});
