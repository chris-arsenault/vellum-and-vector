# Design directions for ecology and civilization

How the owner wants generation processes built. Read before changing any process.

## What we are building

- **Features, not fields.** A world map's features are large, contiguous, carefully
  placed and almost always non-covering: most land lies in no feature of a given layer.
  Each is a shape placed for a cause, and its edges are geography and earlier features —
  a coast, a range crest or foot, a river, a rock contact, a basin's rim, an earlier
  region's edge. Places are formed by their process with chance and noise, as continents
  and terrain are: seeded by earlier features or by chance, grown over the ground the
  process favours, slowed where crossing a boundary costs, their edges shaped by noise
  fixed to the world, so edges settle on the geography the process names with chance
  deciding the rest. One library forms them (`forming`); each process gives it its style
  of place. Fields (climate, soil moisture, density) say where conditions hold.
  Where a change in climate makes an edge that no landform carries — a treeline, a
  desert's dry margin — the edge is a smooth contour of that field across the region,
  never a line between grid stations. Classifying every grid station and outlining the
  clusters that pass a threshold is the historical generator's model, and the current
  generator replaces it rather than tuning it (ADR 0020: no common lattice).
- **Depth over breadth.** Few features with real causes, not many with none. A world
  map is restrained: great regions and places that matter for a stated reason. A small
  village belongs on it when something makes it matter, never because of its size.
- **Map scale decides what a map shows.** A world shows what matters world-wide. A
  refined region adds the lesser things inside the outcomes its parent fixed. Both read
  the same fields fixed to the world, so they agree where they see the same ground.
- **Grounded and realistic.** Processes follow how the real thing forms. Earth informs
  the processes, never a copied outcome. No straight graph networks, such as roads and
  sea lanes laid as straight lines.

## Outcome-based means we can reason about it

- **Effects can be predicted.** We can say what a process produces, how many, why, and
  how each control and code change moves it.
- **Chance and noise are wanted.** They are how worlds differ. Use `atlas-chance` and
  state each one's behaviour as a distribution: what it varies and by how much. For
  example, a biome at r of a rival's weight takes about r³/(1+r³) of the ground they
  share. Reasoning is not determinism.
- **Name every number.** Each constant is named and gives its reason beside it. No
  hidden tuning, and no counts that fall out of field shape, map resolution or quantile
  ranks.
- **Record causes on what they make.** A biome region says why it holds; a dialect says
  what set it apart.
- **No caps and no deleting after the fact.** Restraint comes from what the process is
  designed to produce. Generalising below a map's smallest mapped area is allowed when
  stated.
- **Small in breadth, deep in outcome.** Few mechanisms, each one understood. Neither
  pile on mechanisms nor build something thin. No stories or lineages for their own
  sake.

## How the code is shaped

- **Facts live in catalogues.** Material facts live with their kinds in catalogues
  (`python/src/atlas/generation/materials`: rocks and crusts). Processes ask a kind for
  its facts or call its functions, and keep no tables of their own over those kinds.
- **Keep valid mechanisms and extend them.** Name the specific reasoning failure before
  replacing anything. Fix at the source a measurement shows, never by adjusting numbers
  until a map looks right.
- **Authoring adds a cause.** An author's intent, such as favouring a biome over an area
  for a southern fungus continent, raises that thing's weight there. Chance still
  realises it, it never breaks a physical limit, and the result records the author's
  favour as its cause.

## How we work

- **One process per phase, in a sub-plan.** Start from the map: what features the
  process places on a world and a region, where and why, how many, and which existing
  boundaries form their edges. Then look at what the map shows now and trace the
  difference to its cause in the code. Change what doesn't produce the features.
- **Refuse the historical model.** Before code, check the design against these, and
  reject it if any holds:
  - a feature is a connected cluster of grid stations that passed a threshold;
  - a layer covers all land wall to wall on a world map;
  - a feature's size or count falls out of a field's shape or the grid's spacing;
  - an edge runs between grid stations instead of along a geographic boundary;
  - a change is a tuned number on top of a grid classification;
  - success is shown only by a test of a rule the same change invented.
- **Judge on the map and with tests.** Prove a mechanism with unit tests on constructed
  inputs with clear margins, and judge the outcome by looking at the features on a real
  world: render the layer and inspect it. Nobody waits on `make ci`: run targeted tests,
  then fmt, clippy and eslint.
- **Review against the directions.** An independent review, given these directions and
  the design but not the author's reasoning, checks each process design for the
  historical model before code.
- **Pare back what can't be reasoned about.** If a piece can't be predicted, remove it
  or make it predictable. Don't defend it.
- **Push once at the end of a plan.** Commit when asked. Don't publish data to hosted
  services.

## Where each process stands

Ecology computes on places — natural regions, their links and the bodies earlier
processes placed — and keeps no lattice of its own; fields from earlier products are
integrated over a place's shape or contoured where they alone make an edge. Natural
regions, loess sheets, wildlife ranges, lair territories and dangerous country are
formed by the `forming` library, with chance and the world's noise in their edges.
Civilization still stands on a station survey of its own and reads ecology by point.

| Process         | Direction applied                                                                                                                                                                                               |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Language        | Formed off the lattice via `forming` (no `StationGrid`): old families with terrain/climate voice affinity, budgeted expansions, relict refuges, and per-component dialect branches carrying 1-step `VoiceDrift`. |
| Natural regions | Pieces cut by crust, range feet, plateau and basin rims, ice and climate contours seed regions formed over the land; tolls hold landform and rock edges, climate lines bend; bodies and seas as places.         |
| Soils           | A five-level catena per place by the hillslope rules; body soils; loess sheets formed downwind, dragged against the wind. The map draws soil lands bodies make: black earth, bottomlands, salt flats, ashlands. |
| Biomes          | One regime per place, drawn by the powered share law; crafts take what they cover. The map draws regimes something makes — beyond the arid limit or the treeline, wet, crafted, fungal, authored.               |
| Biogeography    | Lineages over the places' arenas: lowland parted by heights above the treeline, linked across low-sea straits, rifts and ranges; founding by ground in km²; creatures by room for their territories.            |
| Surface cover   | One dominant species per place and layer; a place's mean age from its fire, storm and flood intervals; great scars placed, dated and drawn out along the wind. Cover is drawn on city maps.                     |
| Fauna           | One food web on places, from the ground to the lair; lairs spaced, territories formed over the holder's food; ranges and dangerous country the hearts of their regions; migrations valley to pass to valley.    |
| World chronicle | Latent candidate loci off the lattice; sparse multimodal graph; 4 explicit eras (`peoples`, `upheaval`, `rivalry`, `wonders`) co-evolving seats, blended hubs, ruins, contested keeps and rare wonders; geometric siting; Region inherits chronicle and activates unused loci. |
| Cultures        | Formed off `StationGrid`/`Country::survey` via `forming::form_by_seed` (`Extent::Budget`) and declarative catalogues (`folk`, `ways`, `devotion`); non-covering Lands, `>=90%`-pure isolationist Heartlands, causal Frontier/Substrate/Diaspora Ranges, Blended Cultures at trade hubs, Common Tongues, SacredSeat Spreading/Syncretic/Schism Faiths, multi-share `CultureLookup`, and Tier 1 `atlas-names` voice evolution. |
| Next            | Lesser places, productive land, economy, realms, regional ways and places, magic, notables. Survey findings for each are in the outcome-based plan.                                                              |
