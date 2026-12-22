"""Place travelling herds where two pastures are joined by one narrow way.

Each pasture is good for only part of the year, so the herd has to move between them, and
the way there is squeezed at a strait, a ford, a pass or a neck. That spot is the point of it.
"""

from dataclasses import dataclass

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.catalogues.wildlife import CROSSINGS
from atlas.generation.copperhead.catalogues.wildlife.roles import HERD
from atlas.generation.copperhead.products.biogeography import Animal, Population, Purpose, Site

from .animals import KG_PER_TONNE, sized
from .found import Found
from .maker import Maker

# How far apart the pastures lie and how wide each is, against the map.
NEAREST, FURTHEST, PASTURE = 0.10, 0.34, 0.055
# Pastures tried as the good season's end of a journey, and how far apart they lie.
TRIED, APART = 12, 0.07
# Refuges weighed for each of them.
REFUGES = 2
# Open ground this far to either side, against the map, no longer squeezes a herd.
OPEN = 0.012
# A way less tight than this lets a herd go round, so nothing about it is worth marking.
SQUEEZED = 0.5
# Rivers this great against the greatest of the map are worth calling a ford.
GREAT = 0.45
# Weight of one animal, from the lightest herds to the heaviest.
WEIGHTS = (0.06, 1.4)
# How far above the way the ground beside it has to rise to make a pass, in slopes.
RISES = 2.0
# Pasture that carries a herd through the hard season, and pasture worth travelling to.
CARRIES, WORTH = 0.3, 0.2
# Water on this much of the ground beside a way makes it a strait.
MOSTLY = 0.6


@dataclass(frozen=True)
class Seasons:
    """Pasture that fails for part of the year, and pasture that carries animals through."""

    good: Field
    refuge: Field
    cold: Mask


def seasons(maker: Maker) -> Seasons:
    ground = maker.ground
    pasture = np.maximum(ground.food["grazer"], ground.spell)
    lasts = np.minimum(ground.winter, 1 - ground.drought)
    reach = 0.015 * ground.width
    return Seasons(
        ground.spread(pasture * (1 - lasts), reach),
        ground.spread(ground.food["grazer"] * lasts, reach),
        1 - ground.winter >= ground.drought,
    )


@dataclass(frozen=True)
class Herds:
    maker: Maker

    def squeeze(self, middle: Indices) -> tuple[int, float]:
        """The tightest spot on a way, and how tight it is from nought to one."""
        ground = self.maker.ground
        tight = 1 / (1 + ground.room[middle] / (OPEN * ground.width))
        river = ground.channel[middle]
        tight = np.maximum(tight, np.where(river > GREAT, river, 0))
        best = int(tight.argmax())
        return middle.item(best), tight.item(best)

    def crossing(self, cell: int) -> str:
        ground = self.maker.ground
        near = ground.level.distance(cell) < 2 * OPEN * ground.width
        if ground.sea.item(cell) or (near & ground.sea).sum() > MOSTLY * near.sum():
            return "strait"
        if ground.channel[near].max() > GREAT and ground.room.item(cell) > 2 * ground.level.step:
            return "ford"
        usual = np.median(ground.steep[ground.open])
        return "pass" if ground.steep[near].mean() > RISES * usual else "neck"

    def journeys(self, seat: int, year: Seasons) -> list[Found]:
        ground = self.maker.ground
        away = ground.level.distance(seat) / ground.width
        arrival = ground.arrival(seat, ground.walking)
        reachable = (away > NEAREST) & (away < FURTHEST) & np.isfinite(arrival)
        worth = np.where(reachable, year.refuge / (1 + arrival / ground.width), 0.0)
        ends = ground.peaks("refuges", worth, REFUGES, APART * ground.width)
        found = [self.journey(seat, to, arrival, year) for to in ends]
        return [f for f in found if f]

    def journey(self, seat: int, to: int, arrival: Field, year: Seasons) -> Found | None:
        maker, ground = self.maker, self.maker.ground
        if year.refuge.item(to) < CARRIES:
            return None
        way = ground.way(arrival, to)
        uid = maker.uid(HERD, seat, to)
        size = (PASTURE * ground.width) ** 2
        one = ground.grown(seat, f"good/{uid}", size, np.maximum(ground.food["grazer"], ground.spell),
                           np.maximum(ground.walking, 0))  # fmt: skip
        two = ground.grown(to, f"hard/{uid}", size, ground.food["grazer"], ground.walking)
        # The spot that matters lies on the way, clear of both pastures.
        between = way[~(one | two)[way]]
        if not between.size:
            return None
        moment, tight = self.squeeze(between)
        if tight < SQUEEZED:
            return None
        bodies = ground.outline(one), ground.outline(two)
        if any(b.is_empty for b in bodies):
            return None
        cold = bool(year.cold.item(seat))
        spot = self.crossing(moment)
        kg = KG_PER_TONNE * sized(*WEIGHTS, maker.draw(uid)[0])
        animal = Animal("grazer", maker.bestiary.hardship(one), "", kg, ground.magic(seat))
        times = ("summer", "winter") if cold else ("rains", "dry season")
        passing = "spring and autumn" if cold else "the start and end of the rains"
        population = Population(
            HERD,
            animal,
            Purpose(
                "event",
                CROSSINGS[spot],
                f"Crosses in {passing}" if cold else f"Crosses at {passing}",
            ),
            maker.bestiary.where(seat),
            maker.xy(moment),
            maker.seats(uid, HERD, one, ground.wet),
        )
        sites = (
            maker.site(
                uid,
                Site("pasture", f"{times[0].capitalize()} pasture", times[0]),
                bodies[0],
                "good",
            ),
            maker.site(
                uid,
                Site("pasture", f"{times[1].capitalize()} pasture", times[1]),
                bodies[1],
                "hard",
            ),
            maker.site(uid, Site("trail", "Herd trail", passing), maker.line(uid, way)),
            maker.site(uid, Site("crossing", f"Herd {spot}", passing), ground.point(moment)),
        )
        worth_it = (year.good.item(seat) * year.refuge.item(to)) ** 0.5
        value = worth_it * tight**2 * (0.5 + maker.traffic.item(moment))
        both = bodies[0].union(bodies[1])
        return Found(maker.subject(uid, population, both), sites, value)

    def options(self) -> list[Found]:
        ground, year = self.maker.ground, seasons(self.maker)
        seats = ground.peaks("herds", year.good, TRIED, APART * ground.width)
        return [j for s in seats if year.good.item(s) > WORTH for j in self.journeys(s, year)]
