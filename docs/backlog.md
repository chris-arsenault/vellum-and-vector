# Product backlog

Planned work that is not built. The product today is a self-contained browser with
explicit saves and a private LAN backend that retains completed maps automatically.
Real-scale maps and authored maps are edited by hand and by agents over the local MCP
server; generated World and Region maps are read-only under the
[current product scope](product-spec.md), and an entry that involves editing them
authorizes no implementation, repair or deletion of existing code by itself.

Work on the current generator is planned in its
[design catalogues](design/generation-v2/), where a row marked **In development** is
work to come. The historical generator's open entries were retired with it at commit
`4ed62500` ([ADR 0021](adr/0021-historical-generator-removed.md)). The entries under
Documents list what durable documents still say against a later direction, or leave out.

The reasons and findings behind platform and authoring entries live in
[maps, authoring and platform](design/maps-authoring-and-platform.md).

## World generation

- [ ] **Multi-level regional refinement (depth 2–3+) and cross-scale visual acceptance.**
      Deep nested regional chains (`World -> L1 Province -> L2 Region -> L3 Subregion -> City/Street`)
      currently block end-to-end cross-scale visual acceptance on four concrete defects:
      1. `forming/refine.rs` can fail at Region depth 3 with an unclosed-outline error when
         `adaptive > 1×` (passes at `--adaptive 1`).
      2. Deep-parent terrain evaluation latency grows sharply across 3+ nested region layers.
      3. `natural-regions` applies a fixed 500 km² region floor at all Region depths, suppressing
         sub-regional topography/ecology variation on 60–260 km subregions.
      4. `regional-ways` inherits straight multi-ray chords converging on settlement center points
         (and crossing lake water surfaces) into Street maps instead of curved, water-respecting
         local approaches.
      Re-run the four-scale city/street visual acceptance gate (hamlet, small town, small city,
      large city + district street map) once regional refinement resolves these blockers.

- [ ] **Tier 2 NameForge phonotactic engine in `crates/atlas-names`.** Port the full
      `phonology -> morphology -> style` generator from historical `packages/name-forge`
      (commit `4cbf7ca8`) into `crates/atlas-names` so emergent non-catalogue `FolkKind`s
      and deep language branches can synthesize distinct phoneme inventories, syllable
      templates, and compound morphologies rather than relying solely on Tier 1 Markov
      interpolation, substrate-root + superstrate-ending compounding, and 1-step curated
      drift over the five bundled corpora ([ADR 0025](adr/0025-cultures-languages-faiths-on-forming.md)).

## Real-scale maps and authoring

- [ ] **66. Give a place its bearing, footprint and key number at true size.** On a
      real-scale map a place is drawn at its true size and numbered in a map key.
      Record a bearing for a place; every outline lies east to west. State sizes in
      the key in the viewer's units; the key's text is written in metres when the map
      is published. Draw a settlement's footprint from its plots where it has them,
      not from the people's built ground. Number fords and bridges in the key; they
      are parts of a way, not catalogue places, and are left out.

- [ ] **67. Join crossing streets, bridge moved ones and finish interiors.** Make a
      drawn street that crosses another in its middle form a crossroads and cut the
      street it meets in two; streets join only at a drawn street's ends. Give a moved
      street a bridge where it now crosses water; it is checked and gets none. Inside
      a building, let a door or a window cut the wall it sits on, let a creator name a
      level, and list on a cave or other parent feature the trapdoors that reach it.
      Entry 35 covers a building standing on a street's width.

- [ ] **68. Add the editor controls set aside and repair two faults.** Add find and
      filter across a map's features, jump points and an opening view; they matter
      most on a big town. Add equal-gap guides beside the alignment guides shown while
      dragging. A ring of actions on right-press is a proposal to take up only if the
      panel and palette prove slow. Serve the lists of hex sizes, building uses and
      street classes from the engine that validates them; the frontend repeats them.
      Name an unnamed shape in the history by a plain word, not its kind's identifier.
      Keep the editor open on Escape: pressed on the canvas while editing, it runs the
      region tools' cancel and closes the editor.

- [ ] **69. Add a markup overlay.** A static layer of notes and marks drawn over a map,
      with no effect on the map's features
      ([ADR 0016](adr/0016-real-scale-maps.md)).

