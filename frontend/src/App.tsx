import { useCallback, useEffect, useRef, useState } from "react";
import { viewedChrome } from "./carriedPresentation";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { AtlasContext, AtlasMode } from "@atlas/context";
import type { MapRef, SavedMapDocument } from "@atlas/map";
import { executionMode, openFinishedAtlas } from "./finishedAtlasContext";
import { GenerationWizard } from "./GenerationWizard";
import { FinishedMapEditor } from "./FinishedMapEditor";
import { FinishedMapLibrary } from "./FinishedMapLibrary";
import { NewMapDialog } from "./NewMapDialog";
import { useGeologyWorkflow } from "./useGeologyWorkflow";
import { LoreEncyclopedia } from "./LoreEncyclopedia";
import { CatalogueExplorer } from "./CatalogueExplorer";
import { ErrorMessage } from "./ErrorMessage";
import { Brand } from "./Brand";
import { useHostedAuth, type HostedAuthState } from "./useHostedAuth";
import { HostedAuthPrompt } from "./HostedAuthPrompt";
import { useHostedJobs } from "./useHostedJobs";
import { HostedJobsBanner } from "./HostedJobsBanner";
import { readRequestedMapId, syncMapUrl } from "./hostedConfig";

export type FinishedContext = AtlasContext;
interface Opened {
  generation?: boolean;
  instance: number;
  reference: MapRef;
  saved?: SavedMapDocument;
}
function useAtlasContext(auth: HostedAuthState, hostedBackend: boolean) {
  const mode: AtlasMode = hostedBackend ? "backend" : executionMode();
  const backendUrl = hostedBackend
    ? auth.config!.apiBaseUrl
    : (import.meta.env.VITE_ATLAS_BACKEND_URL ?? location.origin);
  const [context, setContext] = useState<FinishedContext | null>(null);
  const [error, setError] = useState<unknown>(null);
  const needsSignIn = Boolean(auth.config && !auth.preferLocal && !auth.session);

  useEffect(() => {
    if (!auth.ready || needsSignIn) return;
    let disposed = false,
      current: FinishedContext | undefined;
    const close = () => {
      const opened = current;
      current = undefined;
      return opened?.dispose();
    };
    const tokenProvider = hostedBackend ? auth.getAccessToken : undefined;
    void openFinishedAtlas(mode, backendUrl, tokenProvider)
      .then((opened) => {
        if (disposed) return opened.dispose();
        current = opened;
        setContext(opened);
      })
      .catch((err: unknown) => {
        void close();
        if (!disposed) setError(err);
      });
    return () => {
      disposed = true;
      setContext(null);
      void close();
    };
  }, [auth.ready, auth.getAccessToken, needsSignIn, mode, backendUrl, hostedBackend]);

  return { context, error, needsSignIn };
}

export function App() {
  const auth = useHostedAuth();
  const hostedBackend = Boolean(auth.config && !auth.preferLocal && auth.session);
  const { context, error, needsSignIn } = useAtlasContext(auth, hostedBackend);

  if (!auth.ready) {
    return (
      <main className="welcome">
        <Brand />
        <p>Signing in…</p>
        <ErrorMessage error={auth.error} />
      </main>
    );
  }
  if (needsSignIn) return <HostedAuthPrompt auth={auth} />;
  if (!context) {
    return (
      <main className="welcome">
        <Brand />
        <p>Opening atlas…</p>
        <ErrorMessage error={error ?? auth.error} />
      </main>
    );
  }
  return <Atlas context={context} auth={auth} hostedBackend={hostedBackend} />;
}
function useAtlas(context: FinishedContext, auth: HostedAuthState, hostedBackend: boolean) {
  const cache = useQueryClient();
  const opening = useRef(0);
  const current = useRef<MapRef | null>(null);
  const [opened, setOpened] = useState<Opened | null>(null);
  const [lore, setLore] = useState(false);
  const [catalogues, setCatalogues] = useState(false);
  const [library, setLibrary] = useState(false);
  const [newMap, setNewMap] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const map = useQuery({
    queryKey: ["finished-map", opened?.reference],
    enabled: !!opened,
    queryFn: ({ signal }) => context.maps.open(opened!.reference, { signal }),
  });
  const open = useCallback(
    async (reference: MapRef, saved?: SavedMapDocument, generation = false) => {
      const request = ++opening.current;
      try {
        const stored = saved ?? (await context.library.find(reference.mapId)) ?? undefined;
        if (request !== opening.current) return;
        if (saved) cache.setQueryData(["map-navigation", reference], saved.navigation);
        current.current = reference;
        setOpened({ reference, saved: stored, instance: request, generation });
        setLibrary(false);
        syncMapUrl(reference.mapId);
      } catch (err) {
        if (request === opening.current) setError(err);
      }
    },
    [cache, context.library]
  );
  const revise = useRevision(context, opening, current, setOpened);
  const handleJobRevision = useCallback(
    (reference: MapRef) => {
      void revise(reference).catch(setError);
    },
    [revise]
  );
  const hostedJobs = useHostedJobs(
    hostedBackend ? (auth.config?.apiBaseUrl ?? null) : null,
    hostedBackend ? auth.getAccessToken : undefined,
    opened?.reference ?? null,
    handleJobRevision,
    setError
  );
  useInitialMapLink(context, open, setError);
  return {
    context,
    auth,
    hostedBackend,
    hostedJobs,
    opened,
    ...useGeologyWorkflow(context, map.data, { open, revise }, setError, hostedJobs),
    lore,
    catalogues,
    library,
    error,
    map,
    open,
    setLore,
    setCatalogues,
    setLibrary,
    newMap,
    setNewMap,
    setOpened,
  };
}

