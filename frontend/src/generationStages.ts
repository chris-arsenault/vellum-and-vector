import type { StageStatus } from "@atlas/map";

/** A stage as the sidebar shows it: run, the next to run, or waiting behind that one. */
export type StageState = "run" | "next" | "pending";

export function stageStates(stages: StageStatus[]): StageState[] {
  const next = stages.findIndex((stage) => !stage.run);
  return stages.map((stage, index) => (stage.run ? "run" : index === next ? "next" : "pending"));
}

/** What the status line says once nothing is running. */
export function stageSummary(stages: StageStatus[]): string {
  const next = stages.find((stage) => !stage.run);
  const last = stages.filter((stage) => stage.run).at(-1);
  if (!next) return "Every stage has run.";
  return last ? `${last.name} done · ${next.name} pending` : `${next.name} pending`;
}
