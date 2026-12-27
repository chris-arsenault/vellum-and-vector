import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import type { Style } from "ol/style.js";
import type { Geometry as MapGeometry, MapFeature, MapReader } from "@atlas/map";
import { descriptor } from "./testSupport/mapProductFixture";
import { rectangle } from "./presentation";
import { publishedDrawingContent } from "./publishedIllustrationData";
import { territoryWashes } from "./publishedDrawing";
import { cartographicFeatureStyle, type DrawnStyleContext } from "./drawnStyles";
import { atlasColour } from "./drawnSymbols";
import { cartographicLegend } from "./cartographicLegend";
import { defaultCartographicPresentation } from "./cartographicPresentation";
import { PublishedFeatureInformation } from "./PublishedFeatureInformation";
import {
  peoplesSegments,
  placeCharacter,
  placeWays,
  realmTerritories,
  settlementEntityIds,
  settlementStandingLabel,
  type SettlementFeature,
} from "./settlementSurfaceData";
import type { CartographicPresentation, LayerStyle } from "./types";
import type { PublishedFeature } from "./publishedAppearance";

const baseView: CartographicPresentation = {
  ...defaultCartographicPresentation(),
  mode: "drawn",
  style: "wash",
  subject: "political",
  terrain: false,
  labels: true,
  clip: false,
};

function realmMapFixture() {
  const map = descriptor("realms-test");
  map.layers[0].id = "vector:realms";
  map.layers[0].name = "Realms";
  map.layers[0].catalog.featureTypes = [
    {
      id: '["realms","realm",""]',
      kind: "realm",
      label: "Realms",
      path: ["Realms", "Realms", "Realms"],
      magicDepiction: null,
      count: 2,
      geometries: ["Polygon"],
      footprints: false,
    },
  ];
  map.layers[0].catalog.defaultStyle = {
    visible: true,
    opacity: 1,
    color: "#d49f79",
    labels: true,
    minScale: 0,
    types: {},
    groups: {},
    symbols: null,
    filter: null,
  };
  const makeRealm = (id: string, entityId: string, name: string, x: number): MapFeature => ({
    id,
    name,
    entityId,
    spaceId: "surface",
    layerId: "vector:realms",
    kind: "realm",
    typeId: '["realms","realm",""]',
    catalog: { values: {}, origin: "Generated geography", mapOnly: false },
    geometry: rectangle(x, 0, x + 500, 500) as MapGeometry,
    footprint: null,
    attributes: { form: "feudal-kingdom", areaKm2: 25000 },
    relations: [],
    causes: [],
  });
  return {
    map,
    features: [
      makeRealm("realm-feat-1", "polity-1", "Sunward Crown", 0),
      makeRealm("realm-feat-2", "polity-2", "Ashen League", 600),
    ],
  };
}

it("paints drawn-mode territory washes, uppercase serif labels and legend entries for realms", () => {
  const { map, features } = realmMapFixture();
  const styles: LayerStyle[] = [
    {
      layerId: "vector:realms",
      visible: true,
      opacity: 1,
      color: "#d49f79",
      labels: true,
      minScale: 0,
    },
  ];
  const drawing = {
    oceans: [],
    coastEchoes: [],
    mask: null,
    features: features.map((f) => ({
      id: f.id,
      geometry: f.geometry,
      intersectsSubject: true,
      labelGeometry: { type: "Point", coordinates: [250, 250] } as MapGeometry,
      labelWidth: 500,
      placeAnchor: [250, 250] as [number, number],
    })),
  };
  const content = publishedDrawingContent(
    {
      map,
      features,
      entities: [],
      view: baseView,
      styles,
      footprint: rectangle(0, 0, 1200, 600),
      ancestry: [],
    },
    drawing
  );

  const washes = territoryWashes(content);
  expect(washes).toHaveLength(2);
  expect((washes[0].getStyle() as Style).getFill()?.getColor()).not.toEqual(
    (washes[1].getStyle() as Style).getFill()?.getColor()
  );

  const legend = cartographicLegend({
    ...content,
    footprint: rectangle(0, 0, 1200, 600),
    fields: [],
  });
  expect(legend).toEqual([
    { name: "Sunward Crown", color: atlasColour("polity-1"), mark: "wash" },
    { name: "Ashen League", color: atlasColour("polity-2"), mark: "wash" },
  ]);

  const context: DrawnStyleContext = {
    typeId: '["realms","realm",""]',
    name: "Sunward Crown",
    magic: "area",
    view: baseView,
    drawing: drawing.features[0],
  };
  const drawn = cartographicFeatureStyle(content.features[0], content.styles[0], 1, context);
  expect(drawn[0].getStroke()?.getLineDash()).toBeNull();
  expect(drawn[1].getText()?.getText()).toBe("SUNWARD CROWN");
  expect(drawn[1].getText()?.getFont()).toContain("Georgia, serif");
});

