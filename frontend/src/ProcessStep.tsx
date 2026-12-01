import { useId } from "react";
import type { GeologyFeature, ProcessPanel } from "@atlas/map";
import { FeatureList } from "./FeatureList";
import { GeographicRequests } from "./GeographicRequests";
import { ProcessControls } from "./ProcessControls";
import type { GeologySession } from "./useGeologySession";
import type { GeologyStageModel } from "./useGeologyStage";

interface Props {
  process: ProcessPanel;
  number: number;
  model: GeologyStageModel;
  session: GeologySession;
}
/**
 * One process of a later stage, opened like a geology step: its features are outlined on
 * the map as it made them, so what this process alone contributes can be inspected.
 */
export function ProcessStep({ process, number, model, session }: Props) {
  const open = model.open === process.owner;
  const body = useId();
  return (
    <section className="geology-step" data-open={open}>
      <h3>
        <button
          type="button"
          aria-expanded={open}
          aria-controls={body}
          onClick={() => {
            if (!open) model.show(process.owner);
          }}
        >
          <span className="geology-step-number" aria-hidden="true">
            {number}
          </span>
          <span className="geology-step-title">{process.name}</span>
          {process.notices.length > 0 && (
            <span className="geology-step-flag">{process.notices.length} notices</span>
          )}
        </button>
      </h3>
      {open && (
        <div id={body} className="geology-step-body">
          {process.notices.map((message, index) => (
            <p className="hint" key={index}>
              {message}
            </p>
          ))}
          <div className="geology-reroll">
            <button
              type="button"
              disabled={session.busy}
              onClick={() => void session.change({ kind: "reroll", owner: process.owner })}
            >
              Reroll {process.name.toLowerCase()}
            </button>
            <p className="hint">Keeps the settings and returns later stages to pending.</p>
          </div>
          <ProcessControls process={process} session={session} />
          <FeatureList
            features={model.features}
            names={model.names}
            selected={model.selected}
            select={model.select}
            plural="Features"
          >
            {model.selected && <Attributes feature={model.selected} />}
          </FeatureList>
          {process.owner === "rivers-lakes" && (
            <GeographicRequests model={{ ...model, open: "rivers-lakes" }} />
          )}
        </div>
      )}
    </section>
  );
}
/** What the process recorded about the chosen feature. */
function Attributes({ feature }: { feature: GeologyFeature }) {
  const entries = Object.entries(feature.attributes ?? {}).filter(
    ([, value]) => value !== null && typeof value !== "object"
  );
  return (
    <dl className="generation-attributes">
      <div>
        <dt>Kind</dt>
        <dd>{feature.kind}</dd>
      </div>
      {entries.map(([key, value]) => (
        <div key={key}>
          <dt>{key}</dt>
          <dd>{typeof value === "number" ? Number(value.toPrecision(4)) : String(value)}</dd>
        </div>
      ))}
    </dl>
  );
}
