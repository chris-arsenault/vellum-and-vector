"""Find the country of one population, the road it wears and what it makes there."""

from collections import defaultdict
from dataclasses import dataclass, replace
from functools import cached_property
from itertools import islice
from math import ceil, sqrt
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely.ops import substring

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask, identity, key
from atlas.generation.copperhead.catalogues.wildlife import (
    AIR,
    FAR,
    HOME,
    LAND,
    ROAD,
    WATER,
    Work,
)
from atlas.generation.copperhead.catalogues.wildlife import Ground as Kind
from atlas.generation.copperhead.catalogues.wildlife.animals import (
    BEAST,
    FISH,
    SEA_BEAST,
    WATERBIRD,
)
from atlas.generation.copperhead.chance import keyed, noise, smooth
from atlas.generation.copperhead.country import ramp
from atlas.generation.copperhead.products.biogeography import MASSED, Animal, Population, Site
from atlas.generation.copperhead.spatial import Geometry, area, coords, union
from atlas.generation.copperhead.subjects import Radii, Subject

from .animals import Bestiary, sized
from .drawing import Plan
from .ground import Ground, Stream

# How far the farthest roamer walks, flies or swims, against the map.
JOURNEYS = {LAND: 0.30, AIR: 0.55, WATER: 0.35}
# A journey shorter than this many homes never leaves home.
LEAVES = 1.1
# How far its journey can fall short of or pass what a roamer would like.
GIVE = 0.22
# Half the breadth of the road of a scattered and of a massed animal, against its home.
LOOSE, WORN = 0.20, 0.075
# How far the edge of a home fades, against its breadth.
FADES = 0.10
# Homes drawn apart by chance, against the map, and how much of the rest it can outweigh.
APART = 0.12
# Kindness below this holds no home, and ground weaker than this draws no work.
HOLDS, DRAWS = 0.04, 0.12
# Ground this kind, against the kindest, is all it needs.
ENOUGH = 0.45
# How much ground it does not seek counts for an animal that seeks some.
ELSEWHERE = 0.04
# Spots looked at for each work, since not all of them have room for it.
TRIES = 4
# How far down a river the want of water is felt, against the home.
DOWNSTREAM = 1.5
# Falls higher than this stop fish.
LEAP_M = 6.0
# Bold animals that live apart hunt.
HUNTS_BOLD, HUNTS_APART = 0.6, 0.45
# Birthing places against the breadth of a home.
YOUNG = 0.28
# Weight of an animal in kilograms, from the lightest to the heaviest, by its body.
WEIGHTS = {
    BEAST: (60.0, 40_000.0),
    WATERBIRD: (0.05, 400.0),
    FISH: (0.2, 90.0),
    SEA_BEAST: (400.0, 90_000.0),
}
# Cells over which a way forgets the squares it was found on, and how far it strays from them.
ROUNDING, WANDER = 5, 7.0


@dataclass(frozen=True)
class Settled:
    """A population in its country, with everything it uses and has made."""

    subject: Subject[Population]
    sites: tuple[Subject[Site], ...]


