import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const root = join(__dirname, "../../..");
const numericOwners = [
  "rock",
  "water",
  "human",
  "field",
  "transport",
  "publication",
  "processes",
  "tectonics",
  "metric",
  "magic",
  "reconstruction",
  "ecology",
  "chance",
];
const numericFiles = ["flow_graph.rs", "climate.rs", "noise.rs", "prominence.rs"];
function rustFiles(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name);
    return entry.isDirectory() ? rustFiles(path) : path.endsWith(".rs") ? [path] : [];
  });
}
// These adapters consume the field catalogue's declared roles. Raw kind decoding
// and lookup of full entries belong to the field catalogue itself.
function fieldIdentityReads(source: string): string[] {
  const code = source.replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, "");
  return Array.from(
    code.matchAll(
      /\bkinds\s*::|\buse\s+[^;]+?\bkinds\b|\.\s*for_feature\s*\(|\bfeature\s*\.\s*kind\b|"(?:poi|placeKind)"/g
    ),
    ([read]) => read
  );
}
// This check flags keyed containers and comparator sorts in numerical code so a person
// looks at each one. It is a prompt for critical thought, not a ban. Per-cell state over
// a whole lattice belongs in dense cell-indexed storage. Sparse data (the cells a walk has
// visited, a few sources, records keyed by identity) belongs in the structure that fits
// it, a set, map or sort included, with an `hpc-exempt:` reason. Replacing a correct
// sparse structure with a map-sized array or a linear scan turns local work into
// whole-map work, which is a performance defect, not compliance.
const numericGuidance =
  "Each listed line uses a keyed container or comparator sort in numerical code. Decide " +
  "what the data is: per-cell state over the lattice belongs in dense cell-indexed storage; " +
  "sparse or identity-keyed data keeps its set, map or sort with an `hpc-exempt:` reason. " +
  "Do not swap a correct sparse structure for a map-sized array or a linear scan.";
