# 0022 — Prominence: everyday kinds, rare kinds and individuals

- Status: Accepted
- Date: 2026-12-03

## Context

A map holds things of very different standing. Some fill the world and are never told
apart one by one: mountains, oceans, drakes, mushrooms, libraries. Some are rare but not
unique: dragons, universities, volcanoes. A few are individuals a reader knows by name:
a named dragon in its lair, Kilimanjaro, the Colossus of Rhodes.

The gazetteer ([generation guide](../generation.md)) already decides how a record is
shown: kept for later processes, drawn, a named place, or folded onto another record. It
does not say how many of a kind there are or whether an instance is an individual.
Processes decided that each in their own way. Ecology gave the bestiary's rarest
creatures lairs by an abundance cutoff and fixed lair counts; peaks, volcanoes and
regional places were named by their class alone; nothing could hold a named creature.

## Decision

**Prominence is a second axis beside treatment, declared once per kind** in the
generator's kind registry (`atlas-generation-v2/src/prominence.rs`), next to the
gazetteer's treatment:

- **Everyday** kinds exist as distributions: regions, ranges, communities, a building
  on every street. They are shown joined or listed, never counted out.
- **Rare** kinds exist as discrete instances, each with a site. Their number follows
  from the process that makes them: suitable ground over the territory one instance
  holds, settlements that can sponsor them, vents that feed them. No kind has a count
  cap.
- **Singular** kinds are individuals by nature: each instance is one of a kind, as a
  great work is.

**Every discrete instance carries a salience**, a magnitude its own process owns: a
peak's height, a settlement's census, a creature's size and the ground it holds.

**An individual is an instance that stands out.** It exceeds every other instance of
its kind within the kind's neighbourhood by the kind's margin. This generalises
topographic prominence to any kind: the mountain that towers over its range, the oldest
dragon among a country of lairs, the first city of a realm. Everyday kinds can stand
out as well as rare ones. A kind with no neighbourhood never yields individuals.

**A notables process owns individuals.** It runs after the domains whose instances it
reads, applies the rule per kind at the map's scale, takes authors' pins, and keeps the
individuals of a parent map whose instances the refined map holds; a refined map adds
the individuals its own scale reveals. An individual is an identity: its instance, its
kind, its salience and, once published, its name.

**Publication folds individuals onto their instances.** An individual's record
describes its instance; the instance is shown as a named place and takes the
individual's own name.

## Consequences

- Rarity and naming are no longer decided inside processes. A process states its
  instances and their salience; the registry and the notables process decide the rest.
- A new kind declares its tier and, if its instances can stand out, a neighbourhood and
  margin. A new great work is singular and becomes an individual when it exists.
- Bestiary creatures of rare standing hold territories counted from their ground, and
  their lairs are rare instances; the oldest of a country is a named individual.
- A refined map's individuals agree with its parent's.

## Alternatives considered

- **Naming and rarity per process** (the state this replaces): every process repeats the
  decision with its own constants, and the result cannot be compared across domains.
- **Picking individuals at publication only:** publication sees every kind, but a
  refined map would choose again and disagree with its parent, and authors could not
  pin an individual.
- **A fixed number of individuals per world:** a cap, not a reason; a world of high
  ranges should have more great mountains than a flat one.