function useInitialMapLink(
  context: FinishedContext,
  open: (reference: MapRef, saved?: SavedMapDocument) => Promise<void>,
  fail: (error: unknown) => void
) {
  useEffect(() => {
    const requestedId = readRequestedMapId();
    if (!requestedId) return;
    let active = true;
    const resolve = async () => {
      const saved = await context.library.find(requestedId);
      if (saved && active) {
        await open(saved.reference, saved);
        return;
      }
      const maps = await context.contexts.maps();
      const found = maps.find((item) => item.reference.mapId === requestedId);
      if (found && active) await open(found.reference);
    };
    void resolve().catch((err: unknown) => {
      if (active) fail(err);
    });
    return () => {
      active = false;
    };
  }, [context, open, fail]);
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
function Atlas({
  context,
  auth,
  hostedBackend,
}: {
  context: FinishedContext;
  auth: HostedAuthState;
  hostedBackend: boolean;
}) {
  const state = useAtlas(context, auth, hostedBackend);
  const { lore, library, error, map, open, setLore, setLibrary } = state;
  if (lore) return <LoreEncyclopedia onClose={() => setLore(false)} />;
  if (state.catalogues)
    return (
      <CatalogueExplorer reader={context.catalogues} onClose={() => state.setCatalogues(false)} />
    );
  return (
    <>
      {state.hostedJobs && (
        <HostedJobsBanner
          jobs={state.hostedJobs.jobs}
          onOpen={(reference) => void open(reference)}
          onCancel={(jobId) => void state.hostedJobs?.cancel(jobId)}
        />
      )}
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
      catalogues={() => state.setCatalogues(true)}
      library={() => state.setLibrary(true)}
      refine={(selection, name, child, realScale, city) =>
        void state.refine(selection, name, child, realScale, city)
      }
    />
  );
}
// Arconis: docs/architecture/subsystems.arconis#item=j_app — setup launch for creating or opening a map.
function AtlasWelcome({ state }: { state: ReturnType<typeof useAtlas> }) {
  const { auth, hostedBackend } = state;
  const description = hostedBackend
    ? `Signed in${auth.session?.email ? ` as ${auth.session.email}` : ""}. Maps are stored on your Ahara AWS workspace.`
    : state.context.mode === "browser"
      ? "Maps run in this browser. Save a map to keep it after closing the tab."
      : "Worlds and regions are kept on your LAN server and available to your home devices.";
  return (
    <main className="welcome">
      <div className="welcome-card">
        <Brand />
        <h1>Your atlas</h1>
        <p>{description}</p>
        <button className="primary" onClick={state.createGeology}>
          New world
        </button>
        <button onClick={() => state.setNewMap(true)}>New map</button>
        <button onClick={() => state.setLibrary(true)}>
          {hostedBackend
            ? "My maps"
            : state.context.mode === "backend"
              ? "Server maps"
              : "Saved maps"}
        </button>
        <button onClick={() => state.setLore(true)}>Magic lore bible</button>
        <button onClick={() => state.setCatalogues(true)}>Catalogues</button>
        {hostedBackend && (
          <div className="hosted-account-actions">
            <button type="button" onClick={() => auth.toggleLocalMode(true)}>
              Browser-local mode
            </button>
            <button type="button" onClick={auth.signOut}>
              Sign out
            </button>
          </div>
        )}
        {!hostedBackend && auth.config && (
          <button type="button" onClick={() => auth.toggleLocalMode(false)}>
            Switch to Ahara cloud workspace
          </button>
        )}
      </div>
    </main>
  );
}
