import type {
  Bounds,
  Geometry,
  MapDescriptor,
  MapRef,
  RealScaleKind,
  RegionSelection,
} from "./generated";
import type { Geography, HexSize, Quality, StageStatus } from "./generatedGeography";
export type GeographicOutcome =
  | "island"
  | "shield"
  | "volcanicBelt"
  | "range"
  | "plateau"
  | "valley"
  | "highland"
  | "lowland"
  | "river";
export type Placement =
  | { kind: "anywhere" }
  | { kind: "existing"; point: [number, number] }
  | { kind: "at"; point: [number, number] }
  | { kind: "near"; point: [number, number]; radius: number }
  | { kind: "within"; outline: Array<[number, number]> }
  | { kind: "along"; course: Array<[number, number]> }
  | { kind: "inside"; feature: string }
  | { kind: "between"; first: string; second: string };
export type ProcessPanel = {
  owner: string;
  name: string;
  stage: string;
  strategy: string;
  notices: Array<string>;
  controls: Record<string, unknown>;
};
export type GeographicIntent = {
  id: string;
  name: string;
  outcome: GeographicOutcome;
  placement: Placement;
  required: boolean;
  /**
   * Try the specified location first; allow another suitable site if it is unavailable.
   */
  preferLocation: boolean;
  /**
   * Physical reach of the formation in metres.
   */
  reach: number;
  /**
   * Optional author-selected relief or target elevation in metres.
   */
  height: number | null;
  placementRoll: number;
};
export type AdaptiveMultiplier = 1 | 2 | 4 | 8 | 16 | 32;
export type RealScaleChoice = {
  kind: RealScaleKind;
  hexSize: HexSize;
  /** How many hexes span the map from west to east; the map is a 4:3 frame. */
  hexesAcross: number;
};
export type SelectionFraming = "auto" | "sheet" | "outline";
export type CityChoice = { settlement: string; framing?: SelectionFraming };
export type GeologyProduct =
  "landmass-topology" | "geological-provinces" | "landform-definitions" | "elevation";
export interface GeologyControls {
  coasts: {
    count: number;
    sizeVariation: number;
    landFraction: number;
    fragmentation: number;
    roughness: number;
  };
  structure: { orientation: number; diversity: number; spacing: number; activity: number };
  landforms: {
    prominence: number;
    width: number;
    branching: number;
    density: number;
    asymmetry: number;
    rarity: number;
  };
  roughness: number;
}
export interface GeologyFeature {
  dimensions?: [number, number] | null;
  id: string;
  /** The geology step or later process that made the feature. */
  owner: string;
  kind: string;
  geometry: Geometry;
  pinned: boolean;
  /** What a later process recorded about the feature as it made it. */
  attributes?: Record<string, unknown> | null;
}
export interface GeologyPreview {
  generatorVersion?: GeneratorVersion;
  processes?: ProcessPanel[];
  /** Every stage of this map in the order it runs; generation pauses after each one. */
  stages?: StageStatus[];
  geography?: Geography | null;
  latitudeBounds?: [number, number] | null;
  scale?: { quality: Quality; level: number; adaptive?: AdaptiveMultiplier | null };
  instructions?: { instruction: GeographicIntent; inherited: boolean; status: string }[];
  /** What the parent map has changed or made since this map was drawn from it. */
  parentChanges?: { owner: string; name: string }[];
  candidate: string;
  /** The map revision that shows this geology, once it has been published. */
  published: MapRef | null;
  coverage: boolean[] | null;
  corridors: Geometry[];
  prior: string[];
  materialization: { tiles: number; sharedTiles: number; sampleBytes: number };
  bounds: Bounds;
  width: number;
  height: number;
  heights: number[];
  features: GeologyFeature[];
  lineage: {
    id: string;
    origin: {
      owner: string;
      producer: string;
      strategy: string;
      inputs: string[];
      base: string | null;
      cause: string | null;
      instructions: string;
    };
  }[];
  seed: number;
  controls: GeologyControls;
}
export type GeologyChange =
  | { kind: "keepHeight"; feature: string; height: number }
  | { kind: "declare"; instructions: GeographicIntent[] }
  | { kind: "forget"; instruction: string }
  | { kind: "seed"; seed: number }
  | { kind: "reroll"; owner: string }
  | { kind: "rerollStage"; stage: string }
  | { kind: "advance" }
  /** Redraws what depends on the parent's changes, keeping this map's pins and settings. */
  | { kind: "refreshParent" }
  | { kind: "processControls"; owner: string; controls: Record<string, unknown> }
  | ({ kind: "controls" } & GeologyControls)
  | { kind: "pin"; feature: string }
  | { kind: "coast"; feature: string; geometry: Geometry }
  | { kind: "height"; point: [number, number]; radius: number; height: number }
  | { kind: "structure"; feature: string; points: [number, number][] }
  | {
      kind: "landform";
      feature: string;
      height: number;
      width: number;
      points?: [number, number][];
    };
export type GeneratorVersion = NonNullable<MapDescriptor["generatorVersion"]>;
export interface GeneratorInfo {
  version: GeneratorVersion;
  name: string;
  unavailableReason: string | null;
}
export type GeologyStart = {
  generatorVersion?: GeneratorVersion;
  action: "start";
  quality?: Quality;
  adaptive?: AdaptiveMultiplier;
  geography?: Geography;
  controls?: GeologyControls;
  viewer?: boolean;
  local?:
    | { kind: "city" }
    | { kind: "street" | "ground"; hexSize: "1.5m" | "3m" | "10m" | "30m" | "100m" | "300m" };
  centeredWidth?: number;
  framing?: SelectionFraming;
  frame?: Bounds;
  adopt?: MapRef;
  seed?: number;
  selection?: RegionSelection;
  map?: MapRef;
  /** Run every stage of a new map instead of pausing after geology. */
  allStages?: boolean;
};
export type GeologyAction =
  | { action: "generators" }
  | GeologyStart
  | (GeologyStart & { publishAs: string })
  | ({ action: "estimate" } & Pick<
      GeologyStart,
      | "generatorVersion"
      | "frame"
      | "adopt"
      | "quality"
      | "adaptive"
      | "selection"
      | "local"
      | "centeredWidth"
      | "framing"
    >)
  | { action: "defaults"; local?: GeologyStart["local"] }
  // With `publishAs`, the change becomes the map's next revision and its candidate closes.
  | { action: "earlier"; candidate: string; checkpoint: string; publishAs?: string }
  | { action: "available"; map: MapRef }
  | { action: "vary"; candidate: string; change: GeologyChange; publishAs?: string }
  | { action: "accept"; candidate: string; name: string }
  | { action: "discard"; candidates: string[] };
export type GeologyReply<A extends GeologyAction> = A extends { action: "generators" }
  ? GeneratorInfo[]
  : A extends { action: "accept" } | { action: "start"; publishAs: string }
    ? MapRef
    : A extends { action: "estimate" }
      ? {
          quality: Quality;
          level: number;
          spacing: number;
          adaptive: AdaptiveMultiplier;
          finestSpacing: number;
          cellArea: number;
          cells: number;
        }
      : A extends { action: "defaults" }
        ? GeologyControls
        : A extends { action: "discard" }
          ? null
          : A extends { action: "available" }
            ? boolean
            : GeologyPreview;

export const geologyProductNames: Record<GeologyProduct, string> = {
  "landmass-topology": "Continents",
  "geological-provinces": "Geological structure",
  "landform-definitions": "Landforms",
  elevation: "Elevation",
};
