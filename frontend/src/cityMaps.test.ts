import { describe, expect, it } from "vitest";
import type { MapDescriptor, RegionGeometry } from "@atlas/map";
import type { PublishedFeature } from "./publishedAppearance";
import { citySelection, districtChoice, districtSelection, streetSelection } from "./cityMaps";

const map = {
  reference: { mapId: "region", revision: "one" },
  realScale: null,
} as unknown as MapDescriptor;
function feature(
  kind: string,
  geometry: PublishedFeature["geometry"],
  attributes?: Record<string, unknown>
): PublishedFeature {
  return {
    id: `${kind}-1`,
    spaceId: "surface",
    name: "Rivassanrema",
    kind,
    geometry,
    attributes,
  } as unknown as PublishedFeature;
}
const square: RegionGeometry = {
  type: "Polygon",
  coordinates: [
    [
      [0, 0],
      [10, 0],
      [10, 10],
      [0, 10],
      [0, 0],
    ],
  ],
};

describe("city and district maps", () => {
  it("a city-scale settlement on a regional map opens a city map at that settlement", () => {
    const cityFeature = feature(
      "settlement",
      { type: "Point", coordinates: [5, 7] },
      { order: "city", population: 33_800, cityMapEligible: true }
    );
    const opened = citySelection(map, cityFeature);
    expect(opened?.city).toEqual({ settlement: "settlement-1" });
    expect(opened?.selection.parent).toEqual(map.reference);
    expect(opened?.selection.regionPath).toEqual([]);
    expect(streetSelection(map, cityFeature)).toBeNull();
    // A real-scale map's settlements are already its towns.
    expect(
      citySelection({ ...map, realScale: {} } as unknown as MapDescriptor, cityFeature)
    ).toBeNull();
    expect(citySelection(map, feature("district", square))).toBeNull();
    expect(citySelection(map, feature("settlement", square))?.selection.geometry).toEqual(square);
  });

  it("hamlets and small towns skip the city phase and open directly in street view", () => {
    const hamlet = feature(
      "settlement",
      { type: "Point", coordinates: [5, 7] },
      { order: "village", population: 300, cityMapEligible: false }
    );
    expect(citySelection(map, hamlet)).toBeNull();
    const hamletStreet = streetSelection(map, hamlet);
    expect(hamletStreet?.realScale).toEqual({ kind: "ground", hexSize: "10m", hexesAcross: 80 });
    expect(hamletStreet?.selection.featureIds).toEqual(["settlement-1"]);

    const smallTown = feature(
      "settlement",
      { type: "Point", coordinates: [5, 7] },
      { order: "marketTown", population: 3_150, cityMapEligible: false }
    );
    expect(citySelection(map, smallTown)).toBeNull();
    expect(streetSelection(map, smallTown)?.realScale).toEqual({
      kind: "ground",
      hexSize: "30m",
      hexesAcross: 60,
    });
  });

  it("a city map's district opens a real-scale map over its own outline", () => {
    const selection = districtSelection(map, feature("district", square));
    expect(selection?.geometry).toEqual(square);
    expect(selection?.regionPath).toHaveLength(1);
    expect(selection?.regionPath[0]).toMatchObject({ id: "district-1", geometry: square });
    expect(districtChoice.kind).toBe("ground");
    expect(
      districtSelection(map, feature("settlement", { type: "Point", coordinates: [1, 1] }))
    ).toBeNull();
  });
});

it("recognizes Copperhead urbanCapable and tier attributes for city and street entry", () => {
  const metro = feature(
    "settlement",
    { type: "Point", coordinates: [5, 7] },
    { tier: "metropolis", population: 60_000 }
  );
  expect(citySelection(map, metro)?.city).toEqual({ settlement: "settlement-1" });

  const urbanTown = feature(
    "settlement",
    { type: "Point", coordinates: [5, 7] },
    { tier: "town", urbanCapable: true, population: 4_000 }
  );
  expect(citySelection(map, urbanTown)?.city).toEqual({ settlement: "settlement-1" });

  const ruralTown = feature(
    "settlement",
    { type: "Point", coordinates: [5, 7] },
    { tier: "town", urbanCapable: false, population: 2_000 }
  );
  expect(citySelection(map, ruralTown)).toBeNull();
  expect(streetSelection(map, ruralTown)?.realScale).toEqual({
    kind: "ground",
    hexSize: "30m",
    hexesAcross: 60,
  });

  const outpost = feature(
    "settlement",
    { type: "Point", coordinates: [5, 7] },
    { tier: "outpost", population: 180 }
  );
  expect(citySelection(map, outpost)).toBeNull();
  expect(streetSelection(map, outpost)?.realScale).toEqual({
    kind: "ground",
    hexSize: "10m",
    hexesAcross: 80,
  });
});
