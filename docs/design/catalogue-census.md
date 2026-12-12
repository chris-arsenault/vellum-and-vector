# Catalogue census

A survey of the 47 catalogues in the host registry (`crates/atlas-host/src/catalogues.rs`,
`registry()`), taken 2026-12-12 after the catalogue explorer shipped. File and line
references are as of commit `1e3e105b`. Restructuring is deferred; this records the
analysis so the work can start from it.

The owner's question, verbatim: "it seems like the catalogs are all over the place, and many
of them offer little value. do we simply not have the orgnization to differneate useful vs
structual catalogs? or are our catalogs really a collection of constants that don't do much"

## Findings

Both, and the missing organisation is the smaller part.

1. **The registry groups by topic only.** `CatalogueGroup` (Ground, Generation, Life,
   Peoples, Cities, Streets, Towns, Maps) records where a catalogue sits, not what it is.
   By role the 47 split into four kinds, and only the first is "the world" to a reader:

   | Role                                                                    | Count | Catalogues                                                                                                                                                                                    |
   | ----------------------------------------------------------------------- | ----- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | World content: named things a process chooses among, visible on the map | 9     | ancestries, polity forms, great works, creatures, bestiary species, commodities, trades, rites, devotions                                                                                     |
   | Process parameters: tables a process reads to behave                    | 16    | rocks, crusts, deposits, goods, livings, governances, civic orders, economic roles, social characters, street styles, holding uses, premises, services, street tiers, prominence, base voices |
   | Vocabulary: names and kinds with little behaviour                       | 13    | settings, crafts, soil kinds, building traditions, district traits, hotspots, land uses, place kinds, urban works, naming cultures, building functions, landmarks, feature kinds              |
   | Plumbing and config                                                     | 9     | processes, climate bands, town sizes, street classes, town uses, profiles, hex sizes, layers, view presets                                                                                    |

2. **Many catalogues hold a choice's consequences while the choice is written in code.**
   This is why they read as inert constants. See "Decisions made outside the catalogue".

3. **About 20 authored facts have no reader.** See "Facts with no reader".

4. **The same concept is catalogued several times**, sometimes with different numbers.
   See "Overlaps".

5. **Descriptions are missing.** No item in the Streets, Towns or Maps catalogues has
   `about` text. Rocks, commodities and creatures carry their rationale in `//` comments
   (`rock.rs:134-138`, `commodity.rs:187-261`, `bestiary.rs:260-353`), which the explorer
   cannot show.

The catalogue contract (ADR 0027) standardised the form of every table regardless of its
job: a table became a catalogue by being declared as one, not by owning the choice a
process makes from it.

## Direction when this is taken up

1. Cleanup:
   - Delete unread facts.
   - Replace name-only catalogues with plain enums (settings, building functions,
     landmarks, profiles).
   - Merge duplicates.
   - Record each catalogue's role in the registry, so the explorer leads with world
     content and sets plumbing apart.
2. Restructure area by area. Where a decision is code, either move the rule onto the
   items so the catalogue owns the choice, or stop treating the table as a catalogue.
   This applies to land uses, premises, building traditions, services, district traits,
   soil kinds and crafts. It is generator redesign, not cataloguing.

## Decisions made outside the catalogue

- **Land uses:** chosen by hard-coded scoring (`civilization/provisioning/tracts.rs:497-585`).
  `tract_good_and_rate` (`livelihood/ledgers.rs:147-155`) replaces `yield_over` with its own
  rates for 7 of 12 uses: managed wood is 0.65 there and 0.04 in the catalogue.
- **Premises:** 14 of 19 kinds are picked by if/else with literal lot thresholds
  (`street/catalogue.rs:3014-3106`, e.g. `lot_area_m2 >= 260.`). The catalogue's
  `min_frontage_m` and `min_area_m2` are unread. Only the 5 institutions are drawn by
  weight.
- **Services:** eligibility is hand-coded per kind (`street/services.rs`). The catalogue
  adds weight multipliers, and nothing draws from it by weight.
