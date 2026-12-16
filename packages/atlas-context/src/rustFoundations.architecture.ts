import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const root = join(__dirname, "../../..");
function rustFiles(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name);
    return entry.isDirectory() ? rustFiles(path) : path.endsWith(".rs") ? [path] : [];
  });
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
  if (!path.includes("/atlas-hpc/src/")) return [];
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
  "lineage instead: `crates/atlas-publication/src/identity.rs`.";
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
    const generation = join(root, "crates/atlas-generation-v2/src");
    const files = rustFiles(generation);
    expect(files.length).toBeGreaterThan(80);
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

// A catalogue's items are read through the contract (ADR 0027): `key.item()` for a closed
// key, `CATALOGUE.get` or `find` for a keyed one. A free `*_spec` function or a row found by
// scanning and unwrapped beside the catalogue is a second lookup path the contract replaced.
const catalogueLookupGuidance =
  "Each listed line looks up a catalogue row outside the contract. Read the item with " +
  "`key.item()` (closed keys) or the catalogue's `get` or `find`, and put a value computed " +
  "from one item in a method on the item type: crates/atlas-catalogue/src/lib.rs.";
function catalogueLookups(path: string, text: string): string[] {
  const code = text.split("#[cfg(test)]")[0].replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, "");
  if (!/\bstatic\s+[A-Z_0-9]+\s*:\s*(?:LazyLock<\s*)?Catalogue</.test(code)) return [];
  const lookups = [/\bfn\s+\w+_spec\s*[<(]/g, /\.find\([^;]*?\)\s*\.expect\(/g];
  return lookups.flatMap((lookup) =>
    [...code.matchAll(lookup)].map(
      (match) => `${path}:${code.slice(0, match.index).split("\n").length}`
    )
  );
}

describe("Rust catalogue contract", () => {
  it("catalogue modules read their items only through the contract", () => {
    const files = rustFiles(join(root, "crates"));
    const lookups = files.flatMap((path) => catalogueLookups(path, readFileSync(path, "utf8")));
    expect(lookups, catalogueLookupGuidance).toEqual([]);
  });
  it("finds a free spec lookup or an unwrapped row scan beside a catalogue", () => {
    const declared = "pub static TREES: Catalogue<TreeFacts> = Catalogue { };\n";
    expect(catalogueLookups("/a.rs", `${declared}fn tree_spec(t: Tree) {}`)).toHaveLength(1);
    expect(
      catalogueLookups(
        "/a.rs",
        `${declared}let t = TREES.iter()\n  .find(|t| t.x)\n  .expect("t");`
      )
    ).toHaveLength(1);
    expect(catalogueLookups("/b.rs", "fn tree_spec(t: Tree) {}")).toEqual([]);
    expect(
      catalogueLookups("/a.rs", `${declared}#[cfg(test)]\nmod tests { fn x_spec() {} }`)
    ).toEqual([]);
  });
});

describe("Rust foundation architecture", () => {
  it("no crate reads the design documents", () => {
    // The process catalogue under docs/design is design documentation. A build script,
    // source file or test that opens it lets an edit to a document break the build.
    const files = rustFiles(join(root, "crates"));
    expect(files.length).toBeGreaterThan(150);
    expect(
      files.filter((file) => /docs\/design|process-contracts/.test(readFileSync(file, "utf8"))),
      "These files name the design documents. Declare what a process does in Rust beside its " +
        "owner in crates/atlas-generation-v2; a design document is never a build or test input."
    ).toEqual([]);
  });
});

describe("Rust chance and numeric structures", () => {
  it("every rule takes its chance from the chance library", () => {
    const v2 = join(root, "crates/atlas-generation-v2/src");
    const lowLevel =
      /\b(hash_unit|hash_signed|fractal_noise|unit_noise|mesh_noise|world_noise|indexed_hash)\b|\b(?:atlas_chance|crate)::noise\b/;
    const files = rustFiles(v2);
    expect(files.length).toBeGreaterThan(80);
    expect(
      files.filter((file) =>
        lowLevel.test(readFileSync(file, "utf8").replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, ""))
      ),
      "These files draw or read noise directly. Take chance from " +
        "crates/atlas-chance/src/chance.rs instead: its 'What to reach for' table names " +
        "the piece for a choice, a spread, a line, a patchy share, a size or a level that wanders."
    ).toEqual([]);
  });
  it("the numeric structure scope actually covers Rust sources", () => {
    const files = rustFiles(join(root, "crates/atlas-hpc/src"));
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
  });
});

