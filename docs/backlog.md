# Product backlog

The product supports a self-contained browser with explicit saves and a private LAN
backend that retains completed maps automatically. Public hosting remains
future scope. The retired backend prototypes are removed. Real-scale maps and authored
maps are edited, by hand and by agents over the local MCP server; generated World and
Region maps stay read-only under the [current product scope](product-spec.md), and an
entry that involves editing them does not authorize implementation, repair or deletion
of existing code.

The entries under World generation, People, Magic, Regional refinement and Cities and
towns are the generator's open work; entry 37 says which of its process groups run
today. The entries under Documents list what durable documents still say against a later
direction, or leave out.

The reasons and findings behind the entries are written in four design files:
[generation findings](design/generation-findings.md) (land, water, climate, ice, life,
magic as fields, places and landmarks, the speed of generation),
[people and refinement](design/people-and-refinement.md) (society, towns as population,
ways, and how a child map relates to its parent),
[settlements and cities](design/settlements-and-cities.md) (the inside of a settlement
on City and Street maps) and
[maps, authoring and platform](design/maps-authoring-and-platform.md) (map kinds, tools,
the viewer, storage, publication and CI).

## World generation

- [ ] **37. Return each process group to the registry.** Registered today: the people's
      meeting with the ground through history and their pass on the land (trade, feeding,
      growth, gathering, built ground and its upkeep); a City's template, major works and
      settlement turn; a Street map's founding, cultivation, pressure reading, development
      round, trails and crossings; and the publications of the surface, geographic
      features, names, population, urban geography, settlements and the identities a map
      carries from its parent. A World map is refused before it runs, because no
      registered process forms land. A refined map starts from its parent's fields as
      sampled and gains only what those processes add: it forms no relief, drainage,
      climate, ecology or magic of its own and records no places of its people. Each
      group below keeps its algorithms and returns by declaring its processes in the
      registered form: an owner's contract beside the algorithms, each algorithm stating
      where it runs and where it sits in a sequence. The groups return one batch at a
      time, in the order the process catalogue lists them. Each batch owns its own
      design, registration and checks; no accepted work is restarted and nothing is
      fitted field by field.

      | Group | What returns |
      | --- | --- |
      | Population, food and land | Founding, the fading of worn ways and the years ground is held, craft learning |
      | Cultural identity | Identity over an era, and the publication of cultures |
      | Realms | Realms over an era, and the publication of politics |
      | Places, infrastructure and effects | Place offers, the recording of settlements, the publication of the people's places, events, waterworks, place effects, the settlement layout publication |
      | Ecology | Initial, evolving, responding, buried, settled and present ecology, on World and refined maps; authored woodland holding its ground |
      | Magic | Initial magic, its climate, rock and post-glacial steps, its history, classification and publication, local magic sources, the regional magic steps, and the material a town's crafts draw in its last round |
      | Street development | Sanitation |
      | Tectonics | Provinces, margins, uplift, plate motion, continents and sutures, crustal support and relaxation with the support level a refined map takes at its opening, flexure, plumes, mountains, volcanoes, impacts, fractures, geothermal heat |
      | Erosion, sediment and rock | The initial landscape, mass wasting, river erosion, sediment transport, lithification, metamorphism |
      | Ocean and coasts | Coastal detail, margins, marine sediment, coastal forcing, coastal erosion and deposition, ocean connection, distance and depth, shelves, currents |
      | Ice | Ice balance and flow, glacial erosion and deposition, meltwater, glacial landforms, sea ice |
      | Runoff, drainage and rivers | Groundwater, runoff, standing water, drainage, lakes, routing, river networks, channels, floodplains, deltas, regional water, and the growth of a refined map's own drainage network |
      | Atmosphere and classification | Warmth, climate, landform classification, the regional climate and landform readings, the climate a refined map takes from its parent and its heat |
      | Physical history | The epoch history record |
      | Landmarks | Emplacing and maintaining landmarks, and restoring and joining them to a refined map's ground |
      | Real-scale local terrain | Adaptive relief under parent cells, valleys cut along a refined map's drainage, pools, exposed rock, ground cover, caves |

      What the earlier composition did that a returning group decides again: native steps
      carried a seed salt of their own and an initial flag; on a refined map a step's work
      span was the round's exposure; a physical epoch and a regional round ordered ice,
      incision and sediment differently; plate motion ran the mountain, hillslope and
      support steps inside itself; a refined map ran three rounds at exposures of 250, 60
      and 20 years. The earlier arrangement is in the repository's history from before
      the old registration path was deleted: the native step list, the feature slot
      tables and the regional queries that chose and ordered these steps went with it.

      Open in the registered form itself: seven publications take the whole map state,
      and only the urban geography publisher is confined to reading the field and writing
      records; the people's questions about water read the river orders the field holds,
      which on a refined map are the parent's, sampled; a resumed job carries the parent
      in again outside the list of steps; and the creator's presentation file still lists
      the step names of groups that are not registered.

      A Street map has not run to its end in this form. On one district of a City map
      its development round slowed as the town grew: the movement step took longer and
      used more working memory every round until the run was stopped in the fifteenth
      of eighteen rounds. The town by the ninth round lined every road several plots
      deep. The cause is not established. Sanitation, the one step that clears
      premises, does not run, and whether the same slowing occurred before this form
      was not measured.

      The setup screens still offer the settings of groups that are not registered, and
      show them disabled because no registered step reads them. Ten of the twelve
      browser scenarios in the generation wizard, contracts, editing and regional
      generation files fail on that; shared CI does not run browser scenarios.

