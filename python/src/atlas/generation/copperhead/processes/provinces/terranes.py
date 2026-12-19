"""Competing growth along curved grain with dyadic refinement at contacts."""

from dataclasses import dataclass
from math import ceil, sqrt

import atlas_native
import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field, buffer, unpack
from atlas.generation.copperhead.chance import draws, fields, noise, smooth
from atlas.generation.copperhead.contacts import carve
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, area, delaunay


@dataclass
class Mesh:
    origin: Field
    step: Field
    sites: Field
    state: Field

    def links(self) -> np.typing.NDArray[np.int64]:
        # Match the exact Delaunay endpoints to their sources by x, then y.
        edges = delaunay(geo.MultiPoint(self.sites))
        order = np.lexsort((self.sites[:, 1], self.sites[:, 0]))
        xy = np.ascontiguousarray(self.sites).view([("x", "f8"), ("y", "f8")]).ravel()
        ends = edges.view(xy.dtype).reshape(-1, 2)
        return order[np.searchsorted(xy, ends, sorter=order)]

    def refine(self, links: np.typing.NDArray[np.int64], jitter: int) -> bool:
        owner = self.state[:, 0]
        contact = np.zeros(len(owner), dtype=bool)
        contact[links[owner[links[:, 0]] != owner[links[:, 1]]]] = True
        if not contact.any() or contact.all():
            return False
        split = contact.copy()
        # Neighbours one level coarser must also split, retaining their labels.
        a, b = links[:, 0], links[:, 1]
        while True:
            before = np.count_nonzero(split)
            split[b[split[a] & (self.step[b, 0] > self.step[a, 0])]] = True
            split[a[split[b] & (self.step[a, 0] > self.step[b, 0])]] = True
            if np.count_nonzero(split) == before:
                break
        half = np.repeat(self.step[split] * 0.5, 4, axis=0)
        offsets = np.tile([[0, 0], [1, 0], [0, 1], [1, 1]], (int(np.count_nonzero(split)), 1))
        origin = np.repeat(self.origin[split], 4, axis=0) + offsets * half
        sites = origin + (0.14 + 0.72 * draws(jitter, "subcells", len(origin), 2)) * half
        self.state[contact, 0] = -1
        self.state = np.vstack((self.state[~split], np.repeat(self.state[split], 4, axis=0)))
        self.origin = np.vstack((self.origin[~split], origin))
        self.step = np.vstack((self.step[~split], half))
        self.sites = np.vstack((self.sites[~split], sites))
        return True


@dataclass(frozen=True)
class Fabric:
    """The grain of the basement and the rough ground that slows growth across it."""

    seed: int
    bearing: float
    span: float

    def strike(self, at: Field) -> Field:
        bend = fields("grain", [self.seed], at, self.span * 0.9, 2).ravel()
        return self.bearing + 1.1 * bend

    def friction(self, at: Field) -> Field:
        return 1.1 * fields("friction", [self.seed], at, self.span * 0.145, 4).ravel()

    def along_and_across(self, a: Field, b: Field) -> Field:
        """The run of each link with the grain and against it."""
        angle = self.strike((a + b) * 0.5)
        dx, dy = b[:, 0] - a[:, 0], b[:, 1] - a[:, 1]
        return np.column_stack(
            (
                dx * np.cos(angle) + dy * np.sin(angle),
                dy * np.cos(angle) - dx * np.sin(angle),
            )
        )


