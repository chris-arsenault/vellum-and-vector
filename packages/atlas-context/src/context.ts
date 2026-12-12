import type {
  CatalogueReader,
  MapEditing,
  MapLibrary,
  MapNavigation,
  MapReader,
} from "@atlas/map";
import type { ContextManagement } from "./management";

export type AtlasMode = "browser" | "backend";
export interface ContextServices {
  maps: MapReader;
  navigation: MapNavigation;
  /** Authoring and generation; finished maps read through `maps`. */
  editing: MapEditing;
  library: MapLibrary;
  contexts: ContextManagement;
  /** The engine's catalogues, readable with no map open. */
  catalogues: CatalogueReader;
  dispose(): Promise<void>;
}
export type AtlasContext =
  | (ContextServices & { readonly mode: "browser" })
  | (ContextServices & { readonly mode: "backend" });
export type ContextFactories = {
  [Mode in AtlasMode]: () => Promise<ContextServices>;
};

/** Initialize only the chosen host; failures never initialize a different workspace. */
export async function createAtlasContext(
  mode: AtlasMode,
  factories: ContextFactories
): Promise<AtlasContext> {
  // Check the runtime boundary too: configuration can arrive from outside TypeScript.
  if (mode !== "browser" && mode !== "backend") throw new Error("Unknown atlas context");
  return { ...(await factories[mode]()), mode };
}
