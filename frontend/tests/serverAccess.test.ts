import { expect, test } from "./uiTest";

test("an old local preference cannot bypass hosted sign-in", async ({ page }) => {
  await page.addInitScript(() => {
    sessionStorage.setItem("vv.hosted.preferLocal", "1");
    window.__APP_CONFIG__ = {
      apiBaseUrl: location.origin,
      cognitoDomain: "accounts.invalid",
      cognitoClientId: "test",
    };
  });
  await page.goto("/?mode=local");
  await expect(page.getByRole("button", { name: "Sign in with Ahara" })).toBeVisible();
  await expect(page.getByRole("button", { name: /local mode|new world/i })).toHaveCount(0);
});

test("a signed-in map link loads its published revision over authenticated HTTP", async ({
  page,
}) => {
  const { reference } = await (await page.request.get("/fixture/maps")).json();
  await page.addInitScript(() => {
    window.__APP_CONFIG__ = {
      apiBaseUrl: location.origin,
      cognitoDomain: "accounts.invalid",
      cognitoClientId: "test",
    };
    localStorage.setItem(
      "vv.cognito.session",
      JSON.stringify({
        accessToken: "fixture",
        expiresAt: Date.now() + 600000,
        refreshToken: "unused",
        idToken: "fixture",
      })
    );
  });
  await page.route("**/api/jobs", (route) => route.fulfill({ json: [] }));
  const read = page.waitForRequest("**/api/maps/read");
  await page.goto("/?map=" + reference.mapId);
  await expect(page.getByRole("application", { name: "World map canvas" })).toBeVisible();
  expect((await read).headers().authorization).toBe("Bearer fixture");
});
