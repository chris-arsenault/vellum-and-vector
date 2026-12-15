import type { AtlasContext } from "@atlas/context";
import {
  httpMapReader,
  httpMapLibrary,
  httpMapNavigation,
  httpMapEditing,
  httpContextManagement,
  httpCatalogueReader,
  type TokenProvider,
} from "@atlas/transport";

export function openFinishedAtlas(backendUrl: string, token?: TokenProvider): AtlasContext {
  return {
    maps: httpMapReader(backendUrl, token),
    library: httpMapLibrary(backendUrl, token),
    navigation: httpMapNavigation(backendUrl, token),
    editing: httpMapEditing(backendUrl, token),
    contexts: httpContextManagement(backendUrl, token),
    catalogues: httpCatalogueReader(backendUrl, token),
  };
}
