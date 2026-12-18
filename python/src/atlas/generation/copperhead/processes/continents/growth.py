"""Connected, area-budgeted competition on a jittered Voronoi mesh."""

from dataclasses import dataclass, field
from heapq import heappop, heappush
from math import ceil, inf, sqrt
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, MultiPoint

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues import forms
from atlas.generation.copperhead.chance import draws, fields, noise
from atlas.generation.copperhead.products.continents import Landmass, Origin
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, area, delaunay, union

from .controls import Controls

MIN_BUDGET = 0.5
PASSAGE_REACH = 1.3
FLOOD_FLOOR = -3.0
MIN_BASINS = 2
WIDEN_THRESHOLD = 0.1


@dataclass
class Mesh:
    scale: Scale
    sites: Field
    columns: int
    dx: float
    dy: float
    links: list[list[int]]
    points: MultiPoint
    room: Field
    owners: list[int]

    cell: float

    def distance(self, a: int, b: int) -> float:
        x = self.sites.item(a, 0) - self.sites.item(b, 0)
        y = self.sites.item(a, 1) - self.sites.item(b, 1)
        if self.scale.cylindrical:
            x = min(abs(x), self.scale.width - abs(x))
        return sqrt(x * x + y * y)


FREE = -1
SEA = -2
PIN = -3


def mesh(seed: int, s: Scale, c: Controls, protected: Geometry) -> Mesh:
    left, bottom, right, top = s.bounds
    cols, rows = ceil(s.width / s.step), ceil(s.height / s.step)
    dx, dy = s.width / cols, s.height / rows
    n = cols * rows
    offsets = draws(seed, "growth mesh", n, 2) * 0.88 + 0.06
    grid = np.indices((rows, cols))[::-1].reshape(2, -1).T
    sites: Field = (grid + offsets) * [dx, dy] + [left, bottom]
    x, y = sites[:, 0], sites[:, 1]
    cloud = sites
    if s.cylindrical:
        cloud = np.vstack(
            (
                sites,
                sites[x < left + 3 * dx] + [s.width, 0],
                sites[x > right - 3 * dx] - [s.width, 0],
            )
        )
    points = MultiPoint(cloud)
    edges = delaunay(points)
    indices = np.floor((edges - [left, bottom]) / [dx, dy]).astype(np.int64)
    ids = indices[:, :, 1] * cols + indices[:, :, 0] % cols
    links: list[list[int]] = [[] for _ in range(n)]
    lengths: Field = np.linalg.norm(np.diff(edges, axis=1)[:, 0, :], axis=1)
    for k in range(len(ids)):
        i, j, length = ids.item(k, 0), ids.item(k, 1), lengths.item(k)
        if length < 3 * max(dx, dy) and j not in links[i]:
            links[i].append(j)
            links[j].append(i)
    span = min(s.width, s.height)
    margin = np.full(n, s.span)
    if not s.cylindrical:
        margin = np.minimum(x - left, right - x)
    if s.latitudes is None:
        margin = np.minimum(margin, np.minimum(y - bottom, top - y))
    inset = (
        span
        * (
            0.06
            + 0.065
            * s.sample(sites, lambda q: fields("ocean margin", [seed], q, span * 0.31, 3).ravel())
        )
        * (1 - c.land_fraction)
    )
    inset += (
        abs(s.sample(sites, lambda q: noise(seed, "inlets", q, 180000.0, s.step, octaves=11)))
        * 30000
        / 0.08
    )
    owners: np.typing.NDArray[np.int64] = np.where(margin < 0.3 * inset, SEA, FREE)
    if not protected.is_empty:
        owners[geo.intersects_xy(protected.buffer(s.step), x, y)] = PIN
    return Mesh(
        s,
        sites,
        cols,
        dx,
        dy,
        links,
        points,
        margin - inset,
        [owners.item(i) for i in range(n)],
        sqrt(dx * dy),
    )


@dataclass
class Front:
    id: UUID
    core: int
    target: float
    radius: float
    body: forms.Body
    score: Field
    cells: list[int] = field(default_factory=list[int])
    queue: list[tuple[float, int]] = field(default_factory=list[tuple[float, int]])


def components(m: Mesh, *, water: bool = False) -> list[list[int]]:
    free = {i for i, v in enumerate(m.owners) if v == FREE or (water and v == SEA)}
    groups: list[list[int]] = []
    while free:
        group = [free.pop()]
        for i in group:
            for j in m.links[i]:
                if j in free:
                    free.remove(j)
                    group.append(j)
        groups.append(group)
    return groups


