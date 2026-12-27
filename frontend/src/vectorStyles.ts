import { cityGroundStyle, outlinedCityRoad } from "./cityGroundStyle";
import LineString from "ol/geom/LineString.js";
import { Circle, Fill, Stroke, Style, Text } from "ol/style.js";
import type { LayerStyle } from "./types";
import type { RenderFeature } from "./renderFeature";
import type { Style as SymbolStyle, Symbolizer, WellKnownName } from "geostyler-style";
import { magicPlacePresentations, type MagicPlaceSymbol } from "./geographySurfaces";
import { kindFamilies } from "./biomePresentation";
import { magicPlaceStyle } from "./magicStyles";
import { settlementStyle } from "./settlementStyles";
import { waterStyle } from "./waterStyles";
import { atlasColour } from "./drawnSymbols";

const wellKnownMarks: Record<MagicPlaceSymbol, WellKnownName> = {
  circle: "circle",
  square: "square",
  diamond: "square",
  triangle: "triangle",
  star: "star",
  cross: "cross",
};
/** Magic places keep their rule colour and mark so a spring never looks like a crush zone. */
function magicSymbolRules(symbolizers: Symbolizer[]) {
  return [
    ...Object.entries(magicPlacePresentations).map(([rule, presentation]) => ({
      name: rule.replace(/^./, (c) => c.toUpperCase()),
      filter: ["==", "rule", rule] as ["==", string, string],
      symbolizers: symbolizers.map((symbol) => ({
        ...symbol,
        color: presentation.color,
        ...(symbol.kind === "Fill" ? { outlineColor: presentation.color } : {}),
        ...(symbol.kind === "Mark" ? { wellKnownName: wellKnownMarks[presentation.symbol] } : {}),
      })),
    })),
    { name: "Other magical places", elseRule: true, symbolizers },
  ];
}

export function defaultSymbolStyle(
  name: string,
  style: LayerStyle,
  geometries: string[]
): SymbolStyle {
  const kinds = new Set(geometries);
  const layerId = style.layerId.replace(/^vector:/, "");
  const areas = [
    "ecology",
    "biomes",
    "soils",
    "magic",
    "ice",
    "wildlife",
    "resources",
    "hazards",
    "realms",
    "cultures",
  ];
  if (areas.includes(layerId)) kinds.add("Polygon");
  const symbolizers: Symbolizer[] = [];
  if ([...kinds].some((kind) => kind.includes("Polygon")))
    symbolizers.push({
      kind: "Fill",
      color: style.color,
      fillOpacity: 0.3,
      outlineColor: style.color,
      outlineWidth: 2,
    });
  if ([...kinds].some((kind) => kind.includes("Line")))
    symbolizers.push({ kind: "Line", color: style.color, width: 2 });
  if (!symbolizers.length || [...kinds].some((kind) => kind.includes("Point")))
    symbolizers.push({ kind: "Mark", wellKnownName: "circle", color: style.color, radius: 5 });
  if (style.labels)
    symbolizers.push({ kind: "Text", label: "{{name}}", color: style.color, size: 12 });
  if (layerId === "magic") return { name, rules: magicSymbolRules(symbolizers) };
  const families = kindFamilies(layerId);
  if (!families) return { name, rules: [{ name: "Default", symbolizers }] };
  return {
    name,
    rules: [
      ...families.map((biome) => ({
        name: biome.name,
        filter: ["==", "kind", biome.kind] as ["==", string, string],
        symbolizers: symbolizers.map((symbol) => ({
          ...symbol,
          color: biome.color,
          ...(symbol.kind === "Fill" ? { outlineColor: biome.color } : {}),
        })),
      })),
      { name: "Other ecological features", elseRule: true, symbolizers },
    ],
  };
}

