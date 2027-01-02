"""Queryable material mosaic and connected tectonic systems."""

from collections.abc import Iterator
from dataclasses import dataclass
from functools import cached_property
from math import cos, sin
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from shapely import LineString
from shapely.ops import linemerge

from atlas.generation.copperhead.arrays import XY, Field, Indices, buffer, identity, key
from atlas.generation.copperhead.catalogues.geography import (
    CRUST_KEYS,
    ROCK_KEYS,
    Block,
    Province,
    Route,
    Samples,
    Trace,
)
from atlas.generation.copperhead.chance import fields
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import (
    BoundaryIndex,
    Geometry,
    coords,
    copies,
    parts,
    union,
)
from atlas.generation.materials.crust import CRUSTS, Bodies, Crust


@dataclass(frozen=True)
class Substrate:
    """Bare rock before any landform, with the province and rock under each cell."""

    surface: Surface
    samples: Samples

    @property
    def rock(self) -> Indices:
        """The kind of rock under each terrain cell."""
        return self.samples.rock.reshape(self.surface.heights.shape)

    @property
    def crust(self) -> Indices:
        return self.samples.crust.reshape(self.surface.heights.shape)

    def sample_rock(self, x: Field, y: Field, *, wraps: bool = False) -> Indices:
        """Sample nearest bedrock catalogue index at `(x, y)`."""
        if self.samples.rock.size != self.surface.heights.size:
            fill = int(self.samples.rock.item(0)) if self.samples.rock.size > 0 else 0
            return np.full(x.shape, fill, dtype=np.int64)
        return self.surface.grid.nearest(self.rock, x, y, wraps=wraps)


@dataclass(frozen=True)
class Edge:
    id: UUID
    start: UUID
    end: UUID
    axis: LineString
    trace: UUID


def edges(paths: tuple[Trace, ...], period: float | None) -> Iterator[Edge]:
    """The same junction on two arms of a system is one node."""

    def node(system: UUID, point: XY) -> UUID:
        x, y = point
        return identity(system, f"{x % period if period else x:.6f}/{y:.6f}")

    for path in paths:
        for line in parts(geo.get_parts(path.geometry)):
            p = coords(line)
            for i in range(1, len(p)):
                a, b = p[i - 1, :], p[i, :]
                u = node(path.domain.system, (a.item(0), a.item(1)))
                v = node(path.domain.system, (b.item(0), b.item(1)))
                yield Edge(identity(path.id, f"{u}/{v}"), u, v, LineString([a, b]), path.id)


