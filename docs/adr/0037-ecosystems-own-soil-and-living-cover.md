# 0037 — Ecosystems owns soil, habitat and living cover

Proposed 2026-12-21 for Copperhead.

## Decision

One [Ecosystems](../design/copperhead-ecosystems.md) stage settles soil, biome
and living cover in a single decision, after Water. Each ecosystem is judged on
the soil and local rain it would itself make. The winner supplies all three results, which stay
separately inspectable. There is no earlier soil stage and no soil product that
living cover later amends.

Ecosystems are composed from a dominant growth, a way of coping and a companion.
They are not entries in a list of biomes. Desert is a dominant like any other.

The balance is exaggerated on purpose. Exceptional landscapes dominate a world
and ordinary ones are few.

Biogeography owns species identities and ranges and runs afterwards. Map
segmentation can read the resulting landscapes.

## Alternatives

**Soil first, then habitat and cover.** The first soil estimate would be final
before litter gathers in a bog or trees dry a wet flat. Writing back from a
later stage would leave two soils and no clear owner.

**A biome chosen from climate alone.** It is simpler, and gives the same answer
on a floodplain, a limestone upland and a dead riverbed under one sky.

**Simulating growth through time.** It needs a history the world does not have
and is hard to predict or explain. A settled soil per ecosystem gives the same
persistence, since a bog keeps the wet ground it made.

**V2's five relative height bands within natural regions.** Two terraces at one
height can drain to different rivers. Copperhead has the drainage and deposits
to tell them apart.

## Consequences

Contested ground depends on where strongholds lie and on a drawn continental
character, so the same climate can carry different landscapes on two continents.

The spread needs a separate crossing cost for each ecosystem. The shared
competitive growth kernel takes one cost for all, so integration needs a new
native operation or an extension of that one.

Rain raised or lost by living cover counts only inside this stage. Climate and
the river network keep the rain they were made with.

Soil is recomputed from the ground at every scale. Refining a map or changing a
name never adds another generation of organic matter. Terrain, ice and the water
network stay as accepted, under [ADR 0036](0036-world-stages-and-magic-as-law.md).
