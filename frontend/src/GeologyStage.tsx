import { useState } from "react";
import type { GeologyPreview, MapEditing, MapRef } from "@atlas/map";
import { ErrorMessage } from "./ErrorMessage";
import { GenerationStageDialog } from "./GenerationStageDialog";
import { GenerationStages } from "./GenerationStages";
import { stageSummary } from "./generationStages";
import { GeologyOverlay } from "./GeologyOverlay";
import type { PublishedMapEngine } from "./publishedMapEngine";
import { useGeologySession, type GeologySession } from "./useGeologySession";
import { useGeologyStage, type GeologyStageModel } from "./useGeologyStage";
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
 * The Generation sidebar: the stages of this map in the order they run. Generation pauses
 * after each stage so the map can be inspected; each stage's settings open in a dialog.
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
        {session.stage && <Stages session={session} stage={session.stage} engine={props.engine} />}
      </div>
    </aside>
  );
}
function statusText({ stage, busy }: GeologySession) {
  if (busy) return stage ? "Redrawing the map…" : "Reading this map's geology…";
  if (!stage) return "This map's geology could not be read.";
  return stageSummary(stage.stages ?? []);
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
interface StagesProps {
  session: GeologySession;
  stage: GeologyPreview;
  engine: PublishedMapEngine | null;
}
function Stages({ session, stage, engine }: StagesProps) {
  const model = useGeologyStage(session, stage);
  const [opened, setOpened] = useState<string | null>(null);
  const geology = opened !== null && opened === stage.stages?.[0]?.name;
  const close = () => {
    model.draw(null);
    setOpened(null);
  };
  // Opening a stage opens its first step, so its features show on the map at once.
  const open = (name: string) => {
    const first =
      name === stage.stages?.[0]?.name
        ? model.steps[0]
        : stage.processes?.find((process) => process.stage === name)?.owner;
    if (first) model.show(first);
    setOpened(name);
  };
  return (
    <>
      <ParentChanges changes={stage.parentChanges ?? []} session={session} />
      <GenerationStages stage={stage} session={session} open={open} />
      <InstructionOverlay engine={engine} model={model} inspecting={opened !== null} />
      {opened && (
        <GenerationStageDialog
          name={opened}
          geology={geology}
          model={model}
          session={session}
          close={close}
        />
      )}
    </>
  );
}
/** Says what the parent map has changed since this map was drawn, and offers to take it up. */
function ParentChanges({
  changes,
  session,
}: {
  changes: NonNullable<GeologyPreview["parentChanges"]>;
  session: GeologySession;
}) {
  if (changes.length === 0) return null;
  return (
    <section className="geology-parent-changes" aria-label="Parent map changes">
      <p>
        The parent map has changed since this map was drawn:{" "}
        <strong>{changes.map((change) => change.name).join(", ")}</strong>.
      </p>
      <p className="hint">Refreshing keeps this map’s pins, instructions and settings.</p>
      <button
        type="button"
        className="geology-go"
        disabled={session.busy}
        onClick={() => void session.change({ kind: "refreshParent" })}
      >
        Refresh from parent
      </button>
    </section>
  );
}
/** Outlines the open step's or process's features while a stage's settings are open. */
function InstructionOverlay({
  engine,
  model,
  inspecting,
}: {
  engine: StagesProps["engine"];
  model: GeologyStageModel;
  inspecting: boolean;
}) {
  if (!inspecting && model.tool === null) return null;
  return (
    <GeologyOverlay
      engine={engine}
      features={inspecting ? model.features : []}
      selected={inspecting ? (model.selected?.id ?? "") : ""}
      points={model.points}
      closed={model.tool === "coast" || model.tool === "area"}
      drawing={model.drawing}
      select={model.select}
      place={model.place}
    />
  );
}