@dataclass(frozen=True)
class Structure:
    seed: int
    scale: Scale
    chart: Scale
    provinces: Family[Province]
    systems: Family[Route]
    exterior_break: tuple[Geometry, ...] = ()

    @cached_property
    def shelf_break(self) -> BoundaryIndex:
        """Only a contact between shelf and ocean counts, never the crop edge."""
        shelf = [p.geometry for p in self.blocks if p.domain.crust == Crust.SHELF_SEDIMENT]
        ocean = [p.geometry for p in self.blocks if p.domain.crust == Crust.OCEAN_BASALT]
        if not shelf or not ocean:
            return BoundaryIndex(self.exterior_break)
        # Separately clipped polygons can differ at floating-point precision.
        shared = geo.intersection(
            union(shelf).boundary, union(ocean).boundary, grid_size=self.scale.detail * 1e-8
        )
        edges = linemerge(
            [
                line
                for line in parts(geo.get_parts(shared))
                if isinstance(line, geo.LineString) and not line.is_empty
            ]
        )
        return BoundaryIndex([*copies(edges, self.scale), *self.exterior_break])

    @cached_property
    def blocks(self) -> tuple[Block, ...]:
        return self.provinces.resolved

    @cached_property
    def paths(self) -> tuple[Trace, ...]:
        return self.systems.resolved

    @cached_property
    def edges(self) -> tuple[Edge, ...]:
        return tuple(edges(self.paths, self.chart.width if self.chart.cylindrical else None))

    @cached_property
    def index(self) -> geo.STRtree:
        bodies = [p.geometry for p in self.blocks]
        for g in bodies:
            geo.prepare(g)
        return geo.STRtree(bodies)

    @cached_property
    def network(self) -> tuple[geo.STRtree, Indices, Field]:
        images = [
            (i, g, t.domain.width)
            for i, t in enumerate(self.paths)
            for g in copies(t.geometry, self.scale)
        ]
        return (
            geo.STRtree([g for _, g, _ in images]),
            np.array([i for i, _, _ in images], dtype=np.int64),
            np.array([w for _, _, w in images]),
        )

    def influences(self, points: Field) -> tuple[Indices, Indices, Field]:
        """Sparse point, path and distance columns for traces in physical reach."""
        tree, ids, widths = self.network
        sites = np.asarray(geo.points(wrapped(points, self.scale)))
        hits: Indices = np.asarray(
            tree.query(sites, predicate="dwithin", distance=float(np.max(widths, initial=0.0))),
            dtype=np.int64,
        )
        rows, cols = hits[0, :], hits[1, :]
        distances = np.empty(len(rows))
        lines = parts(tree.geometries)
        order = np.argsort(cols)
        for group in np.split(order, np.flatnonzero(np.diff(cols[order])) + 1):
            if len(group):
                line = lines[cols.item(group.item(0))]
                distances[group] = line.distance(sites[rows[group]])
        keep = distances <= widths[cols]
        return rows[keep], ids[cols[keep]], distances[keep]

    def locate(self, points: Field, *, nearest: bool = False) -> Indices:
        xy = wrapped(points, self.scale)
        if nearest:
            # Provinces tile the chart. An exterior point is closest to the
            # province covering its projection on the frame. Only project
            # the lookup, so the rock layout continues at real coordinates.
            a, b, c, d = self.scale.bounds
            xy = np.clip(xy, (a, b), (c, d))
        sites = np.asarray(geo.points(xy))
        result = np.full(len(points), -1, dtype=np.int64)
        hits = self.index.query(sites)
        keep = geo.covers(self.index.geometries[hits[1]], sites[hits[0]])
        result[hits[0][keep]] = hits[1][keep]
        missing = result < 0
        if nearest and missing.any() and self.blocks:
            result[missing] = self.index.nearest(sites[missing])
        return result

    @cached_property
    def strikes(self) -> Field:
        return np.array([p.domain.strike for p in self.blocks] + [np.nan])

    def grain(self, points: Field) -> Field:
        return self.strikes[self.locate(points, nearest=True)]

    def sample(self, points: Field, *, nearest: bool = False) -> Samples:
        """Rank contiguous groups of sites in each established physical layout."""
        indices = self.locate(points, nearest=nearest)
        crust = np.full(len(points), -1, dtype=np.int64)
        rock = crust.copy()
        q = wrapped(points, self.chart)
        order = np.argsort(indices)
        layouts: list[tuple[int, float, int]] = []
        groups: list[tuple[Indices, Crust]] = []
        for ids in np.split(order, np.flatnonzero(np.diff(indices[order])) + 1):
            if not len(ids) or indices[ids[0]] < 0:
                continue
            block = self.blocks[indices.item(ids.item(0))].domain
            crust[ids] = CRUST_KEYS.index(block.crust)
            layout = CRUSTS[block.crust].arrangement
            source = key(block.layout, f"lithology/{self.seed}")
            if isinstance(layout, Bodies):
                layouts.append((source, layout.bodies.scale_m, len(ids)))
                groups.append((ids, block.crust))
            else:
                repeat = layout.bands.repeat_m
                normal = np.array([-sin(block.bedding), cos(block.bedding)])
                wander = fields("wander", [source], q[ids], repeat * 1.5, 9).ravel()
                rock[ids] = select(block.crust, (q[ids] @ normal / repeat + 0.35 * wander) % 1.0)
        if layouts:
            sites = np.concatenate([q[ids] for ids, _ in groups])
            ranks = np.frombuffer(atlas_native.patch_ranks(buffer(sites), layouts, 9))
            start = 0
            for ids, kind in groups:
                rock[ids] = select(kind, ranks[start : start + len(ids)])
                start += len(ids)
        return Samples(indices, crust, rock, self.strikes[indices])


def wrapped(points: Field, s: Scale) -> Field:
    if not s.cylindrical:
        return points
    q = points.copy()
    q[:, 0] = (q[:, 0] - s.bounds[0]) % s.width + s.bounds[0]
    return q


def select(kind: Crust, ranks: Field) -> Indices:
    intervals = CRUSTS[kind].intervals
    ends = np.array([end for end, _ in intervals[:-1]])
    rock = np.array([ROCK_KEYS.index(k) for _, k in intervals], dtype=np.int64)
    return rock[np.searchsorted(ends, ranks, side="right")]


__all__ = [
    "CRUST_KEYS",
    "ROCK_KEYS",
    "Block",
    "Edge",
    "Indices",
    "Province",
    "Route",
    "Samples",
    "Structure",
    "Trace",
    "edges",
    "select",
    "wrapped",
]