- **Building traditions:** the item holds only its draw rule. What a tradition does is
  matched on the key (`settlements/living.rs:804-807`, `civilization/places.rs:919-920`).
- **District traits:** assigned by rules in `urban/character.rs:554-793` and read on the key
  downstream.
- **Polity forms:** governance maps to form through a hard-coded match
  (`affiliation/seats.rs:549-571`), not a draw.
- **Crafts:** all behaviour of the seven magics lives in `crates/atlas-generation-v2/src/crafts/`
  and keys on the `Craft` enum. The catalogue's `medium` and `epigraph` are unread. The
  explorer's craft odds echo the input level.
- **Soil kinds:** `SoilKind::of`, `on_rock` and `impose` (`atlas-materials/src/soil.rs:271-347`)
  decide the kind. The catalogue holds `wet` and the notable-land text.
- **Place kinds:** each kind's placement is hand-written in `civilization/places.rs`.
  `world_scope` is compared only for `MajorSeat`.
- **Hotspots:** downstream code identifies a destination by substring-matching its label
  (`street/services.rs:874-900`), not by a catalogue field.
- **Crusts and deposits:** chosen by code (`structure/crust.rs`, `structure/tectonics.rs`,
  `hydrology/water_reshape.rs`, `hydrology/ice.rs`). The catalogues hold the
  consequences, which are fully read.

## Facts with no reader

Some of these fields are never read anywhere. Others are read only by a test, or are read
but change nothing.

| Catalogue       | Field                                       | Note                                                                                           |
| --------------- | ------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Rocks           | `bedding`, `under_heat`, `made_by`          | `made_by` is read only by a test                                                               |
| Commodities     | `depth_m`                                   | set on 9 items                                                                                 |
| Climate bands   | `process`                                   | `sample_products` hard-codes the source product                                                |
| Crafts          | `medium`, `epigraph`                        |                                                                                                |
| Settings        | every item                                  | the `Setting` enum is used directly                                                            |
| Goods           | `staple`, `category`                        | the staple set is hard-coded at `livelihood/ledgers.rs:344`; `category` is read only by a test |
| Devotions       | `rite_affinity`                             | rites are drawn without consulting devotion                                                    |
| Governances     | `openness_mod`, `reach_mod`                 |                                                                                                |
| Ancestries      | `medium`                                    | only `Coastal` is tested and no ancestry has it                                                |
| Place kinds     | `clears_cover`, `death_brine`, `hall.craft` | `death_brine`: code uses the constants directly                                                |
| Great works     | `WorkAnchor::CraftMedia.craft`              |                                                                                                |
| District traits | `DistrictTraitFacts::craft()`               | never called                                                                                   |
| Street tiers    | `max_grade`, `bridge_eligible`              | constants decide grade and bridging (`street/grower.rs:1016-1019`, `street/access.rs:588-590`) |
| Premises        | `min_frontage_m`, `min_area_m2`             |                                                                                                |
| Services        | `min_wealth`                                | read only for School; Market's value has no effect                                             |
| Profiles        | `real_scale`                                | `layers.rs:151-155` hard-codes the list                                                        |

Retired content still listed: 17 of 45 layers, 83 of 418 feature kinds, and all of
landmarks, which only the historical generator wrote.

## Overlaps

- **Places and works:**
  - Palace appears in place kinds, great works and urban works, and in polity forms'
    `palace_title`.
  - Temple appears in place kinds (Temple, Sanctuary), great works, urban works
    (Cathedral) and hotspots (Shrine).
  - Harbour, fortification and learning repeat the same way across the same catalogues.
  - The market hall is defined in both place kinds and hotspots with near-identical
    numbers.
  - Each craft's hall and great work spell out the same role and landscape twice.
  - `OathCourt` is a key in two catalogues.