@dataclass(frozen=True)
class Home:
    """The search for one population's country."""

    ground: Ground
    bestiary: Bestiary
    plan: Plan

    @property
    def uid(self) -> UUID:
        return self.plan.uid

    @cached_property
    def body_key(self) -> str:
        massed = self.plan.form.gathered > MASSED
        return {LAND: BEAST, AIR: WATERBIRD, WATER: FISH if massed else SEA_BEAST}[self.plan.realm]

    @cached_property
    def hunts(self) -> bool:
        form = self.plan.form
        return form.bold > HUNTS_BOLD and form.gathered < HUNTS_APART

    @cached_property
    def feeds(self) -> Field:
        """How well each cell feeds it, before it has any preference."""
        g = self.ground
        if self.plan.realm == WATER:
            return g.shallows * (0.35 + g.rich) / 1.35
        plants = np.max([v for k, v in g.food.items() if k != "hunter"], axis=0)
        found = g.food["hunter"] if self.hunts else plants
        if self.plan.realm == AIR:
            coast = g.level.blur(g.sea.astype(np.float64), 3 * g.step)
            found = np.maximum(np.minimum(2 * np.maximum(g.wet, coast), 1.0), 0.35 * found)
        # Some live on what no growth supplies.
        for t in self.plan.traits:
            if t.seeks in {Kind.HEIGHTS, Kind.MAGIC, Kind.MARSH}:
                found = np.maximum(found, 0.8 * g.of(t.seeks))
        return np.where(g.open, found, 0.0) * g.loud

    @cached_property
    def lean(self) -> Field:
        """How kind each cell is, with cover for the shy and whatever its traits seek."""
        g, form = self.ground, self.plan.form
        lean = self.feeds
        if self.plan.realm == LAND:
            hidden = 0.3 + 0.7 * np.maximum(g.shares["trees"], g.of(Kind.HEIGHTS))
            lean = lean * hidden ** (1 - form.bold)
        for t in self.plan.traits:
            if t.seeks is not Kind.ANYWHERE:
                near = self.near(t.seeks)
                lean = lean * (ELSEWHERE + (1 - ELSEWHERE) * near / max(near.max(), 1e-9))
        return lean

    def near(self, kind: Kind) -> Field:
        """Closeness to ground it seeks, within reach of a home."""
        return self.ground.level.blur(self.ground.of(kind), 0.35 * self.plan.home_m)

    @property
    def pace(self) -> Field:
        g = self.ground
        return {LAND: g.walking, AIR: g.flying, WATER: g.swimming}[self.plan.realm]

    @cached_property
    def heart(self) -> int | None:
        g = self.ground
        # A home needs room, so what lies around a spot counts as much as the spot.
        kind = g.level.blur(self.lean, 0.4 * self.plan.home_m) * (self.lean > 0)
        if kind.max(initial=0.0) <= 0 or self.feeds.max() < HOLDS:
            return None
        # Good ground is good enough, so chance spreads homes over all of it.
        good = ramp(kind / (ENOUGH * kind.max()))
        found = g.peaks(f"home/{self.uid}", good, 1, APART * g.width)
        return found[0] if found else None

    def grown(self, seat: int, part: str, share: float = 1.0) -> Mask:
        """Country round a seat, following what feeds it and stopping where that ends."""
        size = share * self.plan.home_m**2
        return self.ground.grown(seat, f"{part}/{self.uid}", size, self.feeds, self.pace)

    def journey(self, heart: int) -> tuple[Indices, int] | None:
        """The way to its other country, for an animal that has one."""
        g, form = self.ground, self.plan.form
        reach = JOURNEYS[self.plan.realm] * form.roaming * g.width
        if reach < LEAVES * self.plan.home_m:
            return None
        arrival = g.arrival(heart, self.pace)
        away = np.exp(-(((g.level.distance(heart) - reach) / (GIVE * reach)) ** 2))
        kind = np.where(np.isfinite(arrival), self.feeds * away / (1 + arrival / g.width), 0.0)
        if kind.max() < HOLDS:
            return None
        end = g.peaks(f"far/{self.uid}", kind, 1, APART * g.width)[0]
        return g.way(arrival, end), end

    def climb(self, heart: int) -> Geometry | None:
        """The river a run climbs from its home water, as far as the falls that stop it."""
        g, above = self.ground, defaultdict[UUID, list[Stream]](list)
        for s in g.inputs.streams:
            if s.downstream:
                above[s.downstream].append(s)
        at = g.point(heart)
        mouths = [s for s in g.inputs.streams if s.from_open_water]
        if not mouths:
            return None

        def pull(s: Stream) -> float:
            foot = geo.Point(coords(s.line)[-1])
            return s.discharge**0.5 / (1 + (g.apart(foot, at) / self.plan.home_m) ** 2)

        stem = [max(mouths, key=pull)]
        seen = {stem[0].id}
        while not any(drop > LEAP_M for _, drop in stem[-1].falls):
            feeders = [s for s in above[stem[-1].id] if s.id not in seen]
            if not feeders:
                break
            stem.append(max(feeders, key=lambda s: s.discharge))
            seen.add(stem[-1].id)
        return union(s.line for s in stem)

    def line(self, cells: Indices) -> Geometry:
        """A way across the map without the squares it was found on."""
        g = self.ground
        x, y = g.level.points
        path = np.column_stack((x[cells], y[cells]))
        step, chart = g.step, g.inputs.chart
        if g.inputs.wraps:
            path[:, 0] = np.unwrap(path[:, 0], period=chart.width)
        reach = np.arange(-2 * ROUNDING, 2 * ROUNDING + 1)
        weight = np.exp(-0.5 * (reach / ROUNDING) ** 2)
        room = ((2 * ROUNDING, 2 * ROUNDING), (0, 0))
        padded = np.pad(path, room, mode="reflect", reflect_type="odd")
        inner = slice(reach.size // 2, -(reach.size // 2))
        smoothed = ndi.convolve1d(padded, weight / weight.sum(), axis=0)[inner]
        bends = [
            noise(key(self.uid, "way"), axis, smoothed, smooth(12 * step), step)
            for axis in ("east", "north")
        ]
        return geo.LineString(smoothed + WANDER * step * np.column_stack(bends))

    def site(
        self, kind: str, title: str, body: Geometry, width_m: float, n: int = 0
    ) -> Subject[Site]:
        uid = identity(self.uid, f"site/{kind}/{n}")
        span = sqrt(body.area) or body.length
        site, at = Site(kind, title, width_m), body.representative_point()
        return Subject(uid, at, Radii(span, span), site, parent=self.uid, body=body)

    def spots(self, work: Work, cells: Indices) -> list[int]:
        """The ground that draws a work most, with room between one and the next."""
        g = self.ground
        drawn = np.zeros(g.open.size)
        drawn[cells] = g.of(work.at)[cells]
        if work.rises_m:
            # Water spreads furthest where a valley is level.
            drawn *= np.exp(-g.level.blur(g.steep, g.step) * g.step / work.rises_m)
        most = drawn.max()
        if most < DRAWS:
            return []
        apart = 1.6 * work.breadth * self.plan.home_m
        drawn = np.where(drawn > DRAWS * most, drawn, 0.0)
        return g.peaks(f"{work.key}/{self.uid}", drawn, TRIES * work.count, apart)

    def below(self, cell: int) -> Geometry:
        """The river from this spot down, as far as its want of water is felt."""
        g, at = self.ground, self.ground.point(cell)
        streams = {s.id: s for s in g.inputs.streams}
        reach = min(streams.values(), key=lambda s: s.line.distance(at), default=None)
        path, seen, left = list[Geometry](), set[UUID](), DOWNSTREAM * self.plan.home_m
        while reach and left > 0 and reach.id not in seen:
            seen.add(reach.id)
            line = geo.LineString(coords(reach.line))
            start = 0.0 if path else line.project(at)
            path.append(substring(line, start, start + left))
            left -= path[-1].length
            reach = streams.get(reach.downstream) if reach.downstream else None
        return self.inland(union(path))

    def inland(self, river: Geometry) -> Geometry:
        """A river as far as the shore, without its bed under the sea."""
        points = coords(geo.segmentize(river, self.ground.step))
        wet = np.append(self.ground.sea[self.ground.cells(points)], True)
        shore = int(wet.argmax())
        return geo.LineString(points[:shore]) if shore > 1 else geo.LineString()

    def works(self, held: Mask, way: Indices | None) -> list[Subject[Site]]:
        made: list[Subject[Site]] = []
        for work in dict.fromkeys(w for t in self.plan.traits for w in t.works):
            cells = way if work.along and way is not None else np.flatnonzero(held)
            breadth = work.breadth * self.plan.home_m
            width = breadth / 2 if work.downstream else 0.25 * breadth
            bodies = (self.built(work, spot, breadth) for spot in self.spots(work, cells))
            some = islice((b for b in bodies if not b.is_empty), work.count)
            made += [self.site(work.key, work.label, b, width, n) for n, b in enumerate(some)]
        return made

    def built(self, work: Work, spot: int, breadth: float) -> Geometry:
        """The ground one work covers round a spot, or nothing where it has no room."""
        g, at_sea = self.ground, self.plan.realm == WATER
        if work.downstream:
            return self.below(spot)
        ground = (g.sea if at_sea else g.open).astype(np.float64)
        if work.rises_m:
            rise = g.heights - g.heights.item(spot)
            ground *= (rise > -work.rises_m / 2) & (rise < work.rises_m)
        name = f"{work.key}/{spot}/{self.uid}"
        held = g.grown(spot, name, breadth**2, ground, np.zeros(ground.size))
        return g.outline(held, at_sea=at_sea)

    def born(self, held: Mask) -> tuple[XY, ...]:
        """Where its young are born, on the kindest half of its home."""
        cells = np.flatnonzero(held)
        best = cells[self.lean[cells] >= np.median(self.lean[cells])]
        across = YOUNG * self.plan.home_m
        count = ceil(cells.size * self.ground.cell_m2 / across**2)
        draws = keyed(0, "animal details", [key(self.uid, "young")], count).ravel()
        points = (self.ground.point(best.item(int(u * best.size))) for u in draws.tolist())
        return tuple((p.x, p.y) for p in points)

    def animal(self, held: Mask) -> Animal:
        form, body = self.plan.form, self.body_key
        plants = self.plan.realm == LAND and not self.hunts
        feeds = self.bestiary.feeding(held) if plants else "hunter"
        draw = keyed(0, "animal weight", [key(self.uid, "weight")]).item()
        # Animals that mass are usually lighter than ones that live apart.
        kg = sized(*WEIGHTS[body], 0.6 * draw + 0.4 * (1 - form.gathered))
        return Animal(feeds, self.bestiary.hardship(held), "", kg, body)

    def settled(self) -> Settled | None:
        g, plan, heart = self.ground, self.plan, self.heart
        if heart is None:
            return None
        at_sea = plan.realm == WATER
        realm_of = Population(plan.realm, plan.form, (), Animal("", "", "", 1.0), "", 0.0, (0, 0))
        names = realm_of.realm
        runs = at_sea and any(t.seeks is Kind.RIVER for t in plan.traits)
        gone = None if runs else self.journey(heart)
        held = self.grown(heart, HOME, 0.55 if gone else 1.0)
        home = g.outline(held, at_sea=at_sea)
        if home.is_empty:
            return None
        fades = FADES * plan.home_m
        sites = [self.site(HOME, names.home, home, fades)]
        form, way, both = plan.form, None, held
        width = max(form.between(LOOSE, WORN) * plan.home_m, g.step)
        if gone:
            way, end = gone
            other = self.grown(end, FAR, 0.45)
            both = held | other
            sites.append(self.site(FAR, names.far, g.outline(other, at_sea=at_sea), fades))
            sites.append(self.site(ROAD, names.road, self.line(way), width))
        elif runs and (river := self.climb(heart)):
            sites.append(self.site(ROAD, names.road, river, width))
        else:
            # Its country gave it nowhere else to go.
            form = replace(
                form,
                roaming=min(form.roaming, LEAVES * plan.home_m / (JOURNEYS[plan.realm] * g.width)),
            )
        sites = [s for s in sites if not s.geometry.is_empty]
        sites += self.works(both, way)
        x, y = g.point(heart).coords[0]
        cover = g.cover[held & g.open]
        population = Population(
            plan.realm,
            form,
            tuple(t.key for t in plan.traits),
            self.animal(held),
            self.bestiary.where(heart, on_land=not at_sea),
            plan.home_m,
            (x, y),
            g.magic(int(np.where(held, g.spell, -1.0).argmax())),
            int(np.bincount(cover).argmax()) if cover.size else -1,
            self.born(held),
        )
        body = area(
            union(
                s.geometry if s.geometry.area else s.geometry.buffer(s.domain.width_m)
                for s in sites
            )
        )
        span = sqrt(body.area)
        subject = Subject(self.uid, geo.Point(x, y), Radii(span, span), population, body=body)
        return Settled(subject, tuple(sites))
