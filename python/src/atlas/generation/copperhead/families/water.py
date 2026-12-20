"""Resolve connected water bodies. Keep junctions, shore crossings and outlets fixed."""

from dataclasses import dataclass, field, replace
from math import ceil, sqrt
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask, identity, key
from atlas.generation.copperhead.catalogues.water import LakeForm, RiverForm, Shore, hollow
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.water import Lake, River
from atlas.generation.copperhead.spatial import Geometry, area
from atlas.generation.copperhead.subjects import Family, Radii, Subject

from .resolution import View, resolve


def family[D](view: View, subjects: list[Subject[D]]) -> Family[D]:
    # Known subjects already carry the identities of the parent courses and basins
    # they occupy. A dry hollow or abandoned reach must not carry a stale shape.
    result: tuple[Family[D], list[object]] = resolve(view, Family[D](), known=tuple(subjects))
    return result[0]


def course(
    line: Field, form: RiverForm, step: float, seed: int, strength: float = 1.0
) -> geo.LineString:
    """Round grid corners and displace the normal, tapering at both anchors."""
    if strength == 0:
        return geo.LineString(line)
    samples = geo.segmentize(geo.LineString(line), step / 10)
    xy = geo.get_coordinates(samples)
    smooth = ndi.gaussian_filter1d(xy, 4, axis=0, mode="nearest")
    tangent = np.gradient(smooth, axis=0)
    length = np.hypot(tangent[:, 0], tangent[:, 1])
    normal = np.column_stack((-tangent[:, 1], tangent[:, 0])) / np.maximum(
        length[:, None], np.finfo(float).eps
    )
    along: Field = np.cumsum(length)
    taper = strength * np.tanh(np.minimum(along - along.item(0), along.item(-1) - along) / step)
    offset = form.bends(seed, smooth, step) * taper
    centre = xy + (smooth - xy) * taper[:, None]
    # At tight turns reduce the envelope until bends no longer cross.
    while np.max(np.abs(offset)) > np.finfo(float).eps * step:
        result = geo.LineString(centre + normal * offset[:, None])
        if result.is_simple:
            return result
        offset *= 0.5
    return geo.LineString(line)


@dataclass(frozen=True)
class Banks:
    """Local ground and connection constraints around one shoreline."""

    radius: float
    relief: Field
    fixed: Mask
    blocked: Mask

    def relax(self, mask: Field, bays: Field) -> Field:
        # Diffuse the footprint, then recover an equal-area contour. Nearby
        # lobes attract one another and unsupported tips retreat into the core.
        spread = ndi.gaussian_filter(mask, self.radius, mode="constant")
        score = spread * np.exp(bays - self.relief**2)
        score[self.blocked] = 0
        score[self.fixed] = 1 + score.max()
        n = int(mask.sum())
        ranked = np.partition(score.ravel(), (-n - 1, -n))
        level = (ranked.item(-n - 1) + ranked.item(-n)) / 2
        slope = np.linalg.norm(np.asarray(np.gradient(score), dtype=np.float64), axis=0)
        # Convert the field to distances in cells so that noise has the
        # same physical meaning on steep and soft shores.
        margin: Field = (score - level) / np.hypot(slope, level / (1 + self.radius))
        # Restore the original narrow neck wherever the contour would split
        # one connected arm into isolated pieces, including pinned inlets.
        core = margin > 0
        pieces, count = ndi.label(core, structure=np.ones((3, 3)))
        if count > 1:
            old, _ = ndi.label(mask, structure=np.ones((3, 3)))
            links = np.unique(np.stack((old[core], pieces[core])), axis=1)
            split = np.flatnonzero(np.bincount(links[0, :]) > 1)
            bridge = np.isin(old, split[split > 0])
            margin[bridge] = np.maximum(margin[bridge], 0.38)
        margin[self.fixed] = 0.5
        margin[self.blocked] = -0.5
        return 0.5 + np.clip(margin, -0.5, 0.5)


