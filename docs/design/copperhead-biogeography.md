# Biogeography in Copperhead

One [process](../../python/src/atlas/generation/copperhead/processes/biogeography/)
decides which animal populations are worth marking on a map, where each lives and
why it is there. It runs after [Ecosystems](copperhead-ecosystems.md) and before
Natural Wonders. [Noise Lab](noise_lab/README.md#wildlife) draws its results.

## A use first, then a cause

A population is placed only where it would change a journey and where the ground
gives a reason for it. Without both, nothing is placed. The animal is worked out
last, from the place. Its use, its reason and its season are kept with it, so a
map can always say why an animal is where it is. The
[catalogue](../../python/src/atlas/generation/copperhead/catalogues/wildlife/)
lists the uses, the reasons and the parts of an animal.

Most land has no marked population. Great landscapes get no preference. Names wait
for cultures and the name generator, so a title describes the animal.

## Animals that move

- **Travelling herds** need a pasture that fails for part of the year and another
  that lasts through it. The way between them is the easiest walk over the ground.
  A herd is marked only if something squeezes that way: a strait, a ford, a pass or
  a neck of land. That spot is the point of it.
- **Migrating birds** fly from marsh that freezes to marsh that stays mild. They
  keep to shores and wet ground. The spot that matters is the rest beside the
  longest stretch without one.
- **Fish runs** follow the main stem of a river up from open water. A high fall
  stops them and they bunch up below it. On a river without one, they gather at its
  fiercest rapids.
- **Shoals** lie near land, where rich water rises or a shallow shelf spreads.

## Animals that stay

Megafauna and resident animals settle on something that holds them: falls full of
fish, a herd's crossing, a pass, lasting water in dry country, a wallow, an island,
sea cliffs, rich water, strong magic, or quiet country with room enough. Movements
are placed first, so hunters can gather where others pass. No two
populations of a map do the same job for the same reason, so a world has fifteen or
so and each is different.

A way's worth depends on **traffic**: how many of the easiest journeys between good
lands pass near it.

## What the animal is

What grows there decides how it feeds. The hardest thing about the country decides
how it copes. Its build suits both, and differs from others on the map that feed
alike. Its size is limited by how much food its ground holds, unless passing fish or
herds feed it. Magic it lives in marks it, and can feed it where growth could not.

Megafauna can have one or two **branches**: smaller populations of the same animal
on ground it could have reached. A branch exists only where its country has changed
it.

## Silent country

One to three landscapes in each world have growth and no animals, each for a reason
of its own. Nothing settles there.

## Detail that belongs to each scale

A region keeps its parent's populations with their identities, and draws finer
borders and trails. It adds smaller populations by the same rules, sized to its own
extent. It also shows how known animals use their ground: calving grounds, nesting
colonies, spawning water and dens. Their seats are fixed when the population is
made, so two regions that share one agree on them.

## On the map

**Animals**, **Places animals use** and **Silent country** are layers that start
hidden. They answer a question about a place more than they make a picture. Each
landscape lists the marked animals that reach it and the ordinary ones anybody would
expect there, or says why it has none.
