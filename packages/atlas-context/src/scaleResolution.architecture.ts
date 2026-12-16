import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const root = join(__dirname, "../../..");
const v2Src = join(root, "crates/atlas-generation-v2/src");
const resolutionDir = join(v2Src, "resolution");
const hostSrc = join(root, "crates/atlas-host/src");
const nativeSrc = join(root, "python/native/src");

function rustFiles(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name);
    return entry.isDirectory() ? rustFiles(path) : path.endsWith(".rs") ? [path] : [];
  });
}

function productionCode(text: string): string {
  const withoutTestDecl = text.replace(/#\[cfg\(test\)\]\s*mod\s+\w+\s*;/g, "");
  return withoutTestDecl.split("#[cfg(test)]")[0].replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, "");
}

function lineHits(path: string, code: string, pattern: RegExp): string[] {
  return [...code.matchAll(pattern)].map(
    (match) => `${path}:${code.slice(0, match.index).split("\n").length}: ${match[0]}`
  );
}

const bannedResolutionTerms =
  /\b(?:renown_m|standing_m|notes_renown|noted_m|NOTED_SHARE|gorge_drop_floor_m|min_width_m|REGIONAL_TARGET_CELLS|WORLD_CELL_AREA|min_cells_across|from_sampling|finest_spacing|cells_in)\b|\b(?:scale|ctx)\s*\.\s*(?:spacing_m|finest_m)\b|\.clamp\(\s*2\s*,\s*6\s*\)/g;

const familyScaleBypasses =
  /\b(?:resolves_extent|resolves_localization|resolves_articulation|ScaleBand|is_world|is_regional|is_local)\b|\bDetail::(?:World|Region|Metric)\b|\.\s*metric\b/g;