- [ ] **38. Finish the registered form.** Entry 37 lists four things still open in the
      registered form. These are the rest. Move the last decisions about where a step
      applies out of the step bodies and into what the step declares: a town's founding
      decides inside itself where it applies, household placement and the support
      answer branch on the map type, and one control states its own map types. Make the
      list of steps one list: it branches on whether the map is refined, orchestration
      and publication steps declare no place where they run, and the checkpoint
      boundary is found by one step's name. Decide whether a step carries a seed salt
      of its own; every step's is the same today. Remove what no registered step uses,
      or return it with its group: four public functions (recording a region's people,
      publishing the people's places, a region's place effects, founding on the land),
      the reading of an era's places when there are none, the translation of one input
      form into another in the urban registration, and the clearance code. Run the
      local census through the registered steps; it runs the people's pass by hand.
      When the groups of entry 37 are back, generate one chain from a World map through
      a Region and a City to a Street map and look at whether major landmarks appear
      and roughly agree at each step. The groups return in the catalogue's order, which
      puts the refinement of elevation after seven groups of society, ecology and
      magic; a City's relief faults (entry 65) wait on it.

- [ ] **32. Costly advection quality improvements — deferred.** Per the owner's
      2026-11-16 direction, quality changes that would substantially slow generation
      belong here rather than in the active performance and quality work. Candidates
      include higher-order scalar transport, richer material mixtures or more retained
      rock contacts, and geometry-based preservation of narrow transported features
      where that requires substantial new work. These are proposals, not demonstrated
      needs: visible remapping blur, loss of minor rock kinds and broken transported
      corridors remain unverified. Revisit only with an observed map problem, a
      concrete remedy and its expected or measured generation cost. Record any
      confirmed gap, overlap or motion defect here if its remedy also incurs a
      substantial slowdown; distinguish the defect from the deferred remedy. Retain
      the shared lattice and forward overlap method in the current work. Particle,
      moving-mesh and plate-local storage rewrites are not approved alternatives.
      Partial openings currently add oceanic crust volume without retaining a separate
      subcell basalt patch in the surface columns. Making that patch explicit would add
      material facets and reconstruction work; first establish an unwanted map outcome.
      Likewise, province-attached cell motion and sampled fault motion need an observed
      detachment before replacing either representation. Mixed-bed flags record combining
      parcels, not a count of distinct rock kinds. The current two-kind projection, bounded
      contacts, dominant-donor corridors and polar fallback remain approximations to review
      against visible geography, not numerical-accuracy defects to fix speculatively.

- [ ] **1. Express every generation parameter in world units.** Distances,
      elevations, areas and physical rates are declared in world units inside the
      algorithms and their parameters, so changing sampling resolution never
      changes a parameter's physical meaning. Restate the remaining thresholds
      that are written in cells, flow units or epochs, and remove output adapters
      that compensate for lattice units. Keep generation deterministic and its
      causal process sequence intact.

- [x] **2. Decide what an ice-age round's bands become.** People inside a
      geological epoch live a loose pass: they move with the wild and build
      nothing, so an epoch leaves no towns. The same people go on into the
      settled eras; nobody is founded twice
      ([ADR 0012](adr/0012-people-live-on-the-lands-layers.md)).

- [ ] **3. Ocean-surrounded worlds.** The map-boundary setting reserves this
      choice. Add a physical ocean rim that survives tectonic, erosional and
      sea-level epochs, using the existing conditioning and authored-protection
      rules; a painted border or land clipped at the map edge is not an ocean
      boundary.

- [x] **4. Let inherited weak beds affect later deformation.** Ground supplies
      finite seam thickness, continuity and cap geometry to collision and
      reactivation. Salt and ordinary weak beds use the same response; erosion
      and disruption can remove it. No fixed broad, low belt template is imposed
      ([ADR 0007](adr/0007-magic-systems-are-materials.md)).

- [ ] **5. Support true spherical worlds.** Generate a complete planet with
      spherical distances, cell areas and adjacency and no physical boundary at the
      poles. Adapt physical operators, directional fields and conservative
      material transport to the surface, and move plates by rotations about the
      planet's centre. Keep feature identity, authoring and refinement coherent
      across projection seams and poles, with local metre frames for finer
      geography. Start from an approximately uniform triangular spherical mesh
      with projected atlas views, reusing the process pipeline and epoch history
      where their geometry permits; a 3D globe viewer is separate work. Today
      pole-to-pole coverage uses cylindrical metre geometry with independent
      terrain along its closed north and south edges.

- [ ] **30. Break continents apart in later epochs.** A default world should
      end with an ocean between two distinct continents. Plates now travel far
      and weld what they bring together, and nothing reliably splits a large
      landmass afterwards. Add a process that rifts a continent in a later
      epoch and opens sea between the pieces.

- [ ] **27. Carry very long rivers across wide continents.** Parameters support
      narrow worlds and fat ones, and an Earth-sized, full-latitude example world
      ships with the product, so continents must be able to hold rivers that cross
      them. Let the land settings produce broad, compact continents. Let major
      rivers occupy the long lows that tectonics makes: basins beside ranges, where
      mountain weight bends the crust down, rifts and failed rifts, and let them cut
      through ranges where they cross. Let sediment fill those lows into river
      plains. Judge rivers at world scale by these lows and at regional scale by
      rock, where trellis drainage forms. Spherical worlds (item 5) are separate
      work.

- [ ] **39. Cut valleys and leave divides on a World map.** Make river, hillslope and
      ice erosion concentrate, so a World map shows trunk valleys that stand out from
      the ground beside them and divides between them. Rock already limits how deep a
      cut goes. An audit of the erosion work found no measurable effect on valleys and
      divides, and it did not record which change it measured.

