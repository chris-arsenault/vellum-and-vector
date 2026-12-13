import { Circle, Fill, RegularShape, Stroke, Style, Text } from "ol/style.js";
import type { LayerStyle } from "./types";
import type { RenderFeature } from "./renderFeature";
import { magicPlacePresentation, type MagicPlaceSymbol } from "./geographySurfaces";

function magicMark(symbol: MagicPlaceSymbol, color: string) {
  const base = {
    radius: 6,
    fill: new Fill({ color }),
    stroke: new Stroke({ color: "#233638", width: 1.5 }),
  };
  switch (symbol) {
    case "square":
      return new RegularShape({ ...base, points: 4, angle: Math.PI / 4 });
    case "diamond":
      return new RegularShape({ ...base, points: 4, angle: 0 });
    case "triangle":
      return new RegularShape({ ...base, points: 3 });
    case "star":
      return new RegularShape({ ...base, radius: 7, radius2: 3, points: 5 });
    case "cross":
      return new RegularShape({ ...base, points: 4, radius2: 0, angle: 0 });
    default:
      return new Circle({ ...base, radius: 5 });
  }
}

function magicLabelText(feature: RenderFeature, local: boolean) {
  if (local && typeof feature.attributes.title === "string" && feature.attributes.title) {
    return feature.attributes.title;
  }
  return feature.attributes.nameStatus === "label" ? "" : feature.name;
}

function magicLabel(text: string, color: string, local: boolean) {
  if (!text) return undefined;
  return new Text({
    text,
    font: local ? "600 11px system-ui" : "12px system-ui",
    fill: new Fill({ color: local ? "#fffdf7" : color }),
    stroke: new Stroke({ color: "#19272a", width: 3 }),
  });
}

/** Generated magic landscapes & formations: colour and mark follow the classification rule. */
export function magicPlaceStyle(feature: RenderFeature, style: LayerStyle): Style {
  const { color, symbol } = magicPlacePresentation(String(feature.attributes.rule));
  const local = feature.attributes.scaleTier === "local";
  const isLine = feature.geometry.type.includes("Line");
  const isPoint = feature.geometry.type.includes("Point");
  return new Style({
    text: style.labels ? magicLabel(magicLabelText(feature, local), color, local) : undefined,
    stroke: new Stroke({ color, width: isLine ? 2.6 : local ? 1.8 : 1.5 }),
    fill: new Fill({ color: color + (local ? "55" : "66") }),
    image: isPoint ? magicMark(symbol, color) : undefined,
    zIndex: local ? 38 : 30,
  });
}
