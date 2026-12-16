"""Shelf island habits. Each item selects, orients and composes its own geometry."""

from dataclasses import dataclass, replace
from math import atan2, cos, pi, sin, tau
from typing import override

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.shapes import Frame, Primitive

from .selection import Entry, unit

# One row per outline. Keys use three layout draws, three per bar (up to
# ten bars) and a separate bearing for each of up to five shoals.
OUTLINE_DRAWS = 3 + 3 * 10 + 5


@dataclass(frozen=True)
class Setting:
    key: int
    ruggedness: float
    offshore_share: float
    volcanic_track: float
    warmth: float
    great: float
    cape_curvature: float


@dataclass(frozen=True)
class Island(Entry):
    stands_alone: bool
    landmark: bool
    oceanic_margin: bool
    satellite_chain: str | None
    elongation: float
    offshore_multiples: XY
    jitter: float = 0.45

    def weight(self, g: Setting) -> float:
        raise NotImplementedError

    def clearance(self, radii: XY, detail: float) -> float:
        return max(max(radii) * 1.35, detail * 2.0)

    def orient(self, bearing: float, sea: XY | None, roll: Field) -> float:
        return bearing

    def compose(self, f: Frame, warmth: float, rugged: float, roll: Field) -> list[Primitive]:
        return [Primitive(f)]


class Continental(Island):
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
    def clearance(self, radii: XY, detail: float) -> float:
        return max(radii[1] * 1.18, detail * 1.8)


class Foreland(Parallel):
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
        notch = 0.34 + 0.2 * roll.item(1) if rugged < 0.58 and roll.item(0) < 0.72 else 0.0
        bend = (0.14 + 0.2 * roll.item(2)) * (1 if roll.item(3) < 0.5 else -1)
        return [Primitive(f, "bowed", (bend, 1.0 if roll.item(4) < 0.5 else -1.0, notch))]


class Keys(Parallel):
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
        rx, ry = f.radii
        step = f.step
        bow = rx * (0.22 + 0.2 * roll.item(0)) * (1 if roll.item(1) < 0.5 else -1)
        bars = warmth > 0.52 and rugged < 0.62
        shoals = rugged < 0.52
        n = (
            6 + int(roll.item(2) * 5)
            if bars
            else 3 + int(roll.item(2) * 3)
            if shoals
            else 4 + int(roll.item(2) * 4)
        )
        result: list[Primitive] = []
        for k in range(n):
            a, b, c = (roll.item(3 + 3 * k + i) for i in range(3))
            s = (k + (0.45 if bars else 0.4)) / n
            u = (2 * s - 1) * (0.92 if bars else 0.85 if shoals else 0.88)
            y = bow * (1 - u * u)
            if bars:
                # Long ribbons turn into transverse bars at the far end of the arc.
                cross = s > 0.62
                angle = (
                    f.bearing
                    + atan2(-2 * bow * u, rx)
                    + (pi / 2 if cross else 0)
                    + (2 * a - 1) * (0.16 if cross else 0.08)
                )
                long = (
                    max(ry * (0.42 + 0.3 * b), step * 2)
                    if cross
                    else max(rx / n * (0.72 + 0.4 * b), step * 2.4)
                )
                wide = max(ry * (0.16 + 0.12 * c), step * 1.4)
            elif shoals:
                y += (2 * a - 1) * 0.35 * ry
                size = ry * (1.15 if k + 2 >= n else 0.55)
                long = max(size * (0.75 + 0.6 * b), step * 2.2)
                wide = max(size * (0.45 + 0.37 * c), step * 1.6)
                angle = f.bearing + (2 * roll.item(33 + k) - 1) * 0.45
            else:
                taper = 1.12 - 0.52 * s
                long = max(rx / n * taper * (0.62 + 0.43 * b), step * 2)
                wide = max(ry * 0.48 * taper * (0.65 + 0.45 * c), step * 1.6)
                angle = f.bearing + (2 * a - 1) * 0.25
            x = u * rx
            centre = (
                f.centre[0] + x * cos(f.bearing) - y * sin(f.bearing),
                f.centre[1] + x * sin(f.bearing) + y * cos(f.bearing),
            )
            result.append(Primitive(replace(f, centre=centre, radii=(long, wide), bearing=angle)))
        return result


class Volcanic(Island):
    @override
    def weight(self, g: Setting) -> float:
        return (0.12 * g.offshore_share + 0.88 * g.volcanic_track) * (0.35 + 1.15 * g.great)


class Atoll(Island):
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
        key="continentalIsle",
        name="Continental shelf island",
        about="A detached crustal block or drowned ridge summit standing out on the continental shelf beyond the mainland surf and skerry belt.",
        elongation=1.72,
        landmark=True,
        oceanic_margin=False,
        offshore_multiples=(2.4, 5.0),
        satellite_chain="drowned-archipelago",
        stands_alone=True,
    ),
    Foreland(
        key="soundForelandIsle",
        name="Sound-enclosing foreland island",
        about="An elongated shore-parallel moraine or cordilleran island hugging close off a mainland bight to enclose a broad inland sound, with forked tail spits or inner gulf islets and outer barrier bars.",
        elongation=4.85,
        landmark=True,
        oceanic_margin=False,
        offshore_multiples=(0.28, 0.82),
        satellite_chain="barrier-chain",
        stands_alone=True,
        jitter=0.14,
    ),
    Keys(
        key="peninsulaKeyChain",
        name="Peninsula-tip key chain",
        about="A sweeping bowed arc of stepping-stone coral keys, moraine shoal islands, or plunging ridge peaks trailing seaward off a mainland cape or peninsula tip.",
        elongation=3.6,
        landmark=True,
        oceanic_margin=False,
        offshore_multiples=(0.45, 1.45),
        satellite_chain="barrier-chain",
        stands_alone=True,
        jitter=0.24,
    ),
    Volcanic(
        key="volcanicIsle",
        name="Volcanic island",
        about="A steep oceanic or back-arc volcanic island emerging from deep water, flanked by satellite vents along its trend.",
        elongation=1.25,
        landmark=True,
        oceanic_margin=True,
        offshore_multiples=(3.0, 6.0),
        satellite_chain="volcanic-arc",
        stands_alone=True,
    ),
    Atoll(
        key="coralAtollIsle",
        name="Coral reef island",
        about="A low carbonate island or reef-rimmed cay in warm seas, surrounded by a ring of reef motus and passes.",
        elongation=1.85,
        landmark=True,
        oceanic_margin=True,
        offshore_multiples=(2.8, 5.8),
        satellite_chain="atoll-ring",
        stands_alone=True,
    ),
    Outer(
        key="outerIslet",
        name="Outer shelf islet",
        about="A solitary offshore rocky islet, outer bank cay, or satellite island flanking a larger offshore island group.",
        elongation=1.52,
        landmark=False,
        oceanic_margin=False,
        offshore_multiples=(2.4, 5.0),
        satellite_chain=None,
        stands_alone=True,
    ),
)
BY_KEY = {item.key: item for item in ISLANDS}
