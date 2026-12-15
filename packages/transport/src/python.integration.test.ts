import { expect, test } from "vitest";
import { httpMapReader } from "./httpMapReader";
import { httpMapEditing } from "./httpMapEditing";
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

test("filters, pages and resolves published geography in the map space", async () => {
  const reader = httpMapReader(base);
  const { primarySpaceId: spaceId } = await reader.open(reference);
  const query = { spaceId, layerIds: ["rivers"], text: "beck" };
  const first = await reader.features(reference, query);
  expect(first.items).toHaveLength(256);
  const last = await reader.features(reference, { ...query, cursor: first.next! });
  expect(last.items).toHaveLength(1);
  expect(last.next).toBeNull();
  const ponds = await reader.features(reference, {
    spaceId,
    geometry: { type: "Point", coordinates: [4, 4] },
  });
  expect(ponds.items.map((p) => p.name)).toEqual(["Pond"]);
  const chosen = await reader.selectRegion(reference, { spaceId, featureIds: [ponds.items[0].id] });
  const geometry = chosen.geometry;
  expect(await reader.areas(reference, spaceId, [geometry])).toEqual([4]);
  expect(
    await reader.coverage(reference, {
      spaceId,
      polygons: [geometry],
      points: [
        [3, 3],
        [0, 0],
      ],
    })
  ).toEqual([[true, false]]);
  const results = await reader.geometries(reference, spaceId, [
    { operation: "intersects", geometry, other: geometry },
    { operation: "difference", geometry, mask: geometry },
    { operation: "covers", geometry, points: [[4, 4]] },
  ]);
  expect(results).toEqual([
    { kind: "boolean", value: true },
    { kind: "geometry", value: null },
    { kind: "coverage", value: [true] },
  ]);
  const events = await reader.history(reference);
  expect(events.items[0].title).toBe("Flood");
  expect((await reader.entities(reference, [events.items[0].id]))[0].name).toBe("Otter");
});

test("reads source bytes, ranges, illustrations and export through public map storage", async () => {
  const reader = httpMapReader(base);
  const { url } = await reader.source(reference, "elevation");
  const response = await fetch(url, { headers: { Range: "bytes=0-1" } });
  expect(response.status).toBe(206);
  expect(response.headers.get("content-range")).toBe("bytes 0-1/1194");
  expect(await response.text()).toBe("II");
  expect((await fetch(url, { headers: { Range: "bytes=1200-" } })).status).toBe(416);
  expect((await fetch(url, { method: "HEAD" })).headers.get("content-length")).toBe("1194");
  const image = await reader.asset(reference, "elevation");
  expect(image.bytes.byteLength).toBe(1194);
  expect((await reader.illustration(reference))[0].mediaType).toBe("application/geo+json");
  const exported = await reader.export(reference, "geojson");
  expect(JSON.parse(new TextDecoder().decode(exported.bytes)).features).toHaveLength(259);
});

test("inspection reads the tile below the selected polygon and its history", async () => {
  const reader = httpMapReader(base);
  const { primarySpaceId: spaceId } = await reader.open(reference);
  const result = await reader.inspect(reference, {
    spaceId,
    position: [4, 4],
    featureIds: undefined,
  });
  expect(result.features.map((f) => f.name)).toEqual(["Pond"]);
  expect(result.values[0].value).toBe(150);
  expect(result.samples[0].id).toBe("cell");
  expect(result.causes[0].title).toBe("Flood");
});

test("registry search returns ordered scoped rows, facets and filterable columns", async () => {
  const reader = httpMapReader(base);
  const page = await reader.registry(reference, {
    scope: "world",
    bounds: undefined,
    page: 90,
    limit: 10,
    sort: { key: "height", descending: true },
    query: {
      search: "water",
      type: "stream",
      named: true,
      protectedOnly: false,
      status: "open",
      state: "",
      profile: "",
      space: "",
      attributes: [{ key: "height", min: "7", max: "", text: "" }],
    },
  });
  expect(page.page).toBe(25);
  expect(page.rows).toHaveLength(7);
  expect(page.matching).toBe(257);
  expect(page.rows[0].type.label).toBe("Stream");
  expect(page.facets.categories.status).toEqual(["open"]);
  expect(page.columns[0].label).toBe("Height");
  expect(await reader.settlement(reference, page.rows[0].feature.id)).toBeNull();
  expect(await reader.findAddress(reference, "Mill Lane")).toEqual([]);
});

test("an interior reads its place and connections from published parent geography", async () => {
  const reader = httpMapReader(base);
  const child = (await httpMapLibrary(base).related(reference)).children[0];
  const { primarySpaceId: spaceId } = await reader.open(child);
  const steps = (await reader.features(child, { spaceId, text: "Steps" })).items[0];
  expect((await reader.site(child)).place.name).toBe("Old Inn");
  const candidates = await reader.connections(child, steps.id);
  expect(candidates[0].mapId).toBe(reference.mapId);
  expect(candidates[0].label).toContain("Grotto");
});

