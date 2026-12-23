# Biogeography in Copperhead

One [process](../../python/src/atlas/generation/copperhead/processes/biogeography/)
settles which animal populations a map has, where each lives and what it has done
there. It runs after [Ecosystems](copperhead-ecosystems.md) and before
[Resources](copperhead.md#resources). [Noise Lab](noise_lab/README.md#wildlife) draws its results.

A population is a **form** and two or three **traits**. The form says how it lies on
the land. The traits are facts about the animal, and they are why anyone would care
that it is there. Its body follows from the country it settles in: what grows there
decides how it feeds, and the hardest thing about the place decides what it has to
cope with. Names wait for cultures and the name generator, so a title describes the
animal.

## Form

A form is a place on three sliding scales. Size is separate.

| Scale    | From nought                     | To one                                |
| -------- | ------------------------------- | ------------------------------------- |
| Gathered | Spread thin over a wide country | Massed in one part of it              |
| Roaming  | Rooted in one country           | Walking between two, by a worn road   |
| Bold     | Hiding in cover                 | Holding its ground against all comers |

Land, air and water share this model. They differ in the ground a population can
use, what feeds it and what a journey costs. So a travelling herd, a migrating flock
and a fish run are all roaming forms, and a lone giant is a scattered one.

## Traits

The [catalogue](../../python/src/atlas/generation/copperhead/catalogues/wildlife/traits.py)
holds the traits. A trait can change the world, give a later stage something to use,
or set up a situation where every choice costs somebody something. Any one of these
is enough. Each trait records a fact and what is at stake.

A trait that changes the world lists **pushes** on shared quantities, such as springs,
salt, warmth, magic, height or how often the ground is cleared. A push acts on the
home, the far country, the road or a **work**: something the animals have made with a
place of its own, such as a dammed valley or a hill of bones. Pushes add up in any
order. Nothing reads the name of a trait, so a new trait needs no rule for how it
meets the others.

Chance draws the traits. A form tilts the odds without ruling anything out, and a
trait already on the map is unlikely to come again.

## Where they live

Any ground kind enough to a population can hold it, and chance chooses among all of
it. Kind ground feeds it, hides it if it is shy, and has what its traits seek. Homes
can overlap. The greatest home on a map is several times the least, and most land has
no marked population.

## What the land does about it

[Living cover settles again](../../python/src/atlas/generation/copperhead/processes/ecosystems/lived.py)
wherever animals changed the ground. The changed ground goes through the same contest
that settled the map. The land changes only where that gives another answer, so a
desert with springs becomes whatever grows on watered hot ground there. The result is
kept apart from the untouched ecosystems, so a rerun starts from clean country.

Animals raise and lower terrain. Digging stops at the lowest ground near by and a reef
stops below the surface, so neither moves a river or a coast. Rivers and lakes are
settled before animals are. A dam therefore floods its valley with standing water and
dries the ground beside the river below it, and the drawn river keeps its course.

## Silent country

One to three landscapes in each world have growth and no animals, each for a reason
of its own. Nothing settles there.

## Detail that belongs to each scale

A region keeps its parent's populations with their identities, countries, roads and
works, and draws finer edges. What they did follows from those shapes, so a region
finds the same changes in the same places. It adds smaller populations by the same
rules, sized to its own extent. A map fine enough also shows where young are born.

## On the map

**Animals**, **Places animals use** and **Silent country** are layers that start
hidden. An animal lists its traits and what is at stake. Each landscape lists the
animals that reach it and the ordinary ones anybody would expect there, or says why it
has none. A surface shows the ground whose growth animals have changed.