export function matchesTextFilter(feature: RenderFeature, style: LayerStyle) {
  return (
    !style.filter ||
    JSON.stringify([feature.name, feature.attributes])
      .toLowerCase()
      .includes(style.filter.toLowerCase())
  );
}
/** A record named only by its type ("Cirques 12") draws without a label. */
function labelling(feature: RenderFeature, style: LayerStyle): LayerStyle {
  return style.labels && feature.attributes.nameStatus === "label"
    ? { ...style, labels: false }
    : style;
}
function politicalRegionStyle(feature: RenderFeature, style: LayerStyle) {
  return new Style({
    stroke: new Stroke({ color: style.color, width: 0.7, lineDash: [6, 4] }),
    text: style.labels
      ? new Text({
          text: feature.name,
          font: "11px system-ui",
          fill: new Fill({ color: style.color }),
        })
      : undefined,
  });
}
function domainFeatureStyle(feature: RenderFeature, layerStyle: LayerStyle, style: LayerStyle) {
  if (feature.kind === "settlement") return settlementStyle(feature, style);
  if (feature.kind === "politicalRegion") return politicalRegionStyle(feature, style);
  const family = layerStyle.layerId.replace(/^vector:/, "");
  if (family === "realms" || feature.kind === "realm") return realmStyle(feature, style);
  if (family === "magic" && typeof feature.attributes.rule === "string")
    return magicPlaceStyle(feature, layerStyle);
  return null;
}
export function featureStyle(
  feature: RenderFeature,
  layerStyle: LayerStyle,
  resolution: number,
  realScale?: boolean
) {
  const style = labelling(feature, layerStyle);
  if (!matchesTextFilter(feature, style)) return [];
  return (
    domainFeatureStyle(feature, layerStyle, style) ??
    outlinedCityRoad(feature, resolution, style.color, style.labels) ??
    cityGroundStyle(feature, false, style.labels, realScale ? resolution : undefined) ??
    geographicStyle(feature, style, resolution)
  );
}
function realmIdentity(feature: RenderFeature) {
  const relation = feature.relations.find((r) =>
    ["sovereign", "controlledBy", "claimedBy", "administeredBy"].includes(r.kind)
  )?.targetId;
  if (relation) return relation;
  const entityId = (feature as { entityId?: unknown }).entityId;
  return typeof entityId === "string" && entityId ? entityId : feature.id;
}
function realmStyle(feature: RenderFeature, style: LayerStyle) {
  const color = atlasColour(realmIdentity(feature));
  const claim = feature.kind === "claim";
  return new Style({
    fill: new Fill({ color: color + (claim ? "28" : "52") }),
    stroke: new Stroke({
      color,
      width: claim ? 1.5 : 2,
      lineDash: claim ? [7, 5] : undefined,
    }),
    text: style.labels
      ? new Text({
          text: feature.name.toUpperCase(),
          font: "600 12px Georgia, serif",
          fill: new Fill({ color }),
          stroke: new Stroke({ color: "#203739", width: 3 }),
        })
      : undefined,
  });
}
function featureColor(feature: RenderFeature, style: LayerStyle) {
  const route = routeVisual(feature);
  if (route?.color) return route.color;
  const eco = ecologicalColor(feature);
  if (eco) return eco;
  if (feature.layerId === "cultures") return atlasColour(realmIdentity(feature));
  return style.color;
}
function featureLineDash(feature: RenderFeature) {
  if (feature.kind === "fault") return [6, 4];
  if (feature.layerId === "claims") return [7, 5];
  return routeLineDash(feature);
}
function geographicStyle(feature: RenderFeature, style: LayerStyle, resolution: number) {
  const water = waterStyle(feature, style, resolution);
  if (water) return water;
  const color = featureColor(feature, style);
  const result = new Style({
    text: style.labels
      ? new Text({
          text: feature.name,
          font: "12px system-ui",
          fill: new Fill({ color }),
          stroke: new Stroke({ color: "#203739", width: 3 }),
        })
      : undefined,
    stroke: new Stroke({
      color,
      width: featureStrokeWidth(feature, resolution),
      lineDash: featureLineDash(feature),
    }),
    fill: new Fill({ color: color + (feature.layerId === "geology" ? "18" : "64") }),
    image: new Circle({
      radius: pointRadius(feature),
      fill: new Fill({ color }),
      stroke: new Stroke({ color: "#233638", width: 1.5 }),
    }),
  });
  return profiledLineStyles(feature, result, color, resolution);
}
/** A landmark stands out from the detected landforms around it. */
function pointRadius(feature: RenderFeature) {
  if (feature.kind === "landmark") return 6;
  if (feature.layerId === "geology") return 2;
  return feature.kind === "settlement" ? 4 : 5;
}
function featureStrokeWidth(feature: RenderFeature, resolution: number) {
  if (feature.kind === "landmark") return 2.5;
  return feature.layerId === "geology"
    ? Math.min(1, 0.4 + 600 / resolution)
    : physicalStrokeWidth(feature, resolution);
}
function ecologicalColor(feature: RenderFeature) {
  const families: readonly { kind: string; color: string }[] | null = kindFamilies(feature.layerId);
  return families?.find((biome) => biome.kind === feature.kind)?.color ?? null;
}
function profiledLineStyles(
  feature: RenderFeature,
  base: Style,
  color: string,
  resolution: number
) {
  const widths = feature.attributes.widths;
  if (
    feature.geometry.type !== "LineString" ||
    !Array.isArray(widths) ||
    widths.length !== feature.geometry.coordinates.length ||
    (feature.kind === "river" && riverWidth(feature) / resolution <= 1)
  )
    return base;
  base.setStroke(null);
  const coordinates = feature.geometry.coordinates;
  return [
    base,
    ...coordinates.slice(1).map(
      (coordinate, i) =>
        new Style({
          geometry: new LineString([coordinates[i], coordinate]),
          stroke: new Stroke({
            color,
            lineDash: feature.kind === "river" ? stretchDash(feature, i) : undefined,
            width: segmentWidth(
              feature,
              (Number(widths[i]) + Number(widths[i + 1])) / 2,
              resolution
            ),
          }),
        })
    ),
  ];
}
function physicalStrokeWidth(feature: RenderFeature, resolution: number) {
  if (feature.kind === "fault") return 1;
  if (feature.layerId === "roads") return routeStrokeWidth(feature);
  if (feature.kind !== "river") return 2;
  return channelStrokeWidth(riverWidth(feature), resolution);
}
/** Routes read by class and kind: highways bold, roads solid, trails dashed, water blue, veil violet. */
interface RouteVisual {
  color?: string;
  width: number;
  lineDash?: number[];
}
const routeVisuals: Record<string, RouteVisual> = {
  highway: { color: "#a64532", width: 2.8 },
  road: { width: 1.8 },
  track: { color: "#8f7754", width: 1.0, lineDash: [4, 4] },
  trail: { color: "#8f7754", width: 1.0, lineDash: [4, 4] },
  river: { color: "#3b7ea1", width: 1.8 },
  "river-route": { color: "#3b7ea1", width: 1.8 },
  coastal: { color: "#2f6c8f", width: 1.5, lineDash: [6, 4, 2, 4] },
  ocean: { color: "#245a7a", width: 1.3, lineDash: [2, 5] },
  "sea-lane": { color: "#2f6c8f", width: 1.4, lineDash: [6, 4, 2, 4] },
  lane: { width: 1.2, lineDash: [6, 6] },
  veil: { color: "#8d5ec2", width: 2.0, lineDash: [8, 4, 2, 4] },
  "veil-crossing": { color: "#8d5ec2", width: 2.0, lineDash: [8, 4, 2, 4] },
};
function routeVisual(feature: RenderFeature): RouteVisual | null {
  if (feature.layerId !== "roads") return null;
  const roadClass =
    typeof feature.attributes.roadClass === "string" ? feature.attributes.roadClass : null;
  return (roadClass && routeVisuals[roadClass]) || routeVisuals[feature.kind] || routeVisuals.road;
}
function routeStrokeWidth(feature: RenderFeature) {
  return routeVisual(feature)?.width ?? routeVisuals.road.width;
}
/** A river that runs only in its wet season is a broken line; a bed with no river is dotted. */
const seasonalDash = [8, 5],
  dryDash = [1, 5];