@dataclass(frozen=True)
class Shoreland:
    owner: Indices
    heights: Field
    pins: Mask
    shore: Shore

    def banks(self, site: "LakeSite", grid: Grid, label: int) -> Banks:
        radius = self.shore.radius(site.cells, grid.step)
        rows, cols = np.divmod(site.cells, len(grid.x))
        pad = 1 + ceil(radius * 2)
        left, bottom = min(map(int, cols)) - pad, min(map(int, rows)) - pad
        y = np.arange(bottom, max(map(int, rows)) + pad + 1, dtype=np.int64)[:, None]
        x = np.arange(left, max(map(int, cols)) + pad + 1, dtype=np.int64)[None, :]
        height, width = len(grid.y), len(grid.x)
        outside = (y < 0) | (y >= height) | (x < 0) | (x >= width)
        index = (np.clip(y, 0, height - 1), np.clip(x, 0, width - 1))
        blocked = outside | np.not_equal(self.owner[index], label)
        lift = np.maximum(0, self.heights[index] - site.stage)
        relief = lift / (grid.step * 0.003 + site.depth * 0.8)
        return Banks(radius, relief, self.pins[index] & ~blocked, blocked)


def shore(
    grid: Grid, cells: Indices, form: LakeForm, seed: int, banks: Banks | None = None
) -> Geometry:
    """Resolve one waterline, then articulate its edge with the form's seeded noise."""
    rows, cols = np.divmod(cells, len(grid.x))
    radius = banks.radius if banks else 0.0
    pad = 1 + ceil(2 * radius)
    left, bottom = min(map(int, cols)) - pad, min(map(int, rows)) - pad
    nx, ny = max(map(int, cols)) - left + pad + 1, max(map(int, rows)) - bottom + pad + 1
    mask = np.zeros((ny, nx))
    mask[rows - bottom, cols - left] = 1
    step = grid.step
    if banks:
        # Broad bays belong to the footprint, so they participate in the
        # same area, ridge and river constraints as the rest of the shore.
        x, y = np.meshgrid(np.arange(nx, dtype=float) + left, np.arange(ny, dtype=float) + bottom)
        samples: Field = np.column_stack(
            (grid.x.item(0) + x.ravel() * step, grid.y.item(0) + y.ravel() * step)
        )
        span = step * (1 + 2 * radius)
        bays = form.shore(seed, samples, span).reshape(mask.shape) / span
        mask = banks.relax(mask, bays)
    x = np.linspace(0, nx - 1, 8 * (nx - 1) + 1)
    y = np.linspace(0, ny - 1, 8 * (ny - 1) + 1)
    sub = Grid(grid.x.item(0) + (x + left) * step, grid.y.item(0) + (y + bottom) * step, step / 8)
    u, v = np.meshgrid(x, y)
    coverage = ndi.map_coordinates(mask, [v, u], order=3, mode="nearest")
    detail = 1 / sqrt(1 + radius)
    near = np.abs(coverage - 0.5) < form.relief * detail
    j, i = np.nonzero(near)
    points = np.column_stack((sub.x[i], sub.y[j]))
    coverage[near] += detail * form.shore(seed, points, step) / step
    return area(sub.above(coverage, 0.5))


@dataclass(frozen=True)
class LakeSite:
    cells: Indices
    stage: float
    sill: float
    depth: float
    inflow: float
    outflow: float
    saline: bool
    outlet: int | None
    external: bool

    def form(self, grid: Grid) -> LakeForm:
        return hollow(self.depth, grid.step * sqrt(self.cells.size))


@dataclass(frozen=True)
class Route:
    uid: UUID
    river: River
    shores: Geometry
    crossing: tuple[bool, bool]
    pin: geo.LineString | None = None


