import { expect, it } from "vitest";
import { Circle, Style, RegularShape } from "ol/style.js";
import { featureStyle, defaultSymbolStyle } from "./vectorStyles";
import { rectangle } from "./presentation";
import { biomeFamilies } from "./biomePresentation";
import { magicPlacePresentations } from "./geographySurfaces";
import Parser from "geostyler-openlayers-parser";
import type { LayerStyle } from "./types";
import type { RenderFeature } from "./renderFeature";

const layer: LayerStyle = {
  color: "#226699",
  labels: false,
  layerId: "rivers",
  visible: true,
  opacity: 1,
  minScale: 0,
};
function river(widths: number[]): RenderFeature {
  return {
    id: "river",
    name: "River",
    kind: "river",
    layerId: "rivers",
    geometry: { type: "LineString", coordinates: widths.map((_, i) => [i * 1000, i * 500]) },
    attributes: { widths },
    relations: [],
  };
}
function styles(feature: RenderFeature, resolution: number) {
  const style = featureStyle(feature, layer, resolution);
  return (Array.isArray(style) ? style : [style]) as Style[];
}
function width(feature: RenderFeature, resolution: number) {
  return styles(feature, resolution)
    .map((style) => style.getStroke()?.getWidth())
    .filter((value) => value !== undefined) as number[];
}

it("retains the hierarchy of shared city journeys at overview scale", () => {
  const road = { ...river([10, 10]), kind: "thoroughfare", layerId: "roads" };
  const main = { ...road, attributes: { widths: [24, 24], arterialStrength: 0.7 } };
  const feeder = { ...road, attributes: { widths: [10, 10], arterialStrength: 0.1 } };
  expect(width(main, 50)[0]).toBeGreaterThan(width(feeder, 50)[0] * 2);
  expect(width(main, 1)[0]).toBe(24);
  expect(width({ ...road, attributes: { widthM: 7 } }, 0.5)[0]).toBe(14);
});

it("distinguishes unresolved tributaries and trunks at continental zoom without splitting every segment", () => {
  const small = river([10, 12, 15]),
    large = river([100, 150, 230]);
  expect(width(small, 5000)[0]).toBeLessThan(width(large, 5000)[0]);
  expect(width(small, 5000)[0]).toBeLessThan(1);
  expect(styles(large, 5000)).toHaveLength(1);
});

it("distinguishes political seats without using zoom to add or remove settlement features", () => {
  const town: RenderFeature = {
    ...river([]),
    kind: "settlement",
    layerId: "settlements",
    geometry: { type: "Point", coordinates: [0, 0] },
    attributes: { population: 6000, settlementRole: "capital" },
  };
  for (const resolution of [10000, 1]) {
    const capital = styles(town, resolution)[0];
    expect((capital.getImage() as RegularShape).getPoints()).toBe(5);
    expect(capital.getImage()!.getDeclutterMode()).toBe("declutter");
    const regional = styles(
      { ...town, attributes: { ...town.attributes, settlementRole: "regionalCapital" } },
      resolution
    )[0];
    expect((regional.getImage() as RegularShape).getPoints()).toBe(4);
    expect(capital.getZIndex()).toBeGreaterThan(regional.getZIndex()!);
  }
});

it("shows occupied City ground with labels off and leaves district interiors visible", () => {
  const ground = { ...river([]), geometry: rectangle(0, 0, 100, 100), kind: "urbanGround" };
  const paint = (use: string, secondaryUse?: string) =>
    styles({ ...ground, attributes: { groundUse: use, secondaryUse } }, 100)[0]
      .getFill()
      ?.getColor();
  expect(paint("Civic precinct")).toBeTruthy();
  expect(paint("Crowded housing")).not.toEqual(paint("Civic precinct"));
  expect(paint("Crowded housing", "Trade frontage")).not.toEqual(
    paint("Crowded housing", "Working ground")
  );
  expect(styles({ ...ground, kind: "district" }, 100)[0].getFill()).toBeFalsy();
  const block = { ...ground, kind: "cityBlock", attributes: { use: "civic" } };
  expect(styles(block, 100)[0].getFill()?.getColor()).toEqual(paint("Civic precinct"));
});

