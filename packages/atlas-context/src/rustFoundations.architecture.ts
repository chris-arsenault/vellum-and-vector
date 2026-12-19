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
// V2 is kept for comparison only, so no check reads it.
function sharedFiles(): string[] {
  return rustFiles(join(root, "crates")).filter((path) => !path.includes("/atlas-generation-v2/"));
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
    const files = sharedFiles();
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
    const files = sharedFiles();
    expect(files.length).toBeGreaterThan(50);
    expect(
      files.filter((file) => /docs\/design|process-contracts/.test(readFileSync(file, "utf8"))),
      "These files name the design documents. Declare what a process does in Rust beside its " +
        "owner; a design document is never a build or test input."
    ).toEqual([]);
  });
});

describe("Rust numeric structures", () => {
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

// The crates each foundation crate may depend on: values, never host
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
  "atlas-chance": ["atlas-catalogue", "atlas-map", "rustfft"],
};

describe("Rust crate dependency boundary", () => {
  it("shared crates depend on values, not host adapters or services", () => {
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
});
