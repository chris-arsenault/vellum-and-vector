import type { CatalogueReader, MapEditing, MapLibrary, MapNavigation, MapReader } from "@atlas/map";
import type { ContextManagement } from "./management";

export interface AtlasContext {
  maps: MapReader;
  navigation: MapNavigation;
  /** Authoring and generation; finished maps read through `maps`. */
  editing: MapEditing;
  library: MapLibrary;
  contexts: ContextManagement;
  /** The engine's catalogues, readable with no map open. */
  catalogues: CatalogueReader;
}