- [ ] **40. Show old structure inland: long ranges and bedded rock.** Old seams take up
      stress and build ranges far from a plate's edge: worlds show distinct rocky
      systems and narrow ridges beside broad highland, with unequal flanks that soften.
      Make those ranges long, thin and mature, and publish them as range features;
      ground a landmark holds up does not count. Whether a seam also reactivates as a
      basin is not recorded as built. Sea floor stranded inland is laid down as
      connected beds with their own bedding, buried, and worn from one side. Make
      repeated beds read as clean bands and let escarpments retreat by their own
      erosion, with no drawn cliff or maintained landmark standing in. Repeated coarse
      remapping blends the contacts between beds (entry 32).

- [ ] **41. Keep landmark upkeep on a landmark's own ground.** On one world a thin
      straight strip of land crosses open sea. Its rock was put there by landmark
      upkeep, on ground with no continental crust that lay under water an epoch
      earlier. Trace how upkeep, and the path a carried landmark follows, reach that
      ground, and confine upkeep to where the landmark stands. Geology is not changed
      to hide the strip.

- [ ] **42. Measure slope over a physical distance.** Slope is read as the gradient
      across one cell, so the same hillside reads gentler on a coarser lattice, and
      every rule that reads slope, yields among them, changes with resolution. Read
      slope over a length in metres. This is one case of entry 1.

- [ ] **43. Finish the place catalogue.** The catalogue defines and publishes every
      kind of place. Open in it:
  - Areas. Rivers are area entries with lineage and hosting. Move ranges and ridges
    onto the same contract, so peaks and passes stand on them and record the link
    when placed; a ridge may need a crest line inside its area. Move the remaining
    area kinds the same way: cover and biomes, lakes, wetlands, valleys, plateaus,
    fjords, bays, area-shaped magic kinds, oceans, faults, roads, lanes, political
    regions, and realms as one area with its extents of sovereignty, control and
    claim. Each kind retires its old publisher in the same change.
  - Relations. A kind can declare that it needs, excludes, contains or pairs with
    another, and nothing reads the declaration. Give each a reader or delete it. A
    town that takes a new name leaves its old name in other records' labels; carry
    the new name through.
  - Slots. Most kinds leave unwritten their variety, naming term, landform for
    recognition, origins, appearance and account. An importance is worked out for
    every place and nothing uses it (entry 81).
  - Coarse maps. Decide for each kind what a record means on a map too coarse to show
    the thing at its size (a fall somewhere in this cell, or a run of falls) and the
    scale at which it becomes the thing itself. Mills, farm country and working
    districts have no agreed meaning yet. Of the kinds asked how they appear on a
    City map, more are hidden than shown, and the hidden ones do not say which
    answers are final.

- [ ] **44. Give peaks an origin and falls a whole drop to spend.** Give every carried
      peak an origin. Let local erosion shape a peak where a set form looks stamped.
      Look at peaks made by towns and at peaks published late on a World map, which no
      map has shown. Give a carried peak a generated name that does not keep the word
      Peak, as most do. For falls, treat the whole drop of a river cell as a budget
      that rock and chance spend: the cell may run flat and fall once, or fall in
      steps. This replaces the test for a step in the bed as the source of falls, and
      it needs the rock catalogue. It should also spread falls among their origins: on
      one region most falls had the one catch-all origin, a great drop, and ledges and
      portages hardly appeared. Give a carried fall at the end of its river its drop:
      the step that makes the drop lowers the bed below the lip, and at a river's end
      no bed lies below.

- [ ] **45. Run generation steps without allocation or text keys.** A design exists and
      none of it is built. A small core allocates its memory at setup and none during
      a round, holds bands as dense arrays with a front and a back copy, writes answers
      into bands the caller supplies, and names kinds, layers, channels, processes,
      causes and answer keys by numbers compiled from the catalogue. Text and JSON are
      built in one place, where publication joins numbers back to names. Steps move
      onto the core group by group: place effects and the people's pass, the water
      network and river erosion, publication, the remaining steps, then towns. On the
      reference chain the slowest steps outside towns are place effects, the water
      network and river erosion. The work was paused before it started. Integer
      fixed-point state with floats banned is not adopted. A test that counts
      allocations and a parallel driver over the core's index ranges are left open in
      the design.

- [ ] **96. Read finished worlds for what they show and why.** Read six standard worlds,
      whole and in sections, for continents and oceans, long and asymmetric ranges,
      plateau ranges and remnant beds, and tell apart features that show, features
      that are absent, limits of the map's resolution, and explanations the processes
      support. Accepting how a map looks does not show that a physical pathway works.
      Review peak forms, the banks of falls, plains, lakes and river lineage on a world
      and on a region. Checks recorded as never made: the whole-world effect of the
      relief mechanisms after they were built, a run with flexure removed to show what
      it causes, the land's forms after the last restructuring of the relief code, and
      a full default long history. A chain from a country down to a city was to be
      rerun to read how many people each level keeps. The measurements the storage
      rewrite put off to one end-to-end city run were not taken. Six standard worlds
      each took well over an hour, and that speed was not judged adequate.

## People

- [ ] **28. Music as a part of culture.** Decide what music stands for in a
      generated people, how it relates to tongue, faith and custom, how it
      travels and what a map shows because of it. No taxonomy, audio or playback
      is chosen.
- [ ] **29. Exchange beyond food.** Goods and materials move between places as food
      does. On the one world reviewed, trade meets about a hundredth of all wants, few
      towns trade and one town carries most of it. Decide whether exchange should
      weigh more on the map, and strengthen it through its own process if so.

- [ ] **46. Let places reorder the towns.** Seats, harbours, passes and river nodes pull
      people, and the pull reaches the food supply. At world scale it changes a town's
      size a little and leaves the order of towns as it was: capitals keep their rank.
      Strengthen the draw through the processes that carry it, until a seat or a
      harbour can lift a town above its neighbours. The pull strengths in use are first
      values that were never looked at against maps.

