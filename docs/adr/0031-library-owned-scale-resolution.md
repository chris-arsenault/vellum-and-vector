# 0031 — The library runs the scale step; a feature's record says what is decided

- Status: Accepted
- Date: 2026-12-14

## Context

[ADR 0030](0030-lean-gis-and-multiscale-generation-subjects.md) gave generation one
stored record for a feature across map scales (`Subject<D>` in `SubjectSet<D>`) and a
runner that matched finished candidates against inherited records.

In its first two uses, waterfalls and volcanoes, each family still wrote the whole flow
itself: a scan of the terrain for finished features, its own tests of the map's scale,
its own budget arithmetic, then a hand-off to the runner for bookkeeping. Three
consequences followed.

- **Every feature became a pipeline.** A new family meant a new scan, match and split
  flow, several hundred lines long.
- **Waterfalls were found, not made.** The scan classified breaks in the bed profile. A
  coarse map has no such break to find, so a world river carried nothing for finer maps
  to resolve, and one river held one fall.
- **Nothing said how much of a feature was decided.** The record held a place and an
  optional body. It did not say whether a feature was an individual yet, how exact its
  place was meant to be, or when its body and parts were due. A volcanic belt's budget
  was spent per map, so neighbouring maps could each spend it. Effects were plain
  circles, read through wiring written for each pair of processes, and waterfall spray
  was read by nothing.

The owner's direction, recorded verbatim in the plan:

> these features are expected to be generative, not classifier. and they are expected to
> deform the actual terrain

> we need some kind of feature class that contains these values and holds identity and
> realization across scales.

> So are we going to have to build a the pipeline like this for every feature? That's not
> necessarily bad, but it's not what I expected and I think it speaks to a lack of
> architecture

## Decision

`crates/atlas-generation-v2/src/resolution` owns the scale step. A family supplies only
how its kind behaves.

1. **The record says what is decided and what is open.** A subject is either an open
   **population** or an **individual**.
   - A population holds a support (a stretch of river, a province), a budget in the
     family's own measure, and its character: how far apart members usually sit, how far
     a member may look for its site, how unequal members are and how they bunch. None of
     its members is an individual yet.
   - An individual holds three sizes: the extent of its ground, its renown (the distance
     at which it is still the notable thing of its kind), and the renown of its parts.
     Its place carries the slack a finer map may still settle. Its body, its parts and
     the outline of each effect are absent until a map answers for them.
2. **One scale step, run by the library** (`resolve`). On every map it carries what the
   coarser map held, opens the populations this map has evidence for, establishes the
   members this map notes, settles each place within the slack left open, and gives a
   feature its body, its parts and its effect outlines. Two tests meet a map's scale and
   no family makes either. A map **notes** a feature, and holds it or its parts as
   individuals, when its renown reaches across a set share of the country the map
   covers. A map **draws** a feature, and gives it a body or an effect its outline, when
   its extent spans the map's mesh.
3. **A population's members are one fixed sequence, greatest first.** The support holds
   one member for each of its spacings, so the usual member is the budget divided among
   them: a river twice as long holds twice as many falls, not falls twice as tall. How
   unequal the members are is the population's character. Member _n_ has its identity,
   its size and its drawn position from the population's own identity, never from the
   map. Any map that notes a member finds the same member, of the same size, near the
   same place. A member is known no further than it stands out among its own: the tenth
   greatest of a river's falls is the greatest over about a tenth of the river, and one
   beside a greater one of its own is not marked. A sheet therefore marks only the
   members that stand apart on it, however large each is, and a flight of falls is one
   mark until a map can part them. The same holds for parts: they lie within their
   whole, so a map holds them as individuals once the whole is broad enough on it to
   tell them apart. A
   coarse map establishes the great members and stops at the first it does not note;
   neighbouring maps agree; the budget is spent once.
4. **A family is a contract** (`Family`): the populations a map has evidence for, the
   sizes of a member, the sites a member can sit on, the member itself, its body, its
   parts, its effects and their outlines, and what an individual costs its population.
   Which form a member takes is a weighed catalogue draw on its site, and the rows carry
   what the code would otherwise branch on.
