import { expect, test } from "./uiTest";
import { pageErrors } from "./harness";

test("catalogues show each fact's meaning, follow references and give odds for set inputs", async ({
  page,
}) => {
  const errors = pageErrors(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Catalogues", exact: true }).click();
  const nav = page.getByRole("navigation", { name: "Catalogues", exact: true });
  await nav.getByRole("button", { name: /^Building traditions/ }).click();
  const article = page.getByRole("article", { name: "Building traditions" });

  // A draw rule reads as named data with its meaning, never as bare numbers.
  const stone = article.getByRole("region", { name: "Stone", exact: true });
  await expect(stone.getByText("height (m)", { exact: true })).toBeVisible();
  await expect(stone.getByText("rise", { exact: true })).toBeVisible();

  // Odds follow the inputs a reader sets: a moving people takes to hide.
  const odds = article.getByRole("region", { name: "Odds", exact: true });
  const hide = odds
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "Hide" }) });
  await expect(hide).toHaveCount(1);
  await expect(hide.locator(".catalogue-number")).toHaveText("0.0%");
  await odds.getByRole("combobox", { name: /^pattern/ }).selectOption("mobile");
  await expect
    .poll(async () => parseFloat((await hide.locator(".catalogue-number").textContent()) ?? "0"))
    .toBeGreaterThan(40);

  // A reference reaches its item, which lists what refers back to it.
  await nav.getByRole("button", { name: /^Funerary rites/ }).click();
  const rites = page.getByRole("article", { name: "Funerary rites" });
  await rites
    .getByRole("region", { name: "Salt barrows", exact: true })
    .getByRole("button", { name: "Salt", exact: true })
    .click();
  const salt = page
    .getByRole("article", { name: "Magical crafts" })
    .getByRole("region", { name: "Salt", exact: true });
  await expect(salt).toBeVisible();
  await expect(salt.getByRole("button", { name: "Salt barrows", exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});
