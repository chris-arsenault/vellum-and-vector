import { useEffect, useRef, useState } from "react";
import { viewedChrome } from "./carriedPresentation";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { AtlasContext } from "@atlas/context";
import type { MapRef, SavedMapDocument } from "@atlas/map";
import { executionMode, openFinishedAtlas } from "./finishedAtlasContext";
import { GenerationWizard } from "./GenerationWizard";
import { FinishedMapEditor } from "./FinishedMapEditor";
import { FinishedMapLibrary } from "./FinishedMapLibrary";
import { NewMapDialog } from "./NewMapDialog";
import { useGeologyWorkflow } from "./useGeologyWorkflow";
import { LoreEncyclopedia } from "./LoreEncyclopedia";
import { ErrorMessage } from "./ErrorMessage";
import { Brand } from "./Brand";

export type FinishedContext = AtlasContext;
interface Opened {
  generation?: boolean;
  instance: number;
  reference: MapRef;
  saved?: SavedMapDocument;
}
export function App() {
  const mode = executionMode();
  const [context, setContext] = useState<FinishedContext | null>(null);
  const [error, setError] = useState<unknown>(null);
  useEffect(() => {
    let disposed = false,
      current: FinishedContext | undefined;
    const close = () => {
      const opened = current;
      current = undefined;
      return opened?.dispose();
    };
    void openFinishedAtlas(mode, import.meta.env.VITE_ATLAS_BACKEND_URL ?? location.origin)
      .then((opened) => {
        if (disposed) return opened.dispose();
        current = opened;
        setContext(opened);
      })
      .catch((error: unknown) => {
        void close();
        if (!disposed) setError(error);
      });
    return () => {
      disposed = true;
      void close();
    };
  }, [mode]);
  if (!context)
    return (
      <main className="welcome">
        <Brand />
        <p>Opening atlas…</p>
        <ErrorMessage error={error} />
      </main>
    );
  return <Atlas context={context} />;
}
function useAtlas(context: FinishedContext) {
  const cache = useQueryClient();
  const opening = useRef(0);
  const current = useRef<MapRef | null>(null);
  const [opened, setOpened] = useState<Opened | null>(null);
  const [lore, setLore] = useState(false);
  const [library, setLibrary] = useState(false);
  const [newMap, setNewMap] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const map = useQuery({
    queryKey: ["finished-map", opened?.reference],
    enabled: !!opened,
    queryFn: ({ signal }) => context.maps.open(opened!.reference, { signal }),
  });
  const open = async (reference: MapRef, saved?: SavedMapDocument, generation = false) => {
    const request = ++opening.current;
    try {
      const stored = saved ?? (await context.library.find(reference.mapId)) ?? undefined;
      if (request !== opening.current) return;
      if (saved) cache.setQueryData(["map-navigation", reference], saved.navigation);
      current.current = reference;
      setOpened({ reference, saved: stored, instance: request, generation });
      setLibrary(false);
    } catch (error) {
      if (request === opening.current) setError(error);
    }
  };
  const revise = useRevision(context, opening, current, setOpened);
  return {
    context,
    opened,
    ...useGeologyWorkflow(context, map.data, { open, revise }, setError),
    lore,
    library,
    error,
    map,
    open,
    setLore,
    setLibrary,
    newMap,
    setNewMap,
    setOpened,
  };
}
/**
 * A regenerated revision takes the open map's place. The editor stays mounted, so its panels,
 * camera and tool carry on; the revision is read first so the map never leaves the screen.
 */
function useRevision(
  context: FinishedContext,
  openingRef: { current: number },
  currentRef: { current: MapRef | null },
  setOpened: (update: (value: Opened | null) => Opened | null) => void
) {
  const cache = useQueryClient();
  return async (reference: MapRef) => {
    const request = openingRef.current;
    const map = await context.maps.open(reference);
    if (request !== openingRef.current || currentRef.current?.mapId !== reference.mapId) return;
    cache.setQueryData(["finished-map", reference], map);
    currentRef.current = reference;
    setOpened((value) => value && { ...value, reference });
  };
}
function Atlas({ context }: { context: FinishedContext }) {
  const state = useAtlas(context);
  const { lore, library, error, map, open, setLore, setLibrary } = state;
  if (lore) return <LoreEncyclopedia onClose={() => setLore(false)} />;
  return (
    <>
      <AtlasContent state={state} />
      <ErrorMessage error={error ?? map.error} />
      {library && (
        <FinishedMapLibrary
          context={context}
          close={() => setLibrary(false)}
          open={(reference, saved) => open(reference, saved)}
          retained={(ids) => {
            if (state.opened && !ids.has(state.opened.reference.mapId)) state.setOpened(null);
          }}
        />
      )}
      {state.newMap && (
        <NewMapDialog
          editing={context.editing}
          close={() => state.setNewMap(false)}
          open={(reference) => {
            state.setNewMap(false);
            void open(reference);
          }}
        />
      )}
    </>
  );
}
function AtlasContent({ state }: { state: ReturnType<typeof useAtlas> }) {
  const { map, opened, context } = state;
  // What the viewer chose to show, handed to whichever map opens next.
  const [viewed] = useState(viewedChrome);
  if (state.geology)
    return (
      <GenerationWizard
        {...state.geology}
        editing={context.editing}
        generate={state.generateGeology}
        cancel={() => state.setGeology(null)}
      />
    );
  if (!map.data || !opened) return <AtlasWelcome state={state} />;
  return (
    <FinishedMapEditor
      key={opened.instance}
      context={context}
      map={map.data}
      saved={opened.saved}
      viewed={viewed}
      generation={{
        initial: opened.generation,
        regenerate: state.regenerate,
        openRevision: state.openRevision,
      }}
      open={state.open}
      create={state.createGeology}
      newMap={() => state.setNewMap(true)}
      lore={() => state.setLore(true)}
      library={() => state.setLibrary(true)}
      refine={(selection, name, child, realScale, city) =>
        void state.refine(selection, name, child, realScale, city)
      }
    />
  );
}
// Arconis: docs/architecture/subsystems.arconis#item=j_app — setup launch for creating or opening a map.
function AtlasWelcome({ state }: { state: ReturnType<typeof useAtlas> }) {
  return (
    <main className="welcome">
      <div className="welcome-card">
        <Brand />
        <h1>Your atlas</h1>
        <p>
          {state.context.mode === "browser"
            ? "Maps run in this browser. Save a map to keep it after closing the tab."
            : "Worlds and regions are kept on your LAN server and available to your home devices."}
        </p>
        <button className="primary" onClick={state.createGeology}>
          New world
        </button>
        <button onClick={() => state.setNewMap(true)}>New map</button>
        <button onClick={() => state.setLibrary(true)}>
          {state.context.mode === "backend" ? "Server maps" : "Saved maps"}
        </button>
        <button onClick={() => state.setLore(true)}>Magic lore bible</button>
      </div>
    </main>
  );
}
