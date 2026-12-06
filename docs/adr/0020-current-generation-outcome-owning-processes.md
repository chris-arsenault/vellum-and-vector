# 0020 — Current generation: outcome-owning processes on revisioned products

- Status: Accepted
- Date: 2026-11-30

## Context

The atlas is an authoring aid. A creator generates geography, inspects it, rerolls one
part, edits another, compares candidates and accepts a result. The work needs outcomes
that can be controlled, rerolled, edited and accepted one at a time, quickly enough to
compare alternatives.

The finished-map contract, GIS storage, the catalogue of feature kinds and the viewer
([ADR 0001](0001-spatial-authority.md),
[ADR 0015](0015-finished-maps-and-execution-hosts.md),
[ADR 0017](0017-gis-native-storage-and-rust-native-data.md)) are independent of how the
numbers under a map are produced. The historical generator in `crates/atlas-generation`
produces them by running registered processes repeatedly over one shared working state
on one lattice (ADRs 0004–0014 and 0018).

## Decision

Current generation is a separate generator in `crates/atlas-generation-v2`. It publishes
through the same finished-map contract and `atlas-publication`, and shares no process,
state or map with the historical generator.

- **Process.** A process owns one meaningful geographic outcome and its typed products.
  User-visible outcomes and useful controls set process boundaries. It reads declared
  inputs and author instructions.
- **Strategy.** A strategy is the behavior of one process at one map scale.
- **Stage.** A stage is a user-facing group of processes and an authoring checkpoint.
- **Product.** A product is semantic data owned by one process: geometry, a graph,
  attributes, a sampled surface or a spatial function, as the owner chooses. Maps have
  no common lattice and no universal field list. A GIS raster is a materialization of
  a product at a requested fidelity.
- **Revision.** Products and author instructions are immutable revisions. A revision
  records its owner, producer, input and base revisions, cause and changed extent, so
  lineage can be inspected.
- **One pass per candidate.** The orchestrator resolves declared dependencies, selects
  strategies and runs each affected process once per candidate, in dependency order.
  Richness comes from the algorithm inside a process, which may iterate and search
  within bounds.
- **Candidates.** A candidate pins the instruction revision, upstream product
  revisions, seed, parameters and strategy. A reroll branches from those pinned inputs.
  Accepting selects a coherent checkpoint; a rejected candidate leaves nothing behind.
- **Amendments.** A later process changes an earlier product through a declared, typed
  operation, committed together with its own product and validated as a group.
- **Author instructions.** Exact edits, regional controls, required and preferred
  properties and relationships are one kind of input, supplied before or after the
  stage that realizes them. A lock is a required existing value. A template is a saved
  collection of instructions.
- **Shared spatial computation.** Processes build on shared spatial functions, typed
  sampling and reconstruction, indexed geometry and graphs, adaptively sampled storage
  and revision-aware reuse of unchanged spatial chunks.
- **Refinement.** A finer map refines inherited identity, character and shared boundary
  conditions from the pinned parent revisions.
- **Design authority.** The process, strategy and product catalogues in
  [docs/design/generation-v2](../design/generation-v2/) own responsibilities, inputs,
  outputs, permitted amendments, controls and acceptance. Code declares what it
  implements and never reads the catalogues.

## Alternatives considered

- **Extend the historical generator.** It already generates geology, water, climate,
  life, magic, people and cities. Its outcomes arise from repeated passes over shared
  state, which does not yield products that are rerolled, edited and accepted one at a
  time. Rejected in favour of a separate crate with no obligation to the historical
  processes.
- **Repeat processes against one another inside the current generator.** Rounds in
  which processes feed back would move complexity into orchestration and make one
  candidate depend on a whole schedule. Rejected: each process runs once and carries
  its own complexity.
- **One shared lattice or latent model for every product.** A single representation
  simplifies exchange between processes and fixes every product to one fidelity.
  Rejected: owners choose representations and fidelity independently.

## Consequences

- The repository holds two generators. **New world** opens the current one;
  **Historical generation** opens the other. Its retirement is tracked by
  [ADR 0021](0021-historical-generator-removed.md).
- ADRs 0004–0014 and 0018 describe the historical generator and set no requirements
  for current generation.
- A domain enters current generation through its catalogue rows first. Rows marked
  **In development** describe work to come.
- An influence that runs between domains is a declared one-way input or a typed
  amendment. Nothing reruns an upstream process to absorb a downstream result.
- Local edits and rerolls recompute the affected extent and share unchanged spatial
  chunks between revisions.
- The [generation guide](../generation.md) describes the implemented stage.
