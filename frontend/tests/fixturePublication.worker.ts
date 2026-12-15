import type { MapRef } from "@atlas/map";

export interface FixtureMaps {
  reference: MapRef;
  /** The unsaved child of "Coastal reach" that a supplied Refine reply opens. */
  child: MapRef;
}
export async function installFixtureMap(): Promise<FixtureMaps> {
  return (await fetch("/fixture/maps")).json();
}
