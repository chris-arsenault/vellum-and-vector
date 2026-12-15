import { defineConfig } from "@playwright/test";
import base from "./playwright.config";

export default defineConfig({
  ...base,
  webServer: undefined,
  testMatch: /realScale(Authoring|LandTools|Structures|TownTools)\.test\.ts/,
});
