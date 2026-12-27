import { cityGroundStyle, cityRoadStyle } from "./cityGroundStyle";
import { Circle, Fill, Stroke, Style, Text } from "ol/style.js";
import GeoJSON from "ol/format/GeoJSON.js";
import Point from "ol/geom/Point.js";
import type { LayerStyle } from "./types";
import type { MagicDepiction, RenderFeature } from "./renderFeature";
import type { CartographicPresentation, CartographicOverride } from "./types";
import { drawnIcon, atlasColour } from "./drawnSymbols";
import { settlementPriority } from "./settlementStyles";
import { featureStyle } from "./vectorStyles";
import { drawnLabelGeometry } from "./drawnLabels";
import type { DrawingFeature } from "./drawingGeometry";
import type { Geometry } from "geojson";
import type { DrawingGeography } from "./publishedAppearance";
import { biomeStyle } from "./drawnEcology";
import { drawnPlace, placeMark } from "./drawnPlaces";
import { drawnMagic } from "./drawnMagic";

export interface DrawnStyleContext {
  typeId: string;
  name: string;
  magic: MagicDepiction;
  view: CartographicPresentation;
  footprint?: Geometry;
  geography?: DrawingGeography;
  features?: RenderFeature[];
  drawing: DrawingFeature;
}
const ink = "#53452f",
  paper = "#eee4c9",
  water = "#a7c4c0";