function numericSubstitutes(path: string, text: string) {
  if (
    !path.includes("/atlas-hpc/src/") &&
    !numericOwners.some((owner) => path.includes(`/${owner}/`)) &&
    !numericFiles.some((file) => path.endsWith(`/${file}`))
  )
    return [];
  const lines = text.split("\n");
  return lines.flatMap((line, index) =>
    /\b(HashMap|HashSet|BTreeMap|BTreeSet)\b|\.sort(_unstable)?_by(_key)?\s*\(/.test(line) &&
    ![line, lines[index - 1] ?? ""].some((text) => text.includes("hpc-exempt:"))
      ? [`${path}:${index + 1}`]
      : []
  );
}

// Every draw repeats: generation names its records in the map's lineage, which is hashed
// from the seed and the selection (`identity.rs`). The identity a map is stored under is
// made at random; a name, a draw or an order taken from it differs on every generation.
const storedNameGuidance =
  "Each listed line names something by the identity its map is stored under, which is made " +
  "at random, so the result changes each time the map is generated. Name it in the map's " +
  "lineage instead: `scope.lineage()` or `state.lineage()` from " +
  "crates/atlas-publication/src/identity.rs.";
// This net catches the plain spellings. A stored identity passed along under another name
// (a publisher's `area`, a function's `owner`) gets through it, so the proof that a change
// kept draws repeating is to generate the same map twice on the local atlas and compare.
function storedNames(path: string, text: string): string[] {
  const code = text.replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, "");
  const stored = String.raw`(?:scope\s*\.\s*(?:world|area)\b|\b(?:area_id|world_id)\b(?:\s*\(\s*\))?)`;
  const uses = [
    new RegExp(String.raw`${stored}\s*\.\s*(?:to_bytes|to_string|0\b)\s*\(?`, "g"),
    new RegExp(String.raw`\b(?:Id::v5|semantic_id)\s*\(\s*&?\s*(?:\w+\s*\.\s*)*${stored}`, "g"),
    new RegExp(String.raw`\bLineage\s*\{[^}]*${stored}`, "g"),
    /\bUuid::new_v4\b|\brandom_id\s*\(/g,
  ];
  return uses.flatMap((use) =>
    [...code.matchAll(use)].map(
      (match) => `${path}:${code.slice(0, match.index).split("\n").length}`
    )
  );
}

describe("Rust generation names nothing by a stored identity", () => {
  it("no generation source keys a name on the identity its map is stored under", () => {
    const generation = join(root, "crates/atlas-generation/src");
    const files = rustFiles(generation).filter((file) => !file.endsWith("/identity.rs"));
    expect(files.length).toBeGreaterThan(500);
    expect(
      files.flatMap((file) => storedNames(file, readFileSync(file, "utf8"))),
      storedNameGuidance
    ).toEqual([]);
  });
  it("finds a stored identity used as a name and passes a lineage", () => {
    const found = (code: string) => storedNames("x.rs", code).length;
    expect(found("let seed = self.scope.area.to_bytes();")).toBe(1);
    expect(found("land::establish(&state.scope.area.to_string())")).toBe(1);
    expect(found("let id = Id::v5(previous.id, &feature.area_id.to_bytes());")).toBe(1);
    expect(found("semantic_id(\n    self.scope.world,\n    kind,\n    key,\n)")).toBe(1);
    expect(found('Id::v5(state.area_id(), b"node")')).toBe(1);
    expect(found("let area = random_id();")).toBe(1);
    expect(found("let seed = scope.area.0 as i32;")).toBe(1);
    expect(found("Lineage { world: scope.world, area }")).toBe(1);
    expect(found("#[cfg(test)]\nmod tests {}\nfn late() { scope.area.to_bytes(); }")).toBe(1);
    expect(found("let seed = self.scope.lineage().area.to_bytes();")).toBe(0);
    expect(found('Id::v5(feature.id, b"regional reach")')).toBe(0);
    expect(found("area_id: Some(state.scope.area),")).toBe(0);
    expect(found("// scope.area.to_bytes() names nothing\n")).toBe(0);
  });
});

describe("Rust foundation architecture", () => {
  it("no crate reads the design documents", () => {
    // The process catalogue under docs/design is design documentation. A build script,
    // source file or test that opens it lets an edit to a document break the build.
    const files = rustFiles(join(root, "crates"));
    expect(files.length).toBeGreaterThan(500);
    expect(
      files.filter((file) => /docs\/design|process-contracts/.test(readFileSync(file, "utf8"))),
      "These files name the design documents. Declare what a process does at each type of " +
        "map in Rust beside its owner (crates/atlas-generation/src/processes/strategies.rs); " +
        "a design document is never a build or test input."
    ).toEqual([]);
  });
  it("recurring town processes ask for policies without reading the settlement identity", () => {
    const files = rustFiles(join(root, "crates/atlas-generation/src/processes/town"));
    for (const file of files) {
      const source = readFileSync(file, "utf8").split("#[cfg(test)]")[0];
      const code = source.replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, "");
      expect(code, file).not.toMatch(/\bTemplate\b|\.\s*template\s*\.\s*selected\b/);
    }
  });
  it("town and trail adapters consume field POI roles without decoding concrete field identities", () => {
    const generation = join(root, "crates/atlas-generation/src");
    const adapters = [
      ...rustFiles(join(generation, "atlas/town")),
      ...rustFiles(join(generation, "processes/town")),
      join(generation, "atlas/state/real_scale_trails.rs"),
    ];
    expect(
      adapters.flatMap((file) =>
        fieldIdentityReads(readFileSync(file, "utf8")).map((read) => `${file}: ${read}`)
      )
    ).toEqual([]);
    expect(
      fieldIdentityReads('use field::poi::{kinds as k}; if feature.kind == "farm" {}')
    ).toEqual(["use field::poi::{kinds", "feature.kind"]);
    expect(fieldIdentityReads('attrs.get("poi").or_else(|| lookup.for_feature(f))')).toEqual([
      '"poi"',
      ".for_feature(",
    ]);
  });
  it("registers every human owner mutation through the opaque command boundary", () => {
    const human = join(root, "crates/atlas-generation/src/human");
    const offered = ["owner.rs", "loss.rs", "carry.rs"].flatMap((name) =>
      [...readFileSync(join(human, name), "utf8").matchAll(/pub\(super\) fn (\w+)\(/g)].map(
        (match) => match[1]
      )
    );
    const operations = readFileSync(join(human, "operations.rs"), "utf8");
    const registered = [...operations.matchAll(/owner\.(\w+)\(/g)].map((match) => match[1]);
    expect(offered.length).toBeGreaterThan(0);
    expect(registered.sort()).toEqual(offered.sort());
    expect(operations).toContain("Command::with_inputs");
  });
});

describe("Rust chance and numeric structures", () => {
  it("every rule takes its chance from the chance library", () => {
    // The library in `chance.rs` was taken out of the rules that drew for themselves, and
    // every rule in every domain now draws through it. A file that reaches past it for
    // the hash or the noise octaves writes its own way of drawing again.
    const generation = join(root, "crates/atlas-generation/src");
    const v2 = join(root, "crates/atlas-generation-v2/src");
    const lowLevel =
      /\b(hash_unit|hash_signed|fractal_noise|unit_noise|mesh_noise|world_noise|indexed_hash)\b|\b(?:atlas_chance|crate)::noise\b/;
    const files = [...rustFiles(generation), ...rustFiles(v2)];
    expect(files.length).toBeGreaterThan(500);
    expect(
      files.filter((file) => {
        if (file === join(generation, "noise.rs")) return false;
        return lowLevel.test(
          readFileSync(file, "utf8").replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, "")
        );
      }),
      "These files draw or read noise directly. Take chance from " +
        "crates/atlas-chance/src/chance.rs instead: its 'What to reach for' table names " +
        "the piece for a choice, a spread, a line, a patchy share, a size or a level that " +
        "wanders. crates/atlas-generation/src/chance/examples.rs grows a town wall with these primitives."
    ).toEqual([]);
  });
  it("the numeric structure scope actually covers Rust sources", () => {
    const files = [
      ...rustFiles(join(root, "crates/atlas-hpc/src")),
      ...numericOwners.flatMap((owner) =>
        rustFiles(join(root, "crates/atlas-generation/src", owner))
      ),
      ...numericFiles.map((file) => join(root, "crates/atlas-generation/src", file)),
    ];
    expect(files.length).toBeGreaterThan(0);
    expect(
      files.flatMap((path) => numericSubstitutes(path, readFileSync(path, "utf8"))),
      numericGuidance
    ).toEqual([]);
  });
  it("rejects numerical substitutes while allowing query and cache metadata", () => {
    expect(
      numericSubstitutes("/atlas-hpc/src/index.rs", "use std::collections::HashMap;")
    ).toHaveLength(1);
    expect(
      numericSubstitutes("/atlas-hpc/src/order.rs", "values.sort_by(|a,b| a.cmp(b));")
    ).toHaveLength(1);
    expect(numericSubstitutes("/execution.rs", "use std::collections::HashMap;")).toEqual([]);
    expect(numericSubstitutes("/rock/cargo.rs", "use std::collections::BTreeMap;")).toHaveLength(1);
    expect(numericSubstitutes("/water/column.rs", "use std::collections::HashMap;")).toHaveLength(
      1
    );
    expect(numericSubstitutes("/human/carry.rs", "use std::collections::HashMap;")).toHaveLength(1);
    expect(numericSubstitutes("/flow_graph.rs", "use std::collections::HashMap;")).toHaveLength(1);
    for (const path of ["/processes/creep.rs", "/tectonics/motion.rs", "/metric/operator.rs"])
      expect(numericSubstitutes(path, "use std::collections::HashMap;")).toHaveLength(1);
    expect(numericSubstitutes("/field/shared.rs", "use std::collections::HashMap;")).toHaveLength(
      1
    );
  });
});

describe("Rust crate dependency boundary", () => {
  it("map and generation crates depend on values, not host adapters or services", () => {
    const metadata = JSON.parse(
      execFileSync("cargo", ["metadata", "--locked", "--no-deps", "--format-version", "1"], {
        cwd: root,
        encoding: "utf8",
      })
    ) as {
      packages: { name: string; dependencies: { name: string; kind: string | null }[] }[];
    };
    // What a generator publishes through depends on the map values and on no generator.
    const publication = ["atlas-map", "serde", "serde_json", "ts-rs", "bytemuck", "tiff", "rayon"];
    const allowedBy: Record<string, string[]> = {
      "atlas-hpc": [],
      "atlas-map": ["serde", "serde_json", "ts-rs", "rstar"], // rstar: in-memory bounds index; no host capability.
      "atlas-names": ["serde", "serde_json"],
      // Rock, deposit and soil catalogues: facts only, read by any generator.
      "atlas-materials": ["serde"],
      "atlas-publication": publication,
      "atlas-chance": ["atlas-map", "rustfft"], // Spatial power spectra on the execution host.
      "atlas-generation-v2": [
        "ts-rs",
        "atlas-hpc",
        "atlas-chance",
        "atlas-map",
        "atlas-materials",
        "atlas-publication",
        "rstar",
        "serde",
        "serde_json",
      ],
      "atlas-generation": [
        "atlas-hpc",
        ...publication,
        "atlas-chance",
        "atlas-publication",
        "atlas-names",
        "ciborium", // Value encoding for owner mementos; no host or storage service.
        "smallvec", // Inline numeric parcel storage; no host capability.
        "uuid",
      ],
    };
    for (const [name, allowed] of Object.entries(allowedBy)) {
      const pkg = metadata.packages.find((candidate) => candidate.name === name);
      expect(pkg, name).toBeDefined();
      expect(
        pkg!.dependencies.filter((dep) => dep.kind === null && !allowed.includes(dep.name))
      ).toEqual([]);
    }
  });
  it("keeps the drainage station lattice private to hydrology in atlas-generation-v2", () => {
    const v2 = join(root, "crates/atlas-generation-v2/src");
    const files = rustFiles(v2).filter(
      (file) => file !== join(v2, "hydrology.rs") && !file.startsWith(join(v2, "hydrology/"))
    );
    expect(files.length).toBeGreaterThan(80);
    const leaks = files.filter((file) => {
      const code = readFileSync(file, "utf8").replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, "");
      return /\bStationGrid\b|\bhydrology::Mesh\b|\bhydrology::\{[^}]*\bMesh\b/.test(code);
    });
    expect(
      leaks,
      "The drainage station lattice (hydrology::Mesh and StationGrid) is private to hydrology; " +
        "downstream processes read published WaterNetwork features, Reshaping accessors, and DetailMap."
    ).toEqual([]);
  });
});