- [ ] **47. Finish the questions people ask of ground and places.** Check each offer of
      food or water that a place makes against what the land there yields. Count thick
      ice as ground nobody lives on; today only its shrunken harvests keep people off
      it. Give harm its kinds when a reader needs to tell them apart; it has one.

- [ ] **48. Let sieges and failing realms leave lasting marks.** A siege wears down what
      stands on its ground and damages no named work: the catalogue's event is not
      raised for it. Let a siege damage the works at the place it strikes. A realm's
      health settles to its target well inside one era-long step, so a successor's
      weak start is gone by the next era. Let a weak start last long enough to show in
      the realm's reach.

- [ ] **49. Let clearing act on soil water and Greenwood within the human eras.**
      Cleared land once returned groundwater to the soil and drew on Greenwood sap by
      the cleared share; neither is rebuilt. No water step runs during the human eras,
      so soil water answers clearing only in the next geological epoch. Run the water
      response inside the eras, and let clearing draw on Greenwood through Greenwood's
      own processes. Hunting and fishing lower their stocks once an era and do not
      enter regrowth; decide whether they should.

- [ ] **50. Look for the outcomes the people's processes were built to give.** Each
      mechanism below is built and was checked by unit tests or traces. The outcome it
      was built for was never looked for on a map. Follow named places on one world
      and look for each:
  - A seat that moves takes people with it over the following eras, and an abandoned
    town is resettled on its ruins when its country recovers.
  - An emptied island is resettled across water, and places facing each other across
    a strait share more traditions than places joined overland.
  - Forest returns on an abandoned field, a long-farmed country holds less game than
    an untouched one, and people respond to both in later eras.
  - A realm whose land fails loses reach in the next era, and a realm that falls
    below its own reach breaks into successors.
  - A realm reaches further through people who share its tongue.
  - Crafts cluster where their medium lies and move with it, and a pass that people
    cut changes the roads and towns on both sides.

- [ ] **51. Decide whether peoples carry traits of their own.** Traits per people are
      set aside with no design. Decide what a trait is, which process gives a people
      one and what a map shows because of it.

- [ ] **52. Show towns on the map and let them level their ground.** A town is visible
      on a World or Region map and flattens the ground it stands on. Towns had
      footprints, graded seats and marks before people moved onto the land's layers.
      A search for what that move removed was begun and recorded nothing. Restore the
      three through the processes that build.

- [ ] **53. Check the suspected causes of straight roads and hidden ways.** Remedies
      for towns clustered on mountain tops and for roads that came out as disconnected
      fragments are written and were never seen on a generated map. Four suspected
      causes were never checked. A straight road along a ridge may come from Fire's
      hearth-keeping craft removing the cost of the climb. Coastal pairs of places may
      be joined by straight sea lanes, because a sea cell costs a traveller the same
      as a river cell. A land way that follows a river may be drawn under the river's
      line. A place a region takes from its parent may not count as the end of a way,
      so the way is dropped. Check each and repair those that hold. On one world the
      eastern lands have few roads; no cause is recorded.

## Magic

Shared physical magic interactions are implemented in the
[generation guide](generation-workflows.md): items 4 and 6–11, existing
source/access/maintenance boundaries within item 12, and shared producers for
14–19. Regional execution remains open in those regional items. New society
designs and deferred authoring retain their separate scope.

People's use of magic follows
[ADR 0012](adr/0012-people-live-on-the-lands-layers.md): each system's craft
breaks a rule an existing process obeys. Item 12 lists the rules not yet broken.
Item 13 remains deferred authoring.

- [x] **6. Hold sea ice with Aurora shelf charge.** Marine ice reads retained
      persistence; melting and transport act on its actual carrier.
- [x] **7. Drift stocks with ocean currents.** Declared marine carriers follow
      currents and water-connected recipients alongside the other shared carriers.
- [x] **8. Carry Greenwood litter into receiving ground.** River sediment moves
      charged organic material into deposits and retained beds; groundwater can
      leach it and return charge at suitable ground. Braided-channel morphology
      remains shared river work.
- [x] **9. Mobilise existing brine under clearance.** Reduced root uptake returns
      actual stored groundwater and its dissolved charge. Water volume per area
      is not treated as a water-table elevation; clearance cannot create Salt.
- [x] **10. Develop isolated basins and move their residue.** Shared coastal
      contact, sediment movement, connectivity and drying support Salt formation;
      storms carry actual grains. Available material and water determine whether
      the sequence completes, and later deposits can cover its residue.
- [x] **11. Show actual Veil displacement.** Completed surveys retain overlapping
      wild-zone identities; inspection compares earlier and current footprints.
      Disjoint or ended patches do not acquire invented trajectories.
- [ ] **12. Rules people's magic does not yet break.** A rule can be broken only
      once a process asks it as a shared question. Still written inside their
      processes: a wall holding in a siege (Fire), the season that vegetation
      and climate feel inside a hearth ring (Fire), when the ice ends (Aurora),
      where storms go (Pressure), tongues and faiths crossing a door (Veil), and
      whose tongue the born take, which readers of old ice would answer
      (Aurora). Also open: the practitioners' own price is told in a place's
      record and not modelled; people who leave a craft's medium keep the craft
      and never forget it; a held sea bed has not been traced through the lake
      solver; Hallowed wards on a draft world are too weak for vowed ground to
      appear; Salt and Hallowed stocks neither age nor grow during the human
      eras. Temple cities, pilgrim traffic and fortresses at doors have no
      mechanism yet.
- [ ] **13. Author ward lines and paired doors.** Let an authored magic source be a
      line for a ward and two linked ends for a door.
