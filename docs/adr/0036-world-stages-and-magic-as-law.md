# 0036 — One World, an ordered stage list, and magic as law

Accepted 2026-12-19. Applies to Copperhead.

## Decision

A World holds the typed products of one map and its ground. It is immutable.
One visible list of stages sets the order, and each stage returns the World
with its products added. Processes keep ordinary typed arguments.

Each magical system is matter and law. Matter is a stored product. Law is a
hand-written function in that system's catalogue file which World calls by
name when it answers a physical question. Hallowed diversion applies to every
ground change, flow and carried quantity, so a process cannot forget it.

Natural quantities are stored. Magical changes are added when World answers.

The [design](../design/copperhead.md#world-state-and-interactions) describes
the current mechanism.

## Alternatives

- **A registry of questions and responses.** Each system registered named
  contributions, and a resolver combined them. It was extensible in form, but
  eight fixed systems do not need discovery. Following one effect meant
  reading the registry, the resolver and the string keys.
- **One interface for every process.** The processes take different inputs
  and return different results. A shared signature would hide the types that
  make each one readable.
- **Each process applies the magic it meets.** Aurora, Greenwood, Salt and
  Pressure ground changes crossed sanctuaries because only relief remembered
  to divert.

## Consequences

Adding a law edits World and the system that owns it. World therefore knows
every system by name. Copperhead maps saved before this decision cannot be
reopened for generation. Their published layers remain readable.