test("keeps region topology, child references, views and version conflicts through a save", async () => {
  const library = httpMapLibrary(base);
  const navigation = httpMapNavigation(base);
  const { primarySpaceId: spaceId } = await httpMapReader(base).open(reference);
  const initial = await navigation.read(reference);
  const outline = await navigation.commit(reference, initial, {
    kind: "putRegion",
    data: {
      id: "shore",
      name: "Shore",
      spaceId,
      parentId: null,
      child: null,
      geometry: {
        type: "Polygon",
        coordinates: [
          [
            [1, 1],
            [6, 1],
            [6, 6],
            [1, 6],
            [1, 1],
          ],
        ],
      },
    },
  });
  await expect(
    navigation.commit(reference, outline, {
      kind: "putRegion",
      data: { ...outline.regions[0], id: "overlap" },
    })
  ).rejects.toThrow();
  const focused = await navigation.commit(reference, outline, {
    kind: "putView",
    data: { id: "dock", name: "Dock", regionId: "shore", settings: { zoom: 5 } },
  });
  await expect(
    navigation.commit(reference, focused, { kind: "removeRegion", data: "shore" })
  ).rejects.toThrow();
  const [child] = (await library.related(reference)).children;
  const denied = { ...child, mapId: child.mapId.slice(0, -1) + "3" };
  await expect(
    navigation.commit(reference, focused, {
      kind: "attachChild",
      data: { region_id: "shore", child: denied },
    })
  ).rejects.toThrow(/denied/);
  const attached = await navigation.commit(reference, focused, {
    kind: "attachChild",
    data: { region_id: "shore", child },
  });
  const request = {
    reference,
    expectedVersion: 0,
    navigation: attached,
    settings: { visible: true },
  };
  await expect(library.save({ ...request, reference: denied })).rejects.toThrow(/denied/);
  const stored = await library.save(request);
  expect(stored.version).toBe(1);
  await expect(library.save(request)).rejects.toThrow();
  expect(await library.open(reference.mapId)).toEqual(stored);
  expect(await navigation.read(reference)).toEqual(attached);
});

test("snaps a drawing and locates an existing region", async () => {
  const map = await httpMapReader(base).open(reference);
  const nav = httpMapNavigation(base);
  const initial = { version: 0, regions: [], views: [] };
  const query = {
    spaceId: map.primarySpaceId,
    parentId: null,
    editingId: null,
    position: null,
    viewport: map.bounds,
    cuts: [],
  };
  const result = await nav.draw(reference, initial, {
    query,
    geometry: {
      type: "Polygon",
      coordinates: [
        [
          [1, 1],
          [6, 1],
          [6, 6],
          [1, 6],
          [1, 1],
        ],
      ],
    },
    tolerance: 0.1,
  });
  const region = {
    ...result.candidate!,
    id: "region",
    spaceId: query.spaceId,
    parentId: null,
    child: null,
  };
  expect(
    (
      await nav.choices(
        reference,
        { ...initial, regions: [region] },
        { ...query, position: [4, 4] }
      )
    ).childId
  ).toBe("region");
});

test("creates and reopens authored ground across terrain edits and undo", async () => {
  const editing = httpMapEditing(base);
  const library = httpMapLibrary(base);
  const reader = httpMapReader(base);
  const ref = await editing.newMap({
    name: "Straits",
    profile: "region",
    width: 1600,
    height: 100,
  });
  const map = await reader.open(ref);
  expect(map.realScale?.kind).toBe("authored");
  expect(map.layers.some((layer) => layer.id === "vector:landmasses")).toBe(true);
  const original = await reader.asset(ref, ref.mapId + ":terrain");
  const result = await editing.terrain(ref, {
    type: "stroke",
    value: {
      points: [[800, 50]],
      mode: "raise",
      strength: 1,
      radius: 20,
      stepHeight: 100,
      target: 0,
    },
  });
  expect(result.rect).toBeTruthy();
  expect(result.canUndo).toBe(true);
  const changed = await reader.asset(ref, ref.mapId + ":terrain");
  expect(changed.bytes.length).toBeGreaterThan(0);
  expect(original.bytes.length).toBeGreaterThan(0);
  const undo = await editing.undoTerrain(ref);
  expect(undo.canRedo).toBe(true);
  expect(undo.canUndo).toBe(false);
  expect((await editing.redoTerrain(ref)).canUndo).toBe(true);
  expect((await library.open(ref.mapId)).reference).toEqual(ref);
  await expect(
    editing.undoTerrain({ ...reference, mapId: reference.mapId.slice(0, -1) + "3" })
  ).rejects.toThrow(/denied/);
}, 20000);

test("records a coast, creator locks and branching undo history on the same map", async () => {
  const editing = httpMapEditing(base);
  const reader = httpMapReader(base);
  const ref = await editing.newMap({ name: "Atoll", profile: "region", width: 1600, height: 100 });
  const result = await editing.edit(ref, {
    command: "create",
    layerId: "vector:landmasses",
    kind: "landmass",
    name: "Shoal",
    attributes: {},
    creatorLayer: null,
    geometry: {
      type: "Polygon",
      coordinates: [
        [
          [100, 10],
          [500, 10],
          [500, 85],
          [100, 85],
          [100, 10],
        ],
      ],
    },
  });
  expect(result.created).toHaveLength(1);
  const id = result.created[0];
  const query = { spaceId: result.map.primarySpaceId, featureIds: [id] };
  expect((await reader.features(ref, query)).items[0].name).toBe("Shoal");
  expect((await editing.history(ref)).steps[0].label).toBeTruthy();
  await editing.undo(ref);
  expect((await reader.features(ref, query)).items).toHaveLength(0);
  await editing.redo(ref);
  const updated = await editing.edit(ref, {
    command: "setAttributes",
    ids: [id],
    name: "Lagoon",
    attributes: {},
  });
  expect((await reader.features(ref, query)).items[0].name).toBe("Lagoon");
  await editing.undo(ref);
  await editing.edit(ref, {
    command: "lockLayer",
    id: updated.map.realScale!.creatorLayers[0].id,
    locked: true,
  });
  await expect(editing.edit(ref, { command: "delete", ids: [id] })).rejects.toThrow();
  await expect(editing.redo(ref)).rejects.toThrow();
  expect((await reader.features(ref, query)).items[0].name).toBe("Shoal");
}, 20000);