def plan(seed: int, m: Mesh, c: Controls, budget: float, pins: tuple[Landmass, ...]) -> list[Front]:
    s = m.scale
    left, bottom, _, _ = s.bounds
    shares = draws(seed, "continental allocation", c.count + 1).ravel()
    weights: Field = np.exp(shares[1:] * (2.4 + 3.4 * shares.item(0)) * c.size_variation)
    ids = [identity(seed, f"mainland/{i}") for i in range(c.count)]
    pinned = {p.id for p in pins}
    choices = [i for i in range(c.count) if ids[i] not in pinned]
    total = sum(weights.item(i) for i in choices)
    groups = components(m)
    capacities = np.array([len(g) for g in groups], dtype=np.float64)
    assigned = np.zeros(len(groups))
    group = np.zeros(len(m.sites), dtype=np.int64)
    for i, g in enumerate(groups):
        group[g] = i
    clearance = np.full(len(m.sites), 1.5)
    claimed = np.zeros(len(m.sites))
    available: np.typing.NDArray[np.bool_] = np.equal(m.owners, FREE)
    ground = available.copy()
    fronts: list[Front] = []
    ocean = 3 * (1 - c.land_fraction)
    for i in sorted(choices, key=lambda i: -weights.item(i)):
        if not available.any() or budget < MIN_BUDGET:
            break
        share = weights.item(i) / total
        target = budget * share
        radius = sqrt(max(1.0, target)) * m.cell
        roll = key(ids[i], "plan")
        clearance.fill(1.5)
        for f in fronts:
            x = abs(m.sites[:, 0] - m.sites.item(f.core, 0))
            y = abs(m.sites[:, 1] - m.sites.item(f.core, 1))
            if s.cylindrical:
                x = np.minimum(x, s.width - x)
            clearance = np.minimum(clearance, np.hypot(x, y) / (radius + f.radius))
        room = np.clip(m.room / (0.5 * radius), 0.0, 1.0)
        committed = ((assigned + target) / capacities)[group]
        score = (
            clearance
            + ocean * room
            + s.sample(
                m.sites,
                lambda q, roll=roll, radius=radius: fields(
                    "core", [roll], q, radius * 0.64, 3
                ).ravel(),
            )
            - 4 * (claimed + committed**2)
        )
        core = int(np.argmax(np.where(available, score, -np.inf)))
        assigned[group[core]] += target
        x0, y0 = m.sites.item(core, 0), m.sites.item(core, 1)
        lat = s.latitude(y0)
        body = forms.body(
            roll,
            (share, c.fragmentation, 0.35 if lat is None else abs(lat) / 90),
            (x0, y0),
            target * m.cell**2,
            forms.GrowthMesh(
                ((left, bottom, m.dx, m.dy), m.columns, s.cylindrical),
                m.sites,
                np.where(ground, np.maximum(0, m.room), -1.0),
            ),
        )
        claimed += np.maximum(0, 2.5 - body.reach) ** 2
        ground &= body.reach > PASSAGE_REACH
        available[core] = False
        available[m.links[core]] = False
        value = body.score - ocean * (1 - np.clip(m.room / radius, 0.0, 1.0)) ** 2
        fronts.append(Front(ids[i], core, target, radius, body, value, queue=[(-inf, core)]))
    return fronts


def near_other(m: Mesh, site: int, owner: int, gap: float) -> bool:
    """An adjacent claim always blocks growth. Check physical separation on fine meshes."""
    if any(m.owners[n] >= 0 and m.owners[n] != owner for n in m.links[site]):
        return True
    seen = {site}
    pending = [site]
    for i in pending:
        for j in m.links[i]:
            if j in seen:
                continue
            seen.add(j)
            if m.distance(site, j) <= gap:
                if m.owners[j] >= 0 and m.owners[j] != owner:
                    return True
                pending.append(j)
    return False


def compete(m: Mesh, fronts: list[Front], spent: set[int], gap: float, floor: float) -> None:
    active: list[tuple[float, int]] = []
    for i, f in enumerate(fronts):
        if f.queue and i not in spent and len(f.cells) < f.target:
            heappush(active, (len(f.cells) / f.target, i))
    while active:
        _, i = heappop(active)
        f = fronts[i]
        while f.queue:
            _, a = f.queue[0]
            if m.owners[a] != FREE or near_other(m, a, i, gap):
                heappop(f.queue)
                continue
            if f.cells and f.body.below(a, floor):
                spent.add(i)
                break
            heappop(f.queue)
            m.owners[a] = i
            f.cells.append(a)
            for b in m.links[a]:
                if m.owners[b] == FREE:
                    touch = sum(m.owners[j] == i for j in m.links[b])
                    heappush(f.queue, (-f.score.item(b) - touch * m.cell / f.radius, b))
            if len(f.cells) < f.target:
                heappush(active, (len(f.cells) / f.target, i))
            break


def flood(m: Mesh, fronts: list[Front]) -> None:
    gap = min(36000.0, max(4000.0, min(m.scale.width, m.scale.height) * 0.0045))
    floor = -1.5
    spent: set[int] = set()
    while True:
        compete(m, fronts, spent, gap, floor)
        # Transfer only the unplaced share, in proportion to original physical area.
        unplaced = 0.0
        recipients: list[Front] = []
        for i, f in enumerate(fronts):
            if f.queue and i not in spent:
                recipients.append(f)
            else:
                unplaced += max(0.0, f.target - len(f.cells))
                f.target = min(f.target, len(f.cells))
        if unplaced < 1:
            return
        if not recipients:
            floor -= 0.25
            if floor < FLOOD_FLOOR:
                return
            spent.clear()
            recipients = [f for f in fronts if f.queue]
        total = sum(f.radius**2 for f in recipients)
        if total <= 0:
            return
        for f in recipients:
            f.target += unplaced * f.radius**2 / total


