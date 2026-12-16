import type { GeneratorVersion, MapRef, ReadOptions } from "@atlas/map";

/** Host lifecycle summaries, never numerical payloads. Map presentation uses MapReader. */
export interface StoredContext {
  generatorVersion?: GeneratorVersion | null;
  reference: MapRef;
  name: string;
  parent: MapRef | null;
  profile: string;
  complete: boolean;
  head: boolean;
  saved: boolean;
  problem: string | null;
  /** When the map's first revision was written, UTC ISO 8601; null for revisions stored before maps recorded times. */
  created: string | null;
  /** When this revision was last published, edited or saved. */
  updated: string | null;
  /** Ground the map's footprint covers, in square kilometres. */
  areaKm2: number | null;
}
export interface OrphanContext {
  kind: string;
  id: string;
  reference: MapRef | null;
  problem: string | null;
}
export interface ContextInventory {
  maps: StoredContext[];
  orphans: OrphanContext[];
  cleanup: string[];
  problems: string[];
}
export type DeleteContext =
  | { kind: "map"; id: string; descendants: boolean }
  | { kind: "orphan"; orphan: OrphanContext }
  | { kind: "cleanup"; id: string };
export interface ContextManagement {
  /** Navigation rows before the full inventory checks individual revisions and retained files. */
  maps(options?: ReadOptions): Promise<StoredContext[]>;
  list(options?: ReadOptions): Promise<ContextInventory>;
  delete(target: DeleteContext, options?: ReadOptions): Promise<ContextInventory>;
}
