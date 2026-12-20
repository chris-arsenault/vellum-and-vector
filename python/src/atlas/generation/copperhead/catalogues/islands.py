"""Shelf island habits. Each item selects, orients and composes its own geometry."""

from abc import ABC, abstractmethod
from dataclasses import dataclass, replace
from math import atan2, copysign, cos, pi, sin, tau
from typing import override

from shapely import Polygon

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.shapes import Frame, Primitive, realize
from atlas.generation.copperhead.spatial import area, union

from .island_bank import (
    SINGLE_SKERRIES,
    STEPPING_ARC,
    STRAIT_CLUSTER,
    Developed,
    Style,
    outlines,
)
from .island_relief import MESA_ATOLL, RIDGE_OROGEN, VOLCANIC_CONE
from .kinds import ChainKind, IslandKind
from .selection import Entry, unit

RING_POINTS = 3

# One row per outline. Keys use three layout draws, three per bar (up to
# ten bars) and a separate bearing for each of up to five shoals.
OUTLINE_DRAWS = 3 + 3 * 10 + 5


def side(roll: float) -> float:
    """Either side of a line with equal chance."""
    return copysign(1.0, 0.5 - roll)


@dataclass(frozen=True)
class Setting:
    """What is known where an island stands. Every measure runs from 0 to 1."""

    ruggedness: float
    """How rugged the shores nearby are."""
    offshore_share: float
    """Distance offshore as a share of the way across the shelf."""
    volcanic_track: float
    """How much volcanic activity the sea floor carries here."""
    warmth: float
    """How well the sea suits reefs."""
    great: float
    """Size, from the least islet towards the greatest island."""
    cape_curvature: float
    """How sharply the nearest shore juts out to sea."""


TYPICAL = Setting(
    ruggedness=0.5,
    offshore_share=0.55,
    volcanic_track=0.15,
    warmth=0.4,
    great=0.45,
    cape_curvature=0.25,
)


@dataclass(frozen=True)
class Outline:
    seed: int
    frame: Frame
    style: Style | None
    parts: list[Primitive]


def develop(plans: list[Outline]) -> list[Developed]:
    """Share the bank evaluator with chains. Batch the fitted vector constructions."""
    rings = iter(realize([p.parts for p in plans if p.style is None]))
    return [
        outlines([(p.seed, p.frame)], p.style)[0]
        if p.style is not None
        else (area(union(area(Polygon(r)) for r in next(rings) if len(r) >= RING_POINTS)), None)
        for p in plans
    ]


@dataclass(frozen=True)
class Island(Entry):
    key: IslandKind
    oceanic_margin: bool
    """Whether it rises from the deep sea floor rather than the shelf."""
    satellite_chain: ChainKind | None
    """The chain of lesser islands about it."""
    elongation: float
    """Length as a multiple of breadth."""
    jitter: float = 0.45
    """How far it turns from the grain of the sea floor, in radians."""

    def weight(self, g: Setting) -> float:
        raise NotImplementedError

    def aspect(self, roll: float) -> float:
        return max(1.0, self.elongation * (0.85 + 0.39 * roll))

    def constituent_span(self, radii: XY) -> float | None:
        # Satellites scale with the flank width available for their chain.
        return 0.36 * radii[1] if self.satellite_chain else None

    def clearance(self, radii: XY, detail: float) -> float:
        return max(max(radii) * 1.35, detail * 2.0)

    def orient(self, bearing: float, _sea: XY | None, _roll: Field, /) -> float:
        return bearing

    def outline(self, seed: int, f: Frame, warmth: float, rugged: float, roll: Field) -> Outline:
        style = self.bank(f, warmth, rugged, roll.item(0))
        return Outline(seed, f, style, [] if style else self.compose(f, warmth, rugged, roll))

    def bank(self, _f: Frame, _warmth: float, rugged: float, _draw: float, /) -> Style | None:
        return Style(SINGLE_SKERRIES, 1.0 - rugged, RIDGE_OROGEN)

    def compose(self, f: Frame, _warmth: float, _rugged: float, _roll: Field, /) -> list[Primitive]:
        return [Primitive(f)]


