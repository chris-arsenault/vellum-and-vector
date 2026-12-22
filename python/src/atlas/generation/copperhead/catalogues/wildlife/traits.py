"""Facts about an animal that make it matter.

A trait can change the world, feed a later stage, give a story something hard to choose
between, or any mix of these. What it does to the land is a list of pushes on shared
quantities, so effects add up in any order and nothing ever asks which trait did it.
"""

from dataclasses import dataclass
from enum import StrEnum

from .forms import AIR, LAND, WATER


class Quantity(StrEnum):
    """What an animal can change. Living cover answers to the change and never to the animal."""

    # Degrees added to the coldest and warmest months.
    WINTER = "winter_c"
    SUMMER = "summer_c"
    # Rain, as the logarithm of the change.
    RAIN = "rain"
    # Buried water brought up to the roots, and river water taken away.
    SPRINGS = "springs"
    PARCHED = "parched"
    # Standing water added and taken away.
    FLOODED = "flooded"
    DRAINED = "drained"
    # Food in the soil added and taken away.
    FED = "fed"
    STARVED = "starved"
    SALTED = "salted"
    # Loose ground carried off, as the logarithm of the loss.
    STRIPPED = "stripped"
    # Metres added to the ground.
    HEIGHT = "height_m"
    # Every magic put out, and one magic brought in.
    DISPELLED = "dispelled"
    SPELLBOUND = "spellbound"
    # Times a year that standing growth is cleared.
    CLEARED = "cleared"
    # Woods roofed over until only fungi grow beneath, and growth from its other country.
    ROOFED = "roofed"
    SOWN = "sown"


class Ground(StrEnum):
    """Country that draws a population, or a spot that draws its work."""

    RIVER = "river"
    HEIGHTS = "heights"
    WOODS = "woods"
    DRY = "dry"
    MARSH = "marsh"
    COLD = "cold"
    MAGIC = "magic"
    SHALLOWS = "shallows"
    ANYWHERE = "anywhere"


# Parts of the country a population uses that a push can act on.
HOME, FAR, ROAD = "home", "far", "road"


@dataclass(frozen=True)
class Push:
    quantity: Quantity
    by: float
    # One of the parts above, or a work of the same trait.
    where: str = HOME
    # Breadth of the patches it comes in, against the home. Nought is all of it.
    patches: float = 0.0


@dataclass(frozen=True)
class Work:
    """Something the animals have made that has a place of its own on a map."""

    key: str
    label: str
    at: Ground
    # Breadth against the home, and the most of them where the ground allows.
    breadth: float
    count: int = 1
    # Whether it lies along the road where there is one.
    along: bool = False
    # Metres above the spot that it still reaches. Nothing holds it down where this is nought.
    rises_m: float = 0.0
    # Whether it runs down the river below the spot, instead of lying round it.
    downstream: bool = False


@dataclass(frozen=True)
class Trait:
    key: str
    # The word it puts before the animal.
    called: str
    # What the animal does, and what that leaves people to choose between.
    fact: str
    stakes: str
    pushes: tuple[Push, ...] = ()
    works: tuple[Work, ...] = ()
    seeks: Ground = Ground.ANYWHERE
    realms: frozenset[str] = frozenset({LAND})
    # How gathering, roaming and boldness tilt the odds. Nothing is ever ruled out.
    tilt: tuple[float, float, float] = (0.0, 0.0, 0.0)

    @property
    def shapes_land(self) -> bool:
        return bool(self.pushes)


Q, G = Quantity, Ground
ALL = frozenset({LAND, AIR, WATER})
WINGED = frozenset({LAND, AIR})