it("uses physical bank widths and the longitudinal width profile at close zoom", () => {
  const feature = river([50, 100, 200]);
  expect(width(feature, 1)).toEqual([75, 150]);
  expect(width(feature, 10)[0]).toBeLessThan(width(feature, 1)[0]);
  expect(feature.attributes.widths).toEqual([50, 100, 200]);
});

it("keeps non-river line symbols and manual river lines usable", () => {
  expect(width({ ...river([10, 10]), kind: "road", attributes: {} }, 5000)).toEqual([2]);
  expect(width({ ...river([10, 10]), attributes: {} }, 5000)[0]).toBeGreaterThan(0);
});
it("distinguishes subsurface fault traces from topographic and landform boundaries", () => {
  const fault = { ...river([10, 10]), kind: "fault", layerId: "faults", attributes: {} };
  const style = styles(fault, 5000)[0];
  expect(style.getStroke()?.getLineDash()).toEqual([6, 4]);
  expect(style.getStroke()?.getWidth()).toBe(1);
});

it("uses biome colors for ecological polygons and preserves thematic rules in GeoStyler", async () => {
  const ecology = { ...layer, layerId: "ecology", color: "#588860" };
  const colors = ["forest", "wetland", "ember", "grassland"].map((kind) => {
    const feature = {
      ...river([]),
      kind,
      layerId: "ecology",
      geometry: rectangle(0, 0, 100, 100),
      attributes: { biome: "Named region" },
    };
    const style = featureStyle(feature, ecology, 1000) as Style;
    expect(style.getStroke()?.getColor()).toBe(biomeFamilies.find((b) => b.kind === kind)!.color);
    return style.getFill()?.getColor();
  });
  expect(new Set(colors).size).toBe(4);
  const symbols = defaultSymbolStyle("Biomes", ecology, ["Polygon"]);
  expect(symbols.rules.find((rule) => rule.name === "Ember grove")?.filter).toEqual([
    "==",
    "kind",
    "ember",
  ]);
  const parsed = await new Parser().writeStyle(symbols);
  expect(parsed.errors ?? []).toEqual([]);
});
it("marks generated magic places by rule so springs, vents and crush zones differ", async () => {
  const magic = { ...layer, layerId: "magic", color: "#c199ee" };
  const place = (system: string, rule: string): RenderFeature => ({
    ...river([]),
    kind: `${system}:${rule}`,
    layerId: "magic",
    geometry: { type: "Point", coordinates: [0, 0] },
    attributes: { system, rule, placeType: rule },
  });
  const styled = ["spring", "vent", "crush", "field"].map(
    (rule) =>
      featureStyle(place(rule === "crush" ? "pressure" : "fire", rule), magic, 1000) as Style
  );
  expect(new Set(styled.map((style) => style.getStroke()?.getColor())).size).toBe(4);
  expect(styled[0].getStroke()?.getColor()).toBe(magicPlacePresentations.spring.color);
  expect((styled[1].getImage() as RegularShape).getPoints()).toBe(4);
  expect(styled[0].getImage()).toBeInstanceOf(Circle);
  const authored = { ...place("fire", "spring"), kind: "magicSource", attributes: {} };
  expect((featureStyle(authored, magic, 1000) as Style).getStroke()?.getColor()).toBe(magic.color);
  const symbols = defaultSymbolStyle("Magic", magic, ["Point"]);
  expect(symbols.rules.find((rule) => rule.name === "Vent")?.filter).toEqual([
    "==",
    "rule",
    "vent",
  ]);
  const parsed = await new Parser().writeStyle(symbols);
  expect(parsed.errors ?? []).toEqual([]);
});

