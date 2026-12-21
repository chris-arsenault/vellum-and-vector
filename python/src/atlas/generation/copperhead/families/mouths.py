"""Full terminal layouts are made before cropping or allocating flow across a rim."""

from dataclasses import dataclass, replace
from math import pow as power_of
from uuid import UUID

import numpy as np
import shapely as geo
from shapely.affinity import translate

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues.mouths import Delivery
from atlas.generation.copperhead.chance import Spectrum, Stream, noise
from atlas.generation.copperhead.products.shores import Arm, Mouth
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Family, Subject

from .resolution import View


@dataclass(frozen=True)
class Fan:
    uid: UUID
    origin: Field
    axis: Field
    delivery: Delivery
    depth: float
    hardness: float

    @property
    def basis(self) -> Field:
        a, b = self.axis.item(0), self.axis.item(1)
        return np.array([[b, -a], [a, b]])

    def local(self, x: Field, y: Field) -> tuple[Field, Field]:
        u, v = x - self.origin.item(0), y - self.origin.item(1)
        a, b = self.axis.item(0), self.axis.item(1)
        return b * u - a * v, a * u + b * v

    def bend(self, name: str, points: Field, strength: float) -> Field:
        span = self.delivery.reach
        line = geo.segmentize(geo.LineString(points), span / 80)
        xy = geo.get_coordinates(line)
        along = np.arange(len(xy)) / (len(xy) - 1)
        grain = noise(key(self.uid, name), "delta bend", xy, Spectrum(0.45 * span), span / 80)
        gradient: Field = np.gradient(xy, axis=0)
        dx, dy = gradient[:, 0], gradient[:, 1]
        amount = grain * strength * span * 0.19 * np.sin(np.pi * along) ** 2 / np.hypot(dx, dy)
        return xy + np.column_stack((-dy * amount, dx * amount))

    def layout(self) -> tuple[Arm, ...]:
        load = self.delivery
        rng = Stream(key(self.uid, "river mouth junctions"))
        heading = rng.uniform(-0.31, 0.31) + 0.47 * load.drift
        length = load.reach * (1.16 + 0.42 * load.branching)
        main = self.bend(
            "trunk", length * np.array([[0.0, 0.0], [heading * 0.32, 0.48], [heading, 1.0]]), 0.78
        )
        lines = load.divide(main, (0, heading), rng, lambda _: self.hardness, self.bend)
        arms: list[Arm] = []
        for i, (points, share) in enumerate(lines):
            xy = self.origin + points @ self.basis
            q: Field = np.full(len(points), share, dtype=float)
            starts = [0, *map(int, 1 + np.flatnonzero(np.diff(q)))]
            for j, (a, b) in enumerate(zip(starts, [*starts[1:], len(q) - 1], strict=True)):
                if a == b:
                    continue
                part = q.item(a)
                arms.append(
                    Arm(
                        identity(self.uid, f"pass/{i}/{j}"),
                        geo.LineString(xy[a : b + 1]),
                        part,
                        load.width * power_of(part, 0.45),
                        self.depth * power_of(part, 0.34),
                        b == len(q) - 1,
                    )
                )
        return tuple(arms)


def inherited(parent: Family[Mouth], view: View) -> list[Subject[Mouth]]:
    """Translate the whole directed layout with its carrier across longitude."""
    result: list[Subject[Mouth]] = []
    for s in parent.within(view.frame, view.period).resolved:
        m = s.domain
        dx = s.centre.x - geo.Point(m.approach.coords[-1]).x
        if dx:

            def move(g: Geometry, offset: float = dx) -> Geometry:
                return translate(g, xoff=offset)

            arms = tuple(
                replace(a, line=geo.LineString(geo.get_coordinates(move(a.line)))) for a in m.arms
            )
            relief = m.relief
            if relief:
                grid = relief.grid
                relief = replace(relief, grid=replace(grid, x=grid.x + dx))
            m = replace(
                m,
                relief=relief,
                arms=arms,
                approach=geo.LineString(geo.get_coordinates(move(m.approach))),
                gain=move(m.gain),
                loss=move(m.loss),
            )
        result.append(replace(s, domain=m))
    return result