- [ ] **54. Renew Greenwood from a town's plantings.** A town's practices act on the
      systems' own material: Fire is held in custody, springs are drawn down until
      they fail, doors are kept, ground is consecrated and root paths are cut. One
      part is open. Let established plantings in a town feed Greenwood's own sources
      and carriers, so a planted town changes the Greenwood around it and not only
      itself.

Explicit preserved organisms, resurrection and new biological mass-death models
remain undecided ecology/society proposals. Current meetings use existing material,
vegetation, mortality and hazard mechanisms; their names do not imply those added
simulations.

## Regional refinement

- [ ] **31. Human visual comparison of sampling methods — much later.** Compare
      representative maps made with the historical adaptive regional surface and
      the current common world/regional sampling rules. The owner accepts the
      current method as an improvement; this is deferred human visual review,
      not a prerequisite, benchmark, numerical parity test or request to revert it.

- [ ] **14. Regional terrain.** Add calderas as closed-basin roots with crater
      lakes, lava plateaus, and spring lines at escarpment feet. Add landmark
      responses (falls lip retreat lengthening the gorge, scarp and rim retreat,
      breach deepening) and conjunctions (a canyon bridge town, falls portages,
      dome-ring trough roads, escarpment pass towns). Keep flat parent ground flat
      so small rivers get valley floors and riparian strips, and keep shore relief
      on resistant rock near the parent's low coastal heights.
- [ ] **15. Regional coasts.** Re-root the drainage network at a moved shore, add
      barred lagoons through longshore drift, add depth classes (shoal and
      intertidal, bay, shelf), and let the shore read magic's declared coastal
      forcing.
- [ ] **16. Regional climate.** Carry moisture downwind on the captured wind and
      form fog belts on Pressure coasts.
- [ ] **33. Local climate on every map.** Regional maps alone adjust captured
      temperature for slope aspect (sun exposure) and cold-air pooling, through the
      regional media step. These are two chosen micro-climate effects; valley
      inversions, lake effects, coastal fog and settlement heat have no counterpart.
      Pooling compares a cell with its height blurred over half a parent cell, a
      parent-relative length that has no physical meaning on a frame inside one
      parent cell. Decide which local climate responses exist, run them as climate
      processes at every map scale with physical lengths, and retire the
      regional-only media terms.
- [ ] **34. Cancel inside a step.** A cancelled job stops only between process
      steps; a long step keeps the server busy until it finishes. Numerical loops
      that run for minutes observe the job's cancellation.
- [ ] **17. Regional ecology.** Form peat bogs behind moraines.
- [ ] **18. Regional magic.** Resolve captured stocks onto their carriers, add a
      regional storm medium, crust dried basins as Salt beds, retrace Pressure rays
      near a changed coast, give the Hallowed rim a geographic width, measure Veil
      strain per metre, release Fire from captured cores, base aquifer springs on
      network catchment, scale door pairing distance to the frame, and add
      magic-landmark conjunctions.
