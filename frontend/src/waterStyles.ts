import { Circle, Fill, Stroke, Style, Text } from "ol/style.js";
import type { LayerStyle } from "./types";
import type { RenderFeature } from "./renderFeature";

const SEASONAL_DASH = [8, 5];
const DRY_DASH = [2, 5];

function featureLabel(
  feature: RenderFeature,
  style: LayerStyle,
  color: string,
  options?: { bold?: boolean; offsetY?: number }
) {
  if (!style.labels || feature.attributes.nameStatus === "label") return undefined;
  return new Text({
    text: feature.name,
    font: options?.bold ? "600 13px system-ui" : "12px system-ui",
    offsetY: options?.offsetY ?? 0,
    textBaseline: options?.offsetY ? "bottom" : "middle",
    fill: new Fill({ color }),
    stroke: new Stroke({ color: "#203739", width: 3 }),
  });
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

function pointWaterfallStyle(feature: RenderFeature, style: LayerStyle, isMajor: boolean): Style[] {
  const z = isMajor ? 25 : 15;
  return [
    new Style({
      zIndex: z,
      image: new Circle({
        radius: isMajor ? 6.5 : 4.6,
        fill: new Fill({ color: "#e0f7ff" }),
        stroke: new Stroke({ color: "#0b4f7c", width: isMajor ? 2.4 : 2.0 }),
        declutterMode: "none",
      }),
    }),
    new Style({
      zIndex: z,
      text: featureLabel(feature, style, "#e0f7ff", {
        bold: isMajor,
        offsetY: isMajor ? -10 : -8,
      }),
    }),
  ];
}

function waterfallStyle(feature: RenderFeature, style: LayerStyle): Style[] {
  const isMajor = feature.attributes.cascadeTier === "major" || feature.attributes.tier === "major";
  if (feature.geometry.type === "Point") return pointWaterfallStyle(feature, style, isMajor);
  const z = isMajor ? 26 : 20;
  return [
    new Style({
      zIndex: z,
      stroke: new Stroke({ color: "#0b4f7c", width: isMajor ? 7 : 5.5 }),
    }),
    new Style({
      zIndex: z + 1,
      stroke: new Stroke({ color: "#f0fbff", width: isMajor ? 3.8 : 2.8 }),
      text: featureLabel(feature, style, "#e0f7ff", { bold: isMajor }),
    }),
  ];
}

function cascadeStyle(feature: RenderFeature, style: LayerStyle): Style[] | Style | null {
  if (feature.kind === "waterfall") return waterfallStyle(feature, style);
  if (feature.kind === "cataract") {
    return [
      new Style({ zIndex: 18, stroke: new Stroke({ color: "#0c4a6e", width: 5.5 }) }),
      new Style({
        zIndex: 19,
        stroke: new Stroke({ color: "#bae6fd", width: 3.0, lineDash: [5, 3] }),
        text: featureLabel(feature, style, "#bae6fd", { offsetY: -8 }),
      }),
    ];
  }
  if (feature.kind === "rapids") {
    return [
      new Style({ zIndex: 14, stroke: new Stroke({ color: "#0e7490aa", width: 3.4 }) }),
      new Style({
        zIndex: 15,
        stroke: new Stroke({ color: "#e0f2fe", width: 2.0, lineDash: [2, 4] }),
      }),
    ];
  }
  if (feature.kind === "channel-surface") {
    return new Style({
      zIndex: 8,
      fill: new Fill({ color: "#1b5a94cc" }),
      stroke: new Stroke({ color: "#0f3d68", width: 1.1 }),
    });
  }
  return null;
}

function riverLineStyle(
  feature: RenderFeature,
  style: LayerStyle,
  hierarchy: string,
  resolution: number
): Style | Style[] | null {
  if (Array.isArray(feature.attributes.widths)) return null;
  const widthM = riverWidthMetres(feature);
  const regime = feature.attributes.regime;
  const { color, width } = riverAppearance(hierarchy, regime, widthM, resolution);
  if (feature.attributes.hasChannelSurface === true && widthM / resolution >= 2.2) {
    const label = featureLabel(feature, style, color);
    return label ? new Style({ zIndex: 12, text: label }) : [];
  }
  return new Style({
    zIndex: 9,
    text: featureLabel(feature, style, color),
    stroke: new Stroke({ color, width, lineDash: riverLineDash(regime) }),
  });
}

/** Scale-aware visual hierarchy for generated rivers, lakes, waterfalls, cataracts, and rapids. */
export function waterStyle(
  feature: RenderFeature,
  style: LayerStyle,
  resolution: number
): Style | Style[] | null {
  if (feature.layerId === "rivers") {
    const cascade = cascadeStyle(feature, style);
    if (cascade) return cascade;
  }

  const hierarchy = feature.attributes.hierarchy;
  if (typeof hierarchy !== "string") return null;

  if (feature.layerId === "rivers" && (feature.kind === "river" || feature.kind === "stream")) {
    return riverLineStyle(feature, style, hierarchy, resolution);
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