- [ ] **70. Make and ship building art.** A building on a town map shows art chosen by
      its use. The index of art is empty, so every use shows the placeholder. Make the
      art in development and ship it with the app; the product has no tool that
      generates art.

- [ ] **71. Keep terrain undo across a restart and finish labels and properties.**
      Terrain edits on an authored map undo from a stack held in memory, apart from
      the stored steps that undo everything else, so they are lost on a restart. Store
      them with the other steps. Two tools asked for are not recorded as built:
      labels, and editing a placed feature's properties.

- [ ] **72. Exercise authoring end to end.** Authoring of world, region and city maps
      passed its unit and store tests and was never used as a whole. Use the
      authored-map editor in a browser and judge its finish against the rest of the
      interface. Run the agent server against a live backend. Run the PostGIS edit
      store against a real database. Confirm terrain authoring in the pure-browser
      mode, and that an authored terrain raster is published as a generated one is.
      Add interaction tests for the width handles on a river and for opening the
      underground by drawing a first cave wall.

- [ ] **73. Join authoring and generation.** Authoring works in the GIS store and never
      touches generation's numbers ([ADR 0019](adr/0019-authored-maps.md)). Three
      things wait on joining the two: refining a region or a city from an authored
      world, which has no recorded route; drawn records acting on what generation
      makes, which has no design; and rock and magic under an authored map, without
      which the cave-wall tool and a building's outside context have nothing to read.

- [ ] **74. Let a creator steer a generated settlement.** Let a creator pick a
      settlement's template from the choices generation ranks. Let a creator move a
      generated place of interest and have it attach to streets and take up its
      livelihood as a generated one does. A creator's choice of layout stands as a
      wish for a kind of town; how the town's processes honour it is not designed,
      because a step that lays a named layout constructs its result.

- [ ] **75. Later scope for authored and real-scale maps.** Proposed and set aside,
      with no design:
  - Several people editing one map at once, and tracing over an image
    ([ADR 0019](adr/0019-authored-maps.md) names both as later work).
  - A hexcrawl presentation for World and Region maps.
  - A layer only the game master sees, which is how secret doors and traps get a
    player's version.
  - Printing at one inch to a five-foot hex.
  - Export of walls and doors to a virtual tabletop.
  - Reusable templates of local spaces, now that structure maps exist
    ([product contract](product-spec.md), section 12.4).

## Viewer and presentation

- [ ] **76. Show a child map sensibly from the moment it is created.** A child map is
      created before it generates and first shows its parent's picture cropped to its
      own extent. On a real-scale child that is a few flat pixels of the parent, held
      for the minutes generation takes. Give a new child something better to show. A
      region whose stored child points at an older revision opens that older revision;
      open the current one. See the
      whole path on the server once, on both stores: create, first publish of a child
      that is all inherited, restart, cancel, reopen and regenerate. Add interface
      tests on prepared maps for cancelling and reopening, and for opening a City map
      from a settlement and a district from a City map.

- [ ] **77. Say why in cell inspection.** Overlays list the people's layers and the rock
      column under plain names, and clicking a cell shows who lives there and the
      rock under it. Add the reason: why people live at this cell, and why a capital
      stands where it does.

- [ ] **78. Show building function as an overlay.** A town map tells homes, civic
      buildings and workplaces apart by roof colours fixed in the style. Offer
      building function as an overlay a reader turns on.

- [ ] **79. Draw rivers, lakes and ice without marks of the lattice.** Smooth a river's
      line through its mouth and its source: the cells beside open water and the
      first cell at the head are left unsmoothed, so short stretches zigzag. Draw a
      lake's outline along its water level where the outline of its member cells
      steps along the lattice. On the topographic map ice is tinted and lakes show
      only where water floats the ice; look at that on a generated map, and check two
      suspicions: that shading turns sunlit ice slopes white, and that the blocky edge
      of the ice is the ice field's own shape at the size of a cell. Make it plain
      where a river runs across ice. Trace two straight horizontal blue lines that
      crossed land and sea at the same rows in one world's picture. The repair for
      roads that wiggled in a regular wave was never seen on a generated map.

- [ ] **80. Make a town's sheet readable.** An exported town sheet reads faint and
      cluttered. Areas where a craft is practised, and the trails to them, crowd the
      map: show the places people go to, and keep practised ground as quiet
      background without removing the magical geography beneath it. Yard labels were
      quietened after the last sheet anyone looked at.

