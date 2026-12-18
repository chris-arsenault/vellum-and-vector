"""Short downwind traces for publication and scientific inspection."""

from collections.abc import Iterator
from dataclasses import dataclass
from math import ceil

import numpy as np
from scipy.spatial import cKDTree

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.products.climate import Ocean, Wind
from atlas.generation.copperhead.scale import Bounds

CALM = 1e-6
STEPS = 24
MIN_STEPS = 2


@dataclass(frozen=True)
class Streamline:
    points: Field
    relative_speed: float
    head_m: float


def starts(seed: int, bounds: Bounds, spacing: float, purpose: str) -> Field:
    west, south, east, north = bounds
    width, height = east - west, north - south
    count = ceil(width * height / spacing**2)
    points = draws(seed, purpose, count * 3, 2) * [width, height] + [west, south]
    tree = cKDTree(points)
    keep = np.ones(len(points), dtype=bool)
    for i in range(len(points)):
        if keep[i]:
            keep[np.asarray(tree.query_ball_point(points[i, :], spacing), dtype=int)] = False
            keep[i] = True
    return points[keep][:count]


def streamlines(wind: Wind | Ocean, bounds: Bounds, seed: int) -> Iterator[Streamline]:
    west, south, east, north = bounds
    marine = isinstance(wind, Ocean)
    spacing = (6 if marine else 7) * wind.grid.step
    steps = 30 if marine else STEPS
    start = starts(
        seed,
        bounds,
        spacing,
        "climate.current.streamlines" if marine else "climate.wind.streamlines",
    )
    surface = wind.surface
    typical = max(float(surface.speed.mean()), np.finfo(float).tiny)
    paths = np.empty((steps + 1, len(start), 2))
    paths[0] = start
    active = np.ones(len(start), dtype=bool)
    lengths = np.zeros(len(start), dtype=np.int64)
    total = np.zeros(len(start))
    prior = np.zeros_like(start)
    for j in range(steps):
        flow = wind.sample(paths[j, :, 0], paths[j, :, 1])
        v = np.column_stack((flow.east, flow.north))
        active &= (flow.speed > CALM) & ((v * prior).sum(axis=1) >= 0)
        paths[j + 1] = paths[j] + v * (spacing * 0.1 / np.maximum(flow.speed, CALM))[:, None]
        x, y = paths[j + 1, :, 0], paths[j + 1, :, 1]
        active &= (x >= west) & (x <= east) & (y >= south) & (y <= north)
        if not active.any():
            break
        lengths += active
        total += flow.speed * active
        prior = v
    for i in range(len(start)):
        n = lengths.item(i)
        if n >= MIN_STEPS + int(marine):
            yield Streamline(paths[: n + 1, i], total.item(i) / n / typical, spacing * 0.15)
