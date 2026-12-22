"""Even ground of a known kind, for tests of what grows on it."""

from collections.abc import Mapping

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.ecosystems import ALL
from atlas.generation.copperhead.country import Country
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.ecosystems.soil import Ground
from atlas.generation.copperhead.scale import Scale

LOAM = {
    "summer_c": 18.0,
    "winter_c": 3.0,
    "rain_m": 0.8,
    "demand_m": 0.85,
    "contrast": 0.3,
    "seep_m": 0.0,
    "deep": 0.0,
    "wet": 0.0,
    "mantle_m": 1.2,
    "sand": 0.35,
    "bases": 0.55,
    "salt": 0.0,
    "slope": 0.004,
    "porous": 0.3,
    "debris_m": 0.0,
}
FIELDS: tuple[str, ...] = Ground._fields
HOT = {"summer_c": 30.0, "winter_c": 19.0, "demand_m": 1.3}


def ground(cells: int, change: Mapping[str, float | Field]) -> Ground:
    known = {**LOAM, **change}
    return Ground._make(
        np.broadcast_to(np.asarray(known[k], dtype=np.float64), cells).copy() for k in FIELDS
    )


def level(rows: int, cols: int, step: float = 1000.0) -> Country:
    """Flat open land with nothing to slow anyone down."""
    chart = Scale(bounds=(0, 0, cols * step, rows * step), cylindrical=False)
    grid = Grid.cover(chart.bounds, step)
    cells = np.arange(rows * cols, dtype=np.int64)
    return Country(grid, cells, np.ones(cells.size), wraps=False, chart=chart, seed=7)


def even(g: Ground) -> Field:
    return np.ones((ALL.size, g.rain_m.size))


def names(member: Indices) -> list[str]:
    return [ALL.members[i].name for i in map(int, member)]
