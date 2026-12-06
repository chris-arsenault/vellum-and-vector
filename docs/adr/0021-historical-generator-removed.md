# 0021 — Retire the historical generator and preserve a reference commit

- Status: Accepted
- Date: 2026-12-01

## Context

The repository contains two generators. The current one follows
[ADR 0020](0020-current-generation-outcome-owning-processes.md). The historical one, in
`crates/atlas-generation`, forms worlds by repeating registered processes over one
shared state on one lattice and has its own decisions (ADRs 0004–0014 and 0018),
guides, process catalogue, design files, checks and setup workflow.

None of its processes run in the current generator, and its documents were being read
as requirements for current work. Its algorithms keep their value as a source: a
mechanism may be wanted again, and a current process may be compared with the one that
preceded it.

## Decision

Remove the historical generator from the working tree, including its crate, V1-only
host and frontend code, checks, guides, catalogue, design files and backlog entries.

Commit `4ed62500` is the reference for the historical implementation and the full
text of the tombstoned ADRs.

| To read                              | At the reference commit                                              |
| ------------------------------------ | -------------------------------------------------------------------- |
| The generator                        | `crates/atlas-generation/`                                           |
| Its decisions                        | `docs/adr/0004-…` to `0014-…`, `docs/adr/0018-…`                     |
| Its guides                           | `docs/generation-workflows.md`, `docs/generation-modules.md`         |
| Its process catalogue                | `docs/design/process-contracts/`                                     |
| Its design findings and open designs | `docs/design/*.md`, `docs/settlement-*.md`, `docs/backlog.md`        |
| Its method for process interactions  | `MATERIALS-AND-PROCESSES-ARCHITECTURE.md`                            |

Read a file with `git show 4ed62500:<path>` and list a directory with
`git ls-tree -r --name-only 4ed62500 <path>`. To run the historical generator for a
comparison, check the reference commit out into a separate working copy.

Use the reference to bring a mechanism back or to compare algorithms. A mechanism that
returns enters the current generator as a process under ADR 0020, through its catalogue
rows; the historical code is the source for the algorithm.

## Alternatives considered

- **Keep it in the tree, marked historical.** Nothing has to be looked up in history.
  Its documents load beside current ones and are weighed as current, and its crate
  keeps shaping shared code, checks and build time. Rejected.
- **Move it to an archive directory or a long-lived branch.** It stays one step away. A
  directory is still searched and read; a branch drifts from the tree it was cut from
  and needs upkeep. A commit is fixed and costs nothing to keep. Rejected.

## Implementation status

ADRs 0004–0014 and 0018 are tombstones that point at the reference commit. Removal is
pending. The [workspace](../../Cargo.toml) and [host](../../crates/atlas-host/Cargo.toml)
still include the historical crate, and the app still offers **Historical generation**.

## Consequences

- The current catalogues' **V1 outcome provenance** column names process identifiers
  from the historical catalogue at the reference commit.
- Preserve finished-map viewing, authored maps, real-scale authoring, the MCP command
  set, storage on both hosts and current generation through the removal.