it("differentiates major, minor, and stream rivers, seasonal regimes, and lake tiers", () => {
  const mkRiver = (hierarchy: string, widthM: number, regime = "perennial"): RenderFeature => ({
    ...river([]),
    geometry: {
      type: "LineString",
      coordinates: [
        [0, 0],
        [1000, 500],
      ],
    },
    attributes: { hierarchy, widthM, regime },
  });
  const trunk = styles(mkRiver("trunk", 220), 2000)[0];
  const major = styles(mkRiver("major", 80), 2000)[0];
  const minor = styles(mkRiver("minor", 25), 2000)[0];
  const stream = styles(mkRiver("stream", 3), 2000)[0];
  const seasonal = styles(mkRiver("minor", 18, "seasonal"), 2000)[0];
  const dry = styles(mkRiver("stream", 5, "dry"), 2000)[0];

  expect(trunk.getStroke()!.getWidth()!).toBeGreaterThan(major.getStroke()!.getWidth()!);
  expect(major.getStroke()!.getWidth()!).toBeGreaterThan(minor.getStroke()!.getWidth()!);
  expect(minor.getStroke()!.getWidth()!).toBeGreaterThan(stream.getStroke()!.getWidth()!);
  expect(trunk.getStroke()!.getColor()).not.toBe(major.getStroke()!.getColor());
  expect(major.getStroke()!.getColor()).not.toBe(stream.getStroke()!.getColor());
  expect(seasonal.getStroke()!.getLineDash()).toEqual([8, 5]);
  expect(dry.getStroke()!.getLineDash()).toEqual([2, 5]);

  const lakeLayer = { ...layer, layerId: "lakes", color: "#3b7ab5" };
  const mkLake = (hierarchy: string, saline = false): RenderFeature => ({
    ...river([]),
    kind: "lake",
    layerId: "lakes",
    geometry: rectangle(0, 0, 1000, 1000),
    attributes: { hierarchy, saline },
  });
  const majorLake = featureStyle(mkLake("major"), lakeLayer, 2000) as Style;
  const pond = featureStyle(mkLake("pond"), lakeLayer, 2000) as Style;
  const saltLake = featureStyle(mkLake("major", true), lakeLayer, 2000) as Style;

  expect(majorLake.getStroke()!.getWidth()!).toBeGreaterThan(pond.getStroke()!.getWidth()!);
  expect(majorLake.getFill()!.getColor()).not.toBe(pond.getFill()!.getColor());
  expect(saltLake.getStroke()!.getColor()).toBe("#d8d2b2");
});

it("renders terrain-carved local magic formations with craft colour and readable site title", () => {
  const magic = { ...layer, layerId: "vector:magic", color: "#c199ee", labels: true };
  const formation: RenderFeature = {
    ...river([]),
    name: "Thermal fissures 340",
    kind: "thermal-fissure",
    layerId: "magic",
    geometry: rectangle(1000, 2000, 1400, 2300),
    attributes: {
      system: "fire",
      rule: "vent",
      title: "Thermal fissure",
      scaleTier: "local",
      nameStatus: "label",
      reason: "Thermal fissure shaped by volcano, fault fracture",
    },
  };
  const rendered = featureStyle(formation, magic, 50) as Style;
  expect(rendered).toBeInstanceOf(Style);
  expect(rendered.getStroke()?.getColor()).toBe(magicPlacePresentations.vent.color);
  expect(rendered.getText()?.getText()).toBe("Thermal fissure");
  expect(rendered.getZIndex()).toBeGreaterThan(30);
});

it("suppresses ordinal fallback labels on unnamed and subordinate water features", () => {
  const rivers = { ...layer, layerId: "vector:rivers", color: "#3878b0", labels: true };
  const subordinateFalls: RenderFeature = {
    ...river([]),
    name: "Waterfalls 536",
    kind: "waterfall",
    layerId: "rivers",
    attributes: { dropMetres: 24, nameStatus: "label" },
  };
  const namedFalls: RenderFeature = {
    ...subordinateFalls,
    name: "Namso Falls",
    attributes: { dropMetres: 120, place: "waterfall" },
  };
  const subStyles = featureStyle(subordinateFalls, rivers, 10) as Style[];
  const namedStyles = featureStyle(namedFalls, rivers, 10) as Style[];
  expect(subStyles.every((s) => !s.getText())).toBe(true);
  expect(namedStyles.some((s) => s.getText()?.getText() === "Namso Falls")).toBe(true);
});

