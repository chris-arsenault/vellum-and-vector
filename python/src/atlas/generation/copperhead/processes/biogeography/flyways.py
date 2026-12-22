"""Place bird migrations where the last rest before a long crossing gathers every flock."""

from dataclasses import dataclass

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.wildlife.animals import WATERBIRD
from atlas.generation.copperhead.catalogues.wildlife.roles import FLYWAY
from atlas.generation.copperhead.products.biogeography import Animal, Population, Purpose, Site

from .animals import sized
from .found import Found
from .ground import FELT
from .maker import Maker, runs

# How far apart the two ends lie, and how wide the ground at each is, against the map.
NEAREST, FURTHEST, GROUNDS = 0.25, 0.8, 0.035
TRIED, APART = 9, 0.08
# Winter grounds weighed for each nesting ground.
WINTERS = 3
# Marsh and water weaker than this gives a flock no rest.
RESTS = 0.10
# How near a flock passes to a rest it uses, and how far apart its rests lie.
ASIDE, STAGE = 0.012, 0.06
# A crossing this long, against the map, is a great one.
LONG = 0.12
# A crossing is named for the sea when this much of it is.
MOSTLY = 0.8
WEIGHTS = (0.03, 14.0)


@dataclass(frozen=True)
class Flyways:
    maker: Maker

    def rests(self) -> Field:
        """Where a flock can feed and sleep. Magic that feeds the ground will also do."""
        ground = self.maker.ground
        spell = np.where(ground.spell > FELT, 0.6 * ground.spell, 0.0)
        return ground.level.blur(np.maximum(ground.wet, spell), ASIDE * ground.width)

    def last_rest(self, way: Indices, rest: Field) -> tuple[int, float, str]:
        """The rest beside the longest stretch without one, and how long that stretch is."""
        ground = self.maker.ground
        bare = rest[way] < RESTS
        inner = [(a, b) for a, b in runs(bare) if a > 0 and b < way.size]
        if not inner:
            return way.item(way.size // 2), 0.0, "water"
        a, b = max(inner, key=lambda r: r[1] - r[0])
        ends = way.item(a - 1), way.item(b)
        crossed = way[a:b]
        wet = ground.sea[crossed].mean()
        over = "sea" if wet > MOSTLY else "dry country" if wet < 1 - MOSTLY else "sea and dry land"
        return max(ends, key=rest.item), (b - a) * ground.level.step, over

    def journeys(self, seat: int, rest: Field) -> list[Found]:
        ground = self.maker.ground
        away = ground.level.distance(seat) / ground.width
        mild = rest * ground.winter
        arrival = ground.arrival(seat, ground.flying)
        reachable = (away > NEAREST) & (away < FURTHEST) & np.isfinite(arrival)
        worth = np.where(reachable, mild / (1 + arrival / ground.width), 0.0)
        ends = ground.peaks("winters", worth, WINTERS, APART * ground.width)
        found = [self.journey(seat, to, arrival, rest) for to in ends]
        return [f for f in found if f]

    def journey(self, seat: int, to: int, arrival: Field, rest: Field) -> Found | None:
        maker, ground = self.maker, self.maker.ground
        mild = rest * ground.winter
        if mild.item(to) < RESTS:
            return None
        way = ground.way(arrival, to)
        moment, length, over = self.last_rest(way, rest)
        uid = maker.uid(FLYWAY, seat, to)
        size = (GROUNDS * ground.width) ** 2
        fit = np.minimum(3 * rest, 1.0) * ground.open
        ends = [ground.grown(s, f"{n}/{uid}", size, fit, ground.flying)
                for n, s in (("nests", seat), ("winters", to))]  # fmt: skip
        bodies = [ground.outline(h) for h in ends]
        if any(b.is_empty for b in bodies):
            return None
        kg = sized(*WEIGHTS, maker.draw(uid)[0])
        magic = ground.magic(moment) or ground.magic(seat)
        population = Population(
            FLYWAY,
            Animal("wader", "nothing", "", kg, magic, WATERBIRD),
            Purpose(
                "event",
                f"The last rest before {length / 1000:,.0f} km of {over}"
                if length
                else "Marsh and water all the way between nesting and winter grounds",
                "Rests here in spring and autumn",
            ),
            maker.bestiary.where(moment),
            maker.xy(moment),
            maker.seats(uid, FLYWAY, ends[0], rest),
        )
        sites = [
            maker.site(uid, Site("nesting-ground", "Summer nesting ground", "summer"), bodies[0]),
            maker.site(uid, Site("wintering-ground", "Winter ground", "winter"), bodies[1]),
            maker.site(uid, Site("flyway", "Flyway", "spring and autumn"), maker.line(uid, way)),
            maker.site(
                uid,
                Site("great-stopover", "Great stopover", "spring and autumn"),
                ground.point(moment),
            ),
        ]
        sites += [
            maker.site(
                uid, Site("stopover", "Stopover", "spring and autumn"), ground.point(c), str(i)
            )
            for i, c in enumerate(self.stages(way, rest, moment))
        ]
        value = (rest.item(seat) * mild.item(to)) ** 0.5 * (
            0.3 + min(length / ground.width / LONG, 1.5)
        )
        value *= 0.5 + rest.item(moment)
        both = bodies[0].union(bodies[1])
        return Found(maker.subject(uid, population, both), tuple(sites), value)

    def stages(self, way: Indices, rest: Field, moment: int) -> list[int]:
        """The other rests along the way, the best first and none close to another."""
        ground = self.maker.ground
        found = [moment, way.item(0), way.item(-1)]
        for cell in way[np.argsort(-rest[way], kind="stable")].tolist():
            if rest.item(cell) < RESTS:
                break
            if all(
                ground.apart(ground.point(f), ground.point(cell)) > STAGE * ground.width
                for f in found
            ):
                found.append(cell)
        return found[3:]

    def options(self) -> list[Found]:
        ground, rest = self.maker.ground, self.rests()
        nests = rest * (1 - 0.8 * ground.winter) * ground.open
        seats = ground.peaks("flyways", nests, TRIED, APART * ground.width)
        return [j for s in seats if rest.item(s) > RESTS for j in self.journeys(s, rest)]