- [ ] **81. Draw less at each zoom.** A refined region draws more slowly than its
      world. Count features and drawing cost layer by layer, then generalise and
      simplify features for the zoom and narrow what each view asks the store for.
      Keep a saved refined region as the test map. Places crowd a whole-map view:
      every place stores an importance and nothing reads it, so use it to choose what
      a zoom shows. Whether publishing every place with its importance is affordable
      was assumed and never measured.

- [ ] **97. Add a satellite appearance.** A base map that paints the land as seen from
      above, beside Surface, Topographic and Relief.

- [ ] **98. Author labels and symbols per feature.** Let a creator set one feature's
      label and symbol in the editor, beside the layer-wide styles.

- [ ] **101. Show tiers, individuals and living things.** Published records carry a
      tier, an individual's own name and lists of living things with each one's chain
      from lineage to form ([ADR 0022](adr/0022-prominence-everyday-rare-and-individuals.md)).
      The feature panel prints them as stored text, identifiers and all, and the map
      draws a named dragon's lair like any wildlife polygon. Head a feature with its
      tier and individual; list living things by name with kingdom and key traits, the
      chain folded away; label individuals larger and let tier choose what a zoom shows
      (entry 81).

- [ ] **102. A written atlas of a world's living things.** Read the tree of lineages,
      groups, species and forms from the published species records and present it as a
      browsable atlas: each lineage with its species, forms, traits, where they live,
      and the havens, lairs and individuals that hold them. Decide then whether the tree
      needs a published table of its own.

## Documents

Each entry names a durable document and what in it a later direction overrides, what
differs from the code, or what it leaves out. A changed decision gets a new ADR, and an
ADR superseded in full becomes a tombstone.

- [ ] **87. ADR 0015 and ADR 0016.**
      [ADR 0015](adr/0015-finished-maps-and-execution-hosts.md) says "Manual authoring
      and undo remain deferred and preserved", and
      [ADR 0016](adr/0016-real-scale-maps.md) says authoring is real-scale only.
      Authoring is in scope on real-scale maps and on authored world, region and city
      maps (ADR 0019); generated World and Region maps stay read-only. ADR 0015's
      component table puts feature extraction and publication in the generation
      crate; the catalogue of feature kinds, the feature records and the raster writer
      are in their own crate, `atlas-publication`.

- [ ] **88. ADR 0019.** [ADR 0019](adr/0019-authored-maps.md) opens with "after
      generation work, build authoring of every level", which reads as authoring
      waiting on generation. Authoring of world, region and city maps takes priority
      over generation.

- [ ] **89. Architecture diagram.** Refresh the
      [subsystems diagram](architecture/subsystems.arconis) to reflect the current
      V2 generator architecture and source anchors.

## Editor and storage

- [ ] **21. Provide cartography toolsets for different layers.** Supply tools for
      terrain, water networks, transport, settlements and structures, political
      boundaries, cultural distributions and magical geography: drawing,
      reshaping and field editing, with symbols, labels, colours, fills, line
      styles and presentation at each scale. Tools edit the shared world geography
      and keep feature identity. Interaction toolsets exist for terrain strokes and
      landforms, rivers and lakes, roads, settlements, buildings and interiors,
      political layers, cultural origins and distributions, magical source
      placement and typed custom surveys; presentation changes wait for the
      owner's direction.
- [ ] **22. Mark blocks used on sample reads.** The
      block cache evicts by a clock
      whose used flag is set only when a block is pinned, so per-sample passes
      through `Band.get` and `Band.set` evict first-in, first-out. Set the flag on
      reads at a cost the resident path does not notice, and compare with
      `make test-perf`.
- [ ] **23. Send generated records to the catalog as one encoding.** Carry the
      stored form (value text plus WKB geometry bytes) across the worker port
      instead of a structured clone, and compare in-progress records, protection
      and identity against the source in that form.
- [ ] **24. Count features without a per-commit scan.** Catalog commits recount
      a world's features with a full count on every commit; maintain the count
      with the commit.
- [ ] **25. Store presentation attribute discovery.** The presentation catalog
      discovers feature attributes with a JSON scan per request; derive them once
      per record revision like the other stored products.
- [ ] **35. Keep buildings off a street's full width.** Authoring clearance
      (`atlas-spatial/src/editing/clearance.rs`, `around`) finds nearby features by the
      building's bounds and tests streets by their centre line, so a building may
      stand on a street by up to about half its width before it is refused. Test the
      street's width as the town process does.

