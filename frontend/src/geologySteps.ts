import {
  geologyProductNames,
  type GeologyControls,
  type GeologyFeature,
  type GeologyPreview,
  type GeologyProduct,
} from "@atlas/map";

/** Whether a map makes its own coasts and rock (world, region) or inherits them (local). */
export type GeologyScale = "world" | "region" | "local";
export type Point = [number, number];

export interface StepField {
  key: string;
  label: string;
  min: number;
  max: number;
  step: number;
  /** How the stored number reads: a share of one, an angle kept in radians, metres or a count. */
  shown: "share" | "degrees" | "metres" | "count";
  /** What the low and high ends of the slider give. */
  ends?: [string, string];
}
const share = (
  key: string,
  label: string,
  ends: [string, string],
  min = 0,
  max = 1
): StepField => ({
  key,
  label,
  ends,
  min,
  max,
  step: 0.01,
  shown: "share",
});
const count = (key: string, label: string, min: number, max: number): StepField => ({
  key,
  label,
  min,
  max,
  step: 1,
  shown: "count",
});
const height = (min: number, max: number, step: number): StepField => ({
  key: "prominence",
  label: "Typical height",
  min,
  max,
  step,
  shown: "metres",
});

/** The geology steps in the order each is built from the ones before it. */
export const stepOrder: GeologyProduct[] = [
  "landmass-topology",
  "geological-provinces",
  "landform-definitions",
  "elevation",
];
export const stepAbout: Record<GeologyProduct, string> = {
  "landmass-topology": "Where land and sea lie.",
  "geological-provinces": "The rock under the land and the faults that cross it.",
  "landform-definitions": "Ranges, plateaus, basins, valleys and volcanoes.",
  elevation: "The finished height of every point, on land and under the sea.",
};
/** What one made shape of a step is called, singular and plural. */
export const stepShapes: Partial<Record<GeologyProduct, [string, string]>> = {
  "landmass-topology": ["landmass", "Landmasses"],
  "geological-provinces": ["province", "Rock provinces"],
  "landform-definitions": ["landform", "Landforms"],
};
const fields: Record<GeologyProduct, StepField[]> = {
  "landmass-topology": [
    count("count", "Landmasses", 1, 12),
    share("landFraction", "Land", ["mostly sea", "mostly land"], 0.05, 0.9),
    share("sizeVariation", "Size difference", ["all alike", "giants and scraps"]),
    share("fragmentation", "Broken edges", ["solid", "islands and inlets"]),
    share("roughness", "Coast detail", ["smooth", "ragged"]),
  ],
  "geological-provinces": [
    { key: "orientation", label: "Grain direction", min: 0, max: 180, step: 5, shown: "degrees" },
    share("diversity", "Rock variety", ["mostly old shield", "mixed"]),
    share("spacing", "Province size", ["many small", "few large"], 0.05, 1),
    share("activity", "Volcanoes and faults", ["quiet", "restless"]),
  ],
  "landform-definitions": [
    height(200, 6000, 50),
    share("width", "Width", ["narrow", "broad"], 0.05, 1),
    count("branching", "Ridge branches", 0, 8),
    share("density", "How many", ["sparse", "everywhere"]),
    share("rarity", "Craters and calderas", ["rare", "common"]),
    share("asymmetry", "Lopsided shapes", ["even", "one-sided"]),
  ],
  elevation: [share("roughness", "Terrain roughness", ["smooth", "craggy"], 0, 1.5)],
};
const groups = {
  "landmass-topology": "coasts",
  "geological-provinces": "structure",
  "landform-definitions": "landforms",
} as const;

export const stepTitle = (step: GeologyProduct) => geologyProductNames[step];
export function stageScale(stage: GeologyPreview): GeologyScale {
  const made = (strategy: string) => stage.lineage.some((r) => r.origin.strategy === strategy);
  if (made("local-terrain")) return "local";
  return made("regional-coast") ? "region" : "world";
}
/** A local map inherits its coasts and rock, so only its landforms and elevation are steps. */
export const stepsOf = (scale: GeologyScale) =>
  scale === "local" ? stepOrder.slice(2) : stepOrder;
/** A region keeps its parent's landmasses and sets only how detailed their coast is. */
export function fieldsOf(step: GeologyProduct, scale: GeologyScale): StepField[] {
  if (step === "landmass-topology" && scale === "region")
    return fields[step].filter((field) => field.key === "roughness");
  if (step === "landform-definitions" && scale === "local")
    return fields[step].map((field) => (field.key === "prominence" ? height(0.5, 40, 0.5) : field));
  return fields[step];
}
export function readField(controls: GeologyControls, step: GeologyProduct, key: string): number {
  if (step === "elevation") return controls.roughness;
  return (controls[groups[step]] as Record<string, number>)[key];
}
export function writeField(
  controls: GeologyControls,
  step: GeologyProduct,
  key: string,
  value: number
): GeologyControls {
  if (step === "elevation") return { ...controls, roughness: value };
  const group = groups[step];
  return { ...controls, [group]: { ...controls[group], [key]: value } };
}
/** One step's own settings, apart from every other step's. */
export const stepSettings = (controls: GeologyControls, step: GeologyProduct) =>
  step === "elevation" ? controls.roughness : controls[groups[step]];
/** `controls` with one step's settings taken from `source`. */
export function withStepSettings(
  controls: GeologyControls,
  step: GeologyProduct,
  source: GeologyControls
): GeologyControls {
  if (step === "elevation") return { ...controls, roughness: source.roughness };
  const group = groups[step];
  return { ...controls, [group]: source[group] };
}

/** The slider works in the shown unit; angles are stored in radians and repeat every half turn. */
export function sliderValue(field: StepField, stored: number) {
  if (field.shown !== "degrees") return stored;
  const degrees = Math.round((stored * 180) / Math.PI);
  return ((degrees % 180) + 180) % 180;
}
export const storedValue = (field: StepField, slider: number) =>
  field.shown === "degrees" ? (slider * Math.PI) / 180 : slider;
export function fieldText(field: StepField, stored: number) {
  if (!Number.isFinite(stored)) return "";
  if (field.shown === "share") return `${Math.round(stored * 100)}%`;
  if (field.shown === "degrees") return `${sliderValue(field, stored)}°`;
  if (field.shown === "metres") return `${stored.toLocaleString("en")} m`;
  return String(stored);
}

const capital = (word: string) => word[0].toUpperCase() + word.slice(1);
/** Shapes are numbered within their kind: Range 1, Range 2, Plateau 1. */
export function featureNames(features: GeologyFeature[]) {
  const seen = new Map<string, number>();
  const names = new Map<string, string>();
  for (const feature of features) {
    const kind =
      feature.owner === "geological-provinces"
        ? `${capital(feature.kind)} province`
        : capital(feature.kind);
    const index = (seen.get(kind) ?? 0) + 1;
    seen.set(kind, index);
    names.set(feature.id, `${kind} ${index}`);
  }
  return names;
}
/** The height the map shows at a point now; null outside the map. */
export function heightAt(stage: GeologyPreview, [x, y]: Point): number | null {
  const [west, south, east, north] = stage.bounds;
  const column = Math.floor(((x - west) / (east - west)) * stage.width);
  const row = Math.floor(((north - y) / (north - south)) * stage.height);
  if (column < 0 || column >= stage.width || row < 0 || row >= stage.height) return null;
  return stage.heights[row * stage.width + column];
}
/** Lengths read in kilometres on a world or region and in metres on a local map. */
export const lengthUnit = (scale: GeologyScale) =>
  scale === "local" ? { label: "m", metres: 1 } : { label: "km", metres: 1000 };
