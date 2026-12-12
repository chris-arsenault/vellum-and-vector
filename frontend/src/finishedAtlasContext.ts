import { createAtlasContext, type AtlasMode } from "@atlas/context";
import {
  RpcMapReader,
  RpcMapLibrary,
  RpcMapNavigation,
  RpcMapEditing,
  httpMapReader,
  httpMapLibrary,
  httpMapNavigation,
  httpMapEditing,
  RpcContextManagement,
  httpContextManagement,
  RpcCatalogueReader,
  httpCatalogueReader,
  type TokenProvider,
} from "@atlas/transport";
import { AtlasContextClient } from "./AtlasContextClient";

export function executionMode(): AtlasMode {
  const mode = document.documentElement.dataset.atlasHost;
  if (mode !== "browser" && mode !== "backend")
    throw new Error("The application document must select its execution host.");
  return mode;
}

export function openFinishedAtlas(
  mode: AtlasMode,
  backendUrl?: string,
  getAccessToken?: TokenProvider
) {
  return createAtlasContext(mode, {
    async browser() {
      const worker = new AtlasContextClient(
        new Worker(new URL("./atlasContext.worker.ts", import.meta.url), { type: "module" })
      );
      try {
        await worker.request({ service: "open" });
      } catch (error) {
        await worker.close();
        throw error;
      }
      return {
        maps: new RpcMapReader((call, options) =>
          worker.request({ service: "maps", call }, options)
        ),
        library: new RpcMapLibrary((call, options) =>
          worker.request({ service: "library", call }, options)
        ),
        navigation: new RpcMapNavigation((call, options) =>
          worker.request({ service: "navigation", call }, options)
        ),
        editing: new RpcMapEditing((call, options) =>
          worker.request({ service: "editing", call }, options)
        ),
        contexts: new RpcContextManagement((call, options) =>
          worker.request({ service: "contexts", call }, options)
        ),
        catalogues: new RpcCatalogueReader((call, options) =>
          worker.request({ service: "catalogues", call }, options)
        ),
        dispose: () => worker.close(),
      };
    },
    async backend() {
      if (!backendUrl) throw new Error("Configure the backend address.");
      const maps = httpMapReader(backendUrl, getAccessToken);
      return {
        maps,
        library: httpMapLibrary(backendUrl, getAccessToken),
        navigation: httpMapNavigation(backendUrl, getAccessToken),
        editing: httpMapEditing(backendUrl, getAccessToken),
        contexts: httpContextManagement(backendUrl, getAccessToken),
        catalogues: httpCatalogueReader(backendUrl, getAccessToken),
        dispose: () => Promise.resolve(),
      };
    },
  });
}
