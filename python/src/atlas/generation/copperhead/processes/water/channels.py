"""Trace the connected, significant parts of the solved network between junctions."""

from collections import Counter
from dataclasses import dataclass
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Indices, Mask, identity
from atlas.generation.copperhead.catalogues.water import Shore, channel
from atlas.generation.copperhead.families.water import LakeSite, Route, Shoreland, Waters
from atlas.generation.copperhead.grid import fronts
from atlas.generation.copperhead.products.continents import Water as Sea
from atlas.generation.copperhead.products.water import Drainage, Lake, River
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.spatial import union
from atlas.generation.copperhead.subjects import Family, Subject

from .balance import Pools
from .routing import Boundary, Ground, Paths


def shoreland(bed: Ground, graph: Drainage, active: Mask, shore: Shore) -> Shoreland:
    """Hold channel contacts and assign each bank to its nearest body of water."""
    shape = bed.marine.shape
    labels = graph.basins
    points = np.nonzero(active)[0]
    incoming = graph.target[points[np.equal(labels[points], 0)]]
    pins = np.zeros_like(active)
    pins[incoming] = True
    pins |= (labels > 0) & np.not_equal(labels, labels[graph.target])
    dry = np.equal(labels, 0)
    nearest = ndi.distance_transform_edt(
        dry.reshape(shape), return_distances=False, return_indices=True
    )
    owner = labels.reshape(shape)[nearest[0], nearest[1]]
    blocked = ~bed.land | bed.inland().reshape(shape)
    if bed.frozen is not None:
        blocked |= bed.frozen
    owner[blocked | ((active | pins) & dry).reshape(shape)] = 0
    return Shoreland(owner, bed.surface.heights, pins.reshape(shape), shore)


def hollows(pools: Pools, paths: Paths) -> dict[int, LakeSite]:
    graph = pools.graph
    depth = graph.depth.ravel()
    wet = np.flatnonzero(depth > 0)
    labels = paths.labels
    order = wet[np.argsort(labels[wet])]
    sites: dict[int, LakeSite] = {}
    for cells in np.split(order, np.flatnonzero(np.diff(labels[order])) + 1):
        if not cells.size:
            continue
        i = labels.item(cells.item(0))
        lip = paths.lips.item(i)
        q = graph.discharge.item(lip)
        sites[i] = LakeSite(
            cells,
            pools.stages.item(i),
            paths.spill.item(lip),
            float(depth[cells].max()),
            pools.incoming.item(i),
            q,
            pools.saline.item(i),
            lip if q > 0 else None,
            paths.held.item(i),
        )
    return sites


def flowing(graph: Drainage, bed: Ground, significant: Mask) -> Mask:
    """Continue a trunk through drier country while it has water."""
    target = graph.target
    land = bed.land.ravel()
    moves = land & np.not_equal(target, np.arange(target.size))
    q = graph.discharge
    active = significant & moves
    for cells in fronts(target, land, moves):
        receiving = target[cells[active[cells]]]
        active[receiving[moves[receiving] & (q[receiving] > 0)]] = True
    return active


def traces(target: Indices, active: Mask, submerged: Mask) -> dict[int, Indices]:
    donors = np.bincount(target[active], minlength=target.size)
    junction = np.not_equal(donors, 1) | submerged
    heads = np.flatnonzero(active & junction)
    result: dict[int, Indices] = {}
    for head in map(int, heads):
        path = [head]
        cell = target.item(head)
        while active[cell] and not junction[cell]:
            path.append(cell)
            cell = target.item(cell)
        path.append(cell)
        result[head] = np.array(path, dtype=np.int64)
    return result


def names(
    seed: int, network: dict[int, Indices], boundary: Boundary, bounds: Bounds
) -> dict[int, UUID]:
    ids: dict[int, UUID] = {}
    used: set[UUID] = set()
    # A child can split a reach at several new junctions. Give each old
    # identity to the piece sharing the most ground with its parent.
    matches: list[tuple[int, int, UUID]] = []
    for head, cells in network.items():
        counts = Counter(boundary.reaches[i] for i in map(int, cells[:-1]) if i in boundary.reaches)
        matches.extend((count, head, uid) for uid, count in counts.items())
    for _, head, uid in sorted(matches, reverse=True):
        if head not in ids and uid not in used:
            ids[head] = uid
            used.add(uid)
    for head, cells in network.items():
        if head not in ids:
            ids[head] = identity(seed, f"river/{bounds}/{head}/{cells.item(-1)}")
    return ids


@dataclass(frozen=True)
class Channels:
    bed: Ground
    graph: Drainage
    lakes: dict[int, Subject[Lake]]
    seas: tuple[Sea, ...]
    boundary: Boundary

    def destination(self, cell: int, ids: dict[int, UUID]) -> tuple[UUID | None, str]:
        if lake := self.lakes.get(self.graph.basins.item(cell)):
            return lake.id, "lake"
        if self.bed.marine.item(cell) or (
            self.bed.enclosed is not None and self.bed.enclosed.item(cell)
        ):
            grid = self.bed.grid
            j, i = divmod(cell, len(grid.x))
            point = geo.Point(grid.x.item(i), grid.y.item(j))
            for sea in self.seas:
                if sea.geometry.covers(point):
                    return sea.id, "ocean" if sea.open else "inland-sea"
            return None, "marine"
        if cell in ids:
            return ids[cell], "river"
        return None, "external" if self.boundary.exits.item(cell) else "closed"

    def reaches(self, waters: Waters, active: Mask) -> Family[River]:
        graph = self.graph
        labels = graph.basins
        submerged = np.isin(labels, list(self.lakes))
        outlets = [s.domain.outlet for s in self.lakes.values() if s.domain.outlet is not None]
        # Lake-internal transfers are for accounting. Only a spilling lake
        # can start another reach, even if the bed rises above a partial pool.
        submerged_only = submerged.copy()
        submerged_only[outlets] = False
        active[submerged_only] = False
        sea = self.bed.inland()
        active[sea & sea[graph.target]] = False
        paths = traces(graph.target, active, submerged | sea)
        ids = names(waters.seed, paths, self.boundary, waters.grid.centres)
        routes: list[Route] = []
        heights = self.bed.elevations + graph.depth.ravel()
        for head, cells in paths.items():
            end = cells.item(-1)
            last = cells.item(-2)
            q = graph.discharge.item(last)
            drop = heights.item(head) - heights.item(end)
            gradient = max(0.0, drop) / ((cells.size - 1) * waters.grid.step)
            river = River(
                channel(gradient, q),
                cells,
                q,
                graph.area.item(last),
                gradient,
                *self.destination(end, ids),
            )
            banks = union(
                self.lakes[i].geometry
                for i in {labels.item(head), labels.item(end)}
                if i in self.lakes
            )
            routes.append(Route(ids[head], river, banks, self.boundary.ends(cells)))
        return waters.rivers(routes)
