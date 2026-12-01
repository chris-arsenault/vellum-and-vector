import type { GenerationStatus } from "@atlas/context";
import type { GeologyControls, GeologyStart, GeologyChange } from "@atlas/map";

interface SuppliedCall {
  method: string;
  request?: {
    recipe?: unknown;
    job_id?: string;
    selection?: unknown;
    configuration?: unknown;
    realScale?: unknown;
    reference?: unknown;
  };
}
interface ScenarioOptions {
  rendering: boolean;
  generation?: boolean;
}

declare global {
  interface Window {
    atlasScenario: { rendering: boolean; generation: boolean };
    generationFixtureInput?: unknown;
    generationCalls: string[];
    generationJobReply: (call: SuppliedCall) => unknown;
    generationFixtureJobs?: GenerationStatus[];
    /** The whole request of the last supplied create, refine or regenerate call. */
    generationFixtureRequest?: SuppliedCall["request"];
    /** The prepared map a supplied Refine reply publishes as the created child. */
    generationFixtureChild?: unknown;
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
      if (url.includes("generation.worker"))
        throw new Error("UI scenarios must use supplied maps, never real generation.");
      if (!rendering && url.includes("raster.worker")) {
        const message =
          "Browser scenario policy: raster rendering requires @rendering and a visual assertion.";
        console.error(message);
        throw new Error(message);
      }
      const worker: Worker = Reflect.construct(target, args);
      if (url.includes("atlasContext.worker")) {
        const send = worker.postMessage.bind(worker);
        const completed = {
          jobId: "supplied-job",
          state: "completed",
          step: "Map published",
          progress: 1,
          result: null as unknown,
          message: null,
        };
        // Refine's job publishes its child into the working store; reading the prepared child
        // copies it there before the app attaches it to the parent's region.
        const published = () => {
          const child = window.generationFixtureChild;
          const read = { service: "maps", call: { method: "open", args: [child] } };
          if (child) send({ id: 0, operation: read });
          return child;
        };
        const supplied = (call: SuppliedCall | null) => {
          if (!generation || !call) return null;
          const reply = window.generationJobReply(call);
          if (reply) return reply;
          if (["create", "refine", "regenerate"].includes(call.method)) {
            window.generationFixtureInput = structuredClone(
              call.method === "create" ? call.request!.recipe : call.request!.configuration
            );
            window.generationFixtureRequest = structuredClone(call.request);
            return Object.assign(completed, {
              result: call.method === "refine" ? published() : null,
            });
          }
          if (call.method === "observe" && call.request?.job_id === completed.jobId)
            return { events: [{ kind: "status", status: completed }], status: completed, next: 1 };
          return null;
        };
        worker.postMessage = (value, options?: Transferable[] | StructuredSerializeOptions) => {
          if (window.supplyGeology(worker, value)) return;
          const call = value.operation.service === "generation" ? value.operation.call : null;
          if (call) window.generationCalls.push(call.method);
          const reply = supplied(call);
          const event = new MessageEvent("message", { data: { id: value.id, value: reply } });
          if (reply) return queueMicrotask(() => worker.dispatchEvent(event));
          if (call && ["create", "refine", "regenerate", "resume"].includes(call.method))
            throw new Error("UI scenarios must supply job output, never run real generation.");
          send(value, Array.isArray(options) ? { transfer: options } : options);
        };
      }
      return worker;
    },
  });
}

export function installSuppliedReplies() {
  window.generationJobReply = (call: SuppliedCall) => {
    if (call.method === "jobs" && window.generationFixtureJobs) return window.generationFixtureJobs;
    const job = window.generationFixtureJobs?.find((job) => job.jobId === call.request?.job_id);
    if (call.method === "resume" && job)
      return Object.assign(job, { state: "running", step: "Resuming latest checkpoint" });
    return call.method === "observe" && job
      ? { events: [{ kind: "status", status: job }], status: job, next: 1 }
      : null;
  };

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
      return { quality: "standard", level: 0, spacing: 14142, cellArea: 2e8, cells: 90000 };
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