def partition(
    host: Geometry, fabric: Fabric, count: int, scale: Scale
) -> list[tuple[Geometry, float, float]]:
    """Grow blocks against each other until their contacts are as fine as the map."""
    seed = fabric.seed
    x, y, u, v = host.bounds
    h = sqrt((u - x) * (v - y) / 2500)
    cols, rows = ceil((u - x) / h), ceil((v - y) / h)
    size = np.array([(u - x) / cols, (v - y) / rows])
    origin = np.asarray(
        np.indices((rows, cols))[::-1].reshape(2, -1).T * size + [x, y], dtype=np.float64
    )
    sites = origin + (0.1 + 0.8 * draws(seed, "cells", len(origin), 2)) * size
    inside = np.flatnonzero(geo.contains_xy(host, sites[:, 0], sites[:, 1]))
    if not len(inside):
        return [(host, 1.0, fabric.bearing)]
    chosen = disperse(sites, inside, seed, count)
    if len(chosen) == 1:
        return [(host, 1.0, fabric.bearing)]
    state = np.full((len(sites), 2), -1.0)
    state[chosen, 0] = np.arange(len(chosen))
    state[chosen, 1] = 0.0
    mesh = Mesh(origin, np.broadcast_to(size, sites.shape), sites, state)
    ratios = draws(seed, "growth", len(chosen), 2)
    shares = (1 - ratios[:, 0]) ** (-1 / 1.2)
    stretch = 1.2 + 2.4 * ratios[:, 1]
    rates = np.column_stack((1 / stretch, np.ones(len(chosen)))) / np.sqrt(shares[:, None])

    strikes = fabric.strike(sites[chosen])
    current = h
    depth = 0
    while True:
        links = mesh.links()
        a, b = mesh.sites[links[:, 0]], mesh.sites[links[:, 1]]
        mid = (a + b) * 0.5
        cost = fabric.friction(mid)
        if depth:
            cost += np.clip(
                0.45 * noise(seed, "contact", mid, smooth(h * 1.6, 7), current * 1.4) / 0.08,
                -0.9,
                0.9,
            )
        edges = np.column_stack((links, fabric.along_and_across(a, b) * np.exp(cost[:, None])))
        mesh.state = unpack(
            atlas_native.competitive_growth(
                buffer(mesh.state), buffer(edges.astype(np.float64)), buffer(rates)
            ),
            2,
        ).copy()
        if (
            current * 0.5 < scale.detail
            or 2**depth >= scale.resolve_m / scale.detail
            or not mesh.refine(links, seed + depth)
        ):
            break
        depth += 1
        current *= 0.5

    return polygons(host, mesh, current, shares, strikes)


def polygons(
    host: Geometry, mesh: Mesh, current: float, shares: Field, strikes: Field
) -> list[tuple[Geometry, float, float]]:
    cells = geo.get_parts(
        geo.voronoi_polygons(geo.MultiPoint(mesh.sites), extend_to=host.envelope, ordered=True)
    )
    blocks = [geo.coverage_union_all(cells[mesh.state[:, 0] == i]) for i in range(len(shares))]
    # Round each contact, then hand unclaimed remnants back to their original owner.
    rest = host
    reach = current * 0.75
    shapes: list[Geometry] = []
    for g in blocks:
        smooth = (
            g.buffer(reach, quad_segs=3).buffer(-2 * reach, quad_segs=3).buffer(reach, quad_segs=3)
        )
        cut, rest = carve(rest, smooth)
        shapes.append(cut)
    result: list[tuple[Geometry, float, float]] = []
    for i, g in enumerate(blocks):
        cut, rest = carve(rest, g) if i + 1 < len(blocks) else (rest, geo.Polygon())
        shape = area(shapes[i].union(cut))
        if shape.area > 0:
            result.append((shape, shares.item(i) / float(np.sum(shares)), strikes.item(i)))
    return result


def disperse(sites: Field, inside: np.typing.NDArray[np.intp], seed: int, count: int) -> list[int]:
    chosen: list[int] = []
    choices = inside[(draws(seed, "dispersal", count, 6) * len(inside)).astype(int)]
    for j in range(len(choices)):
        picks = choices[j, :]
        if not chosen:
            chosen.append(picks.item(0))
            continue
        delta = sites[picks, None, :] - sites[chosen]
        room = np.sum(delta**2, axis=2).min(axis=1)
        if room.max() > 0:
            chosen.append(picks.item(int(np.argmax(room))))
    return chosen
