"""Coastal basins behind a ridge. Distances are measured from the centre of the gate."""

from collections.abc import Callable
from dataclasses import dataclass
from math import cos, pi, sin

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.shapes import Lobe


@dataclass(frozen=True)
class Gate:
    centre: XY
    inward: float
    ridge: float
    half_width: float
    throat: float
    span: float

    def at(self, along: float, depth: float) -> XY:
        x, y = self.centre
        c, s = cos(self.inward), sin(self.inward)
        return x + depth * c - along * s, y + depth * s + along * c

    def entrance(self, r: Field) -> list[Lobe]:
        return [
            Lobe(
                self.at(0.22 * self.throat * (2 * r.item(i) - 1), self.ridge * (-0.25 + 0.52 * i)),
                (0.46 * self.ridge, self.throat),
                self.inward + 0.14 * (2 * r.item(i + 4) - 1),
                0.22,
            )
            for i in range(4)
        ]


@dataclass(frozen=True)
class Basin:
    water: list[Lobe]
    islands: tuple[Lobe, ...] = ()


def trough(g: Gate, r: Field) -> Basin:
    """Twin lobes along the ridge, a delta arm and a rocky island behind the entrance."""
    north = g.half_width * (1.45 + 0.8 * r.item(0))
    south = g.half_width * (1.15 + 0.8 * r.item(1))
    depth = 1.58 * g.ridge
    tangent = g.inward + pi / 2
    parts: list[Lobe] = []
    for i in range(7):
        t = (i - 3) / 3
        along = t * (north if t >= 0 else south)
        size = g.half_width * (0.72 + 0.36 * abs(cos(pi * t)))
        p = g.at(along, depth + 0.22 * g.ridge * (2 * r.item(i + 2) - 1))
        parts.append(
            Lobe(p, (0.92 * size, 0.72 * size), tangent + 0.18 * (2 * r.item(i + 9) - 1), 0.32)
        )
    parts.append(
        Lobe(
            g.at(north * 0.48, depth + g.half_width * 0.92),
            (0.88 * g.half_width, 0.38 * g.half_width),
            g.inward + 0.25,
            0.30,
        )
    )
    radius = max(g.throat * 0.62, g.span * 0.006)
    isle = Lobe(
        g.at(g.throat * 0.75, g.ridge * 1.38), (radius * 1.35, radius * 0.92), tangent + 0.3, 0.28
    )
    return Basin(parts, (isle,))


def sound(g: Gate, r: Field) -> Basin:
    """Three narrowing arms fan out inland beyond the sill."""
    parts: list[Lobe] = []
    for i in range(3):
        angle = g.inward + (i - 1) * 0.68 + 0.18 * (2 * r.item(i) - 1)
        x, y = g.at(0.0, g.ridge * 1.25)
        step = 0.78 * g.half_width
        for j in range(3):
            x += step * cos(angle)
            y += step * sin(angle)
            parts.append(
                Lobe(
                    (x, y),
                    (0.88 * step, g.half_width * (0.58 - 0.12 * j)),
                    angle + 0.15 * (2 * r.item(3 + 3 * i + j) - 1),
                    0.30,
                )
            )
    return Basin(parts)


def lagoon(g: Gate, r: Field) -> Basin:
    centre = g.at(g.half_width * 0.15 * (2 * r.item(0) - 1), g.ridge * 1.72)
    return Basin(
        [
            Lobe(
                centre,
                (1.65 * g.half_width, 1.22 * g.half_width),
                g.inward + pi / 2 + 0.25 * (2 * r.item(1) - 1),
                0.34,
            )
        ]
    )


BASINS: tuple[Callable[[Gate, Field], Basin], ...] = (trough, sound, lagoon)