// The crates each foundation and generation crate may depend on: values, never host
// adapters or services. schemars derives the JSON schemas catalogue items are read by.
const allowedDependencies: Record<string, string[]> = {
  "atlas-hpc": [],
  // The catalogue contract every authored catalogue is declared in.
  "atlas-catalogue": ["serde", "serde_json", "schemars", "ts-rs"],
  // rstar: in-memory bounds index; no host capability.
  "atlas-map": ["atlas-catalogue", "schemars", "serde", "serde_json", "ts-rs", "rstar"],
  "atlas-names": ["atlas-catalogue", "schemars", "serde", "serde_json"],
  // Rock, deposit and soil catalogues: facts only, read by any generator.
  "atlas-materials": ["atlas-catalogue", "schemars", "serde"],
  // What a generator publishes through depends on the map values and on no generator.
  "atlas-publication": [
    "atlas-catalogue",
    "atlas-map",
    "schemars",
    "serde",
    "serde_json",
    "ts-rs",
    "bytemuck",
    "tiff",
    "rayon",
  ],
  // Spatial power spectra on the execution host; draws of catalogue items.
  "atlas-chance": ["atlas-catalogue", "atlas-map", "rustfft", "serde", "schemars"],
  "atlas-generation-v2": [
    "atlas-names",
    "ts-rs",
    "atlas-catalogue",
    "atlas-hpc",
    "atlas-chance",
    "atlas-map",
    "atlas-materials",
    "atlas-publication",
    "ciborium",
    "flate2",
    "rstar",
    "rayon",
    "schemars",
    "serde",
    "serde_json",
  ],
};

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
    for (const [name, allowed] of Object.entries(allowedDependencies)) {
      const pkg = metadata.packages.find((candidate) => candidate.name === name);
      expect(pkg, name).toBeDefined();
      expect(
        pkg!.dependencies.filter((dep) => dep.kind === null && !allowed.includes(dep.name))
      ).toEqual([]);
    }
  });
  it("keeps display raster grids and readers out of native generation", () => {
    const files = rustFiles(join(root, "crates/atlas-generation-v2/src"));
    const leaks = files.filter((file) => {
      const code = readFileSync(file, "utf8").replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, "");
      return /\b(?:RasterGrid|atlas_raster|raster_into)\b/.test(code);
    });
    expect(leaks).toEqual([]);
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
  it("persists every V2 Outcome through ADR 0026 curated containers without host CBOR bypass", () => {
    const productsMod = readFileSync(
      join(root, "crates/atlas-generation-v2/src/store/products/mod.rs"),
      "utf8"
    );
    const kindMatch = /pub fn outcome_container_kind[\s\S]*?\n\}/.exec(productsMod)?.[0] ?? "";
    const writeMatch = /fn write_outcome[\s\S]*?\n\}/.exec(productsMod)?.[0] ?? "";
    expect(kindMatch.length).toBeGreaterThan(0);
    expect(writeMatch.length).toBeGreaterThan(0);
    expect(kindMatch).not.toMatch(/\b_\s*=>/);
    expect(writeMatch).not.toMatch(/\b(?:_|other)\s*=>/);

    const checkpoint = readFileSync(
      join(root, "crates/atlas-generation-v2/src/draft/checkpoint.rs"),
      "utf8"
    );
    expect(checkpoint).not.toMatch(/\bciborium\b/);
    expect(checkpoint).toContain("ledger::write_geology_products");
  });
});