5. **One lookup for what features do to ground** (`Presences`). A reader asks what
   covers a point, or what heat or spray reaches it, and every family that has such a
   feature answers, on the map or from beyond its edge. The media are a catalogue
   (`MEDIA`), and an effect's own outline bounds where it is felt.
6. **Families are a catalogue** (`FAMILIES`). Storage keeps each family's set beside
   the product that owns it and copies sets by walking the catalogue.
7. **Ground is built once.** A process builds a feature's ground on one map, by what
   that map decided: an edifice is raised by the map that first holds the centre, and a
   bed is cut by the first map that gives a fall its body on a river with a channel
   surface. A finer map inherits that ground and builds nothing for it again. This
   replaces the `parent_baked` flag of ADR 0030.

The step holds to these rules for every family:

- A finer map moves a place only within the slack the coarser map left, and never once
  the feature has its body.
- A part sits where its whole put it.
- A place the slack holds no site for, as when a finer map traces a river a little way
  off, goes to the nearest site there is.
- A course in several parts, as a river a lake interrupts, is read along every part.
- An authored feature stays within the tolerance its author gave.
- A member whose form makes it less notable than its size promised, or whose ground
  would overlap a neighbour's, is not established on that map.
- A population's members never take more than its budget; individuals already standing
  on its support are counted against it first.

The two families:

- **Cascades.** A river that descends faster than a river of its flow carries at grade
  holds the excess as a budget in metres over the steep stretch, and steps down about
  once every few of its own widths. Members become
  waterfalls, cataracts or rapids by a weighed draw on the rock and the river at the
  site, and a plunge is shaped by the brink, split, incision and toe catalogues. The bed
  is cut where a fall was placed.
- **Volcanics.** A volcanic province holds a share of its ground under edifices as its
  belt's budget, with a usual distance between neighbouring centres. The landform
  builder's centres are counted first. Further members sit
  on the province's fractures and become stratovolcanoes, shields, calderas or cinder
  cones by a weighed draw on the site and the member's size. A centre's summit crater or
  cone and its flank vents are its parts. Heat is its effect, reaching further along the
  fracture than across it.

## Alternatives considered

- **Keep the candidate runner and add budget helpers.** Placement would stay in each
  family's code before the library is called, and a budget would still be spent per map.
- **Find features in the terrain.** The geographic-resolution essay's candidate method
  for waterfalls reads the bed profile. A coarse map has no discontinuity to read, and
  the owner asked for features that are made and that deform the ground.
- **Draw members per map from the map's lineage.** Neighbouring maps would place
  different members and a coarse map could not name a great member for finer maps to
  keep.
- **One runtime feature type with interpreted behaviour.** ADR 0020 keeps typed,
  outcome-owning products. A family is a Rust trait over its own typed domain payload.
- **Keep per-pair wiring for effects.** Each new reader or family would need wiring for
  the pair.

## Consequences

- A new family adds a row to `FAMILIES`, fills in `Family` and calls `resolve`. It
  writes no scan, match or split flow.
- The stored form of a family's set changed. Maps generated before this record are
  regenerated.
- A world map holds a belt's few broadest further centres where a province's built
  centres leave ground in its budget, and names a great fall only where the fall's
  renown reaches across that share of the world.
- ADR 0030's lean GIS contract, `SubjectSet<D>` storage, organizers, shapers and
  feature-kind facts stand. Its record roles (`Influence`, `DistributionRole`,
  `parent_baked`) and its runner (`refine_subjects`) are replaced by this record.

Limits of this decision:

- Every member of a population exists. A feature that may or may not exist until a map
  looks is not modelled.
- The greatest member of a larger population is greater, as the tallest of a larger
  crowd is taller, and a single member is bounded only by its population's budget.
- A centre a map notes but cannot draw is raised all the same and read at that map's
  mesh.
- Spray is published to the lookup and has no reader yet; the ecology response to it is
  not designed.
