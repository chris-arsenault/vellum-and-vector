import { describe, expect, it } from "vitest";
import { stageStates, stageSummary } from "./generationStages";

const stages = (run: boolean[]) =>
  ["Continental geology", "Magic foundations", "Climate"].map((name, i) => ({
    name,
    owners: [],
    run: run[i],
  }));

describe("generation stages", () => {
  it("marks the first stage not run as next and the rest as pending", () => {
    expect(stageStates(stages([true, false, false]))).toEqual(["run", "next", "pending"]);
    expect(stageStates(stages([true, true, true]))).toEqual(["run", "run", "run"]);
  });
  it("names the last stage run and the stage waiting to run", () => {
    expect(stageSummary(stages([true, false, false]))).toBe(
      "Continental geology done · Magic foundations pending"
    );
    expect(stageSummary(stages([true, true, true]))).toBe("Every stage has run.");
  });
});
