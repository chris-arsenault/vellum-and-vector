"""Read the finished map as kinds of country, and measure the travel between them."""

from collections.abc import Callable, Sequence
from dataclasses import dataclass
from functools import cached_property

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import dijkstra

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.catalogues.cultures.land import (
    Access,
    Craft,
    Ground,
    Land,
    Weather,
)
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.country import edges
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.cultures.survey import Survey
from atlas.generation.copperhead.spatial import Geometry

# Country round a home that decides how people live there.
HOME_M = 45_000.0
# Usual distance between one sample of country and the next.
APART_M = 130_000.0
# Cells of the travel network, and cost of a kilometre against an easy one on foot.
STRIDE_M = 36_000.0
SEA, STEEP, ICE, PARCHED = 1.6, 4.0, 6.0, 1.5
# Strength below which a magic is not noticed.
FAINT = 0.02
STEPS = ((0, 1), (1, 0), (1, 1), (1, -1))


def _sanitize(shape: Geometry) -> Geometry:
    """Turn degenerate lines or rings into valid geometries safe for segmentize."""
    if shape.is_empty:
        return shape
    if isinstance(shape, geo.LinearRing):
        shape = geo.LineString(shape.coords)
    elif type(shape) is geo.GeometryCollection:
        return geo.GeometryCollection([_sanitize(part) for part in shape.geoms])
    if not shape.is_valid:
        return geo.make_valid(shape)
    return shape


def touched(grid: Grid, shapes: Sequence[Geometry], strength: list[float] | None = None) -> Field:
    """The strongest line that crosses or area that covers each cell, and nought elsewhere."""
    result = np.zeros((len(grid.y), len(grid.x)))
    if not shapes:
        return result
    cleaned = [_sanitize(s) for s in shapes]
    x, y = grid.points()
    areas = [s for s in cleaned if s.area > 0]
    if areas:
        result[geo.contains_xy(geo.union_all(areas), x, y)] = 1
    fine = geo.segmentize(np.array(cleaned, dtype=object), grid.step)
    points, whose = geo.get_coordinates(fine, return_index=True)
    if not points.size:
        return result
    held = np.ones(len(cleaned)) if strength is None else np.array(strength)
    col = np.rint((points[:, 0] - grid.x[0]) / grid.step).astype(int)
    row = np.rint((points[:, 1] - grid.y[0]) / grid.step).astype(int)
    inside = (row >= 0) & (row < len(grid.y)) & (col >= 0) & (col < len(grid.x))
    np.maximum.at(result, (row[inside], col[inside]), held[whose][inside])
    return result


