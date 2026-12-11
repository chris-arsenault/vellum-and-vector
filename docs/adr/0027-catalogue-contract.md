# ADR 0027: One catalogue contract for every authored catalogue

**Status:** Accepted  
**Date:** 2026-12-11  
**Governs:** `atlas-catalogue`, and every crate that authors a catalogue: `atlas-materials`, `atlas-generation-v2`, `atlas-publication`, `atlas-map`, `atlas-names`; catalogue draws in `atlas-chance`

## Context

The engine authors many closed sets of kinds with per-kind facts: rocks, soils, goods,
place kinds, civic orders, street styles, trade specialties, the publication vocabulary and
others. A survey on 2026-12-11 found 33 such tables in six different shapes:

- an enum indexing a fixed table (`Kind::facts()`);
- a slice searched by kind (`x_spec(kind)` with `find().expect()` or a fallback row);
- the facts struct carrying `ALL` and `of(kind)`, returned by value with a default;
- tables keyed by text, such as a purpose sentence or a `(layer, kind)` pair;
- a table built by a function at runtime;
- per-variant `match` blocks and embedded JSON.

Display names sat in `id`, `name`, `label` or `title` fields, or nowhere. Lookups that missed
panicked, fell back to a default row or returned a default value. None of the row types
could be serialized. Choices among a catalogue's items were made in the process files, by
closures, positional weight arrays, slot loops or a top score plus a little noise.

The owner asked for a standard catalogue and catalogue-item contract that every existing
catalogue moves into, with no mappers or facades, before building a catalogue-explorer UI.
The owner also asked for standard methods that draw a weighted random catalogue item from
inputs.

## Decision

A leaf crate, `crates/atlas-catalogue` (serde only), defines the contract.

- **`Catalogue<I>`**: `id`, `name`, `about`, and `items: &'static [I]` stored in key order.
- **`Entry<K>`**: `key`, `name`, `about`. Every item struct holds one as `pub entry`,
  flattened when serialized. An item's id is its key's serialized form, so stored map
  values keep their names.
- **`CatalogueItem`**: implemented by the item struct; gives its entry.
- **`CatalogueKey`**: implemented by the key; names its home catalogue.
- **`Closed`**: an enum key whose catalogue holds one item per variant at the variant's own
  place. `key.item()` indexes directly and always finds its item. `check_closed::<K>()`
  proves this in each catalogue's unit test, so no lookup panics or falls back to a
  default.
- **`Catalogue::get`** finds an item by key with a binary search, for text-keyed and
  partial catalogues.
- **`Weighed<In>`**: an item's weight for a draw against given inputs. A weight of nought
  or less leaves the item out. `Catalogue::odds` gives each item's share of the total
  weight without drawing.

Rules for authors:

- Rows are authored directly as contract items in their owning module. The old accessors
  (`facts()`, `spec()`, `x_spec()`, `XFacts::of`, text lookups) are deleted, not wrapped.
- Authored values are item fields. A value computed from one item is a method on the item
  type. A choice that ranges over a catalogue is an associated function of its key.
- A reference to another catalogue is a field typed with that catalogue's key.
- When an item's weight depends on another catalogue's item, the item stores that
  dependence as a typed affinity field, and its `Weighed` implementation combines it with
  the continuous inputs.
- A domain rule stays a rule. A choice among weighed options uses the standard draw in
  `atlas-chance`: `Chance::item` for one, `Chance::items` for N distinct, and
  `Chance::item_order` for every weighing item in drawn order, for a rule that tries items
  until one fits. Each item draws under its id, the serialized form of its key, so adding
  or reordering items never changes another item's draw.

## Alternatives considered

- **A generic `Item<K, F> { key, name, facts: F }` wrapper.** Rejected: every caller would
  read `.facts.x` through a generic shell, and the domain struct would no longer be the
  item.
- **A macro that declares the enum and its rows together.** Rejected: it hides ordinary
  Rust declarations behind macro syntax. Order is instead checked by `check_closed`.
- **The contract in `atlas-map`.** Rejected: `atlas-materials` and `atlas-names` would
  depend on map and spatial code they do not use.
- **A declarative weighting language over named signals.** Rejected: no current choice
  needs more than typed affinity fields and a weight function.

## Consequences

- One accessor, `key.item()`, replaces six lookup shapes. Callers import `Closed`.
- Every catalogue serializes the same way, so a registry can list them for the explorer.
- Item order is part of each catalogue's contract and is checked by a unit test, not by
  the type system.
- Choices that took a top score plus a small random amount become weighted draws, which
  changes which outcomes appear. Each converted choice keeps its likely outcomes likely,
  and a unit test checks the direction.
