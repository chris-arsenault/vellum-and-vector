"""Name each road, shore, spring, lode, border, town and wood that could give a new place a living."""

from collections.abc import Iterable, Iterator, Sequence
from dataclasses import dataclass, replace
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, Point
from shapely.geometry.base import BaseGeometry
from shapely.ops import linemerge

from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.catalogues.foundings import LIVELIHOOD, LIVELIHOODS, ORES, Reason
from atlas.generation.copperhead.families.foundings import Carrier
from atlas.generation.copperhead.processes.cultures.sampling import touched
from atlas.generation.copperhead.spatial import Geometry, polygons, union

from .ground import LocusKind, PhysicalLocus
from .land import CROSSING_M, WOODLAND_WORDS, busy
from .surroundings import Surroundings, disc

# A band strikes the road and is home the same day.
STRIKE_M = 9_000.0
# Bandits camp out of sight of the road.
HIDDEN_M = 2_500.0
# Homes stand this close to the water or the workings they use.
BESIDE_M = 1_500.0
# Breadth of an ore body that lasts long enough to build beside.
LASTING_M = 800.0
# A house of retreat keeps ties with its mother town, a few days' walk away.
MOTHER_REACHES = 3.0
# Town of this many people can spare half a founding community.
PATRON_PEOPLE = 6_000.0


@dataclass(frozen=True)
class Offer:
    """One reason to settle along a support, before its worth is measured."""

    reason: Reason
    id: UUID
    support: Geometry
    worth: Field
    scale: float = 1.0
    tag: str | None = None
    beside: Field | None = None
    """The best worth within founders' reach, for a line or for scattered features."""


def line_parts(shape: BaseGeometry) -> list[BaseGeometry]:
    return [p for p in geo.get_parts(geo.get_parts(shape)) if p.length > 0 and p.area == 0]


def joined(lines: Sequence[BaseGeometry]) -> BaseGeometry:
    """Draw shared stretches once, and run unbranched pieces together."""
    return linemerge([p for p in line_parts(union(lines)) if isinstance(p, LineString)])


