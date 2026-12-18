import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import type {
  CityChoice,
  MapRef,
  MapDescriptor,
  GeologyStart,
  RealScaleChoice,
  RegionSelection,
  SavedMapDocument,
} from "@atlas/map";
import type { FinishedContext } from "./App";
import { attachChild, childSelection } from "./regionalJobs";
import { realScaleFrame } from "./realScale";
import type { HostedJobsController } from "./useHostedJobs";

function childGeology(
  selection: RegionSelection,
  map: MapDescriptor | undefined,
  real?: RealScaleChoice,
  city?: CityChoice
): GeologyStart {
  const start: GeologyStart = {
    action: "start",
    selection,
    generatorVersion: map?.generatorVersion ?? undefined,
  };
  if (city) {
    start.local = { kind: "city" };
    if (city.framing) start.framing = city.framing;
    // Point settlements supply only a click outline. Use the normal city-map extent.
    if (!selection.featureIds.length) start.centeredWidth = 6000;
  } else if (real) {
    const district = selection.regionPath.length > 0;
    const street = district || selection.featureIds.length > 0;
    start.local = { kind: street ? "street" : "ground", hexSize: real.hexSize };
    if (!district) start.centeredWidth = realScaleFrame(real).width;
  }
  return start;
}
interface Maps {
  open(reference: MapRef, saved?: SavedMapDocument, generation?: boolean): Promise<void>;
  /** Shows a new revision of the open map without closing the editor. */
  revise(reference: MapRef): Promise<void>;
}
export function useGeologyWorkflow(
  context: FinishedContext,
  map: MapDescriptor | undefined,
  { open, revise }: Maps,
  fail: (e: unknown) => void,
  hostedJobs?: HostedJobsController | null
) {
  const [geology, setGeology] = useState<{ start: GeologyStart; name: string } | null>(null);
  const cache = useQueryClient();
  const openGeneration = (reference: MapRef) => open(reference, undefined, true);
  const createGeology = () =>
    setGeology({
      start: { action: "start", seed: crypto.getRandomValues(new Int32Array(1))[0] },
      name: "New world",
    });
  const generateGeology = async (start: GeologyStart, name: string) => {
    if (hostedJobs) {
      await hostedJobs.submit(start, name);
      setGeology(null);
      return;
    }
    const reference = await context.editing.geology({ ...start, publishAs: name });
    await attachChild(context, cache, start.selection ?? null, reference).catch(fail);
    await openGeneration(reference);
    setGeology(null);
  };
  const openRevision = async (reference: MapRef) => {
    try {
      const selection = map ? await childSelection(context, cache, map) : null;
      await attachChild(context, cache, selection, reference);
    } catch (error) {
      fail(error);
    }
    await revise(reference);
  };
  const refine = async (
    selection: RegionSelection,
    name: string,
    child?: MapRef,
    real?: RealScaleChoice,
    city?: CityChoice
  ) => {
    try {
      if (child) return await open(child);
      const available =
        (!real || real.kind === "ground") &&
        (await context.editing.geology({ action: "available", map: selection.parent }));
      if (!available) throw new Error("This map has no generation state to refine from.");
      const start = childGeology(selection, map, real, city);
      if (!start.local && map?.profile === "local") start.local = { kind: "street", hexSize: "3m" };
      setGeology({ start, name });
    } catch (e) {
      fail(e);
    }
  };
  const regenerate = async () => {
    try {
      if (map?.realScale?.kind === "authored" && ["world", "region"].includes(map.profile)) {
        return setGeology({
          start: { action: "start", adopt: map.reference },
          name: map.name + " geology",
        });
      }
      if (map && (await context.editing.geology({ action: "available", map: map.reference }))) {
        return await openGeneration(map.reference);
      }
      throw new Error("This map has no generation state to edit.");
    } catch (e) {
      fail(e);
    }
  };
  return { geology, setGeology, createGeology, generateGeology, openRevision, refine, regenerate };
}