it("styles all active Copperhead road kinds in drawn mode", () => {
  const layerStyle: LayerStyle = {
    layerId: "roads",
    visible: true,
    opacity: 1,
    color: "#ac8553",
    labels: false,
    minScale: 0,
  };
  const drawRoad = (kind: string, roadClass: string) => {
    const feature = {
      id: `way-${kind}`,
      name: kind,
      kind,
      layerId: "roads",
      geometry: {
        type: "LineString" as const,
        coordinates: [
          [0, 0],
          [100, 100],
        ],
      },
      attributes: { roadClass },
      relations: [],
    };
    const context: DrawnStyleContext = {
      typeId: kind,
      name: kind,
      magic: "course",
      view: baseView,
      drawing: {
        id: feature.id,
        geometry: feature.geometry as MapGeometry,
        intersectsSubject: true,
        labelGeometry: feature.geometry as MapGeometry,
        labelWidth: 100,
        placeAnchor: [50, 50],
      },
    };
    return cartographicFeatureStyle(feature, layerStyle, 1, context)[0];
  };

  const highway = drawRoad("highway", "highway");
  const road = drawRoad("road", "road");
  const trail = drawRoad("trail", "track");
  const river = drawRoad("river-route", "river");
  const sea = drawRoad("sea-lane", "ocean");
  const veil = drawRoad("veil-crossing", "veil");

  expect(highway.getStroke()?.getWidth()).toBeGreaterThan(road.getStroke()!.getWidth()!);
  expect(highway.getStroke()?.getLineDash()).toBeNull();
  expect(trail.getStroke()?.getLineDash()).toEqual([2, 4]);
  expect(river.getStroke()?.getColor()).toBe("#4e7680");
  expect(sea.getStroke()?.getLineDash()).toEqual([2, 5]);
  expect(veil.getStroke()?.getColor()).toBe("#6f4b8c");
  expect(veil.getImage()).toBeNull();
});

it("omits area instead of rendering NaN km² when polygon areaKm2 is missing or non-numeric", () => {
  const map = descriptor("area-guard");
  const reader = {} as MapReader;
  const renderInfo = (
    catalogValues: Record<string, unknown>,
    attributes: Record<string, unknown> = {}
  ) =>
    renderToStaticMarkup(
      createElement(PublishedFeatureInformation, {
        map,
        reader,
        feature: {
          id: "poly-1",
          name: "Sunward Crown",
          kind: "realm",
          layerId: "realms",
          mapLayerId: "vector:realms",
          geometry: rectangle(0, 0, 10, 10),
          footprint: null,
          catalog: { values: catalogValues, origin: "Generated", mapOnly: false },
          attributes,
          relations: [],
          causes: [],
        } as unknown as PublishedFeature,
        select: () => {},
        region: () => {},
      })
    );

  expect(renderInfo({})).not.toContain("NaN");
  expect(renderInfo({})).not.toContain("km²");
  expect(renderInfo({ areaKm2: "bad" })).not.toContain("NaN");
  expect(renderInfo({ areaKm2: "" })).not.toContain("km²");
  expect(renderInfo({}, { areaKm2: 8320 })).toContain("km²");
  expect(renderInfo({ areaKm2: 12450 })).toContain("km²");
});

const copperheadSettlement: SettlementFeature = {
  id: "sett-1",
  name: "Saltmere",
  kind: "settlement",
  layerId: "settlements",
  geometry: { type: "Point", coordinates: [0, 0] },
  attributes: {
    tier: "metropolis",
    role: "harbor",
    secondaryRoles: ["market", "fortress"],
    builtCharacter: "Terraced limestone wharves and timber warehouses",
    ecosystem: "coastal-heath",
    causes: ["harbor<-sheltered-bay"],
    polityId: "realm-uuid",
    peoples: [
      { culture: "cult-1", faith: "faith-1", share: 0.7 },
      { culture: "cult-2", faith: "faith-1", share: 0.3 },
    ],
  },
  relations: [],
  causes: ["harbor<-sheltered-bay"],
};

it("extracts Copperhead settlement character, standing label and peoples shares", () => {
  expect(settlementStandingLabel(copperheadSettlement)).toBe("Metropolis");
  expect(placeCharacter(copperheadSettlement)).toEqual({
    roles: ["Harbor", "Market", "Fortress"],
    builtCharacter: "Terraced limestone wharves and timber warehouses",
    ecosystem: "Coastal heath",
    causes: ["harbor<-sheltered-bay"],
  });
  expect(settlementEntityIds(copperheadSettlement).sort()).toEqual([
    "cult-1",
    "cult-2",
    "faith-1",
    "realm-uuid",
  ]);
  const names = {
    "cult-1": { name: "Tidefolk" },
    "cult-2": { name: "Uplanders" },
    "faith-1": { name: "Salt Creed" },
  };
  expect(peoplesSegments(names, copperheadSettlement, "custom").map((s) => s.label)).toEqual([
    "Tidefolk",
    "Uplanders",
  ]);
  expect(peoplesSegments(names, copperheadSettlement, "faith").map((s) => s.label)).toEqual([
    "Salt Creed",
  ]);
});

it("resolves Copperhead ways by first/second endpoints and realm territories by entityId", () => {
  const related: SettlementFeature[] = [
    {
      id: "way-1",
      name: "Salt Road",
      kind: "highway",
      layerId: "roads",
      geometry: {
        type: "LineString",
        coordinates: [
          [0, 0],
          [10, 10],
        ],
      },
      attributes: { first: "sett-1", second: "sett-2", traffic: 420, roadClass: "highway" },
      relations: [],
      causes: [],
    },
    {
      id: "sett-2",
      name: "Oakhaven",
      kind: "settlement",
      layerId: "settlements",
      geometry: { type: "Point", coordinates: [10, 10] },
      attributes: {},
      relations: [],
      causes: [],
    },
    {
      id: "realm-feat-1",
      name: "Crown of Salt",
      kind: "realm",
      layerId: "realms",
      geometry: rectangle(0, 0, 50, 50),
      attributes: {},
      relations: [],
      causes: [],
      ...({ entityId: "realm-uuid" } as object),
    },
  ];
  const ways = placeWays(copperheadSettlement, related);
  expect(ways).toHaveLength(1);
  expect(ways[0].other?.name).toBe("Oakhaven");
  expect(ways[0].travellers).toBe(420);
  expect(realmTerritories(copperheadSettlement, related).map((t) => t.id)).toEqual([
    "realm-feat-1",
  ]);
});