def open_banks(m: Mesh, path: list[int], width: float, widen: Field) -> None:
    for j in path:
        m.owners[j] = SEA
        neighbors = set(m.links[j])
        neighbors.update(v for k in m.links[j] for v in m.links[k])
        for n in neighbors:
            if m.owners[n] >= 0 and m.distance(j, n) < width and widen.item(n) > WIDEN_THRESHOLD:
                m.owners[n] = SEA


def crossing(
    m: Mesh, basin: list[int], ocean: set[int], costs: dict[tuple[int, int], float]
) -> list[int]:
    frontier = [(0.0, i) for i in sorted(basin)]
    distance = dict.fromkeys(basin, 0.0)
    prev: dict[int, int] = {}
    while frontier:
        d, i = heappop(frontier)
        if d > distance[i]:
            continue
        if i in ocean:
            path = [i]
            while i in prev:
                i = prev[i]
                path.append(i)
            return path
        for j in m.links[i]:
            if m.owners[j] == PIN:
                continue
            proposal = d + m.distance(i, j) * (
                costs[min(i, j), max(i, j)] if m.owners[j] >= 0 else 0.05
            )
            if proposal < distance.get(j, inf):
                prev[j] = i
                distance[j] = proposal
                heappush(frontier, (proposal, j))
    return []


def passages(m: Mesh, seed: int) -> Geometry:
    """Open substantial inland seas along the cheapest unprotected crossing."""
    s = m.scale
    span = min(s.width, s.height)
    width = max(min(24000.0, max(12000.0, span * 0.0025)), 1.05 * m.cell)
    half = max(min(14000.0, max(4000.0, span * 0.0014)), 0.3 * m.cell)
    paths: list[Geometry] = []
    costs: dict[tuple[int, int], float] = {}
    widen: Field | None = None
    # A cut may join several seas. Label the water again before spending another crossing.
    while True:
        basins = sorted(components(m, water=True), key=len, reverse=True)
        if len(basins) < MIN_BASINS:
            break
        ocean = {
            i
            for group in basins
            if any(s.margin(m.sites.item(j, 0), m.sites.item(j, 1)) < 1.5 * m.cell for j in group)
            for i in group
        } or set(basins[0])
        basin = next((group for group in basins if group[0] not in ocean), list[int]())
        if len(basin) < 0.005 * len(m.owners):
            break
        if widen is None:
            edges = [(i, j) for i, links in enumerate(m.links) for j in links if j > i]
            start = m.sites[[i for i, _ in edges], :]
            delta = m.sites[[j for _, j in edges], :] - start
            if s.cylindrical:
                delta[:, 0] -= s.width * np.rint(delta[:, 0] / s.width)
            mid = start + 0.5 * delta
            raw = s.sample(mid, lambda q: fields("passages", [seed], q, 250000.0, 5).ravel())
            weights: Field = np.exp(1.2 * raw)
            costs = {edge: weights.item(i) for i, edge in enumerate(edges)}
            widen = s.sample(
                m.sites, lambda q: fields("passage banks", [seed], q, 60000.0, 3).ravel()
            )
        path = crossing(m, basin, ocean, costs)
        if not path:
            break
        if len(path) > 1:
            line = unroll(m.sites[path], m.scale)
            paths.append(LineString(line).buffer(half))
            open_banks(m, path, width, widen)
    return union(paths)


def unroll(points: Field, s: Scale) -> Field:
    result = points.copy()
    if s.cylindrical:
        result[:, 0] = np.unwrap(result[:, 0], period=s.width)
    return result


def outlines(m: Mesh, fronts: list[Front]) -> list[Landmass]:
    cells = geo.get_parts(geo.voronoi_polygons(m.points, extend_to=m.scale.frame, ordered=True))
    result: list[Landmass] = []
    for i, f in enumerate(fronts):
        kept = [j for j in f.cells if m.owners[j] == i]
        if not kept:
            continue
        pieces = cells[kept]
        if m.scale.cylindrical:
            width = m.scale.width
            shift: Field = width * np.rint((m.sites.item(f.core, 0) - m.sites[:, 0][kept]) / width)
            for move in (-width, width):
                which: np.typing.NDArray[np.bool_] = np.equal(shift, move)
                if which.any():
                    pieces[which] = geo.transform(
                        pieces[which], lambda a, move=move: np.add(a, (move, 0.0))
                    )
        left, bottom, right, top = m.scale.bounds
        pad = m.scale.width if m.scale.cylindrical else 0.0
        frame = geo.box(left - pad, bottom, right + pad, top)
        shape = geo.union_all(pieces, grid_size=m.cell * 1e-8).intersection(frame)
        inset = m.cell * 0.09
        shape = area(shape.buffer(-2 * inset).buffer(1.65 * inset))
        if shape.is_empty:
            continue
        result.append(Landmass(f.id, shape, Origin(form=f.body.plan)))
    return result
