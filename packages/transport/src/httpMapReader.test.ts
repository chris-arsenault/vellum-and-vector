import { afterEach, expect, test, vi } from "vitest";
import { httpMapReader } from "./httpMapReader";

afterEach(() => vi.unstubAllGlobals());

test("a server failure surfaces without a browser fallback", async () => {
  const fetch = vi.fn(async () => Response.json({ message: "Map unavailable" }, { status: 503 }));
  vi.stubGlobal("fetch", fetch);
  const maps = httpMapReader("https://atlas.invalid", async () => "test");
  await expect(maps.open({ mapId: "world", revision: "head" })).rejects.toThrow("Map unavailable");
  expect(fetch).toHaveBeenCalledOnce();
  expect(fetch).toHaveBeenCalledWith(
    new URL("https://atlas.invalid/api/maps/read"),
    expect.objectContaining({
      headers: expect.objectContaining({ Authorization: "Bearer test" }),
    })
  );
});
