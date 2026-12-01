import { useEffect, useRef, useState } from "react";
import type { GeologyChange, GeologyPreview, MapEditing, MapRef } from "@atlas/map";

type Revision =
  { action: "vary"; change: GeologyChange } | { action: "earlier"; checkpoint: string };
/** The host's handle on the geology being edited; null once the sidebar has closed. */
interface Held {
  candidate: string | null;
}
/**
 * The geology of the open map while the Generation sidebar is open. Every change is
 * published as the map's next revision and shown at once, so the map is the only picture
 * of the geology there is.
 */
export function useGeologySession(
  editing: MapEditing,
  map: MapRef,
  name: string,
  show: (reference: MapRef) => void | Promise<void>
) {
  // Later revisions come from this session, so it starts once from the map it opened on.
  const [opened] = useState(map);
  const [stage, setStage] = useState<GeologyPreview | null>(null);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState<unknown>(null);
  const session = useRef<Held | null>(null);
  useEffect(() => {
    const held: Held = { candidate: null };
    session.current = held;
    const drop = (candidate: string) =>
      void editing.geology({ action: "discard", candidates: [candidate] }).catch(() => {});
    void editing.geology({ action: "start", map: opened, viewer: true }).then(
      (first) => {
        if (session.current !== held) return drop(first.candidate);
        held.candidate = first.candidate;
        setStage(first);
        setBusy(false);
      },
      (failure: unknown) => {
        if (session.current !== held) return;
        setError(failure);
        setBusy(false);
      }
    );
    return () => {
      if (session.current === held) session.current = null;
      if (held.candidate) drop(held.candidate);
      held.candidate = null;
    };
  }, [editing, opened]);
  /** Resolves true once the map shows the change. */
  const revise = async (revision: Revision) => {
    const held = session.current;
    if (!held?.candidate || busy) return false;
    setBusy(true);
    setError(null);
    try {
      const next = await editing.geology({
        ...revision,
        candidate: held.candidate,
        publishAs: name,
      });
      // The change is published even if the sidebar closed meanwhile, so the map still shows it.
      if (next.published) await show(next.published);
      if (session.current !== held) {
        void editing.geology({ action: "discard", candidates: [next.candidate] }).catch(() => {});
        return false;
      }
      held.candidate = next.candidate;
      setStage(next);
      return true;
    } catch (failure) {
      if (session.current === held) setError(failure);
      return false;
    } finally {
      if (session.current === held) setBusy(false);
    }
  };
  const earlier = stage?.prior.at(-1);
  return {
    stage,
    busy,
    error,
    change: (change: GeologyChange) => revise({ action: "vary", change }),
    /** Undefined when this map has no earlier geology to go back to. */
    undo: earlier ? () => revise({ action: "earlier", checkpoint: earlier }) : undefined,
  };
}
export type GeologySession = ReturnType<typeof useGeologySession>;
