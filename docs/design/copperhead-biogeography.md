# Biogeography in Copperhead

One [process](../../python/src/atlas/generation/copperhead/processes/biogeography/)
decides which living things a world has, where each lives and where no animal
does. It runs after [Ecosystems](copperhead-ecosystems.md) and before Natural
Wonders. [Noise Lab](noise_lab/README.md#wildlife) draws its results.

## Wildlife has a geography of its own

Living things follow growth, climate and what they can cross. They do not follow
which landscapes are great. A wondrous beast can roam plain grass, a famous
forest can hold ordinary deer, and either can hold nothing at all. How strange a
kind is comes from its own draw and never looks at where it lives.

## Families

A world has five to seven families of animals, three or four of plants and two or
three of fungi. Each is one old body plan, such as hoofed beasts or webbed fungi.

- **It begins anywhere it could live.** It prefers land its kingdom has not
  reached and keeps away from the rest of its kingdom.
- **It spreads as far as it can travel.** Country much warmer or colder than its
  own is slow to cross, so a range above the treeline parts families and a pass
  joins them. Desert, ice and steep ground are slow too. Straits that were dry
  when the ice held the sea down can be crossed. Deep water stops anything that
  walks or crawls. Fliers, seeds and spores cross at a cost.
- **It takes up one to three magics.** Its kinds change where they live among
  growth that holds one of those.

## Kinds

A kind is a family, a way of living, a size and a mark no other kind has. The
[catalogue](../../python/src/atlas/generation/copperhead/catalogues/wildlife/)
holds the parts, and any family takes any of its ways. Names describe a kind
until cultures and the name generator can name it.

- **Ranges differ steeply.** A family has a few wide kinds and many rare ones.
  Ranges overlap, and each grows over the growth and climate its way of living
  needs, inside the country its family reached.
- **Animals need room.** A kind lasts only where enough of them find food
  together. Its range sets the largest it can be, so a great beast needs broad
  country of any sort and a kind on an island can be a dwarf.
- **Magic changes part of a kind, or all of it.** Animals in ember woodland become
  the ember form of their kind. A kind that began mostly inside one magic
  carries it everywhere. Where two magics meet, a family that takes both shows
  what the meeting makes.

## Silent country

Some country has growth and no animals. Land that no family reached is silent. So
are one to three landscapes in each world, great or small, each with its own
reason: the spores kill, the water is poisoned, or nobody knows why animals will
not enter. Plants and fungi still live there.

## Detail that belongs to each scale

A world map shows the widest kinds. The same ranked population continues on a
finer map, which adds the rarer relatives large enough to show there. A region
keeps its parent's kinds, families and silences with their identities, and bends
their borders where the parent was too coarse. It also shows gatherings: herds,
roosts, groves and rings at seats fixed when the kind was made, so two regions
that share a kind agree on them.

## On the map

**Living kinds**, **Families of living things** and **Silent country** are layers
that start hidden, because ranges overlap. Each landscape lists the kinds that
live in it and says if no animal does. **Families of animals** is a surface field,
so quiet ground answers inspection too.
