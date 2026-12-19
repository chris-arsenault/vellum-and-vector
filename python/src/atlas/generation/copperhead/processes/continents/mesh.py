"""The jittered Voronoi sites continents grow across, and the room around each."""

from dataclasses import dataclass
from functools import cached_property
from math import ceil, sqrt

import numpy as np
import shapely as geo
from shapely import MultiPoint

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask
from atlas.generation.copperhead.catalogues.forms import GrowthMesh
from atlas.generation.copperhead.chance import draws, fields, noise, smooth
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import delaunay

from .controls import Controls


@dataclass(frozen=True)
class Lattice:
    """The even rows and columns each site is jittered from."""

    corner: XY
    columns: int
    dx: float
    dy: float

    @classmethod
    def over(cls, s: Scale) -> "Lattice":
        columns = ceil(s.width / s.step)
        return cls(s.bounds[:2], columns, s.width / columns, s.height / ceil(s.height / s.step))

    @property
    def cell(self) -> float:
        return sqrt(self.dx * self.dy)

    def jittered(self, offsets: Field) -> Field:
        rows = len(offsets) // self.columns
        grid = np.indices((rows, self.columns))[::-1].reshape(2, -1).T
        return (grid + offsets) * [self.dx, self.dy] + [*self.corner]

    def owners(self, points: Field) -> Indices:
        """The site each point came from, also for an image across the longitude seam."""
        index = np.floor((points - [*self.corner]) / [self.dx, self.dy]).astype(np.int64)
        return index[..., 1] * self.columns + index[..., 0] % self.columns


@dataclass(frozen=True)
class Margin:
    """How far each site lies from the edge of the map, and the open water kept there."""

    distance: Field
    inset: Field

    @classmethod
    def around(cls, sites: Field, seed: int, s: Scale, land_fraction: float) -> "Margin":
        left, bottom, right, top = s.bounds
        x, y = sites[:, 0], sites[:, 1]
        distance = np.full(len(sites), s.span)
        if not s.cylindrical:
            distance = np.minimum(x - left, right - x)
        if s.latitudes is None:
            distance = np.minimum(distance, np.minimum(y - bottom, top - y))
        span = min(s.width, s.height)
        ocean = s.sample(sites, lambda q: fields("ocean margin", [seed], q, span * 0.31, 3).ravel())
        inlets = s.sample(sites, lambda q: noise(seed, "inlets", q, smooth(180000.0, 11), s.step))
        inset = span * (0.06 + 0.065 * ocean) * (1 - land_fraction)
        inset += abs(inlets) * 30000 / 0.08
        return cls(distance, inset)

    @property
    def room(self) -> Field:
        return self.distance - self.inset

    @property
    def sea(self) -> Mask:
        return self.distance < 0.3 * self.inset


@dataclass(frozen=True)
class Mesh:
    scale: Scale
    lattice: Lattice
    sites: Field
    links: tuple[tuple[int, ...], ...]
    margin: Margin

    @classmethod
    def cast(cls, seed: int, s: Scale, c: Controls) -> "Mesh":
        lattice = Lattice.over(s)
        count = lattice.columns * ceil(s.height / s.step)
        sites = lattice.jittered(draws(seed, "growth mesh", count, 2) * 0.88 + 0.06)
        margin = Margin.around(sites, seed, s, c.land_fraction)
        return cls(s, lattice, sites, joined(lattice, images(sites, lattice, s)), margin)

    @property
    def cell(self) -> float:
        return self.lattice.cell

    @cached_property
    def cells(self) -> np.typing.NDArray[np.object_]:
        """The ground nearest each site, with seam images after the sites themselves."""
        points = images(self.sites, self.lattice, self.scale)
        return geo.get_parts(geo.voronoi_polygons(points, extend_to=self.scale.frame, ordered=True))

    def at(self, site: int) -> XY:
        return self.sites.item(site, 0), self.sites.item(site, 1)

    def distance(self, a: int, b: int) -> float:
        (ax, ay), (bx, by) = self.at(a), self.at(b)
        x, y = ax - bx, ay - by
        if self.scale.cylindrical:
            x = min(abs(x), self.scale.width - abs(x))
        return sqrt(x * x + y * y)

    def distances(self, site: int) -> Field:
        a, b = self.at(site)
        x, y = abs(self.sites[:, 0] - a), abs(self.sites[:, 1] - b)
        if self.scale.cylindrical:
            x = np.minimum(x, self.scale.width - x)
        return np.hypot(x, y)

    def growing_room(self, ground: Mask) -> GrowthMesh:
        """Ground a skeleton may spread over, and nothing anywhere else."""
        frame = (*self.lattice.corner, self.lattice.dx, self.lattice.dy)
        room = np.where(ground, np.maximum(0, self.margin.room), -1.0)
        return GrowthMesh((frame, self.lattice.columns, self.scale.cylindrical), self.sites, room)

    def path(self, sites: list[int]) -> Field:
        """Consecutive sites as one course, unbroken by the longitude seam."""
        points = self.sites[sites]
        if self.scale.cylindrical:
            points[:, 0] = np.unwrap(points[:, 0], period=self.scale.width)
        return points


def images(sites: Field, lattice: Lattice, s: Scale) -> MultiPoint:
    """The sites, and on a cylinder the few that reach across the seam."""
    if not s.cylindrical:
        return MultiPoint(sites)
    left, _, right, _ = s.bounds
    x, near = sites[:, 0], 3 * lattice.dx
    return MultiPoint(
        np.vstack(
            (sites, sites[x < left + near] + [s.width, 0], sites[x > right - near] - [s.width, 0])
        )
    )


def joined(lattice: Lattice, points: MultiPoint) -> tuple[tuple[int, ...], ...]:
    """Each site's neighbours, leaving out the long edges around the hull."""
    edges = delaunay(points)
    ids = lattice.owners(edges)
    lengths: Field = np.linalg.norm(np.diff(edges, axis=1)[:, 0, :], axis=1)
    links: list[list[int]] = [[] for _ in range(int(ids.max()) + 1)]
    for k in np.flatnonzero(lengths < 3 * max(lattice.dx, lattice.dy)):
        i, j = ids.item(int(k), 0), ids.item(int(k), 1)
        if j not in links[i]:
            links[i].append(j)
            links[j].append(i)
    return tuple(tuple(row) for row in links)
