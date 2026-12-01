import { useEffect, useId, useMemo, useRef } from "react";
import type { GeologyProduct } from "@atlas/map";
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
          <GeographicRequests model={model}>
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
function list(names: string[]) {
  if (names.length < 2) return names.join("");
  return `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}
function Reroll({ model, step }: Props) {
  const title = stepTitle(step).toLowerCase();
  const below = model.steps
    .slice(model.steps.indexOf(step) + 1)
    .map((id) => stepTitle(id).toLowerCase());
  return (
    <div className="geology-reroll">
      <button
        type="button"
        disabled={model.busy}
        onClick={() => void model.change({ kind: "reroll", owner: step })}
      >
        Reroll {title}
      </button>
      <p className="hint">
        Same settings, a different result.{" "}
        {below.length ? `Also redraws ${list(below)}.` : "Nothing else changes."}
      </p>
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
  const chosen = useRef<HTMLButtonElement>(null);
  const chosenId = selected?.id;
  // Read down the list by kind: Caldera 1, Caldera 2, Range 1.
  const listed = useMemo(() => {
    const name = (id: string) => names.get(id) ?? "";
    return [...features].sort((a, b) =>
      name(a.id).localeCompare(name(b.id), "en", { numeric: true })
    );
  }, [features, names]);
  // A shape picked on the map may sit outside the visible part of the list. Current browsers
  // return a promise from scrolling, which an effect must not hand back as its cleanup.
  useEffect(() => {
    chosen.current?.scrollIntoView({ block: "nearest" });
  }, [chosenId]);
  return (
    <div className="geology-group">
      <h4>
        {plural} <span>{features.length}</span>
      </h4>
      {features.length ? (
        <p className="hint">Choose one here or click it on the map.</p>
      ) : (
        <p className="hint">This step made none on this map.</p>
      )}
      <ul className="geology-shapes">
        {listed.map((feature) => (
          <li key={feature.id}>
            <button
              type="button"
              ref={feature.id === chosenId ? chosen : undefined}
              aria-pressed={feature.id === chosenId}
              onClick={() => model.select(feature.id)}
            >
              {names.get(feature.id)}
              {feature.pinned && <small>kept</small>}
            </button>
          </li>
        ))}
      </ul>
      {selected && (
        <ShapeTools model={model} feature={selected} name={names.get(selected.id) ?? ""} />
      )}
    </div>
  );
}
