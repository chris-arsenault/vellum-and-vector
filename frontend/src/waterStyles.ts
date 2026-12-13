import { Fill, Stroke, Style, Text } from "ol/style.js";
import type { LayerStyle } from "./types";
import type { RenderFeature } from "./renderFeature";

const SEASONAL_DASH = [8, 5];
const DRY_DASH = [2, 5];

function featureLabel(feature: RenderFeature, style: LayerStyle, color: string) {
  return style.labels
    ? new Text({
        text: feature.name,
        font: "12px system-ui",
        fill: new Fill({ color }),
        stroke: new Stroke({ color: "#203739", width: 3 }),
      })
    : undefined;
}

function riverWidthMetres(feature: RenderFeature) {
  const width = Number(feature.attributes.widthM ?? feature.attributes.width ?? 0);
  return Number.isFinite(width) && width > 0 ? width : 10;
}

function riverLineDash(regime: unknown) {
  if (regime === "dry") return DRY_DASH;
  return regime === "seasonal" ? SEASONAL_DASH : undefined;
}

function riverAppearance(hierarchy: string, regime: unknown, widthM: number, resolution: number) {
  const baseSymbol = 0.35 + 0.35 * Math.log2(1 + widthM / 10);
  const physical = widthM / resolution;
  const seasonalScale = regime === "dry" ? 0.78 : regime === "seasonal" ? 0.88 : 1;
  if (hierarchy === "trunk") {
    const color = regime === "dry" ? "#4a6c85" : "#104578";
    return { color, width: Math.max(3.2 * seasonalScale, baseSymbol * 1.65, physical) };
  }
  if (hierarchy === "major") {
    const color = regime === "dry" ? "#5f8199" : "#1b5a94";
    return { color, width: Math.max(2.1 * seasonalScale, baseSymbol * 1.35, physical) };
  }
  if (hierarchy === "stream") {
    const color = regime === "dry" ? "#8ca5b5" : "#6a9cc4";
    return {
      color,
      width: Math.max(0.6 * seasonalScale, Math.min(1.05, baseSymbol * 0.65), physical),
    };
  }
  const color = regime === "dry" ? "#7796ab" : "#3878b0";
  return { color, width: Math.max(1.15 * seasonalScale, baseSymbol * 0.95, physical) };
}

function lakeAppearance(hierarchy: string, saline: boolean) {
  if (saline) {
    return {
      fill: "#68b0b888",
      stroke: "#d8d2b2",
      width: hierarchy === "major" ? 1.4 : 0.95,
    };
  }
  if (hierarchy === "major") {
    return { fill: "#3b7ab599", stroke: "#1c4f7d", width: 1.3 };
  }
  if (hierarchy === "pond") {
    return { fill: "#7bb0d977", stroke: "#4b7ea8", width: 0.55 };
  }
  return { fill: "#5591c488", stroke: "#2f6594", width: 0.85 };
}

/** Scale-aware visual hierarchy for generated rivers and lakes. */
export function waterStyle(
  feature: RenderFeature,
  style: LayerStyle,
  resolution: number
): Style | null {
  const hierarchy = feature.attributes.hierarchy;
  if (typeof hierarchy !== "string") return null;

  if (feature.layerId === "rivers" && (feature.kind === "river" || feature.kind === "stream")) {
    if (Array.isArray(feature.attributes.widths)) return null;
    const regime = feature.attributes.regime;
    const { color, width } = riverAppearance(
      hierarchy,
      regime,
      riverWidthMetres(feature),
      resolution
    );
    return new Style({
      text: featureLabel(feature, style, color),
      stroke: new Stroke({ color, width, lineDash: riverLineDash(regime) }),
    });
  }

  if (feature.layerId === "lakes" && feature.kind === "lake") {
    const saline = feature.attributes.saline === true;
    const { fill, stroke, width } = lakeAppearance(hierarchy, saline);
    return new Style({
      text: featureLabel(feature, style, stroke),
      fill: new Fill({ color: fill }),
      stroke: new Stroke({ color: stroke, width }),
    });
  }

  return null;
}