it("gives vector:realms per-polity atlas colours and polygon defaults for realms and cultures", () => {
  const realms = { ...layer, layerId: "vector:realms", color: "#d49f79", labels: true };
  const realm = (id: string, entityId: string, name: string): RenderFeature => ({
    ...river([]),
    id,
    name,
    kind: "realm",
    layerId: "realms",
    geometry: rectangle(0, 0, 1000, 1000),
    attributes: { form: "merchant-league" },
    relations: [],
    ...({ entityId } as object),
  });
  const first = featureStyle(realm("r-1", "polity-alpha", "Alpha League"), realms, 500) as Style;
  const second = featureStyle(realm("r-2", "polity-beta", "Beta Crown"), realms, 500) as Style;
  expect(first.getStroke()?.getColor()).not.toBe(realms.color);
  expect(first.getFill()?.getColor()).not.toBe(second.getFill()?.getColor());
  expect(first.getText()?.getText()).toBe("ALPHA LEAGUE");

  const realmSymbols = defaultSymbolStyle("Realms", realms, []);
  expect(realmSymbols.rules[0].symbolizers.some((s) => s.kind === "Fill")).toBe(true);
  const cultureSymbols = defaultSymbolStyle(
    "Peoples",
    { ...layer, layerId: "vector:cultures", color: "#87b7a0" },
    []
  );
  expect(cultureSymbols.rules[0].symbolizers.some((s) => s.kind === "Fill")).toBe(true);
});

it("styles all Copperhead road kinds and roadClass values distinctly", () => {
  const roads = { ...layer, layerId: "vector:roads", color: "#ac8553" };
  const way = (kind: string, roadClass?: string): Style =>
    featureStyle(
      {
        ...river([10, 10]),
        kind,
        layerId: "roads",
        attributes: roadClass ? { roadClass } : {},
      },
      roads,
      500
    ) as Style;
  const highway = way("highway", "highway");
  const road = way("road", "road");
  const trail = way("trail", "track");
  const riverRoute = way("river-route", "river");
  const coastal = way("sea-lane", "coastal");
  const ocean = way("sea-lane", "ocean");
  const veil = way("veil-crossing", "veil");

  expect(highway.getStroke()!.getWidth()!).toBeGreaterThan(road.getStroke()!.getWidth()!);
  expect(road.getStroke()!.getWidth()!).toBeGreaterThan(trail.getStroke()!.getWidth()!);
  expect(highway.getStroke()!.getLineDash()).toBeNull();
  expect(trail.getStroke()!.getLineDash()).toEqual([4, 4]);
  expect(riverRoute.getStroke()!.getColor()).toBe("#3b7ea1");
  expect(coastal.getStroke()!.getLineDash()).toEqual([6, 4, 2, 4]);
  expect(ocean.getStroke()!.getLineDash()).toEqual([2, 5]);
  expect(veil.getStroke()!.getColor()).toBe("#8d5ec2");
  expect(veil.getStroke()!.getLineDash()).toEqual([8, 4, 2, 4]);
});

it("ranks metropolis above city and outpost below village, falling back to tier", () => {
  const base: RenderFeature = {
    ...river([]),
    kind: "settlement",
    layerId: "settlements",
    geometry: { type: "Point", coordinates: [0, 0] },
    attributes: { population: 5000 },
  };
  const metro = styles({ ...base, attributes: { population: 5000, tier: "metropolis" } }, 500)[0];
  const city = styles({ ...base, attributes: { population: 5000, tier: "city" } }, 500)[0];
  const village = styles(
    { ...base, attributes: { population: 5000, settlementRole: "village" } },
    500
  )[0];
  const outpost = styles({ ...base, attributes: { population: 5000, tier: "outpost" } }, 500)[0];
  expect(metro.getZIndex()!).toBeGreaterThan(city.getZIndex()!);
  expect(village.getZIndex()!).toBeGreaterThan(outpost.getZIndex()!);
  expect((metro.getImage() as RegularShape).getPoints()).toBe(6);
  expect((outpost.getImage() as RegularShape).getRadius()).toBeLessThan(4);
});