- [ ] **90. Publish only the raster layers a map uses.** Publish the raster layers
      a map's scale and kind actually use rather than unused working channels.

- [ ] **91. Repair publication faults found on generated maps.** Three faults, each
      seen and none repaired:
  - The layer catalogue counts no hexes on a map that publishes thousands. The cause
    is not recorded.
  - A published town writes the target of a relationship between two of its features
    by a different identifier rule from the one that named its plots, so
    relationships inside one map do not resolve. A place's main kind is typed data
    and its second use is only a label. Carry identities and relationships through a
    creator's edits, a restored checkpoint, publication and ordinary store queries,
    and confirm that viewing and exporting a town need none of the generator's
    private data.
  - A Draft world several thousand kilometres across fails natively at river
    publication, where a river's line collapses at the precision it is stored at.
    The same world publishes in the browser. It was not investigated.

- [ ] **93. Settle the generation data still held as text or JSON.**
      [ADR 0017](adr/0017-gis-native-storage-and-rust-native-data.md) records which
      data stay text or JSON on purpose. Decide remaining text/JSON and 32-bit raster
      limits and record them in the ADR.

- [ ] **95. Keep the previous build's files when the site is redeployed.** A redeploy
      of the public site removes the previous build's files, so a page left open
      breaks when it next loads a part of the app. Keep the previous build's files
      beside the new ones. The change belongs to the shared deploy outside this
      repository.

- [ ] **99. Run the retained authoring scenarios.** Bring the browser scenarios tagged
      `@deferred-authoring` into the standard Playwright run with the editing tools
      they exercise.

- [ ] **100. Run the wasm-bindgen test binaries.** The standalone wasm-bindgen runner's
      Emscripten test binaries carry duplicate closure exports. Build them so the
      runner executes and can gate CI.

## Hosted workspace

- [ ] **26. Add a hosted workspace with agent operations.** Private persistent
      geography in PostgreSQL/PostGIS, numerical resources in S3, authenticated
      spatial and domain operations, MCP and agent operations over the same
      contracts, and long-running generation for an eventual paid deployment.
  - Requirements: separate domain logic from the browser implementation;
    preserve geographic identity, representation precedence, authored
    protection, scoped spaces, semantic profiles, completed history and
    map-only editing. The local browser product stays usable without an
    account, and nothing uploads automatically.
  - Owner decisions: hosted job lifetime and save semantics (how Save map and
    named versions appear in hosted mode), paid access and billing scope,
    authorization of any data upload or production cutover, and Fine
    generation.
  - Boundaries: build on the `SpatialStore` and `ResourceStore` ports with a
    PostGIS adapter that is its own query implementation, not a SQL
    translation of SQLite or a second copy of the authoring rules. Use scoped
    SQL, indexed predicates and bulk transactions, never per-cell RPC or whole
    `World` rebuilds. Keep binary formats and partition ids identical across
    OPFS and S3 per [ADR 0026](adr/0026-curated-persistent-generation-containers.md)
    (`ByteStore` range-readable packs and curated persistent containers), with
    short-lived scoped resource access and a private bucket.
    Authorize at the service boundary: the shared load balancer validates the
    token issuer and signature, the service checks the token's purpose and
    this application's client id, and the token subject owns the data; no
    client-supplied tenant id grants access.
  - Generation runs as a job outside the HTTP functions, pinned to its inputs,
    recipe, seed and code versions, with one attempt, explicit retry from the
    pinned inputs, and cancellation that stops compute and blocks
    publication. Initial generation stays visibly incomplete while it
    publishes; regeneration switches references atomically. Moving a local
    map to hosted is an explicit export and import with stable identities.
  - Platform: use the shared Ahara load balancer, VPC, RDS, Cognito and state
    bucket, with no NAT gateway or remote-state reads, and reconcile the
    existing Ahara registrations for this project.
  - LAN backend work follows ADR 0015
    and stands apart from this item's public hosting and execution recovery
    proposals. For any hosted transition,
    inspect the applied migration history before choosing a transition and
    never rewrite an applied migration.

The [product contract](product-spec.md) supplies the geographic and authoring
requirements. [ADR 0003](adr/0003-frontend-session.md) defines the execution and
session boundary, and the [generation guide](generation.md) describes
the generation processes.
