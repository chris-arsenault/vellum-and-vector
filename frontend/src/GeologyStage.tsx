import { useId, useState } from "react";
import type { GeologyPreview, MapEditing, MapRef } from "@atlas/map";
import { ErrorMessage } from "./ErrorMessage";
import { GeologyOverlay } from "./GeologyOverlay";
import { GeologyStep } from "./GeologyStep";
import { GeographicRequests } from "./GeographicRequests";
import { ProcessControls } from "./ProcessControls";
import type { PublishedMapEngine } from "./publishedMapEngine";
import { useGeologySession, type GeologySession } from "./useGeologySession";
import { useGeologyStage, type GeologyStageModel } from "./useGeologyStage";
import { stageScale } from "./geologySteps";
import "./geologyStage.css";

interface Props {
  editing: MapEditing;
  reference: MapRef;
  name: string;
  engine: PublishedMapEngine | null;
  close(): void;
  /** Shows a revision this sidebar has just published in place of the open one. */
  open(reference: MapRef): void | Promise<void>;
}
/**
 * The Generation sidebar. The geology stage is a short run of steps, each built from the
 * one before; a change to a step redraws the map from that step down.
 */
export function GeologyStage(props: Props) {
  const session = useGeologySession(props.editing, props.reference, props.name, props.open);
  return (
    <aside className="map-drawer geology-stage" id="map-drawer" aria-label="Generation">
      <header className="drawer-heading">
        <h2>Generation</h2>
        <button aria-label="Close generation" onClick={props.close}>
          ×
        </button>
      </header>
      <Status session={session} />
      <div className="finished-panel-content">
        {session.stage && <Steps session={session} stage={session.stage} engine={props.engine} />}
      </div>
    </aside>
  );
}
function statusText({ stage, busy }: GeologySession) {
  if (busy) return stage ? "Redrawing the map…" : "Reading this map's geology…";
  if (!stage) return "This map's geology could not be read.";
  return stageScale(stage) === "local" ? "Local geology" : "Continental geology";
}
/** Stays the same height whatever it says, so nothing below it moves while the map redraws. */
function Status({ session }: { session: GeologySession }) {
  const { busy, undo } = session;
  return (
    <div className="geology-status" data-busy={busy}>
      <p role="status">{statusText(session)}</p>
      <button type="button" disabled={busy || !undo} onClick={() => void undo?.()}>
        Undo last change
      </button>
      <ErrorMessage error={session.error} />
    </div>
  );
}
interface StepsProps {
  session: GeologySession;
  stage: GeologyPreview;
  engine: PublishedMapEngine | null;
}
function Steps({ session, stage, engine }: StepsProps) {
  const model = useGeologyStage(session, stage);
  const geology = stageScale(stage) === "local" ? "Local geology" : "Continental geology";
  const [selected, setSelected] = useState(geology);
  const stages = [...new Set(stage.processes?.map((process) => process.stage))];
  return (
    <>
      <Seed key={stage.seed} model={model} />
      {stages.length > 0 && (
        <label className="generation-stage-picker">
          Generation stage
          <select
            value={selected}
            onChange={(event) => {
              model.draw(null);
              setSelected(event.target.value);
            }}
          >
            {[geology, ...stages].map((name) => (
              <option key={name}>{name}</option>
            ))}
          </select>
        </label>
      )}
      {selected !== geology && (
        <button
          type="button"
          disabled={session.busy}
          onClick={() => void session.change({ kind: "rerollStage", stage: selected })}
        >
          Reroll {selected}
        </button>
      )}
      <InstructionOverlay engine={engine} model={model} geology={selected === geology} />
      {selected === geology ? (
        <div className="geology-steps">
          {model.steps.map((step, index) => (
            <GeologyStep key={step} model={model} step={step} number={index + 1} />
          ))}
        </div>
      ) : (
        stage.processes
          ?.filter((process) => process.stage === selected)
          .map((process) => (
            <ProcessControls key={process.owner} process={process} session={session}>
              {process.owner === "rivers-lakes" && (
                <GeographicRequests model={{ ...model, open: "rivers-lakes" }} />
              )}
            </ProcessControls>
          ))
      )}
    </>
  );
}
function InstructionOverlay({
  engine,
  model,
  geology,
}: {
  engine: StepsProps["engine"];
  model: GeologyStageModel;
  geology: boolean;
}) {
  if (!geology && model.tool === null) return null;
  return (
    <GeologyOverlay
      engine={engine}
      features={geology ? model.features : []}
      selected={geology ? (model.selected?.id ?? "") : ""}
      points={model.points}
      closed={model.tool === "coast" || model.tool === "area"}
      drawing={model.drawing}
      select={model.select}
      place={model.place}
    />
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
      <p className="hint">Every roll starts from the seed. A new seed redraws all the steps.</p>
    </div>
  );
}
