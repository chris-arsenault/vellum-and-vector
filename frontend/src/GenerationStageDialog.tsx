import { useEffect, useId, useRef, useState } from "react";
import { ErrorMessage } from "./ErrorMessage";
import { GeologyStep } from "./GeologyStep";
import { GeographicRequests } from "./GeographicRequests";
import { ProcessControls } from "./ProcessControls";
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
 * The settings of one stage. A later stage's settings cover the map while they are being
 * chosen. Geology's steps choose and draw shapes on the map, so their dialog docks beside
 * it, as does any stage's dialog while a tool takes points from the map.
 */
export function GenerationStageDialog({ name, geology, model, session, close }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const docked = geology || model.tool !== null;
  useEffect(() => {
    const element = dialog.current;
    if (!element) return;
    if (element.open) element.close();
    if (docked) element.show();
    else element.showModal();
  }, [docked]);
  useEffect(() => {
    const element = dialog.current;
    return () => element?.close();
  }, []);
  return (
    <dialog
      ref={dialog}
      className="generation-stage-dialog"
      data-docked={docked}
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
      <Seed key={model.stage.seed} model={model} />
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
      <button
        type="button"
        disabled={session.busy}
        onClick={() => void session.change({ kind: "rerollStage", stage: name })}
      >
        Reroll {name.toLowerCase()}
      </button>
      {model.stage.processes
        ?.filter((process) => process.stage === name)
        .map((process) => (
          <ProcessControls key={process.owner} process={process} session={session}>
            {process.owner === "rivers-lakes" && (
              <GeographicRequests model={{ ...model, open: "rivers-lakes" }} />
            )}
          </ProcessControls>
        ))}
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