export function drawnLayerStyles(styles: LayerStyle[], faultTypeId?: string) {
  return styles.map((layer) => ({
    ...layer,
    opacity: 1,
    ...(layer.layerId === "geology" && faultTypeId
      ? {
          types: {
            [faultTypeId]: {
              visible: false,
            },
          },
        }
      : {}),
    visible:
      (layer.visible ||
        [
          "roads",
          "pois",
          "magic",
          "ruins",
          "transportSites",
          "waterworks",
          "institutions",
          "magicPractices",
        ].includes(layer.layerId)) &&
      !["control", "claims", "administration"].includes(layer.layerId),
    labels: [
      "settlements",
      "sovereignty",
      "realms",
      "landmasses",
      "oceans",
      "rivers",
      "lakes",
      "ice",
      "biomes",
      "soils",
      "wildlife",
      "resources",
      "hazards",
      "climate",
      "cultures",
      "landmarks",
      "roads",
      "ecology",
      "pois",
      "ruins",
      "magic",
      "geology",
      "transportSites",
      "waterworks",
      "institutions",
      "magicPractices",
    ].includes(layer.layerId),
  }));
}
export function isPolityTerritory(f: RenderFeature) {
  return (
    (f.layerId === "sovereignty" && f.kind !== "politicalRegion") ||
    (f.layerId === "realms" && f.kind === "realm")
  );
}
export function polityIdentity(feature: RenderFeature) {
  const relation = feature.relations.find((r) =>
    ["sovereign", "controlledBy", "claimedBy", "administeredBy"].includes(r.kind)
  )?.targetId;
  if (relation) return relation;
  const entityId =
    feature.layerId === "realms" || feature.kind === "realm"
      ? (feature as { entityId?: unknown }).entityId
      : null;
  return typeof entityId === "string" && entityId ? entityId : feature.id;
}
export function cartographicFeatureStyle(
  feature: RenderFeature,
  style: LayerStyle,
  resolution: number,
  context: DrawnStyleContext
): Style[] {
  if (!drawingVisible(feature, style, context)) return [];
  const shape = context.geography?.get(feature.id);
  if (shape === null) return [];
  const depicted = shape ? { ...feature, geometry: shape } : feature;
  const result = illustrationStyle(depicted, style, resolution, context);
  const name = context.name;
  if (labelEnabled(feature, style, context) && name)
    result.push(labelStyle(depicted, name, context, resolution));
  if (shape && shape !== feature.geometry) applyDrawingShape(result, shape);
  return result;
}
function drawingVisible(f: RenderFeature, style: LayerStyle, c: DrawnStyleContext) {
  return !c.view.overrides[f.id]?.hidden && !hiddenFault(f, style, c);
}
function labelEnabled(f: RenderFeature, style: LayerStyle, c: DrawnStyleContext) {
  return (
    style.labels &&
    c.view.labels &&
    f.attributes.nameStatus !== "label" &&
    !c.view.overrides[f.id]?.labelHidden
  );
}
const renderShapes = new WeakMap<Geometry, import("ol/geom/Geometry.js").default>();
function applyDrawingShape(styles: Style[], shape: Geometry) {
  let geometry = renderShapes.get(shape);
  if (!geometry) {
    geometry = new GeoJSON().readGeometry(shape)!;
    renderShapes.set(shape, geometry);
  }
  for (const style of styles) if (!style.getGeometry()) style.setGeometry(geometry);
}
function hiddenFault(f: RenderFeature, style: LayerStyle, c: DrawnStyleContext) {
  return f.kind === "fault" && f.layerId === "geology" && style.types?.[c.typeId]?.visible !== true;
}
function illustrationStyle(
  f: RenderFeature,
  layer: LayerStyle,
  resolution: number,
  context: DrawnStyleContext
): Style[] {
  const own = context.view.overrides[f.id];
  if (own?.illustrationHidden) return [];
  if (f.geometry.type.includes("Point") && own?.symbol && own.symbol !== "auto")
    return [
      new Style({
        image: drawnIcon(own.symbol, 24, context.view.style === "ink"),
        zIndex: settlementPriority(f),
      }),
    ];
  return shapeStyle(f, layer, resolution, context);
}
/** A magic landmark is a major place, drawn with the landmark marks rather than as a field. */
function magicStyle(
  f: RenderFeature,
  layer: LayerStyle,
  resolution: number,
  c: DrawnStyleContext
): Style[] {
  const place =
    f.kind === "landmark" ? drawnPlace(f, c.view.style === "ink", c.drawing.placeAnchor) : null;
  if (place) return [place];
  return drawnMagic(
    f,
    layer,
    c.magic,
    resolution,
    c.view.subject === "physical",
    c.drawing.placeAnchor
  );
}
const drawnRoadKinds = new Set([
  "highway",
  "road",
  "trail",
  "river-route",
  "sea-lane",
  "veil-crossing",
]);
interface DrawnRouteSpec {
  color: string;
  width: number;
  infraWidth: number;
  lineDash?: number[];
}
const drawnRouteSpecs: Record<string, DrawnRouteSpec> = {
  highway: { color: "#7c3f2c", width: 1.8, infraWidth: 2.6 },
  road: { color: ink, width: 1.1, infraWidth: 2.0, lineDash: [4, 3] },
  trail: { color: "#7a6a50", width: 0.9, infraWidth: 1.5, lineDash: [2, 4] },
  track: { color: "#7a6a50", width: 0.9, infraWidth: 1.5, lineDash: [2, 4] },
  "river-route": { color: "#4e7680", width: 1.2, infraWidth: 2.0, lineDash: [7, 4] },
  river: { color: "#4e7680", width: 1.2, infraWidth: 2.0, lineDash: [7, 4] },
  "sea-lane": { color: "#3d6878", width: 1.1, infraWidth: 1.8, lineDash: [6, 4, 2, 4] },
  coastal: { color: "#3d6878", width: 1.2, infraWidth: 1.9, lineDash: [6, 4, 2, 4] },
  ocean: { color: "#365c6b", width: 1.0, infraWidth: 1.7, lineDash: [2, 5] },
  "veil-crossing": { color: "#6f4b8c", width: 1.4, infraWidth: 2.2, lineDash: [6, 3, 2, 3] },
  veil: { color: "#6f4b8c", width: 1.4, infraWidth: 2.2, lineDash: [6, 3, 2, 3] },
};
function drawnRoute(f: RenderFeature, c: DrawnStyleContext) {
  const roadClass = typeof f.attributes.roadClass === "string" ? f.attributes.roadClass : "";
  const spec = drawnRouteSpecs[roadClass] ?? drawnRouteSpecs[f.kind] ?? drawnRouteSpecs.road;
  return new Style({
    stroke: new Stroke({
      color: c.view.style === "ink" ? ink : spec.color,
      width: c.view.subject === "infrastructure" ? spec.infraWidth : spec.width,
      lineDash: spec.lineDash,
    }),
  });
}
function shapeStyle(
  f: RenderFeature,
  layer: LayerStyle,
  resolution: number,
  c: DrawnStyleContext
): Style[] {
  const special = specialStyle(f, c, resolution);
  if (special) return [special];
  if (f.layerId === "magic") return magicStyle(f, layer, resolution, c);
  if (["realms", "sovereignty", "control", "claims", "administration"].includes(f.layerId))
    return [territory(f, c)];
  if (f.kind === "river") return river(f, layer, resolution, c);
  if (drawnRoadKinds.has(f.kind)) return [drawnRoute(f, c)];
  if (["ocean", "lake"].includes(f.kind))
    return [
      new Style({
        fill: new Fill({ color: c.view.style === "ink" ? "#e2e2d4" : water }),
        stroke: new Stroke({ color: ink, width: 1.2 }),
      }),
    ];
  return [landmark(f, c)];
}
function specialStyle(f: RenderFeature, c: DrawnStyleContext, resolution: number) {
  if (f.kind === "settlement") return settlement(f, c);
  if (f.kind === "fault")
    return new Style({ stroke: new Stroke({ color: "#8d8170", width: 0.7, lineDash: [2, 5] }) });
  if (f.kind === "ocean") return new Style({ fill: new Fill({ color: "#00000000" }) });
  return (
    cityRoadStyle(f, resolution, ink) ??
    cityGroundStyle(f, c.view.style === "ink") ??
    biomeStyle(f, c.view.style === "ink") ??
    drawnPlace(f, c.view.style === "ink", c.drawing.placeAnchor)
  );
}
function river(
  f: RenderFeature,
  layer: LayerStyle,
  resolution: number,
  c: DrawnStyleContext
): Style[] {
  const result = featureStyle(
    f,
    {
      ...layer,
      // A bed with no river in it is the colour of dry ground, not of water.
      color: c.view.style === "ink" ? ink : f.attributes.regime === "dry" ? "#a08a6a" : "#557e83",
      labels: false,
    },
    resolution
  );
  return Array.isArray(result) ? result : [result];
}
function territory(f: RenderFeature, c: DrawnStyleContext) {
  const colour = c.view.style === "ink" ? ink : atlasColour(polityIdentity(f));
  const sovereign = isPolityTerritory(f);
  return new Style({
    fill: new Fill({ color: "#00000000" }),
    stroke: new Stroke({
      color: sovereign ? "#69563f" : colour,
      width: f.kind === "politicalRegion" ? 0.7 : f.layerId === "control" ? 3 : 1.2,
      lineDash: sovereign ? undefined : [6, 4],
    }),
    zIndex: sovereign ? -10 : -5,
  });
}
function settlement(f: RenderFeature, c: DrawnStyleContext) {
  const own = c.view.overrides[f.id];
  const role = String(f.attributes.settlementRole ?? f.attributes.tier ?? "");
  const capital = role === "capital" || role === "metropolis";
  const ruined = ["ruined", "abandoned"].includes(String(f.attributes.status));
  const automatic = ruined ? "ruin" : capital ? "castle" : "town";
  const symbol = own?.symbol && own.symbol !== "auto" ? own.symbol : automatic;
  return new Style({
    image: drawnIcon(symbol, capital ? 32 : 22, c.view.style === "ink"),
    zIndex: settlementPriority(f),
  });
}
function landmark(f: RenderFeature, c: DrawnStyleContext) {
  const own = c.view.overrides[f.id];
  if (own?.symbol && own.symbol !== "auto")
    return new Style({ image: drawnIcon(own.symbol, 24, c.view.style === "ink") });
  if (["peak", "hill", "ruin"].includes(f.kind)) {
    const symbol = f.kind === "ruin" ? "ruin" : "mountain";
    return new Style({
      image: c.view.terrain ? drawnIcon(symbol, 24, c.view.style === "ink") : undefined,
    });
  }
  const polygon = f.geometry.type.includes("Polygon");
  return new Style({
    fill: polygon ? new Fill({ color: "#8c98651c" }) : undefined,
    stroke: polygon
      ? new Stroke({ color: "#7d825b55", width: 0.6 })
      : new Stroke({ color: ink, width: 1 }),
    image: new Circle({
      radius: 3,
      fill: new Fill({ color: ink }),
      stroke: new Stroke({ color: paper, width: 1 }),
    }),
  });
}
function labelStyle(f: RenderFeature, name: string, c: DrawnStyleContext, resolution: number) {
  const own = c.view.overrides[f.id] ?? {};
  const polity = isPolityTerritory(f);
  const width = labelPixelWidth(f, c, resolution);
  return new Style({
    geometry: labelGeometry(f, c, own),
    zIndex: polity ? 1e9 : settlementPriority(f),
    text: labelVisible(f, name, own, width)
      ? new Text({
          text: polity ? name.toUpperCase() : name,
          font: labelFont(f, own, width, name.length),
          placement: labelPlacement(f, own),
          overflow: false,
          maxAngle: Math.PI / 5,
          padding: [3, 4, 3, 4],
          ...labelOffsets(f, own),
          textBaseline: f.kind === "settlement" ? "top" : "middle",
          rotation: own.rotation ?? 0,
          fill: new Fill({ color: ink }),
          stroke: new Stroke({ color: "#eee4c9dd", width: 2.5 }),
        })
      : undefined,
  });
}
function labelGeometry(f: RenderFeature, c: DrawnStyleContext, own: CartographicOverride) {
  return !own.path && !own.anchor && placeMark(f)
    ? new Point(c.drawing.placeAnchor)
    : drawnLabelGeometry(c.drawing, own);
}
function labelPlacement(f: RenderFeature, own: CartographicOverride) {
  return own.path || (f.geometry.type.includes("Line") && !placeMark(f)) ? "line" : "point";
}
function labelFont(f: RenderFeature, own: CartographicOverride, width: number, length: number) {
  const polity = isPolityTerritory(f),
    role = String(f.attributes.settlementRole ?? f.attributes.tier ?? ""),
    capital = role === "capital" || role === "metropolis";
  const size =
    own.size ??
    (polity ? Math.min(23, Math.max(14, width / Math.max(1, length * 0.7))) : capital ? 15 : 12);
  return `${polity || capital ? "600" : "italic"} ${size}px Georgia, serif`;
}
function labelOffsets(f: RenderFeature, own: CartographicOverride) {
  return {
    offsetX: own.offsetX ?? 0,
    offsetY: own.offsetY ?? automaticLabelOffset(f, own),
  };
}
function automaticLabelOffset(f: RenderFeature, own: CartographicOverride) {
  if (own.anchor) return 0;
  if (placeMark(f)) return 16;
  return f.kind === "settlement" ? 12 : 0;
}
function labelVisible(f: RenderFeature, name: string, own: CartographicOverride, width: number) {
  if (own.anchor || own.path || !["sovereignty", "realms"].includes(f.layerId)) return true;
  return width > Math.max(1, name.length * 9);
}
function labelPixelWidth(f: RenderFeature, c: DrawnStyleContext, resolution: number) {
  if (!["sovereignty", "realms"].includes(f.layerId)) return Infinity;
  return c.drawing.labelWidth / resolution;
}