# Animals that change the world they live in.
SHAPERS = (
    Trait(
        "digs wells", "well-digging",
        "Digs down to buried water, so a chain of oases follows its road",
        "If the herd is hunted out the oases close, and every town on the road drinks from them",
        (Push(Q.SPRINGS, 5, "beast-well"), Push(Q.FED, 1.5, "beast-well"),
         Push(Q.SPRINGS, 0.8, ROAD)),
        (Work("beast-well", "Beast well", G.DRY, 0.16, 6, along=True),),
        G.DRY, tilt=(0.3, 0.8, 0),
    ),
    Trait(
        "eats mountains", "mountain-eating",
        "Eats rock, and has gnawed a way through high ground",
        "Two countries that never shared a border now have one, and bare ore lies along it",
        (Push(Q.HEIGHT, -900, "eaten-pass"), Push(Q.STRIPPED, 2.5, "eaten-pass"),
         Push(Q.HEIGHT, -160, HOME, 0.12), Push(Q.STRIPPED, 2.2, HOME, 0.12)),
        (Work("eaten-pass", "Eaten pass", G.HEIGHTS, 0.13, 2, along=True),),
        G.HEIGHTS, tilt=(0.4, 0.2, 0),
    ),
    Trait(
        "dams rivers", "dam-building",
        "Dams a great river, drowning the valley above and drying the land below",
        "Breaking the dam would save the towns downstream and drown them first",
        (Push(Q.FLOODED, 14, "drowned-valley"), Push(Q.PARCHED, 4, "failing-river")),
        (Work("drowned-valley", "Drowned valley", G.RIVER, 0.42, rises_m=45),
         Work("failing-river", "Failing river", G.RIVER, 0.10, downstream=True)),
        G.RIVER, tilt=(0.2, -0.9, 0),
    ),
    Trait(
        "brings winter", "winter-bringing",
        "Winter comes with it, whatever the season",
        "It ruins every harvest it passes, and armies wait for it to freeze the rivers",
        (Push(Q.WINTER, -20), Push(Q.SUMMER, -15)),
        seeks=G.COLD, realms=WINGED, tilt=(0.3, 0.4, 0),
    ),
    Trait(
        "keeps the cold off", "hearth-bodied",
        "So many hot bodies lie together that winter never reaches the ground",
        "Everything else alive shelters there too, and so do people the herd could trample",
        (Push(Q.WINTER, 22), Push(Q.SUMMER, 7), Push(Q.FED, 0.8)),
        seeks=G.COLD, tilt=(1.0, -0.4, 0),
    ),
    Trait(
        "eats magic", "magic-eating",
        "Eats magic out of the ground, and nothing enchanted lives where it feeds",
        "It is the one defence against a spreading blight, and every mage wants it gone",
        (Push(Q.DISPELLED, 9), Push(Q.DISPELLED, 5, ROAD)),
        seeks=G.MAGIC, realms=ALL, tilt=(0, 0.2, 0),
    ),
    Trait(
        "carries magic", "spell-gutted",
        "Feeds where magic rises and leaves it, wild, at the other end of its road",
        "Whoever turns it aside chooses which country wakes up enchanted",
        (Push(Q.SPELLBOUND, 5, FAR, 0.30), Push(Q.SPELLBOUND, 2.5, ROAD, 0.30)),
        seeks=G.MAGIC, realms=WINGED, tilt=(0, 1.4, 0),
    ),
    Trait(
        "sets fires", "fire-setting",
        "Burns its own country every few years to bring up new grass",
        "The black ground it leaves is the best farmland anywhere, for those who can live with it",
        (Push(Q.CLEARED, 0.5), Push(Q.FED, 2.5), Push(Q.SUMMER, 3)),
        seeks=G.WOODS, realms=WINGED, tilt=(0, 0, 0.5),
    ),
    Trait(
        "dies with its ancestors", "bone-heaping",
        "Goes back to one place to die, and has raised hills of bone there",
        "The ivory would buy a kingdom, and the living herd comes back to it every year",
        (Push(Q.HEIGHT, 260, "bone-hills"), Push(Q.FED, 9, "bone-hills"),
         Push(Q.DRAINED, 3, "bone-hills")),
        (Work("bone-hills", "Bone hills", G.ANYWHERE, 0.24),),
        tilt=(0.5, 0.4, 0),
    ),
    Trait(
        "roofs the woods", "roof-weaving",
        "Weaves the treetops shut, so the forest floor is dark at noon",
        "The silk is beyond price, and cutting it lets in the light that kills what makes it",
        (Push(Q.ROOFED, 6), Push(Q.SUMMER, -3), Push(Q.FED, 0.8)),
        seeks=G.WOODS, realms=WINGED, tilt=(0.3, -1.2, 0),
    ),
    Trait(
        "builds islands", "mound-building",
        "Heaps up mud until dry islands stand in the marsh",
        "The islands are the only ground to live on for miles, and their builders are still there",
        (Push(Q.HEIGHT, 9, HOME, 0.10), Push(Q.DRAINED, 14, HOME, 0.10), Push(Q.FED, 2, HOME, 0.10)),
        seeks=G.MARSH, tilt=(0.3, -0.8, 0),
    ),
    Trait(
        "drinks rivers dry", "river-drinking",
        "Drinks a river to its bed for half the year",
        "Drive it off and the fields come back, along with whatever the river used to carry",
        (Push(Q.PARCHED, 6, "failing-river"), Push(Q.PARCHED, 4), Push(Q.DRAINED, 3)),
        (Work("failing-river", "Failing river", G.RIVER, 0.12, downstream=True),),
        G.RIVER, tilt=(0.8, 0, 0),
    ),
    Trait(
        "fells trees", "tree-felling",
        "Pushes over every tree it meets",
        "It opens farmland faster than any axe, and never stops where people want it to",
        (Push(Q.CLEARED, 0.25), Push(Q.CLEARED, 0.35, ROAD), Push(Q.FED, 0.4)),
        seeks=G.WOODS, tilt=(0.3, 0, 0),
    ),
    Trait(
        "grazes to the root", "root-grazing",
        "Eats grass, root and seed, and leaves dust",
        "The desert behind it grows each year, and its meat feeds everyone living there",
        (Push(Q.CLEARED, 0.6), Push(Q.STRIPPED, 2.4), Push(Q.STARVED, 5), Push(Q.PARCHED, 1.2),
         Push(Q.RAIN, -0.5)),
        tilt=(0.9, 0.3, 0),
    ),
    Trait(
        "feeds the ground", "earth-feeding",
        "Dungs so heavily that black earth forms wherever it stands",
        "Two peoples farm its two pastures, and each wants it to stay all year",
        (Push(Q.FED, 9), Push(Q.FED, 6, ROAD), Push(Q.SPRINGS, 0.5)),
        realms=WINGED, tilt=(0.7, 0.2, 0),
    ),
    Trait(
        "salts its bed", "salt-sweating",
        "Sweats salt, and nothing grows where it has slept",
        "The salt is worth as much as silver, and must be cut from under sleeping beasts",
        (Push(Q.SALTED, 9, HOME, 0.18),),
        tilt=(0.6, -0.4, 0),
    ),
    Trait(
        "digs warrens", "warren-digging",
        "Digs burrows wide enough to ride through, and the ground above falls in",
        "The warrens come out on the far side of every wall built on top of them",
        (Push(Q.HEIGHT, -70, HOME, 0.08), Push(Q.DRAINED, 2, HOME, 0.08),
         Push(Q.PARCHED, 1.5, HOME, 0.08), Push(Q.CLEARED, 0.05)),
        tilt=(0.2, -0.7, 0),
    ),
    Trait(
        "plants its far country", "seed-carrying",
        "Carries seeds in its gut, so the growth of each country stands in the other",
        "Its road is a strip of foreign forest that shelters whoever wants to cross unseen",
        (Push(Q.SOWN, 8, ROAD), Push(Q.SOWN, 2.5, FAR, 0.22), Push(Q.FED, 1.5, ROAD)),
        realms=WINGED, tilt=(0, 1.4, 0),
    ),
    Trait(
        "brings rain", "storm-following",
        "Storms follow it, and break where it stops",
        "Dry countries bait it with fields of grain, and the ones it leaves have a drought",
        (Push(Q.RAIN, 0.9), Push(Q.RAIN, 0.45, ROAD)),
        seeks=G.DRY, realms=WINGED, tilt=(0, 0.6, 0),
    ),
    Trait(
        "dies upriver", "river-feeding",
        "Climbs its river to breed and dies there, and the forest feeds on the bodies",
        "Net the river mouth and the forest upstream starves within a lifetime",
        (Push(Q.FED, 9, ROAD), Push(Q.SPRINGS, 1.2, ROAD)),
        realms=frozenset({WATER}), seeks=G.RIVER, tilt=(0.5, 1.6, 0),
    ),
    Trait(
        "builds reefs", "reef-building",
        "Builds reefs that have closed the shallows to ships",
        "The way through shifts every year, so a port lives or dies by who can still find it",
        (Push(Q.HEIGHT, 60, "living-reef"),),
        (Work("living-reef", "Living reef", G.SHALLOWS, 0.22, 3),),
        realms=frozenset({WATER}), seeks=G.SHALLOWS, tilt=(0.4, -0.6, 0),
    ),
)  # fmt: skip