@dataclass(frozen=True)
class Waters:
    seed: int
    view: View
    grid: Grid
    land: Shoreland
    anchors: dict[int, XY] = field(default_factory=dict[int, XY])
    protected: Field | None = None

    def origin(self, river: River) -> tuple[int, geo.Point]:
        cell = river.cells.item(0)
        if anchor := self.anchors.get(cell):
            return cell, geo.Point(anchor)
        row, col = divmod(cell, len(self.grid.x))
        return cell, geo.Point(self.grid.x.item(col), self.grid.y.item(row))

    def lakes(self, sites: dict[int, LakeSite], parent: Family[Lake]) -> Family[Lake]:
        carried = parent.within(self.view.frame, self.view.period).resolved
        original = {s.id: s.domain for s in carried}
        index = geo.STRtree([s.geometry for s in carried])
        claimed: set[UUID] = set()
        result: list[Subject[Lake]] = []
        for label, site in sorted(sites.items(), key=lambda pair: -pair[1].cells.size):
            form = site.form(self.grid)
            uid = identity(self.seed, f"lake/{self.grid.centres}/{site.cells.item(0)}")
            banks = self.land.banks(site, self.grid, label)
            body = shore(self.grid, site.cells, form, key(uid, "banks"), banks)
            overlap, prior = max(
                (
                    (body.intersection(carried[i].geometry).area, carried[i].id)
                    for i in map(int, index.query(body))
                    if carried[i].id not in claimed
                ),
                default=(0.0, None),
            )
            if prior is not None and overlap > 0:
                uid = prior
                claimed.add(uid)
            lake = Lake(
                label,
                form,
                site.stage,
                site.sill,
                site.depth,
                site.inflow,
                site.outflow,
                site.saline,
                site.outlet,
            )
            if site.external and uid in original:
                # The child sees a piece of a single body. Its missing spillway
                # cannot make a fresh lake saline or change its whole-lake flux.
                lake = replace(
                    original[uid],
                    basin=label,
                    stage_m=site.stage,
                    depth_m=site.depth,
                    outlet=None,
                    form=form,
                )
            span = sqrt(body.area)
            result.append(
                Subject(uid, body.representative_point(), Radii(body.length, span), lake, body=body)
            )
        return family(self.view, result)

    def bank_point(self, points: Field, i: int) -> Field:
        """Extend a crossing to the nearest open side of the frame."""
        x, y = points.item(i, 0), points.item(i, 1)
        a, b, c, d = self.view.scale.bounds
        candidates = [(x, b), (x, d)]
        if not self.view.scale.cylindrical:
            candidates.extend(((a, y), (c, y)))
        return np.asarray(min(candidates, key=lambda p: abs(p[0] - x) + abs(p[1] - y)))

    def rivers(self, routes: list[Route]) -> Family[River]:
        if not routes:
            return Family[River]()
        reaches = [self.river(r, 1.0) for r in routes]
        # Preserve junctions from the drainage graph. Only pull bends back
        # where the displacement created a crossing with another channel.
        for strength in (0.5, 0.25, 0.0):
            lines = [r.geometry for r in reaches]
            hits: Indices = np.asarray(
                geo.STRtree(lines).query(lines, predicate="crosses"), dtype=np.int64
            )
            if not hits.size:
                break
            for i in map(int, np.unique(hits)):
                reaches[i] = self.river(routes[i], strength)
        return family(self.view, [r for r in reaches if not r.geometry.is_empty])

    def river(self, route: Route, strength: float) -> Subject[River]:
        uid, river, shores = route.uid, route.river, route.shores
        if route.pin is not None:
            line = route.pin
            return Subject(
                uid,
                line.representative_point(),
                Radii(line.length, line.length),
                river,
                pinned=True,
                body=line,
            )
        grid = self.grid
        rows, cols = np.divmod(river.cells, len(grid.x))
        x = grid.x[cols]
        if self.view.scale.cylindrical:
            x = np.unwrap(x, period=self.view.scale.width)
        xy: Field = np.column_stack((x, grid.y[rows]))
        enters, leaves = route.crossing
        if enters:
            xy[0] = self.bank_point(xy, 0)
        if leaves:
            xy[-1] = self.bank_point(xy, -1)
        for i in (0, -1):
            if anchor := self.anchors.get(river.cells.item(i)):
                xy[i] = anchor
        # Once the channel resolves, its forming width controls bend length.
        width, _ = river.dimensions
        span = max(grid.step, 6 * width)
        line = course(xy, river.form, span, key(uid, "bends"), strength)
        if self.protected is not None:
            points = geo.get_coordinates(line)
            x, y = points[:, 0], points[:, 1]
            occupied = grid.nearest(self.protected, x, y, wraps=self.view.scale.cylindrical)
            if np.any(occupied):
                line = geo.LineString(xy)
        path: Geometry = line if shores.is_empty else line.difference(shores)
        span = max(line.length, sqrt(river.area_m2))
        return Subject(uid, line.representative_point(), Radii(line.length, span), river, body=path)