class Continental(Island):
    @override
    def bank(self, f: Frame, warmth: float, rugged: float, draw: float) -> Style:
        # More drowned and fractured margins favour strait cuts through the whole bank.
        cut = STRAIT_CLUSTER if draw < rugged else SINGLE_SKERRIES
        return Style(cut, 1.0 - rugged, RIDGE_OROGEN)

    @override
    def weight(self, g: Setting) -> float:
        return (
            g.great
            * (0.35 + 0.65 * g.offshore_share)
            * (0.45 + 0.95 * g.ruggedness)
            * (1 - 0.55 * g.volcanic_track)
        )


class Parallel(Island):
    @override
    def bank(self, f: Frame, warmth: float, rugged: float, draw: float) -> None:
        # These constructions already model forked spits and transverse bars.
        return None

    @override
    def clearance(self, radii: XY, detail: float) -> float:
        return max(radii[1] * 1.18, detail * 1.8)


@dataclass(frozen=True)
class Foreland(Parallel):
    """A long foreland, sometimes notched between two spits."""

    notch_ruggedness: float = 0.58
    """The ruggedness beyond which it has no notch."""
    notch_chance: float = 0.72
    """How often one on a gentler shore is notched."""

    @override
    def weight(self, g: Setting) -> float:
        near = unit(1 - g.offshore_share * 1.15)
        return (
            g.great * near * (0.55 + 0.65 * (1 - g.cape_curvature)) * (1 - 0.5 * g.volcanic_track)
        )

    @override
    def orient(self, bearing: float, sea: XY | None, roll: Field) -> float:
        return bearing if sea is None else atan2(sea[0], -sea[1]) + 0.09 * (2 * roll.item(9) - 1)

    @override
    def compose(self, f: Frame, warmth: float, rugged: float, roll: Field) -> list[Primitive]:
        notched = rugged < self.notch_ruggedness and roll.item(0) < self.notch_chance
        notch = 0.34 + 0.2 * roll.item(1) if notched else 0.0
        bend = (0.14 + 0.2 * roll.item(2)) * side(roll.item(3))
        return [Primitive(f, "bowed", (bend, side(roll.item(4)), notch))]


@dataclass(frozen=True)
class KeyArc:
    """The bowed line keys stand on, with the draws which lay each one out."""

    frame: Frame
    bow: float
    count: int
    roll: Field

    def course(self, u: float) -> float:
        """Distance off the long axis at a station from -1 to 1 along it."""
        return self.bow * (1 - u * u)

    def slope(self, u: float) -> float:
        return atan2(-2 * self.bow * u, self.frame.radii[0])

    def spacing(self) -> float:
        return self.frame.radii[0] / self.count

    def draws(self, k: int) -> tuple[float, float, float]:
        return self.roll.item(3 + 3 * k), self.roll.item(4 + 3 * k), self.roll.item(5 + 3 * k)

    def turn(self, k: int) -> float:
        return 2 * self.roll.item(33 + k) - 1

    def key(self, along: float, off: float, radii: XY, turn: float) -> Primitive:
        f = self.frame
        x = along * f.radii[0]
        centre = (
            f.centre[0] + x * cos(f.bearing) - off * sin(f.bearing),
            f.centre[1] + x * sin(f.bearing) + off * cos(f.bearing),
        )
        return Primitive(replace(f, centre=centre, radii=radii, bearing=f.bearing + turn))


@dataclass(frozen=True)
class KeyHabit(ABC):
    """What one kind of chain is built from, and how its members sit along the arc."""

    fewest: int
    extra: int
    lead: float
    reach: float

    def lay(self, frame: Frame, bow: float, roll: Field) -> list[Primitive]:
        arc = KeyArc(frame, bow, self.fewest + int(roll.item(2) * self.extra), roll)
        return [self.member(arc, k, (k + self.lead) / arc.count) for k in range(arc.count)]

    def station(self, share: float) -> float:
        return (2 * share - 1) * self.reach

    @abstractmethod
    def member(self, arc: KeyArc, k: int, share: float, /) -> Primitive: ...


