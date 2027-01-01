import { describe, expect, it } from "vitest";
import { cityGroundPattern, patternKindForMorphology } from "./cityTexture";

describe("cityTexture", () => {
  it("maps every published CityMorphology slug to a cartographic pattern family", () => {
    expect(patternKindForMorphology("radial-sanctum")).toBe("radial");
    expect(patternKindForMorphology("imperial-grid")).toBe("grid");
    expect(patternKindForMorphology("canal-archipelago")).toBe("canal");
    expect(patternKindForMorphology("canopy-spans")).toBe("canopy");
    expect(patternKindForMorphology("sylvan-grove")).toBe("grove");
    expect(patternKindForMorphology("terraced-cascade")).toBe("terrace");
    expect(patternKindForMorphology("courtyard-warren")).toBe("courtyard");
    expect(patternKindForMorphology("organic-web")).toBe("organic");
    expect(patternKindForMorphology(undefined)).toBe("organic");
  });

  it("falls back cleanly to base colour when 2D canvas is unavailable in unit tests", () => {
    expect(cityGroundPattern("#aa7557", "radial-sanctum", 0.75, false)).toBe("#aa7557");
  });
});
