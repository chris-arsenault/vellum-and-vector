import type { GeologyControls, GeologyStart, GeologyChange } from "@atlas/map";

interface ScenarioOptions {
  rendering: boolean;
  generation?: boolean;
}

declare global {
  interface Window {
    atlasScenario: { rendering: boolean; generation: boolean };
    generationCalls: string[];
    supplyGeology: (
      worker: Worker,
      message: {
        id: number;
        operation?: {
          service: string;
          call?: {
            method: string;
            args: { action: string; candidate?: string; change?: GeologyChange }[];
          };
        };
      }
    ) => boolean;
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
    "Browser scenario policy: use openFixtureMap for setup; worker lifecycle tests must declare @generation or generationLifecycle.";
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
      const worker: Worker = Reflect.construct(target, args);
      if (url.includes("atlasContext.worker")) {
        const send = worker.postMessage.bind(worker);
        worker.postMessage = (value, options?: Transferable[] | StructuredSerializeOptions) => {
          if (window.supplyGeology(worker, value)) return;
          send(value, Array.isArray(options) ? { transfer: options } : options);
        };
      }
      return worker;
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
  window.supplyGeology = (worker, message) => {
    const call = message.operation?.call;
    if (message.operation?.service !== "editing" || call?.method !== "geology") return false;
    const [action] = call.args;
    if (action.action !== "available" && action.action !== "discard")
      window.generationCalls.push(action.action);
    if (window.geologyFixture && action.change) window.geologyFixture.lastChange = action.change;
    const response = candidate(window.geologyFixture, action);
    queueMicrotask(() =>
      worker.dispatchEvent(
        new MessageEvent("message", { data: { id: message.id, value: response } })
      )
    );
    return true;
  };
}