@dataclass(frozen=True)
class Bars(KeyHabit):
    """Warm, smooth seas build long ribbons, then bars across the far end of the arc."""

    crossing: float = 0.62

    @override
    def member(self, arc: KeyArc, k: int, share: float, /) -> Primitive:
        a, b, c = arc.draws(k)
        u, (_, ry), step = self.station(share), arc.frame.radii, arc.frame.step
        wide = max(ry * (0.16 + 0.12 * c), step * 1.4)
        if share > self.crossing:
            long = max(ry * (0.42 + 0.3 * b), step * 2)
            turn = arc.slope(u) + pi / 2 + (2 * a - 1) * 0.16
        else:
            long = max(arc.spacing() * (0.72 + 0.4 * b), step * 2.4)
            turn = arc.slope(u) + (2 * a - 1) * 0.08
        return arc.key(u, arc.course(u), (long, wide), turn)


@dataclass(frozen=True)
class Shoals(KeyHabit):
    """Low moraine shoals, scattered off the line and largest at its end."""

    @override
    def member(self, arc: KeyArc, k: int, share: float, /) -> Primitive:
        a, b, c = arc.draws(k)
        u, (_, ry), step = self.station(share), arc.frame.radii, arc.frame.step
        size = ry * (1.15 if k + 2 >= arc.count else 0.55)
        radii = max(size * (0.75 + 0.6 * b), step * 2.2), max(size * (0.45 + 0.37 * c), step * 1.6)
        off = arc.course(u) + (2 * a - 1) * 0.35 * ry
        return arc.key(u, off, radii, arc.turn(k) * 0.45)


@dataclass(frozen=True)
class Peaks(KeyHabit):
    """Drowned summits of a ridge which sinks along the arc."""

    @override
    def member(self, arc: KeyArc, k: int, share: float, /) -> Primitive:
        a, b, c = arc.draws(k)
        u, (_, ry), step = self.station(share), arc.frame.radii, arc.frame.step
        taper = 1.12 - 0.52 * share
        long = max(arc.spacing() * taper * (0.62 + 0.43 * b), step * 2)
        wide = max(ry * 0.48 * taper * (0.65 + 0.45 * c), step * 1.6)
        return arc.key(u, arc.course(u), (long, wide), (2 * a - 1) * 0.25)


BARS = Bars(6, 5, lead=0.45, reach=0.92)
SHOALS = Shoals(3, 3, lead=0.4, reach=0.85)
PEAKS = Peaks(4, 4, lead=0.4, reach=0.88)


@dataclass(frozen=True)
class Keys(Parallel):
    """A bowed line of keys, built as bars, shoals or drowned peaks."""

    bar_warmth: float = 0.52
    """The warmth above which coral builds it as bars."""
    bar_ruggedness: float = 0.62
    """The ruggedness beyond which no bars form."""
    shoal_ruggedness: float = 0.52
    """The ruggedness beyond which its keys are peaks rather than shoals."""

    @override
    def weight(self, g: Setting) -> float:
        cape = unit((g.cape_curvature - 0.18) / 0.82)
        return cape * (0.4 + 0.85 * g.great) * (0.45 + 0.85 * g.warmth + 0.35 * g.ruggedness)

    @override
    def orient(self, bearing: float, sea: XY | None, roll: Field) -> float:
        if sea is None:
            return bearing
        along = atan2(sea[0], -sea[1])
        if cos(bearing - along) < 0:
            along += pi
        return atan2(0.74 * sin(along) + 0.38 * sea[1], 0.74 * cos(along) + 0.38 * sea[0])

    @override
    def compose(self, f: Frame, warmth: float, rugged: float, roll: Field) -> list[Primitive]:
        bow = f.radii[0] * (0.22 + 0.2 * roll.item(0)) * side(roll.item(1))
        return self.habit(warmth, rugged).lay(f, bow, roll)

    def habit(self, warmth: float, rugged: float) -> KeyHabit:
        if warmth > self.bar_warmth and rugged < self.bar_ruggedness:
            return BARS
        return SHOALS if rugged < self.shoal_ruggedness else PEAKS


