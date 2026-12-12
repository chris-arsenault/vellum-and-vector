# ADR 0028: Catalogue facts and draws are named data a reader can explore

**Status:** Accepted  
**Date:** 2026-12-12  
**Governs:** `atlas-catalogue`, every catalogue-declaring crate, the catalogue registry in
`atlas-host`, and the Catalogues page

## Context

ADR 0027 put every authored catalogue on one contract. The owner then asked for a read-only
explorer that shows odds, and said: "we need to make the bare number lists encode their
meaning in away the ui can reference. we just went thorugh and removed all bare numbesr from
the process. it's bad that we have them back". At that point items held positional values
such as a crust's relief `[90, 40, 20, 0.1]`. Weight functions held each item's numbers in
`match` blocks, for example `Building::Hide if mobile => 1.95`. Asked whether those numbers
should move onto the items, the owner answered "ok do the weights".

## Decision

- **Schemas from the declarations.** Every catalogue item, key and the types they hold
  derive `schemars::JsonSchema`. Doc comments become field descriptions, and a unit stays in
  the field name (`height_m`, `winter_c`). `atlas_catalogue::schema_of` gives an item's
  schema, which describes each type it holds under `$defs`, named by the type.
- **No number by position.** `Catalogue::check` fails when an item's schema holds a list or
  tuple of numbers, or any fixed-length list. The only exception is a tuple key. Each
  catalogue's own unit test runs the check.
- **Named records** in `atlas-catalogue`:
  - `Span { low, high }`: a range.
  - `Rise { from, over }`: how far a measure has risen past a threshold, from nought to one.
  - `Share<K>`, `Added<K>`, `Scaled<K>` and `Level<K>`: a value for one key of another
    catalogue.
- **Draws are item data.** Each weighed catalogue gives its items a typed draw record or
  enum with named fields, for example `BuildingDraw`, `RiteDraw`, `DistrictDraw`,
  `HoldingDraw`, `PremisesDraw` and `ServiceDraw`. The weight function interprets the item's
  draw and never matches on the item's key. A number shared by every item is a labelled
  constant.
- **Inputs are values.** The inputs a catalogue is weighed against form an owned,
  deserializable type implementing `atlas_catalogue::Inputs`. It holds only the signals the
  weight reads, and `typical()` gives its starting case. Processes build it with `new(...)`
  from their runtime state. Lists a process lends are `Cow`.
- **Registry and service.** `atlas-host::catalogues` lists every catalogue with its group,
  key type name, schema, items and the inputs it is weighed by. `odds` returns each item's
  weight and share for the values a reader sets. Both hosts answer the same `CatalogueCall`:
  the browser worker through `BrowserWorkspace.catalogues`, and the LAN and hosted backends
  at `POST /api/catalogues`. The frontend reaches it as `ContextServices.catalogues`.
- **References by type name.** A schema definition whose name equals a catalogue's key type
  holds ids of that catalogue's items. A registry test fails when two types share such a
  name. `#[schemars(rename)]` keeps them apart: `PolityForm`, `BodyForm`.

## Alternatives considered

- **A hand-kept table of field meanings in TypeScript.** Rejected: field meaning would drift
  from the Rust declarations it describes.
- **Showing odds while leaving weight numbers in code.** Rejected by the owner: the numbers
  that decide a draw are the facts a reader most needs.
- **One general weighting language for every catalogue.** Rejected again, as in ADR 0027.
  Each catalogue's draw is its own typed shape, which the compiler checks and which reads
  as the rule it states.

## Consequences

- A new catalogue that authors a list of numbers fails its own unit test.
- Changing a draw means editing item rows. The weight function changes only when a rule
  takes a new shape.
- The serialized shape of catalogue items changed: ranges are `{low, high}`, and per-key
  values are lists of keyed records. Nothing stored reads catalogue items.
- Choosing a different input type, or making a borrowed input owned, copies a few values
  per draw. Hot draws (holdings, premises, trades) borrow lists through `Cow`.