@dataclass(frozen=True)
class Country:
    """Offers from the ground and people of one map, cropped to its frame."""

    seed: int
    frame: Geometry
    land: Surroundings

    def carriers(self) -> tuple[Carrier, ...]:
        offers = [
            *self.crossings(),
            *self.roads(),
            *self.shores(),
            *self.springs(),
            *self.lodes(),
            *self.borders(),
            *self.farmland(),
            *self.plunder(),
            *self.retreats(),
            *self.woods(),
        ]
        order = {way.reason: i for i, way in enumerate(LIVELIHOODS)}
        offers.sort(key=lambda o: order[o.reason])
        return tuple(c for o in offers if (c := self.measure(o)) is not None)

    def measure(self, offer: Offer) -> Carrier | None:
        """Average the worth over the part of the support people would use."""
        grid, way = self.land.ground.grid, LIVELIHOOD[offer.reason]
        custom = self.land.leaning(offer.reason.value)
        offer = replace(
            offer,
            worth=offer.worth * custom,
            beside=None if offer.beside is None else offer.beside * custom,
        )
        reached = offer.worth if offer.beside is None else offer.beside
        if offer.support.area:
            held = reached[geo.contains_xy(offer.support, *self.land.lines)]
            if not held.size:
                at = offer.support.representative_point()
                held = grid.nearest(reached, np.array([at.x]), np.array([at.y]))
        else:
            points = geo.get_coordinates(geo.segmentize(offer.support, grid.step))
            held = grid.nearest(reached, points[:, 0], points[:, 1])
        total = float(held.sum()) if held.size else 0.0
        if total <= 0:
            return None
        prime = float((held**2).sum()) / total * offer.scale
        return Carrier(offer.id, way, offer.support, offer.worth, reached, prime, offer.tag)

    def name(self, reason: Reason, shape: BaseGeometry) -> UUID:
        """One name per reason, shape and map, so a finer map founds its own places."""
        at = shape.representative_point()
        sheet = "/".join(str(round(edge)) for edge in self.frame.bounds)
        return identity(self.seed, f"founding/{reason.value}/{sheet}/{round(at.x)}/{round(at.y)}")

    def along(
        self, reason: Reason, shapes: Iterable[BaseGeometry], worth: Field
    ) -> Iterator[Offer]:
        """One carrier for the whole network, so breaks in a drawn line change nothing."""
        parts = [p for shape in shapes for p in line_parts(shape.intersection(self.frame))]
        if parts:
            line = joined(parts)
            beside = self.land.around(worth, LIVELIHOOD[reason].search_m / 2)
            yield Offer(reason, self.name(reason, self.frame), line, worth, beside=beside)

    def crossings(self) -> Iterator[Offer]:
        land = self.land
        roads = [r.line for r in land.roads if not r.line.is_empty]
        rivers = [r for r in land.ground.river_geoms if not r.is_empty]
        if not roads or not rivers:
            return
        landings = union(roads).intersection(union(rivers)).buffer(CROSSING_M)
        worth = land.crossing * land.passing * land.buildable
        for part in polygons(landings.intersection(self.frame)):
            yield Offer(Reason.CROSSING, self.name(Reason.CROSSING, part), part, worth)

    def roads(self) -> Iterator[Offer]:
        land = self.land
        near = np.maximum(0.0, 1 - land.road_m / (1.5 * land.ground.step_m))
        worth = near * land.halt * land.passing * land.buildable
        return self.along(Reason.ROAD, [r.line for r in land.roads], worth)

    def shores(self) -> Iterator[Offer]:
        land = self.land
        reach = LIVELIHOOD[Reason.SHORE].search_m
        # Headlands and creeks lengthen a drawn shore without lengthening the sail along it.
        shapes = [s.simplify(reach / 4) for s in land.ground.shore_geoms]
        worth = land.shelter * land.waters(reach) * land.peopled * land.untaken
        return self.along(Reason.SHORE, shapes, worth)

    def near_loci(
        self, reason: Reason, loci: list[PhysicalLocus], strengths: list[float], ground: Field
    ) -> Iterator[Offer]:
        """Group features one place could use together, and prefer sites beside the best."""
        if not loci:
            return
        land, reach = self.land, LIVELIHOOD[reason].search_m
        points = [Point(x.point) for x in loci]
        beside = land.around(touched(land.ground.grid, points, strengths), BESIDE_M)
        worth = beside * ground
        reached = land.around(worth, reach)
        districts = union([p.buffer(reach) for p in points]).intersection(self.frame)
        for part in polygons(districts):
            inside = [i for i, p in enumerate(points) if part.covers(p)]
            best = loci[max(inside, key=lambda i: strengths[i])] if inside else None
            tag = best.tag if best and best.tag else None
            yield Offer(reason, self.name(reason, part), part, worth, tag=tag, beside=reached)

    def springs(self) -> Iterator[Offer]:
        land = self.land
        loci = [x for x in land.ground.loci if x.kind in (LocusKind.SPRING, LocusKind.LAKE_OUTLET)]
        worth = land.thirst * land.peopled * land.waterside * land.buildable
        return self.near_loci(Reason.SPRING, loci, [x.strength for x in loci], worth)

    def lodes(self) -> Iterator[Offer]:
        land = self.land
        loci = [x for x in land.ground.loci if x.kind is LocusKind.RESOURCE and x.tag in ORES]
        # A thin pocket is worked out in a season. A broad body keeps a village for generations.
        lasting = [x.breadth_m**2 / (x.breadth_m**2 + LASTING_M**2) for x in loci]
        strengths = [x.strength**2 * share for x, share in zip(loci, lasting, strict=True)]
        worth = land.peopled * land.above_water
        return self.near_loci(Reason.LODE, loci, strengths, worth)

    def borders(self) -> Iterator[Offer]:
        land = self.land
        # Guards hold the ways through: a road over the border, then a defile.
        through = np.maximum(land.roadside, 0.4 * land.steep_country)
        worth = land.frontier * through * land.peopled * land.open_land
        shapes = [g.boundary for g in land.realms]
        return self.along(Reason.BORDER, shapes, worth)

    def farmland(self) -> Iterator[Offer]:
        """Each town's fields, nearest town first, so shared country is not counted twice."""
        land = self.land
        taken: BaseGeometry = Point()
        for town in sorted(land.towns, key=lambda t: (-t.population, str(t.id))):
            support = disc(town, 1.5).intersection(self.frame).difference(taken)
            taken = taken.union(disc(town, 1.5))
            for part in polygons(support):
                uid = identity(town.id, f"founding/fields/{self.name(Reason.FIELDS, part)}")
                yield Offer(Reason.FIELDS, uid, part, land.fields * land.peopled * land.buildable)
        # Beyond every town, a few live on what they grow.
        for part in polygons(self.frame.difference(taken)):
            uid = self.name(Reason.FIELDS, part)
            yield Offer(Reason.FIELDS, uid, part, land.fields * land.peopled * land.buildable)

    def plunder(self) -> Iterator[Offer]:
        land = self.land
        lair = land.lawless * land.cover * land.open_land
        hidden = 1 - np.exp(-((land.road_m / HIDDEN_M) ** 2))
        strike = np.exp(-((land.road_m / STRIKE_M) ** 2))
        ambush = lair * hidden * strike * land.passing
        yield from self.along(Reason.PLUNDER, [r.line for r in land.roads], ambush)
        coves = np.zeros(land.ground.shape)
        for lane in land.lanes:
            near = np.exp(-((land.distance_to_line(lane.line) / STRIKE_M) ** 2))
            coves = np.maximum(coves, land.lawless * land.shelter * near * busy(lane.traffic))
        for offer in self.along(Reason.PLUNDER, [r.line for r in land.lanes], coves):
            yield replace(offer, id=identity(offer.id, "coves"))

    def retreats(self) -> Iterator[Offer]:
        land = self.land
        worth = land.quiet * land.striking * land.open_land
        for town in land.towns:
            if not town.devout:
                continue
            support = disc(town, MOTHER_REACHES).intersection(self.frame)
            if support.area > 0:
                uid = identity(town.id, "founding/retreat")
                patron = town.population / (town.population + PATRON_PEOPLE)
                yield Offer(Reason.RETREAT, uid, support, worth, patron)

    def woods(self) -> Iterator[Offer]:
        land = self.land
        worth = land.hunting * land.peopled * land.buildable
        shapes = [
            r.geometry
            for r in land.ground.ecosystems
            if any(word in r.kind.lower() for word in WOODLAND_WORDS)
        ]
        named = union(shapes).intersection(self.frame) if shapes else Point()
        for part in (*polygons(named), *polygons(self.frame.difference(named))):
            yield Offer(Reason.WOODS, self.name(Reason.WOODS, part), part, worth)
