import { useMemo, useState } from "react";
import type { GeologyChange, GeologyControls, GeologyPreview, GeologyProduct } from "@atlas/map";
import type { GeologySession } from "./useGeologySession";
import {
  featureNames,
  stageScale,
  stepSettings,
  stepsOf,
  withStepSettings,
  type Point,
} from "./geologySteps";

/** A tool that takes points clicked on the map. The Elevation step always takes one. */
export type DrawTool =
  "coast" | "structure" | "landform" | "location" | "area" | "course" | "request";
/** Slider edits to one step that the map does not show yet. */
interface Draft {
  /** The step's settings on the map when the edits began. */
  over: string;
  value: GeologyControls;
}
const settingsKey = (controls: GeologyControls, step: GeologyProduct) =>
  JSON.stringify(stepSettings(controls, step));

function appendVertex(points: Point[], point: Point) {
  const last = points.at(-1);
  return last && last[0] === point[0] && last[1] === point[1] ? points : [...points, point];
}

/** Each step's edits last until the map's own settings for that step change: an apply or an undo. */
function useSettings(stage: GeologyPreview, steps: GeologyProduct[]) {
  const [drafts, setDrafts] = useState<Partial<Record<GeologyProduct, Draft>>>({});
  const applied = stage.controls;
  const controls = steps.reduce((all, step) => {
    const draft = drafts[step];
    return draft?.over === settingsKey(applied, step)
      ? withStepSettings(all, step, draft.value)
      : all;
  }, applied);
  return {
    /** The settings the sliders show: the map's, with the edits not yet applied. */
    controls,
    pending: (step: GeologyProduct) => settingsKey(controls, step) !== settingsKey(applied, step),
    edit: (step: GeologyProduct, value: GeologyControls) =>
      setDrafts({ ...drafts, [step]: { over: settingsKey(applied, step), value } }),
    reset: (step: GeologyProduct) => setDrafts({ ...drafts, [step]: undefined }),
    /** The map's settings with one step's edits taken up; other steps' edits keep waiting. */
    applying: (step: GeologyProduct) => withStepSettings(applied, step, controls),
  };
}
/** What the Generation sidebar is showing: the open step, its chosen shape, tool and edits. */
export function useGeologyStage(session: GeologySession, stage: GeologyPreview) {
  const scale = stageScale(stage);
  const steps = stepsOf(scale);
  /** The open geology step or later process; its features are outlined on the map. */
  const [open, setOpen] = useState<string>(steps[0]);
  const [chosen, setChosen] = useState("");
  const [tool, setTool] = useState<DrawTool | null>(null);
  const [points, setPoints] = useState<Point[]>([]);
  const settings = useSettings(stage, steps);
  const features = useMemo(
    () => stage.features.filter((feature) => feature.owner === open),
    [stage, open]
  );
  const names = useMemo(() => {
    const names = featureNames(features);
    for (const { instruction } of stage.instructions ?? []) {
      if (instruction.placement.kind !== "existing") names.set(instruction.id, instruction.name);
    }
    return names;
  }, [features, stage.instructions]);
  const rest = () => {
    setTool(null);
    setPoints([]);
  };
  /** Redraws the map with the change; a tool's points stay if the change is refused. */
  const change = async (change: GeologyChange) => {
    const applied = await session.change(change);
    if (applied) rest();
    return applied;
  };
  return {
    ...settings,
    stage,
    scale,
    steps,
    open,
    features,
    names,
    tool,
    points,
    change,
    busy: session.busy,
    selected: features.find((feature) => feature.id === chosen),
    drawing: open === "elevation" || tool !== null,
    show(step: string) {
      setOpen(step);
      setChosen("");
      rest();
    },
    select(id: string) {
      setChosen(id);
      rest();
    },
    draw(next: DrawTool | null, initial: Point[] = []) {
      setTool(next);
      setPoints(initial);
    },
    place: (point: Point) =>
      tool !== "request" &&
      setPoints((previous) =>
        tool === "location" || (open === "elevation" && !tool)
          ? [point]
          : appendVertex(previous, point)
      ),
    clearPoints: () => setPoints([]),
    apply: (step: GeologyProduct) => change({ kind: "controls", ...settings.applying(step) }),
  };
}
export type GeologyStageModel = ReturnType<typeof useGeologyStage>;