- **Governance:** governances (a people's), polity forms (a realm's, derived by match) and
  civic orders (a city's) are three vocabularies.
- **Ancestries:** `FolkKind` (`civilization/catalogues/folk.rs:54`) mirrors every ancestry
  field as positional arrays, the form the contract forbids for catalogues.
- **Naming:** base voices and naming cultures are the same five things, joined by id
  string (`atlas-host/src/geology/naming.rs:511-514`).
- **Settings:** the list exists three times: the catalogue, `Setting::ALL`, and a const
  array in `ecology/resources/minerals.rs:30`.
- **Crafts:** the list exists in the catalogue, the `Craft` enum, `SupportKind` and a
  hand-written `craft_label` (`street/services.rs:299-309`).
- **Resources:** commodities, `ResourceKind` and goods are joined by hand-written matches.
- **Streets and buildings:** the Towns catalogues serve only the town-authoring tools;
  generation never imports `atlas_map::town`, despite the module doc saying it does.
  - Streets: generation publishes street tiers (`thoroughfare` … `track`), while
    authoring publishes street classes (`mainStreet` … `alley`). The frontend checks both.
  - Buildings: town uses (24) and building functions sit on the authoring side, trades
    and premises on the generation side. Names overlap (Smithy/Smith, Warehouse/Storehouse).
  - Bridge span is ruled in three places.
- **Published kinds:** kind strings in street tiers, holding uses, services, trades and
  premises match feature kinds only by spelling. The frontend keeps hand copies of street
  classes, town uses, landmarks and building functions.

## Per-catalogue census

Explorer value means what a reader gains from browsing the catalogue.

### Ground, generation, life, naming

| Catalogue        | Items | Role                      | What drives it; who reads it                                                                                                     | Explorer value    |
| ---------------- | ----- | ------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ----------------- |
| Rocks            | 25    | Parameters                | Soil, hydrology, landforms and Fire read derived values (weathering, permeability, exposure). No item text; 3 of 11 facts unread | Some              |
| Crusts           | 7     | Parameters                | Lithology, relief and many marine checks read it; crust chosen by code                                                           | Some              |
| Deposits         | 7     | Parameters                | Soils read every fact; deposit chosen by hydrology and ice code                                                                  | Some              |
| Soil kinds       | 17    | Vocabulary                | `wet` and notable-land text read; kind decided in code; 7 items lack text                                                        | Some              |
| Settings         | 9     | Vocabulary                | Items unread                                                                                                                     | Little            |
| Commodities      | 13    | Content / parameters      | Mineral draws, districts, placers, chronicle; `depth_m` unread; no item text                                                     | High              |
| Crafts           | 7     | Vocabulary                | Names only; behaviour in `crafts/`                                                                                               | Little            |
| Processes        | 43    | Plumbing                  | Run order, dependencies, strategy per scale; every field read                                                                    | Some (developers) |
| Climate bands    | 7     | Plumbing                  | Raster legend; `process` unread                                                                                                  | Little            |
| Creatures        | 8     | Content                   | Every fact read by lineages; rationale only in `//` comments                                                                     | High              |
| Bestiary species | 17    | Content                   | Ground needs, groups, epithets, traits read                                                                                      | High              |
| Base voices      | 5     | Parameters                | Weighed draw from homeland ground; meaningful odds                                                                               | Some              |
| Naming cultures  | 5     | Vocabulary (heavily used) | Word corpora for name generation                                                                                                 | Some              |

### Peoples and cities

| Catalogue           | Items | Role                    | What drives it; who reads it                                                                | Explorer value |
| ------------------- | ----- | ----------------------- | ------------------------------------------------------------------------------------------- | -------------- |
| Ancestries          | 7     | Content                 | Drives homelands, ways and chronicle; published on cultural regions; `medium` has no effect | High           |
| Goods               | 27    | Parameters              | Trade reads reach, value, sector; `staple` and `category` dead                              | Some           |
| Devotions           | 10    | Content (thin)          | Drawn; faith regions published; `rite_affinity` dead                                        | Some           |
| Ways of living      | 5     | Parameters              | Two numbers; the substance is `support()` code                                              | Little         |
| Governances         | 6     | Content / parameters    | Drawn; 2 of 5 modifiers dead                                                                | Some           |
| Building traditions | 5     | Vocabulary + draw       | Effects hard-coded on the key                                                               | Little         |
| Funerary rites      | 5     | Content                 | Drawn; ground title and purpose published on burial places                                  | Some to high   |
| Polity forms        | 7     | Content + parameters    | Territory, seats, diplomacy read every fact; derived from governance by match               | High           |
| Land uses           | 12    | Vocabulary / parameters | Chosen by code; yields overridden in ledgers                                                | Little         |
| Place kinds         | 22    | Plumbing / vocabulary   | Layers, sizes, city reservations; placement hand-written; 3½ dead fields                    | Little to some |
| Great works         | 13    | Content                 | Drawn; published as named landmarks with title and purpose                                  | High           |
| Civic orders        | 8     | Parameters              | Drawn; posture read widely; visible only as a `charter` attribute                           | Some           |
| Economic roles      | 6     | Parameters              | Demand vectors                                                                              | Little         |
| Social characters   | 5     | Parameters              | Street and lot texture                                                                      | Some           |
| District traits     | 14    | Vocabulary              | Assigned by code; demand delta read                                                         | Little         |
| Urban works         | 7     | Content / plumbing      | Drawn; label published unnamed; overlaps three catalogues                                   | Some           |
| Hotspots            | 10    | Vocabulary / plumbing   | Sizes and siting; identified downstream by label substrings                                 | Little         |

### Streets, towns, maps

| Catalogue          | Items | Role                                 | What drives it; who reads it                                                     | Explorer value     |
| ------------------ | ----- | ------------------------------------ | -------------------------------------------------------------------------------- | ------------------ |
| Street tiers       | 5     | Parameters                           | Width and curve read; `max_grade`, `bridge_eligible` dead; tier assigned by code | Little             |
| Street styles      | 8     | Parameters (a draw among strategies) | Every field read; style not published, seen only through street form             | Some               |
| Holding uses       | 11    | Parameters                           | Per-parcel weighted draw; visible as plot kinds; farm uses by code match         | Some               |
| Trades             | 22    | Content                              | Two draws; published on buildings; magic-craft variants                          | High               |
| Premises           | 19    | Content (names) / parameters         | 14 of 19 chosen by code; size facts unread                                       | Some               |
| Services           | 10    | Parameters                           | Eligibility hand-coded; published on the landmarks layer                         | Some               |
| Town sizes         | 5     | Config                               | Town-authoring tools only                                                        | Little             |
| Street classes     | 5     | Config                               | Town-authoring tools only; frontend copies the list                              | Little             |
| Town uses          | 24    | Config                               | Building-tool palette; frontend copies the ids                                   | Little             |
| Building functions | 3     | Vocabulary                           | Key and name; generation writes the same strings by hand                         | Little             |
| Profiles           | 5     | Config                               | Its one fact unread                                                              | Little             |
| Hex sizes          | 6     | Config                               | Real-scale grid                                                                  | Little             |
| Layers             | 45    | Config                               | Legend of what a map can hold; 17 rows historical                                | Some               |
| View presets       | 5     | Config                               | View switcher                                                                    | Little             |
| Feature kinds      | 418   | Vocabulary                           | Display path and name of every kind; 83 historical                               | Some (as a legend) |
| Landmarks          | 12    | Vocabulary                           | Only historical maps carry it                                                    | Little             |
| Prominence         | 30    | Parameters                           | Tier and standing rules decide what gets named; `Singular` unused                | Some               |

## How this was gathered

Three read-only agents read every item type and row and traced non-test readers by key
type, `.item()` calls, the static and field accesses. Four claims were checked by hand:
`staple` unread, premises size facts unread, the ledger yield override, and
`rite_affinity` unread. All four held.

Not verified:

- whether the bestiary species name is read outside tests;
- how the frontend shows the `district-program`, `planned-destination`, `trade`,
  `premisesKind` and `tier` attributes;
- whether the generator has its own settlement-size scale overlapping town sizes.
