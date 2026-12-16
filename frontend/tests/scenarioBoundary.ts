import type { GeologyControls, GeologyStart, GeologyChange } from "@atlas/map";

interface ScenarioOptions {
  rendering: boolean;
  generation?: boolean;
}

declare global {
  interface Window {
    atlasScenario: { rendering: boolean; generation: boolean };
    generationCalls: string[];
    supplyGeology: (action: {
      action: string;
      candidate?: string;
      change?: GeologyChange;
    }) => unknown;
    geologyFixture?: {
      /** The geology the sidebar opens on. */
      first: { controls: GeologyControls; [key: string]: unknown };
      /** The reply to every sidebar change; its `published` names the map to show. */
      second: unknown;
      result: unknown;
      local?: unknown;
      requestedLevel?: string;
      lastChange?: GeologyChange;
      submitted?: GeologyStart;
      /** The name the last setup or sidebar change published under. */
      publishedAs?: string;
    };
  }
}

export function assertGenerationScenario() {
  if (window.atlasScenario?.generation) return;
  const message =
    "Browser scenario policy: use openFixtureMap for setup; generation lifecycle tests must declare @generation or generationLifecycle.";
  console.error(message);
  throw new Error(message);
}

/** Runs in each page. Numerical preconditions remain real; raster presentation is opt-in. */
export function installScenarioBoundary({ rendering, generation = false }: ScenarioOptions) {
  window.atlasScenario = { rendering, generation };
  window.generationCalls = [];
  const NativeWorker = window.Worker;
  window.Worker = new Proxy(NativeWorker, {
    construct(target, args) {
      const url = String(args[0]);
      if (!rendering && url.includes("raster.worker")) {
        const message =
          "Browser scenario policy: raster rendering requires @rendering and a visual assertion.";
        console.error(message);
        throw new Error(message);
      }
      return Reflect.construct(target, args);
    },
  });
}

export function installSuppliedReplies() {
  function startCandidate(
    fixture: NonNullable<Window["geologyFixture"]>,
    action: GeologyStart & { publishAs?: string }
  ) {
    if (!action.map) {
      fixture.requestedLevel = action.local?.kind;
      fixture.submitted = action;
    }
    if (action.publishAs) {
      fixture.publishedAs = action.publishAs;
      return fixture.result;
    }
    return fixture.requestedLevel ? fixture.local : fixture.first;
  }
  function candidate(
    fixture: Window["geologyFixture"],
    action: {
      action: string;
      candidate?: string;
      local?: { kind: string };
      map?: unknown;
      publishAs?: string;
    }
  ) {
    if (action.action === "available") return Boolean(fixture?.local);
    if (action.action === "discard") return null;
    if (!window.atlasScenario.generation || !fixture)
      throw new Error("UI scenarios must supply geology candidates.");
    if (action.action === "generators")
      return [
        { version: 2, name: "V2", unavailableReason: null },
        {
          version: 3,
          name: "Copperhead",
          unavailableReason: "Copperhead cannot generate worlds yet.",
        },
      ];
    if (action.action === "estimate")
      return {
        quality: "standard",
        adaptive: 8,
        level: 0,
        spacing: 14142,
        cellArea: 2e8,
        cells: 90000,
      };
    if (action.action === "defaults") return fixture.first.controls;
    if (action.action === "start") return startCandidate(fixture, action as GeologyStart);
    // A sidebar change is published as it is made.
    fixture.publishedAs = action.publishAs;
    return fixture.second;
  }
  window.supplyGeology = (action) => {
    if (action.action !== "available" && action.action !== "discard")
      window.generationCalls.push(action.action);
    if (window.geologyFixture && action.change) window.geologyFixture.lastChange = action.change;
    return candidate(window.geologyFixture, action);
  };
}
