import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import type { CityChoice, RealScaleChoice } from "@atlas/context";
import type { MapRef, MapDescriptor, GeologyStart, RegionSelection } from "@atlas/map";
import type { FinishedContext } from "./App";
import { attachChild } from "./regionalJobs";
import { realScaleFrame } from "./realScale";

interface Generation {
  refine(
    selection: RegionSelection,
    name: string,
    child?: MapRef,
    realScale?: RealScaleChoice,
    city?: CityChoice
  ): Promise<void>;
  regenerate(): Promise<void>;
}
function childGeology(
  selection: RegionSelection,
  real?: RealScaleChoice,
  city?: CityChoice
): GeologyStart {
  const start: GeologyStart = { action: "start", selection };
  if (city) {
    start.local = { kind: "city" };
    // Point settlements supply only a click outline. Use the normal city-map extent.
    if (!selection.featureIds.length) start.centeredWidth = 6000;
  } else if (real) {
    const district = selection.regionPath.length > 0;
    start.local = { kind: district ? "street" : "ground", hexSize: real.hexSize };
    if (!district) start.centeredWidth = realScaleFrame(real).width;
  }
  return start;
}
export function useGeologyWorkflow(
  context: FinishedContext,
  map: MapDescriptor | undefined,
  open: (r: MapRef) => Promise<void>,
  generation: Generation,
  fail: (e: unknown) => void
) {
  const [geology, setGeology] = useState<{ start: GeologyStart; name: string } | null>(null);
  const cache = useQueryClient();
  const createGeology = () =>
    setGeology({
      start: { action: "start", seed: crypto.getRandomValues(new Int32Array(1))[0] },
      name: "New world",
    });
  const acceptGeology = async (reference: MapRef) => {
    await attachChild(context, cache, geology?.start.selection ?? null, reference);
    await open(reference);
    setGeology(null);
  };
  const refine: Generation["refine"] = async (selection, name, child, real, city) => {
    try {
      if (
        (!real || real.kind === "ground") &&
        (await context.editing.geology({ action: "available", map: selection.parent }))
      ) {
        if (child) await open(child);
        else {
          const start = childGeology(selection, real, city);
          if (!start.local && map?.profile === "local") {
            start.local = { kind: "street", hexSize: "3m" };
          }
          setGeology({ start, name });
        }
      } else await generation.refine(selection, name, child, real, city);
    } catch (e) {
      fail(e);
    }
  };
  const regenerate = async () => {
    try {
      if (map?.realScale?.kind === "authored" && ["world", "region"].includes(map.profile)) {
        setGeology({
          start: { action: "start", adopt: map.reference },
          name: map.name + " geology",
        });
        return;
      }
      if (map && (await context.editing.geology({ action: "available", map: map.reference }))) {
        setGeology({ start: { action: "start", map: map.reference }, name: map.name });
      } else await generation.regenerate();
    } catch (e) {
      fail(e);
    }
  };
  return { geology, setGeology, createGeology, acceptGeology, refine, regenerate };
}