class Volcanic(Island):
    @override
    def bank(self, f: Frame, warmth: float, rugged: float, draw: float) -> Style:
        return Style(STEPPING_ARC, warmth * (1 - rugged), VOLCANIC_CONE)

    @override
    def weight(self, g: Setting) -> float:
        return (0.12 * g.offshore_share + 0.88 * g.volcanic_track) * (0.35 + 1.15 * g.great)


class Atoll(Island):
    @override
    def bank(self, f: Frame, warmth: float, rugged: float, draw: float) -> Style | None:
        # Below two samples across the narrowest motu, retain V2's breached arcs.
        if 0.16 * f.radii[1] < 2 * f.step:
            return None
        return Style(SINGLE_SKERRIES, max(0.5, warmth), MESA_ATOLL)

    @override
    def weight(self, g: Setting) -> float:
        return (
            unit((g.warmth - 0.55) / 0.45)
            * (0.35 + 0.65 * g.offshore_share)
            * (0.3 + 0.85 * g.great)
            * (1.1 - 0.5 * g.ruggedness)
        )

    @override
    def compose(self, f: Frame, warmth: float, rugged: float, roll: Field) -> list[Primitive]:
        n = 4 + int(4 * roll.item(0))
        start = tau * roll.item(1)
        result: list[Primitive] = []
        for i in range(n):
            mid = start + tau * i / n + 0.16 * (2 * roll.item(2 + 3 * i) - 1)
            span = tau / n * (0.44 + 0.3 * roll.item(3 + 3 * i))
            width = 0.16 + 0.1 * roll.item(4 + 3 * i)
            result.append(Primitive(f, "arc", (mid, span, width)))
        return result


class Outer(Island):
    @override
    def weight(self, g: Setting) -> float:
        return (1 - g.great) * (0.4 + 0.85 * g.ruggedness + 0.35 * g.offshore_share)


ISLANDS: tuple[Island, ...] = (
    Continental(
        key=IslandKind.CONTINENTAL,
        name="Continental shelf island",
        about="A detached crustal block or drowned ridge summit standing out on the continental shelf beyond the mainland surf and skerry belt.",
        elongation=1.72,
        oceanic_margin=False,
        satellite_chain=ChainKind.DROWNED,
    ),
    Foreland(
        key=IslandKind.FORELAND,
        name="Sound-enclosing foreland island",
        about="An elongated shore-parallel moraine or cordilleran island hugging close off a mainland bight to enclose a broad inland sound, with forked tail spits or inner gulf islets and outer barrier bars.",
        elongation=4.85,
        oceanic_margin=False,
        satellite_chain=ChainKind.BARRIER,
        jitter=0.14,
    ),
    Keys(
        key=IslandKind.KEYS,
        name="Peninsula-tip key chain",
        about="A sweeping bowed arc of stepping-stone coral keys, moraine shoal islands, or plunging ridge peaks trailing seaward off a mainland cape or peninsula tip.",
        elongation=3.6,
        oceanic_margin=False,
        satellite_chain=ChainKind.BARRIER,
        jitter=0.24,
    ),
    Volcanic(
        key=IslandKind.VOLCANIC,
        name="Volcanic island",
        about="A steep oceanic or back-arc volcanic island emerging from deep water, flanked by satellite vents along its trend.",
        elongation=1.25,
        oceanic_margin=True,
        satellite_chain=ChainKind.ARC,
    ),
    Atoll(
        key=IslandKind.ATOLL,
        name="Coral reef island",
        about="A low carbonate island or reef-rimmed cay in warm seas, surrounded by a ring of reef motus and passes.",
        elongation=1.85,
        oceanic_margin=True,
        satellite_chain=ChainKind.ATOLL,
    ),
    Outer(
        key=IslandKind.OUTER,
        name="Outer shelf islet",
        about="A solitary offshore rocky islet, outer bank cay, or satellite island flanking a larger offshore island group.",
        elongation=1.52,
        oceanic_margin=False,
        satellite_chain=None,
    ),
)
BY_KEY: dict[str, Island] = {item.key: item for item in ISLANDS}