/** A solver's mesh: how many stations a process can afford, never how large a feature is. */
const familyMeshReads = /\.\s*measures\s*\(|\bfinest_step_m\b|\.\s*spacing\b(?!\s*\()/g;

/** A feature's own size raised until the map can show it. */
const familyWidenedSizes =
  /\b(?:(?:half_)?(?:width|length)|radius|r[xy]|depth|drop|reach)_m\s*[:=](?!=)[^;,]*\.max\([^;,)]*\b(?:detail_m|resolve_m)\b/g;

/** What a map shows, stated as a length instead of taken from the map's extent. */
const statedScale = /\bScaleContext::from_lengths\b/g;

const familyBackdoorShaping = /\bshaping\.amendment\s*\(|"channel-surface"/g;

const familyOwnedPrimitives =
  /\b(?:DistributionSpec|Articulation|CorridorLocusSpec|corridor_locus_modulations|realize_corridor_locus|decompose_course_stretch|organize_along_course|organize_on_network|sculpt_edifice_form|sculpt_sub_edifice_form)\b|\bSubject::new\s*\(/g;

export function enumVariants(enumName: string, rustText: string): string[] {
  const clean = productionCode(rustText);
  const body = new RegExp(`pub\\s+enum\\s+${enumName}\\s*\\{([^}]+)\\}`).exec(clean)?.[1] ?? "";
  return [...body.matchAll(/\b([A-Z]\w*)\b/g)].map((m) => m[1]);
}

export function resolutionExports(modText: string): string[] {
  const clean = productionCode(modText);
  const blocks = [...clean.matchAll(/pub\s+use\s+[\w:]+::\{([^}]+)\};/g)].map((m) => m[1]);
  const singles = [...clean.matchAll(/pub\s+use\s+(?:[\w:]+::)+(\w+)\s*;/g)].map((m) => m[1]);
  const symbols = blocks.flatMap((block) =>
    block
      .split(",")
      .map(
        (part) =>
          part
            .trim()
            .split(/\s+as\s+/)
            .pop() ?? ""
      )
      .filter((name) => /^\w+$/.test(name))
  );
  return [...new Set([...symbols, ...singles])].sort();
}

export function effectMediaVariants(containerText: string): string[] {
  return enumVariants("EffectMedium", containerText);
}

function classifyCrateModules(): {
  familyFiles: { file: string; code: string }[];
  nonFamilyFiles: { file: string; code: string }[];
} {
  const candidates = rustFiles(v2Src)
    .filter((file) => !file.startsWith(resolutionDir) && !file.endsWith("_tests.rs"))
    .map((file) => ({ file, code: productionCode(readFileSync(file, "utf8")) }));
  return {
    familyFiles: candidates.filter(({ code }) => /\bimpl\b[^{]*\bFamily\s+for\b/.test(code)),
    nonFamilyFiles: candidates.filter(({ code }) => !/\bimpl\b[^{]*\bFamily\s+for\b/.test(code)),
  };
}

describe("Progressive geographic resolution architecture (Essay v2)", () => {
  it("keeps Essay vocabulary free of invented renown decluttering and fixed-metre floors", () => {
    const hits = rustFiles(v2Src).flatMap((file) =>
      lineHits(file, productionCode(readFileSync(file, "utf8")), bannedResolutionTerms)
    );
    expect(
      hits,
      "Geographic resolution uses the Essay's Radius Test extents and continuous physical " +
        "derivations rather than sheet-label renown rules or fixed-metre clamps."
    ).toEqual([]);
  });

  it("sizes features from what carries them and maps from their extent, never from a mesh", () => {
    const { familyFiles, nonFamilyFiles } = classifyCrateModules();
    const meshSizes = familyFiles.flatMap(({ file, code }) => [
      ...lineHits(file, code, familyMeshReads),
      ...lineHits(file, code, familyWidenedSizes),
    ]);
    // `Terrain::scale_context` restates the lengths the geology of the same map was given.
    const stated = [...familyFiles, ...nonFamilyFiles]
      .filter(({ file }) => !/(?:src\/(?:scale|elevation)|\/testing)\.rs$/.test(file))
      .flatMap(({ file, code }) => lineHits(file, code, statedScale));
    expect(
      [...meshSizes, ...stated],
      "A feature keeps its own size on every map: one too small to shape stays a point until a " +
        "finer map shapes it. What a map shows follows from its extent and quality."
    ).toEqual([]);
  });

  it("maps every FamilyKey to an impl Family module and forbids scale or shaping bypasses", () => {
    const keys = enumVariants("FamilyKey", readFileSync(join(resolutionDir, "family.rs"), "utf8"));
    const { familyFiles, nonFamilyFiles } = classifyCrateModules();
    const missingImpls = keys.filter(
      (key) =>
        !familyFiles.some(({ code }) =>
          new RegExp(`const\\s+KEY\\s*:\\s*FamilyKey\\s*=\\s*FamilyKey::${key}\\b`).test(code)
        )
    );
    expect(missingImpls).toEqual([]);
    const familyViolations = familyFiles.flatMap(({ file, code }) => [
      ...lineHits(file, code, familyScaleBypasses),
      ...lineHits(file, code, familyBackdoorShaping),
    ]);
    const siblingLeaks = nonFamilyFiles.flatMap(({ file, code }) =>
      lineHits(file, code, familyOwnedPrimitives)
    );
    expect(
      [...familyViolations, ...siblingLeaks],
      "Family modules own subject construction and articulation without scale/Detail/.metric " +
        "gates; sibling modules never construct subjects or duplicate family locus shapers."
    ).toEqual([]);
  });
});

describe("Progressive resolution library surface and Presences media", () => {
  it("exports zero uncalled shelf symbols from crate::resolution", () => {
    const exported = resolutionExports(readFileSync(join(resolutionDir, "mod.rs"), "utf8"));
    expect(exported.length).toBeGreaterThan(10);
    const callerCorpus = [v2Src, hostSrc, nativeSrc]
      .flatMap(rustFiles)
      .filter((file) => !file.startsWith(resolutionDir) && !file.endsWith("_tests.rs"))
      .map((file) => productionCode(readFileSync(file, "utf8")))
      .join("\n");
    const unused = exported.filter((sym) => !new RegExp(`\\b${sym}\\b`).test(callerCorpus));
    expect(
      unused,
      "Every pub symbol re-exported from crates/atlas-generation-v2/src/resolution/mod.rs " +
        "must have a production caller outside src/resolution/."
    ).toEqual([]);
  });

  it("wires every EffectMedium in MEDIA to at least one downstream Presences reader", () => {
    const variants = effectMediaVariants(readFileSync(join(resolutionDir, "container.rs"), "utf8"));
    expect(variants).toEqual(["Heat", "Spray", "CraftAura"]);
    const nonFamilyReaders = rustFiles(v2Src)
      .filter((file) => !file.startsWith(resolutionDir) && !file.endsWith("_tests.rs"))
      .map((file) => productionCode(readFileSync(file, "utf8")))
      .filter((code) => !/\bimpl\b[^{]*\bFamily\s+for\b/.test(code));
    const unread = variants.filter(
      (variant) =>
        !nonFamilyReaders.some(
          (code) =>
            new RegExp(`\\bEffectMedium::${variant}\\b`).test(code) &&
            /\b(?:strongest|reaching)\s*\(/.test(code)
        )
    );
    expect(
      unread,
      "Every EffectMedium declared in MEDIA must be read through Presences::strongest or " +
        "Presences::reaching by at least one downstream process outside Family emitters."
    ).toEqual([]);
  });

  it("detects banned terms, family scale bypasses, sibling leaks, exports, and media", () => {
    expect(
      lineHits(
        "x.rs",
        "let r = s.renown_m; let n = a.clamp(2, 6); let g = scale.spacing_m + ctx.finest_m + min_cells_across;",
        bannedResolutionTerms
      )
    ).toHaveLength(5);
    expect(
      lineHits(
        "w.rs",
        "if reach.metric && d.detail == Detail::Metric && scale.resolves_extent(x) {}",
        familyScaleBypasses
      )
    ).toHaveLength(3);
    expect(
      lineHits("m.rs", "let a = d.spacing; let b = s.measures(f, None).step_m;", familyMeshReads)
    ).toHaveLength(2);
    expect(
      lineHits(
        "n.rs",
        "let half_width_m = (0.4 * w).max(2. * scale.detail_m); let clear_m = w.max(scale.detail_m);",
        familyWidenedSizes
      )
    ).toHaveLength(1);
    expect(
      lineHits("water_forms.rs", "let s = CorridorLocusSpec { .. };", familyOwnedPrimitives)
    ).toHaveLength(1);
    expect(resolutionExports("pub use a::{Foo, Bar as Baz};\npub use b::Qux;")).toEqual([
      "Baz",
      "Foo",
      "Qux",
    ]);
    expect(effectMediaVariants("pub enum EffectMedium { Heat, Spray }")).toEqual(["Heat", "Spray"]);
  });
});