- [ ] **19. Regional people.** A regional map lives its inherited people with
      the world's pass and reads its places, ways, fords, bridges and mills
      from its own layers. Open:
  - Built ground, remains and farmland far from people are inherited as an
    even share of each parent cell and stay as squares. Gather them as people
    are gathered, so a town has an old quarter and a region can find its own
    ruins.
  - Cultural regions and realms are the parent's outlines; read them from the
    region's layers. Restore each realm's seat and whether it has ended, so a
    region can find capitals.
  - A town the parent recorded keeps the parent's point and population while
    its crowd may sit a few cells away. Put the record where the child's own
    crowd stands and give it that crowd's size. The town keeps its name, and
    nothing is fitted to the parent's figure.
  - Craft places captured from the parent and those read from the region's
    layers are not reconciled.
  - Ways do not hear the road costs and joined cells that places declare
    (worn ground at a town, a bridge, a door's two ends). A way that passes
    between two river cells diagonally finds no crossing.
  - Advancing ice and erosion beyond the redrawn relief do not damage what
    grows on a region.
  - Embankments, drained marsh, breakwaters, canals, portages and way-stations
    have no catalogue entries.
- [ ] **20. Let different people own and refine different regions** of one world.

- [ ] **55. Give a refined map's land no second history.** As recorded, the work steps
      of a refined map's three rounds together span one whole world epoch, at every
      level of refinement. Steps that find a present state or a balance are right to
      run. Steps that add up wear over time are not: weathering, solution, creep,
      sediment export, coastal wear, glacial erosion, fire, canopy loss, the release
      of organic matter, magic's reactions, transport and leaching, and the wear of
      travel. Stop those on a refined map. This changes
      [ADR 0008](adr/0008-regional-refinement-is-conditioned-amplification.md),
      which stands as written until then. A refined map also starts with no memory of the
      place effects its parent already applied, so harbours, dams, mines, peaks and
      forge heat act on the ground again at each level. Carry that memory from parent
      to child.

- [ ] **56. Draw rivers on a refined map only where the country supplies them.**
      Refinement draws a river along almost every line of cells, in dry country and
      wet alike. The cause is not established. Trace where the excess comes from: what
      the child captures from its parent, the named courses it inherits, channels the
      parent held unrealized, the water that arrives locally and from upstream, the
      test that decides a course is large enough for this map, and the step that marks
      it present. Repair the cause the trace shows through the water processes that
      exist, and check the result on a refined map and on a map refined from it. Water
      lost to the bed, drying and changed courses are possible explanations, not
      features to add: this is a static map builder, and seasonal rivers are not
      wanted. No count of rivers is a target.

- [ ] **57. Shape rivers, valleys, lakes and moraines on a refined map.** Make the
      processes give each of these a believable form. Each fault was seen on refined
      maps and none is traced to a cause:
  - Tributaries on smooth uplands and range flanks run long, straight and parallel,
    like the teeth of a comb, and valleys are cut weakly. One thick straight river is
    unexplained.
  - River mouths and valleys were reviewed as rivers that never reach the coast and
    valleys that do not follow their rivers. Later maps showed connected rivers; the
    review was not closed.
  - Lakes have jagged outlines where rounded ones are expected, rivers run along a
    lake's shore, and lakes are rare on courses that ice never covered.
  - Old ice leaves its deposits, and at Draft quality they do not read as moraine
    ridges.
  - At Draft quality the boundaries between rock kinds follow triangle edges, and the
    coast shows blocky notches.
  - The oxbows a wandering river leaves behind are not published.

- [ ] **58. Carry a river's identity through lakes and second refinements.** A refined
      map knows which part of its parent's river it holds as a share of the river's
      length. Measure that share against the parent map's river, not the world's, so
      a region refined a second time reads positions correctly. Measure position along
      the river by length, as the share is measured; it is counted in cells, and the
      share is read only approximately from the parent's line. Carry the parent's
      identity through a lake: a followed river stops at a lake cell with no onward
      flow, and the stretch below may lose its name. Record how each continuing river
      ends, so a long parent river that continues for only a few cells can be
      explained. Places have been seen following their river only a handful of times.

- [ ] **59. Carry major landmarks and hosted places onto a refined map.** A child map
      starts from its parent's present state and may differ freely; major landmarks
      appear and roughly agree, and nothing is fitted to the parent. Bring the carrying
      of places
      into line with that. A place that records a host moves with the host: a gorge is
      a line, the carry step leaves it where the parent had it, and one stood where
      the child's river did not run. About thirty catalogue kinds still ask for a
      place to be dropped when no site is found, and the carry step ignores the
      request; take the request out of the contract. Three cases have no settled
      answer: a kind whose search for its counterpart comes back empty, two parent
      places that land on one child place, and a place left where the parent had it.
      Check each remaining removal of a published feature (a parent's river line, a
      landmark's claim, the people's replaceable features) against
      [ADR 0009](adr/0009-named-entities-persist-and-cells-are-shares.md). Entry 85
      lists what that ADR still promises beyond the landmark rule.

- [ ] **60. Let ecology on a refined map recover, vary and feel its people.** On a
      refined map each round's cutting strips soil and forest faster than the
      shortened regrowth between rounds restores them, so ground can reach the next
      round with its soil gone. Balance the two through the processes. Cover comes out
      broad and uniform, on regions and under towns; let it vary with relief, soil,
      wetness and use, and add no noise to stand in for that. A refined map develops
      without asking what people clear, graze, hunt and fish; ask those questions
      there as a World map does.

- [ ] **61. Look at a refined map's edges on organic outlines.** A refined map's
      lattice covers only its own ground, and what crosses the edge is booked as
      outflow or inflow: water leaves at outlets, crust arrives from outside, and
      smoothing passes nothing across. None of this has been looked at on a generated
      map. A point inside the map's bounds but beyond its outermost cell centres is
      given to the nearest cell a short way in; that rule was written when a refined
      map was a rectangle and needs checking now that a map is its organic outline.
      Two suspicions about places published outside a map's bounds were never checked:
      that records far from the edge have a second cause, and that a region crossing
      the world's seam writes its named seats without wrapping them.

- [ ] **62. Give real-scale ground a design of its own.** Real-scale ground is generated
      by running the whole regional sequence on a few kilometres of land. No map made
      that way was accepted, and none was made after most of the fixes went in. Open:
  - A pipeline. Three rounds of world-scale erosion and people's effects are the wrong
    model of how a glen or a river valley gets its shape. Design how ground forms at
    the size of a hex a person stands in. No design exists.
  - A target. Write what a forest map and a glen should read as: streams with banks,
    clearings, trails, named places at plausible size. Every size, density and cost
    added for real scale is a first guess, checked by its units and never on a map:
    how thin cover must be before rock shows and how much of a coarse map turns to
    outcrop, the densities of trees, shrubs, boulders and reeds, the cost of a trail,
    the size of field blocks and strips, and how far a carried river may wander from
    its parent's line. Steps in the ground are named as an edge kind and are not
    recorded as built.
  - Ways and crossings. Roads are bent to the fine ground, and the network of ways
    that travel is worked out on is not, so travel still follows the parent's
    straight lines. A deep crossing gets a bridge on a road or street and nothing on
    a track or trail.
  - Cover. Shrubs have no share of their own and are read from surface classes. Scrub
    and scree have shares only on a map with magic. Plant and stone sizes are kept in
    two lists, the ground process's and the catalogue's.
  - Two faults seen before the fixes and not since: a river that ended about a
    kilometre short of the map's edge, and a town moved to the map's edge when the
    ground was bent.
  - Caves. Volcanic ground produced lava tubes, fissures, shafts and entrances on the
    surface map. Dissolved passages in soluble rock have not been seen on any map;
    the one other map tried held no cave-forming rock.
  - Clutter. Generation scatters single trees, shrubs, boulders and reeds on the
    finest maps. Whether it scatters anything else is a proposal set aside.
  - Leftovers of the Site and Interior levels: special cases in the people's sequence,
    a presentation entry, an exemption in the generation settings, a review that
    refuses a real-scale frame, and interior wording in settings and feature context.
    Remove each.

- [ ] **63. Make refinement quick enough to use.** A real-scale map a few kilometres
      across takes minutes, and one a few tens of kilometres across takes most of an
      hour: the slowest steps grow several times faster than the number of triangles.
      A shortcut for smoothing applies only while one parent cell is at least as wide
      as the whole map. Find the steps that grow that way and repair them. A large
      real-scale map fails on submission in the browser with an uncaught engine
      exception and runs natively; the cause is unverified. One region took several
      times as long as others on similar settings; the cause is unknown. Speed work on
      real-scale generation waits until its maps are worth having.

## Cities and towns

- [ ] **64. Define a town and a city by what they do.** A town is read off the people
      layer as a place where more people live than their own land feeds, and its
      market, defence, seat and temple are then set from its head count, so function
      follows the count. That definition is rejected as too simple (2026-11-28). The
      replacement on record: a town is what it does (market, harbour, crossing, seat,
      shrine, stronghold, works) and the people who live by that; processes found and
      lose those functions pass after pass, the functions feed back on where people
      gather, a town's rank is its functions, and a finer map sites the same functions
      as quarters. Design it across World, Region, City and Street maps, starting with
      the review of the settlement rules against a region that did not take place.

- [ ] **65. Known limits of City and Street maps.** City and street formation in the
      generator is closed as good enough. These limits are recorded, not
      scheduled, and none is picked up unless the owner asks.
  - Relief can cut a City map into strips and separate pockets; one city shows it.
    Relief is geology. The fault waits for relief on refined maps, and the rule that
    keeps building off steep ground is not loosened for it.
  - A wall planned early can ring ground the city never fills. Cities with no wall,
    one wall, or an older wall standing inside with gates as centres were not
    compared.
  - A populated district shows few places of interest of its own, and large works are
    few. Three City steps sketched for this are not built: sites for places inside a
    district, commissions for major works, and the ageing of parks, precincts and
    monuments. The chances and population bands for major works are not set.
  - Wealth is read from how well ground is built and how near it is to the heart,
    because the people layers hold no measure of means.
  - City growth does not ask which ground nobody can live on.
  - The coupling that lets a city's quarters act back on its people was put off.
  - Three assumptions were never checked: that each of the fourteen templates has a
    city-scale form; that a city's walls and a town's own walls are one thing at two
    scales, so a district takes the city's walls; and that a few rounds at a busy
    spot can place prominent places without growing streets round them.
  - A Street map has not run to its end, and sanitation, the step that clears
    premises, is designed only as a proposal (entry 37).
  - A district's street map comes out much thinner than its district's share of the
    city, and the thinner half fills in pockets. Neither is diagnosed.
  - Street maps were made on one district. Contrasting and neighbouring districts, a
    settlement taken straight from a Region map, and streets that continue across a
    district's edge were not tried.
  - Some occupied buildings have no address, and some entrance points fall inside a
    roof. Ground that cannot be reached and an entrance put in the wrong place are
    not told apart.
  - No trial produced a district that specialises in one kind of production: civic
    and commercial clusters form and stay mixed. No town near the size of a capital
    was tried, and towns on contrasting sites (an inland market, ground hemmed by
    terrain or water, strong magic) were not compared.
  - Plots repeat. Indoor exchange leaves no civic open space, and incomes even out
    across neighbourhoods.
  - Written after the last town anyone inspected and never seen on a map: shop sites
    round a square, furnished public ground, attached houses with fitted roofs, one
    authority for waste, and civic provision that reads usable area.
  - Where only a destination's name is known, the town guesses a cargo for it.
  - Not designed: whether a finishing pass is needed once it is seen what repeated
    movement connects, how much work one pass does, and a shared description of a
    district's tendency, which is proposed and not built. The sizes, frequencies and
    clientele of place families are artistic settings, not measurements.
  - The city and street code is more than twice the size of geology's.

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

## Documents

Each entry names a durable document and what in it a later direction overrides, what no
longer describes the code, or what it leaves out. The documents themselves are unchanged.

- [ ] **82. Product contract.** In the [product contract](product-spec.md):
  - Section 10.6 says "A town is where more people live than their own land feeds".
    That definition is rejected as too simple (entry 64).
  - The paragraph on deferred manual editing says to preserve its code and tests.
    Authoring is in scope on real-scale maps and on authored world, region and city
    maps, and the archived TypeScript authoring code is deleted. AGENTS.md carries
    the same paragraph.
  - The text on regional maps says "The child map includes a rectangular working area
    around the selected subject". A refined map is its selected organic outline.
  - The same text says inherited people "grow, starve and move" on the finer land.
    The people's refinement processes run on a refined map and its people roughly
    match its parent's; nothing copies or fits the parent's number.

- [ ] **83. Generation guide.** In the [generation guide](generation-workflows.md):
  - The Society section says "A town is where more people live than their own land
    feeds" (entry 64).
  - It says "Child maps use a rectangular working frame around the subject" and "The
    selected outline does not constrain generated feature geometry". A refined map
    is its selected organic outline.
  - It says a way's travellers "follow the smaller place's size and the cost of the
    way". The generator sends travellers between every pair of places within
    reach along their cheapest route, and each leg carries the sum.
  - Its table of compositions gives Ground, Settlement and Cave rows as what runs.
    The group that forms real-scale ground, cover and caves is not registered
    (entry 37).

- [ ] **84. Generation modules guide.** The [modules guide](generation-modules.md) has
      no account of the area contract: areas with lineage, and places that record the
      host they stand on (entry 43).

- [ ] **85. ADR 0009.**
      [ADR 0009](adr/0009-named-entities-persist-and-cells-are-shares.md) describes,
      in its section on the state of the code, headers in the files of the deleted
      TypeScript generator. Its rule itself stands for Region maps: every named thing
      is found on the finer map. A real-scale child owes its parent only that major
      landmarks appear and roughly agree (ADR 0016).

- [ ] **86. ADR 0011.** The closing paragraph of
      [ADR 0011](adr/0011-processes-couple-through-keys-and-a-ledger.md) says the
      registry keeps "legacy operations still awaiting migration" under a legacy
      category until they are migrated by the process spreadsheet, and that named
      stages and feedback groups order the steps. Only processes in the registered
      form run, no legacy category exists, and the scheduler with its feedback groups
      is deleted.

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

- [ ] **89. Architecture diagram.** The
      [subsystems diagram](architecture/subsystems.arconis) names process groups that
      are not registered (entry 37), and a caption carries the rejected definition of
      a town.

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
      [block cache](../packages/domain/src/lattice/blockCache.ts) evicts by a clock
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
      (`atlas-gis/src/authoring/clearance.rs`, `around`) finds nearby features by the
      building's bounds and tests streets by their centre line, so a building may
      stand on a street by up to about half its width before it is refused. Test the
      street's width as the town process does.
- [ ] **36. Read rock columns without copying their cargo.** Coastal erosion reads
      whole rock columns with each layer's cargo list for every cell; its profile is
      dominated by cargo copies and allocation. Read the layers a process needs and
      move cargo only where material moves. Water evolution and ancestral fluvial
      erosion need a profile on a city chain before their change is chosen
      ([ADR 0017](adr/0017-gis-native-storage-and-rust-native-data.md)).

- [ ] **90. Publish only the raster layers a map uses.** A refined map publishes several
      hundred raster layers and a real-scale map close to nine hundred. Most are
      magic's working channels, magic stocks epoch by epoch and the attributes of
      every rock layer; they mean nothing on a map a few kilometres across and take
      about a minute to write. Publish the layers a map of that kind uses.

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

- [ ] **92. Resume City and Street jobs.** A resumed City job fails because an output
      it already wrote is held under a different scope; the organic outline is
      suspected and unverified. Make the job resume. Confirm that a job holding a
      town's own state resumes from its checkpoint at a completed boundary with
      nothing lost, without a journal per process or finer checkpoints.

- [ ] **93. Settle the generation data still held as text or JSON.**
      [ADR 0017](adr/0017-gis-native-storage-and-rust-native-data.md) records which
      data stay text or JSON on purpose. Three points are left: the generation
      catalogue document stays JSON until its fields are fixed, and nobody returned
      to it; magic point keys, fault keys and naming seeds are text keys the ADR does
      not list; and a raster holds 32-bit values, so a cell index above about sixteen
      million reads back rounded. Decide each and record it in the ADR.

- [ ] **94. Build the browser engine and run the browser suite.** The browser engine
      stopped linking in mid-November, and the toolchain was pinned afterwards.
      Whether the engine builds and the browser suite runs was not recorded, and
      shared CI runs no browser scenarios, so nothing reports it. Establish it; entry
      37 lists the scenarios that fail on the settings of unregistered groups. Remove
      the scenario that submits a real-scale generation from a browser, and the old
      helper checks that test what generation produces; neither kind of test is kept.
      Two architecture checks failed when last recorded: keyed containers inside the
      town's movement and walking steps, and a spatial-index library as a dependency
      of the map contracts.

- [ ] **95. Keep the previous build's files when the site is redeployed.** A redeploy
      of the public site removes the previous build's files, so a page left open
      breaks when it next loads a part of the app. Keep the previous build's files
      beside the new ones. The change belongs to the shared deploy outside this
      repository.

## Hosted workspace

- [ ] **26. Add a hosted workspace with agent operations.** Private persistent
      geography in PostgreSQL/PostGIS, numerical resources in S3, authenticated
      spatial and domain operations, MCP and agent operations over the same
      contracts, and long-running generation for an eventual paid deployment. - Requirements: separate domain logic from the browser implementation;
      preserve geographic identity, representation precedence, authored
      protection, scoped spaces, semantic profiles, completed history and
      map-only editing. The local browser product stays usable without an
      account, and nothing uploads automatically. - Owner decisions: hosted job lifetime and save semantics (how Save map and
      named versions appear in hosted mode), paid access and billing scope,
      authorization of any data upload or production cutover, and Fine
      generation. - Boundaries: build on the `SpatialStore` and `ResourceStore` ports with a
      PostGIS adapter that is its own query implementation, not a SQL
      translation of SQLite or a second copy of the authoring rules. Use scoped
      SQL, indexed predicates and bulk transactions, never per-cell RPC or whole
      `World` rebuilds. Keep binary formats and partition ids identical across
      OPFS and S3, with short-lived scoped resource access and a private bucket.
      Authorize at the service boundary: the shared load balancer validates the
      token issuer and signature, the service checks the token's purpose and
      this application's client id, and the token subject owns the data; no
      client-supplied tenant id grants access. - Generation runs as a job outside the HTTP functions, pinned to its inputs,
      recipe, seed and code versions, with one attempt, explicit retry from the
      pinned inputs, and cancellation that stops compute and blocks
      publication. Initial generation stays visibly incomplete while it
      publishes; regeneration switches references atomically. Moving a local
      map to hosted is an explicit export and import with stable identities. - Platform: use the shared Ahara load balancer, VPC, RDS, Cognito and state
      bucket, with no NAT gateway or remote-state reads, and reconcile the
      existing Ahara registrations for this project. - The old backends and migrations
      are removed. LAN backend work follows ADR 0015 and does not adopt this item's
      public hosting or execution recovery proposals. For any future hosted transition,
      inspect the applied migration history before choosing a transition and
      never rewrite an applied migration.

The [product contract](product-spec.md) supplies the geographic and authoring
requirements. [ADR 0003](adr/0003-frontend-session.md) defines the execution and
session boundary, and the [generation design](generation-workflows.md) describes
the generation processes.