@dataclass(frozen=True)
class Atlas:
    """Fields of the finished map that decide how people could live."""

    grid: Grid
    wraps: bool
    dry: Mask
    marine: Mask
    heights: Field
    weather: dict[str, Field]
    ground: dict[str, Field]
    access: dict[str, Field]
    magic: dict[Craft, Field]

    @property
    def step_m(self) -> float:
        """Grid cell spacing in metres."""
        return self.grid.step

    def round_home(self, values: Field, over: Mask) -> Field:
        """The mean over the ground of one kind within a day or two of each cell."""
        width = max(1, round(2 * HOME_M / self.grid.step) + 1)
        mode = edges(wraps=self.wraps)
        there = ndi.uniform_filter(over.astype(float), width, mode=mode)
        total = ndi.uniform_filter(np.where(over, values, 0.0), width, mode=mode)
        return total / np.maximum(there, 1e-9)

    def most(self, values: Field) -> Field:
        width = max(1, round(2 * HOME_M / self.grid.step) + 1)
        return np.asarray(ndi.maximum_filter(values, width, mode=edges(wraps=self.wraps)))

    @cached_property
    def relief(self) -> Field:
        mean = self.round_home(self.heights, self.dry)
        square = self.round_home(self.heights**2, self.dry)
        return 2 * np.sqrt(np.maximum(0.0, square - mean**2))

    def samples(self, seed: int) -> Indices:
        """Cells people could live on, drawn evenly by area."""
        odds = -np.expm1(-((self.grid.step / APART_M) ** 2))
        warm = self.weather["warmth_c"] + self.weather["season_c"] / 2 > 0
        rolls = draws(seed, "cultures.survey", self.dry.size).reshape(self.dry.shape)
        found = np.flatnonzero(self.dry & warm & (rolls < odds))
        return found if found.size else np.flatnonzero(self.dry)[:1]

    def lands(self, cells: Indices) -> tuple[Land, ...]:
        def read(fields: dict[str, Field], how: Callable[[Field], Field]) -> dict[str, list[float]]:
            return {k: how(v).ravel()[cells].tolist() for k, v in fields.items()}

        def mean(v: Field) -> Field:
            return self.round_home(v, self.dry)

        weather, access = read(self.weather, mean), read(self.access, self.most)
        ground = read({**self.ground, "height_m": self.heights}, mean)
        ground["relief_m"] = self.relief.ravel()[cells].tolist()
        # One good lode is enough to dig, however poor the ground round it.
        ground["metal"] = self.most(self.ground["metal"]).ravel()[cells].tolist()
        magic = {c: self.most(v).ravel()[cells].tolist() for c, v in self.magic.items()}
        return tuple(
            Land(
                Weather(**{k: v[i] for k, v in weather.items()}),
                Ground(**{k: v[i] for k, v in ground.items()}),
                Access(**{k: v[i] for k, v in access.items()}),
                tuple((c, v[i]) for c, v in magic.items() if v[i] > FAINT),
            )
            for i in range(cells.size)
        )

    def survey(self, seed: int) -> Survey:
        cells = self.samples(seed)
        row, col = np.divmod(cells, len(self.grid.x))
        points = np.column_stack((self.grid.x[col], self.grid.y[row]))
        area = float(self.dry.sum()) * (self.grid.step / 1000) ** 2
        return Survey(self.lands(cells), self.network.between(row, col), points, area)

    @cached_property
    def network(self) -> "Network":
        stride = max(1, round(STRIDE_M / self.grid.step))
        steep = np.tanh(self.relief / 500)
        cost = 1 + STEEP * steep**2 + PARCHED * self.weather["aridity"] ** 2
        cost = np.where(self.dry, cost, ICE)
        cost = np.where(self.marine, SEA, cost)
        coarse = ndi.uniform_filter(cost, stride, mode=edges(wraps=self.wraps))
        rows, cols = (len(range(stride // 2, n, stride)) for n in cost.shape)
        return Network(
            coarse[stride // 2 :: stride, stride // 2 :: stride][:rows, :cols],
            stride,
            stride * self.grid.step / 1000,
            self.wraps,
        )


@dataclass(frozen=True)
class Network:
    """Journeys over a coarse grid. Water is slow, and ranges and deserts are slower."""

    cost: Field
    stride: int
    step_km: float
    wraps: bool

    @cached_property
    def roads(self) -> tuple[Field, Indices, Indices]:
        """What each step costs, and the two cells it joins."""
        rows, cols = self.cost.shape
        index = np.arange(self.cost.size).reshape(self.cost.shape)
        starts: list[Indices] = []
        ends: list[Indices] = []
        costs: list[Field] = []
        for dy, dx in STEPS:
            y, x = np.mgrid[: rows - dy, :cols]
            to = x + dx
            inside = np.full(x.shape, self.wraps) | ((to >= 0) & (to < cols))
            y, x, to = y[inside], x[inside], to[inside] % cols
            starts.append(index[y, x])
            ends.append(index[y + dy, to])
            mean = 0.5 * (self.cost[y, x] + self.cost[y + dy, to])
            costs.append(mean * self.step_km * np.hypot(dy, dx))
        return np.concatenate(costs), np.concatenate(starts), np.concatenate(ends)

    def between(self, row: Indices, col: Indices) -> Field:
        rows, cols = self.cost.shape
        down = np.minimum(row // self.stride, rows - 1)
        at: Indices = down * cols + np.minimum(col // self.stride, cols - 1)
        if at.size == 0:
            return np.zeros((0, 0), dtype=np.float64)
        costs, starts, ends = self.roads
        graph = coo_matrix((costs, (starts, ends)), shape=(rows * cols, rows * cols))
        roads = graph.tocsr()
        return np.asarray(dijkstra(roads, directed=False, indices=at)[:, at], dtype=np.float64)
