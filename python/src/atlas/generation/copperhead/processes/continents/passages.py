"""Open substantial inland seas along the cheapest unprotected crossing."""

from dataclasses import dataclass
from functools import cached_property
from heapq import heappop, heappush
from math import inf

import numpy as np
from shapely import LineString

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import fields
from atlas.generation.copperhead.spatial import Geometry, union

from .growth import PINNED, SEA, WET, Territory
from .mesh import Mesh

MIN_BASINS = 2
WIDEN_THRESHOLD = 0.1
WATER_COST = 0.05
# An inland sea smaller than this share of the map stays a lake.
MIN_SHARE = 0.005


@dataclass(frozen=True)
class Weakness:
    """Where the rock gives way most easily, and where a passage spreads beyond its course."""

    seed: int
    mesh: Mesh

    @cached_property
    def costs(self) -> dict[tuple[int, int], float]:
        s, sites = self.mesh.scale, self.mesh.sites
        edges = [(i, j) for i, links in enumerate(self.mesh.links) for j in links if j > i]
        start = sites[[i for i, _ in edges], :]
        delta = sites[[j for _, j in edges], :] - start
        if s.cylindrical:
            delta[:, 0] -= s.width * np.rint(delta[:, 0] / s.width)
        middle = start + 0.5 * delta
        raw = s.sample(middle, lambda q: fields("passages", [self.seed], q, 250000.0, 5).ravel())
        weights: Field = np.exp(1.2 * raw)
        return {edge: weights.item(i) for i, edge in enumerate(edges)}

    @cached_property
    def banks(self) -> Field:
        return self.mesh.scale.sample(
            self.mesh.sites,
            lambda q: fields("passage banks", [self.seed], q, 60000.0, 3).ravel(),
        )


@dataclass(frozen=True)
class Crossing:
    """Work from an inland basin toward the ocean, over land or through water."""

    territory: Territory
    weakness: Weakness
    ocean: set[int]

    def cost(self, i: int, j: int) -> float:
        dry = self.territory.owners[j] >= 0
        rate = self.weakness.costs[min(i, j), max(i, j)] if dry else WATER_COST
        return self.territory.mesh.distance(i, j) * rate

    def open_to(self, site: int) -> list[int]:
        links, owners = self.territory.mesh.links, self.territory.owners
        return [j for j in links[site] if owners[j] != PINNED]

    def cheapest(self, basin: list[int]) -> list[int]:
        frontier = [(0.0, i) for i in sorted(basin)]
        distance = dict.fromkeys(basin, 0.0)
        before: dict[int, int] = {}
        while frontier:
            d, i = heappop(frontier)
            if d > distance[i]:
                continue
            if i in self.ocean:
                return walked(before, i)
            for j in self.open_to(i):
                proposal = d + self.cost(i, j)
                if proposal < distance.get(j, inf):
                    before[j] = i
                    distance[j] = proposal
                    heappush(frontier, (proposal, j))
        return []


def walked(before: dict[int, int], site: int) -> list[int]:
    path = [site]
    while path[-1] in before:
        path.append(before[path[-1]])
    return path


def oceans(mesh: Mesh, basins: list[list[int]]) -> set[int]:
    """Every sea reaching the edge of the map, or the largest where none does."""
    s = mesh.scale
    edge = [g for g in basins if any(s.margin(*mesh.at(j)) < 1.5 * mesh.cell for j in g)]
    return {i for group in edge for i in group} or set(basins[0])


def flood_banks(territory: Territory, path: list[int], width: float, banks: Field) -> None:
    mesh, owners = territory.mesh, territory.owners
    for j in path:
        owners[j] = SEA
        near = set(mesh.links[j])
        near.update(v for k in mesh.links[j] for v in mesh.links[k])
        for n in near:
            if owners[n] >= 0 and mesh.distance(j, n) < width and banks.item(n) > WIDEN_THRESHOLD:
                owners[n] = SEA


def passages(territory: Territory, seed: int) -> Geometry:
    mesh = territory.mesh
    span = min(mesh.scale.width, mesh.scale.height)
    width = max(min(24000.0, max(12000.0, span * 0.0025)), 1.05 * mesh.cell)
    half = max(min(14000.0, max(4000.0, span * 0.0014)), 0.3 * mesh.cell)
    weakness = Weakness(seed, mesh)
    cut: list[Geometry] = []
    # A cut may join several seas. Label the water again before spending another crossing.
    while True:
        basins = sorted(territory.basins(WET), key=len, reverse=True)
        if len(basins) < MIN_BASINS:
            break
        ocean = oceans(mesh, basins)
        inland = next((group for group in basins if group[0] not in ocean), list[int]())
        if len(inland) < MIN_SHARE * len(territory.owners):
            break
        path = Crossing(territory, weakness, ocean).cheapest(inland)
        if not path:
            break
        if len(path) > 1:
            cut.append(LineString(mesh.path(path)).buffer(half))
            flood_banks(territory, path, width, weakness.banks)
    return union(cut)
