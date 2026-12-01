import { useId } from "react";
import type { GeologyProduct } from "@atlas/map";
import { FeatureList } from "./FeatureList";
import { StepFields } from "./GeologyFields";
import { GeographicRequests } from "./GeographicRequests";
import { HeightTool, ShapeTools } from "./GeologyTools";
import type { GeologyStageModel as Model } from "./useGeologyStage";
import { stepAbout, stepShapes, stepTitle } from "./geologySteps";

interface Props {
  model: Model;
  step: GeologyProduct;
}
/** One step of the stage: a heading that opens it and, when open, everything that changes it. */
export function GeologyStep({ model, step, number }: Props & { number: number }) {
  const open = model.open === step;
  const body = useId();
  return (
    <section className="geology-step" data-open={open}>
      <h3>
        <button
          type="button"
          aria-expanded={open}
          aria-controls={body}
          onClick={() => {
            if (!open) model.show(step);
          }}
        >
          <span className="geology-step-number" aria-hidden="true">
            {number}
          </span>
          <span className="geology-step-title">{stepTitle(step)}</span>
          {model.pending(step) && <span className="geology-step-flag">settings not applied</span>}
        </button>
      </h3>
      {open && (
        <div id={body} className="geology-step-body">
          <p className="hint">{stepAbout[step]}</p>
          <Reroll model={model} step={step} />
          <Settings model={model} step={step} />
          <GeographicRequests model={{ ...model, open: step }}>
            {step === "elevation" ? (
              <HeightTool model={model} />
            ) : (
              <Shapes model={model} step={step} />
            )}
          </GeographicRequests>
        </div>
      )}
    </section>
  );
}
function Reroll({ model, step }: Props) {
  const title = stepTitle(step).toLowerCase();
  return (
    <div className="geology-reroll">
      <button
        type="button"
        disabled={model.busy}
        onClick={() => void model.change({ kind: "reroll", owner: step })}
      >
        Reroll {title}
      </button>
      <p className="hint">Keeps the settings and redraws the processes that depend on this step.</p>
    </div>
  );
}
function Settings({ model, step }: Props) {
  const pending = model.pending(step);
  return (
    <div className="geology-group">
      <h4>Settings</h4>
      <StepFields
        step={step}
        scale={model.scale}
        controls={model.controls}
        update={(value) => model.edit(step, value)}
      />
      <div className="geology-actions">
        <button
          type="button"
          className="geology-go"
          disabled={model.busy || !pending}
          onClick={() => void model.apply(step)}
        >
          Apply settings
        </button>
        <button type="button" disabled={!pending} onClick={() => model.reset(step)}>
          Reset
        </button>
      </div>
    </div>
  );
}
function Shapes({ model, step }: Props) {
  const { features, names, selected } = model;
  const [, plural] = stepShapes[step] ?? ["shape", "Shapes"];
  return (
    <FeatureList
      features={features}
      names={names}
      selected={selected}
      select={model.select}
      plural={plural}
    >
      {selected && (
        <ShapeTools model={model} feature={selected} name={names.get(selected.id) ?? ""} />
      )}
    </FeatureList>
  );
}
