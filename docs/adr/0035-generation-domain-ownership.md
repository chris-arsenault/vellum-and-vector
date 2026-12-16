# 0035 — Python owns generation rules and catalogues

Accepted 2026-12-16. Clarifies the language boundary in
[ADR 0033](0033-server-execution.md).

## Decision

Typed Python owns physical models, feature composition, process decisions and
catalogue facts, relationships and functions. Keep each rule with its domain
owner so the science harness and production can use the same implementation.
Preserve the named facts, stable keys and weighted draws of
[ADR 0027](0027-catalogue-contract.md) and
[ADR 0028](0028-catalogue-facts-and-draws-as-named-data.md).

Rust supplies reusable operations over packed grids, meshes and graphs,
geometry, chance, noise and bulk codecs. Pass typed batches across PyO3.
When a Rust function reads a catalogue, examine the work it performs. Move
domain decisions with their catalogue. Keep the numerical work that needs
native execution and supply its inputs in bulk.

For example, Python can derive permeability from each rock's porosity,
jointing and solubility. A native drainage calculation can index the resulting
table by rock key while sampling terrain. Changing the relationship then
requires one model edit and no Python call per terrain sample.

## Consequences

The [process inventory](../generation.md#process-ownership) describes the
current implementation. Some native operations still contain domain rules.
Treating every existing Rust caller as a reason to retain its dependencies
would preserve that split indefinitely.

A migration is complete when the real callers use the shared implementation,
their behavior has been checked, and the previous path has been removed.
Record which computations remain native and why. Moving only the scheduler
or exposing an existing process through PyO3 leaves its domain rules in place.
