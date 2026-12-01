import type { GeologyPreview } from "@atlas/map";
import { stageStates, type StageState } from "./generationStages";
import type { GeologySession } from "./useGeologySession";

const stateLabel: Record<StageState, string> = { run: "Done", next: "Next", pending: "Pending" };

interface Props {
  stage: GeologyPreview;
  session: GeologySession;
  /** Opens the settings of one stage. */
  open(name: string): void;
}
/**
 * The stages of this map in the order they run. Generation pauses after each one: run the
 * next when the map shows what you want, or roll a stage already run again. Rolling or
 * changing a stage returns every later stage to pending.
 */
export function GenerationStages({ stage, session, open }: Props) {
  const stages = stage.stages ?? [];
  const states = stageStates(stages);
  return (
    <ol className="generation-stages">
      {stages.map((item, index) => (
        <li key={item.name} className="generation-stage" data-state={states[index]}>
          <span className="geology-step-number" aria-hidden="true">
            {index + 1}
          </span>
          <span className="generation-stage-name">{item.name}</span>
          <span className="generation-stage-state">{stateLabel[states[index]]}</span>
          <StageActions
            name={item.name}
            state={states[index]}
            session={session}
            open={() => open(item.name)}
          />
        </li>
      ))}
    </ol>
  );
}
function StageActions({
  name,
  state,
  session,
  open,
}: {
  name: string;
  state: StageState;
  session: GeologySession;
  open(): void;
}) {
  if (state === "pending") return null;
  if (state === "next") {
    return (
      <span className="generation-stage-actions">
        <button
          type="button"
          className="geology-go"
          disabled={session.busy}
          onClick={() => void session.change({ kind: "advance" })}
        >
          Run {name.toLowerCase()}
        </button>
      </span>
    );
  }
  return (
    <span className="generation-stage-actions">
      <button
        type="button"
        disabled={session.busy}
        onClick={() => void session.change({ kind: "rerollStage", stage: name })}
      >
        Reroll
      </button>
      <button type="button" onClick={open} aria-label={`${name} settings`}>
        Settings…
      </button>
    </span>
  );
}
