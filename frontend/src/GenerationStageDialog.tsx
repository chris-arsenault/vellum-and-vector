import { useEffect, useId, useRef, useState } from "react";
import { ErrorMessage } from "./ErrorMessage";
import { GeologyStep } from "./GeologyStep";
import { ProcessStep } from "./ProcessStep";
import type { GeologySession } from "./useGeologySession";
import type { GeologyStageModel } from "./useGeologyStage";

interface Props {
  name: string;
  /** The first stage: its steps, shapes and seed rather than process settings. */
  geology: boolean;
  model: GeologyStageModel;
  session: GeologySession;
  close(): void;
}
/**
 * The settings of one stage, docked beside the map. Each step or process opens in turn;
 * the open one's features are outlined on the map and chosen there or from its list.
 */
export function GenerationStageDialog({ name, geology, model, session, close }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const element = dialog.current;
    element?.show();
    return () => element?.close();
  }, []);
  return (
    <dialog
      ref={dialog}
      className="generation-stage-dialog"
      aria-label={`${name} settings`}
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
    >
      <header className="drawer-heading">
        <h2>{name}</h2>
        <button type="button" aria-label="Close stage settings" onClick={close}>
          ×
        </button>
      </header>
      <ErrorMessage error={session.error} />
      {geology ? (
        <GeologySettings model={model} />
      ) : (
        <ProcessSettings name={name} model={model} session={session} />
      )}
    </dialog>
  );
}
function GeologySettings({ model }: { model: GeologyStageModel }) {
  return (
    <>
      {(model.stage.generatorVersion !== 3 || model.scale === "world") && (
        <Seed key={model.stage.seed} model={model} />
      )}
      <div className="geology-steps">
        {model.steps.map((step, index) => (
          <GeologyStep key={step} model={model} step={step} number={index + 1} />
        ))}
      </div>
    </>
  );
}
function ProcessSettings({
  name,
  model,
  session,
}: {
  name: string;
  model: GeologyStageModel;
  session: GeologySession;
}) {
  return (
    <>
      <div className="geology-reroll">
        <button
          type="button"
          disabled={session.busy}
          onClick={() => void session.change({ kind: "rerollStage", stage: name })}
        >
          Reroll {name.toLowerCase()}
        </button>
        <p className="hint">Rolls every process of this stage again with the same settings.</p>
      </div>
      <div className="geology-steps">
        {model.stage.processes
          ?.filter((process) => process.stage === name)
          .map((process, index) => (
            <ProcessStep
              key={process.owner}
              process={process}
              number={index + 1}
              model={model}
              session={session}
            />
          ))}
      </div>
    </>
  );
}
function Seed({ model }: { model: GeologyStageModel }) {
  const current = model.stage.seed;
  const [seed, setSeed] = useState(current);
  const id = useId();
  return (
    <div className="geology-seed">
      <label htmlFor={id}>Seed</label>
      <input
        id={id}
        type="number"
        step={1}
        value={Number.isFinite(seed) ? seed : ""}
        onChange={(event) => setSeed(event.target.valueAsNumber)}
      />
      <button
        type="button"
        disabled={model.busy || !Number.isInteger(seed) || seed === current}
        onClick={() => void model.change({ kind: "seed", seed })}
      >
        Use seed
      </button>
      <button
        type="button"
        disabled={model.busy}
        onClick={() =>
          void model.change({ kind: "seed", seed: crypto.getRandomValues(new Int32Array(1))[0] })
        }
      >
        Random seed
      </button>
      <p className="hint">
        Every roll starts from the seed. A new seed redraws geology and returns the later stages to
        pending.
      </p>
    </div>
  );
}
