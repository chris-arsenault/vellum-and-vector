import type { Bounds, Geometry, MapRef, RegionSelection } from "./generated";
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
  owner: GeologyProduct;
  kind: string;
  geometry: Geometry;
  pinned: boolean;
}
export interface GeologyPreview {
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
      owner: GeologyProduct;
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
  | { kind: "seed"; seed: number }
  | { kind: "reroll"; owner: GeologyProduct }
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
export type GeologyStart = {
  action: "start";
  controls?: GeologyControls;
  viewer?: boolean;
  local?:
    | { kind: "city" }
    | { kind: "street" | "ground"; hexSize: "1.5m" | "3m" | "10m" | "30m" | "100m" | "300m" };
  centeredWidth?: number;
  frame?: Bounds;
  adopt?: MapRef;
  seed?: number;
  selection?: RegionSelection;
  map?: MapRef;
};
export type GeologyAction =
  | GeologyStart
  | (GeologyStart & { publishAs: string })
  | { action: "defaults"; local?: GeologyStart["local"] }
  // With `publishAs`, the change becomes the map's next revision and its candidate closes.
  | { action: "earlier"; candidate: string; checkpoint: string; publishAs?: string }
  | { action: "available"; map: MapRef }
  | { action: "vary"; candidate: string; change: GeologyChange; publishAs?: string }
  | { action: "accept"; candidate: string; name: string }
  | { action: "discard"; candidates: string[] };
export type GeologyReply<A extends GeologyAction> = A extends
  { action: "accept" } | { action: "start"; publishAs: string }
  ? MapRef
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