function waterLineDash(feature: RenderFeature) {
  if (feature.attributes.regime === "dry") return dryDash;
  return feature.attributes.regime === "seasonal" ? seasonalDash : undefined;
}
/** How a stretch between two points of a river's course is drawn, by its months in flow. */
function stretchDash(feature: RenderFeature, i: number) {
  const months = feature.attributes.flowingMonths;
  if (!Array.isArray(months)) return waterLineDash(feature);
  const flowing = Math.min(Number(months[i]), Number(months[i + 1]));
  return flowing >= 11.5 ? undefined : flowing >= 0.5 ? seasonalDash : dryDash;
}
/** Trails, sea lanes and veil crossings are patterned; roads, highways and river routes are solid. */
function routeLineDash(feature: RenderFeature) {
  if (feature.layerId === "rivers") return waterLineDash(feature);
  return routeVisual(feature)?.lineDash;
}
function riverWidth(feature: RenderFeature) {
  const samples = feature.attributes.widths;
  const width = Array.isArray(samples)
    ? samples.reduce<number>(
        (maximum, value) =>
          typeof value === "number" && Number.isFinite(value) ? Math.max(maximum, value) : maximum,
        0
      )
    : Number(feature.attributes.widthM ?? feature.attributes.width ?? 0);
  return Number.isFinite(width) && width > 0 ? width : 10;
}
function channelStrokeWidth(width: number, resolution: number) {
  // Unresolved rivers retain a width hierarchy; close zoom uses bank-to-bank width.
  const symbol = 0.35 + 0.35 * Math.log2(1 + width / 10);
  return Math.max(symbol, width / resolution);
}
function segmentWidth(feature: RenderFeature, width: number, resolution: number) {
  return feature.kind === "river"
    ? channelStrokeWidth(width, resolution)
    : Math.max(1.7, width / resolution);
}
