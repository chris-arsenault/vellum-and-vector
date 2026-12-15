import { expect, test } from "vitest";
import { httpMapReader } from "./httpMapReader";
import { httpMapLibrary } from "./httpMapLibrary";
import { httpMapNavigation } from "./httpMapNavigation";

const base = process.env.ATLAS_TEST_URL!;
const reference = {
  mapId: "00000000-0000-0000-0000-000000000001",
  revision: "00000000-0000-0000-0000-000000000010",
};
test("published maps and saved navigation through the Python server", async () => {
  const library = httpMapLibrary(base);
  const maps = await library.list();
  expect(maps.items.map((item) => item.name)).toEqual(["Island 1", "Island 2"]);
  const saved = await library.open(reference.mapId);
  expect(saved.reference).toEqual(reference);
  expect(await library.find(reference.mapId)).toEqual(saved);
  expect((await library.related(reference)).children).toEqual([maps.items[1].reference]);
  expect(await httpMapNavigation(base).read(reference)).toEqual(saved.navigation);
  const reader = httpMapReader(base);
  const map = await reader.open(reference);
  expect(map.spaces[0].precision).toBe(0.001);
  expect(map.footprint.type).toBe("Polygon");
  expect(map.layers[0].catalog.geometries).toEqual(["LineString"]);
  expect(await reader.layers(reference)).toEqual(map.layers);
  const denied = { ...reference, mapId: reference.mapId.slice(0, -1) + "3" };
  await expect(reader.open(denied)).rejects.toThrow(/access is denied/);
  await expect(library.find(denied.mapId)).rejects.toThrow(/access is denied/);
});