# Animals that matter for what people will do about them.
TEMPTERS = (
    Trait(
        "prized horns", "horn-crowned",
        "Its horns are worth more than the land it stands on",
        "Every year there are fewer, and the people who live beside it are the ones who sell it",
        realms=frozenset({LAND}), tilt=(0, 0, -0.3),
    ),
    Trait(
        "kills on sight", "man-killing",
        "Kills any person it sees",
        "Its country is empty, so whoever has nowhere else to run runs into it",
        realms=ALL, tilt=(-0.2, 0, 1.0),
    ),
    Trait(
        "can be ridden", "rideable",
        "Can be ridden, and nothing else on legs keeps up with it",
        "It breeds only in its own country, so whoever holds that decides who has cavalry",
        realms=WINGED, tilt=(0.3, 0.5, -0.3),
    ),
    Trait(
        "carries a plague", "plague-bearing",
        "Carries a plague it never dies of",
        "The cure is made from its living blood, so it can neither be let near nor killed off",
        realms=WINGED, tilt=(0.4, 0.3, 0),
    ),
    Trait(
        "blood heals", "heal-blooded",
        "Its blood heals any wound, and giving it kills the animal",
        "There are fewer of them than people who are dying",
        realms=ALL, tilt=(-0.6, 0, -0.5),
    ),
    Trait(
        "hoards metal", "metal-hoarding",
        "Strips metal from the dead and buries it in its lair",
        "Whatever armies have lost near here is down there, and robbing it sends it out for more",
        works=(Work("hoard", "Hoard", G.HEIGHTS, 0.05),),
        realms=WINGED, tilt=(-0.6, -0.4, 0.6),
    ),
    Trait(
        "gathers before battles", "battle-following",
        "Gathers where many people are about to die, days before they do",
        "Generals read it, bait it and fake it, and a town that sees it has a week to leave",
        realms=WINGED, tilt=(0, 0.7, 0),
    ),
    Trait(
        "remembers faces", "grudge-keeping",
        "Remembers a face and what it did, and teaches it to its young",
        "Families are safe or hunted here for what a grandparent did, and some claim to be others",
        realms=ALL, tilt=(-0.2, 0, 0.4),
    ),
    Trait(
        "digs up the dead", "grave-digging",
        "Digs up the buried dead and carries them off whole",
        "Nobody along its road can bury anyone, or keep secret whom they buried",
        realms=WINGED, tilt=(0, 0.4, 0.2),
    ),
    Trait(
        "raises lost children", "foundling-raising",
        "Takes in lost children and raises them",
        "The children grow up speaking to it, and fight anyone who comes to bring them home",
        tilt=(0.2, 0, 0.2),
    ),
    Trait(
        "turns from iron", "iron-shy",
        "Will not cross iron, not even a buried chain",
        "Whoever lays the chain decides whose fields it tramples this year",
        tilt=(0.7, 0.7, 0),
    ),
    Trait(
        "hide turns blades", "blade-proof",
        "Its hide turns any blade, living or tanned",
        "An army in that leather cannot be beaten, and only its own horn will cut it",
        tilt=(0, 0, 0.4),
    ),
)  # fmt: skip

TRAITS = {t.key: t for t in (*SHAPERS, *TEMPTERS)}
