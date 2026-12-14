import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const root = join(__dirname, "../../..");
const v2Src = join(root, "crates/atlas-generation-v2/src");
const resolutionDir = join(v2Src, "resolution");
const hostSrc = join(root, "crates/atlas-host/src");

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
  /\b(?:renown_m|standing_m|notes_renown|noted_m|NOTED_SHARE|gorge_drop_floor_m|min_width_m)\b|\.clamp\(\s*2\s*,\s*6\s*\)/g;

const familyScaleBypasses =
  /\b(?:resolves_extent|ScaleBand|is_world|is_regional|is_local)\b|\.\s*metric\b/g;

const familyBackdoorShaping = /\bshaping\.amendment\s*\(|"channel-surface"/g;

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
  const clean = productionCode(containerText);
  const body = /pub\s+enum\s+EffectMedium\s*\{([^}]+)\}/.exec(clean)?.[1] ?? "";
  return [...body.matchAll(/\b([A-Z]\w*)\b/g)].map((m) => m[1]);
}

describe("Progressive geographic resolution architecture (Essay v2)", () => {
  it("keeps Essay vocabulary free of invented renown decluttering and fixed-metre floors", () => {
    const files = rustFiles(v2Src);
    const hits = files.flatMap((file) =>
      lineHits(file, productionCode(readFileSync(file, "utf8")), bannedResolutionTerms)
    );
    expect(
      hits,
      "Geographic resolution uses the Essay's Radius Test extents and continuous physical " +
        "derivations rather than sheet-label renown rules or fixed-metre clamps."
    ).toEqual([]);
  });

  it("forbids scale tests, metric flags, and back-door ground pipelines inside Family modules", () => {
    const familyFiles = rustFiles(v2Src).filter(
      (file) =>
        !file.startsWith(resolutionDir) &&
        !file.endsWith("_tests.rs") &&
        /\bimpl\b[^{]*\bFamily\s+for\b/.test(productionCode(readFileSync(file, "utf8")))
    );
    expect(familyFiles.length).toBeGreaterThanOrEqual(2);
    const scaleHits = familyFiles.flatMap((file) =>
      lineHits(file, productionCode(readFileSync(file, "utf8")), familyScaleBypasses)
    );
    const shapingHits = familyFiles.flatMap((file) =>
      lineHits(file, productionCode(readFileSync(file, "utf8")), familyBackdoorShaping)
    );
    expect(
      [...scaleHits, ...shapingHits],
      "A Family module supplies how its kind localizes, articulates GroundWork, decomposes, " +
        "and manifests; crate::resolution owns every scale check and process owners apply GroundWork."
    ).toEqual([]);
  });
});

describe("Progressive resolution library surface and Presences media", () => {
  it("exports zero uncalled shelf symbols from crate::resolution", () => {
    const exported = resolutionExports(readFileSync(join(resolutionDir, "mod.rs"), "utf8"));
    expect(exported.length).toBeGreaterThan(10);
    const callerCorpus = [...rustFiles(v2Src), ...rustFiles(hostSrc)]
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
    expect(variants).toEqual(["Heat", "Spray"]);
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

  it("detects banned terms, family scale bypasses, exported symbols, and media variants", () => {
    expect(
      lineHits("x.rs", "let r = s.renown_m; let n = a.clamp(2, 6);", bannedResolutionTerms)
    ).toHaveLength(2);
    expect(
      lineHits("w.rs", "if reach.metric && scale.resolves_extent(x) {}", familyScaleBypasses)
    ).toHaveLength(2);
    expect(resolutionExports("pub use a::{Foo, Bar as Baz};\npub use b::Qux;")).toEqual([
      "Baz",
      "Foo",
      "Qux",
    ]);
    expect(effectMediaVariants("pub enum EffectMedium { Heat, Spray }")).toEqual(["Heat", "Spray"]);
  });
});
