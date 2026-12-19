"""Connected, area-budgeted competition between continents on a jittered Voronoi mesh."""

from dataclasses import dataclass, field
from heapq import heappop, heappush
from math import inf, sqrt
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field, Mask, identity, key
from atlas.generation.copperhead.catalogues import forms
from atlas.generation.copperhead.chance import draws, fields
from atlas.generation.copperhead.products.continents import Landmass
from atlas.generation.copperhead.products.origins import Mainland
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, area

from .controls import Controls
from .mesh import Mesh

MIN_BUDGET = 0.5
PASSAGE_REACH = 1.3
FLOOD_FLOOR = -3.0

FREE = -1
SEA = -2
PINNED = -3
DRY = frozenset({FREE})
WET = frozenset({FREE, SEA})


@dataclass
class Front:
    """A continent as it grows, with the sites it has taken and those it wants next."""

    id: UUID
    core: int
    target: float
    radius: float
    body: forms.Body
    score: Field
    cells: list[int] = field(default_factory=list[int])
    queue: list[tuple[float, int]] = field(default_factory=list[tuple[float, int]])

    @property
    def filled(self) -> float:
        return len(self.cells) / self.target

    @property
    def hungry(self) -> bool:
        return len(self.cells) < self.target


@dataclass
class Territory:
    """Who holds each site of the mesh. A site is free, sea, pinned or a front's own."""

    mesh: Mesh
    owners: list[int]

    @classmethod
    def survey(cls, mesh: Mesh, protected: Geometry) -> "Territory":
        owners = np.where(mesh.margin.sea, SEA, FREE)
        if not protected.is_empty:
            kept = protected.buffer(mesh.scale.step)
            owners[geo.intersects_xy(kept, mesh.sites[:, 0], mesh.sites[:, 1])] = PINNED
        return cls(mesh, [owners.item(i) for i in range(owners.size)])

    def basins(self, states: frozenset[int]) -> list[list[int]]:
        """Connected groups of sites in any of these states."""
        rest = {i for i, owner in enumerate(self.owners) if owner in states}
        groups: list[list[int]] = []
        while rest:
            group = [rest.pop()]
            for i in group:
                for j in self.mesh.links[i]:
                    if j in rest:
                        rest.remove(j)
                        group.append(j)
            groups.append(group)
        return groups

    def rival(self, site: int, owner: int) -> bool:
        return self.owners[site] >= 0 and self.owners[site] != owner

    def crowded(self, site: int, owner: int, gap: float) -> bool:
        """An adjacent claim always blocks growth. Check physical separation on fine meshes."""
        links = self.mesh.links
        if any(self.rival(n, owner) for n in links[site]):
            return True
        seen = {site}
        pending = [site]
        for i in pending:
            fresh = [j for j in links[i] if j not in seen]
            seen.update(fresh)
            near = [j for j in fresh if self.mesh.distance(site, j) <= gap]
            if any(self.rival(j, owner) for j in near):
                return True
            pending.extend(near)
        return False

    def outline(self, owner: int, front: Front) -> Landmass | None:
        """The ground of one front's sites, gathered around its core across the seam."""
        mesh, scale = self.mesh, self.mesh.scale
        kept = [j for j in front.cells if self.owners[j] == owner]
        if not kept:
            return None
        pieces = mesh.cells[kept]
        left, bottom, right, top = scale.bounds
        pad = scale.width if scale.cylindrical else 0.0
        if pad:
            core, _ = mesh.at(front.core)
            for move in (-pad, pad):
                turns = np.rint((core - mesh.sites[:, 0][kept]) / pad)
                across = np.equal(pad * turns, move)
                pieces[across] = geo.transform(
                    pieces[across], lambda a, move=move: np.add(a, (move, 0.0))
                )
        frame = geo.box(left - pad, bottom, right + pad, top)
        shape = geo.union_all(pieces, grid_size=mesh.cell * 1e-8).intersection(frame)
        inset = mesh.cell * 0.09
        shape = area(shape.buffer(-2 * inset).buffer(1.65 * inset))
        return None if shape.is_empty else Landmass(front.id, shape, Mainland(form=front.body.plan))

    def outlines(self, fronts: list[Front]) -> list[Landmass]:
        made = (self.outline(i, front) for i, front in enumerate(fronts))
        return [m for m in made if m is not None]


def pole_share(s: Scale, y: float) -> float:
    latitude = s.latitude(y)
    return 0.35 if latitude is None else abs(latitude) / 90


class Siting:
    """Seat continents one at a time, each where the ones before it leave the most room."""

    def __init__(self, territory: Territory, controls: Controls) -> None:
        mesh = territory.mesh
        self.mesh = mesh
        self.controls = controls
        self.fronts: list[Front] = []
        self.ocean = 3 * (1 - controls.land_fraction)
        basins = territory.basins(DRY)
        self.capacity = np.array([len(g) for g in basins], dtype=np.float64)
        self.assigned = np.zeros(len(basins))
        self.basin = np.zeros(len(mesh.sites), dtype=np.int64)
        for i, group in enumerate(basins):
            self.basin[group] = i
        self.claimed = np.zeros(len(mesh.sites))
        self.ground: Mask = np.equal(territory.owners, FREE)
        self.available = self.ground.copy()

    @property
    def full(self) -> bool:
        return not self.available.any()

    def clearance(self, radius: float) -> Field:
        """Room around each site, in combined radii of this body and its nearest neighbour."""
        clearance = np.full(len(self.mesh.sites), 1.5)
        for front in self.fronts:
            near = self.mesh.distances(front.core) / (radius + front.radius)
            clearance = np.minimum(clearance, near)
        return clearance

    def appeal(self, roll: int, target: float, radius: float) -> Field:
        mesh = self.mesh
        taste = mesh.scale.sample(
            mesh.sites, lambda q: fields("core", [roll], q, radius * 0.64, 3).ravel()
        )
        room = np.clip(mesh.margin.room / (0.5 * radius), 0.0, 1.0)
        committed = ((self.assigned + target) / self.capacity)[self.basin]
        crowding = 4 * (self.claimed + committed**2)
        return self.clearance(radius) + self.ocean * room + taste - crowding

    def seat(self, uid: UUID, target: float, share: float) -> None:
        mesh = self.mesh
        radius = sqrt(max(1.0, target)) * mesh.cell
        roll = key(uid, "plan")
        appeal = self.appeal(roll, target, radius)
        core = int(np.argmax(np.where(self.available, appeal, -np.inf)))
        self.assigned[self.basin[core]] += target
        centre = mesh.at(core)
        body = forms.body(
            roll,
            (share, self.controls.fragmentation, pole_share(mesh.scale, centre[1])),
            centre,
            target * mesh.cell**2,
            mesh.growing_room(self.ground),
        )
        self.claimed += np.maximum(0, 2.5 - body.reach) ** 2
        self.ground &= body.reach > PASSAGE_REACH
        self.available[core] = False
        self.available[list(mesh.links[core])] = False
        shallow = 1 - np.clip(mesh.margin.room / radius, 0.0, 1.0)
        value = body.score - self.ocean * shallow**2
        self.fronts.append(Front(uid, core, target, radius, body, value, queue=[(-inf, core)]))


def plan(
    seed: int, territory: Territory, c: Controls, land_area: float, pinned: set[UUID]
) -> list[Front]:
    """Share the land out and seat the largest continents first."""
    budget = land_area / territory.mesh.cell**2
    shares = draws(seed, "continental allocation", c.count + 1).ravel()
    weights: Field = np.exp(shares[1:] * (2.4 + 3.4 * shares.item(0)) * c.size_variation)
    ids = [identity(seed, f"mainland/{i}") for i in range(c.count)]
    choices = [i for i in range(c.count) if ids[i] not in pinned]
    total = sum(weights.item(i) for i in choices)
    siting = Siting(territory, c)
    if budget < MIN_BUDGET:
        return []
    for i in sorted(choices, key=lambda i: -weights.item(i)):
        if siting.full:
            break
        share = weights.item(i) / total
        siting.seat(ids[i], budget * share, share)
    return siting.fronts


@dataclass
class Contest:
    """Grow every front toward its share. The emptiest always takes the next site."""

    territory: Territory
    fronts: list[Front]
    gap: float
    spent: set[int] = field(default_factory=set[int])

    @classmethod
    def between(cls, territory: Territory, fronts: list[Front]) -> "Contest":
        scale = territory.mesh.scale
        gap = min(36000.0, max(4000.0, min(scale.width, scale.height) * 0.0045))
        return cls(territory, fronts, gap)

    def claim(self, i: int, floor: float) -> bool:
        """Take the best site still open to this front, or record that none is good enough."""
        front, owners = self.fronts[i], self.territory.owners
        while front.queue:
            _, site = front.queue[0]
            if owners[site] != FREE or self.territory.crowded(site, i, self.gap):
                heappop(front.queue)
                continue
            if front.cells and front.body.below(site, floor):
                self.spent.add(i)
                return False
            heappop(front.queue)
            self.take(i, site)
            return True
        return False

    def take(self, i: int, site: int) -> None:
        front, owners, mesh = self.fronts[i], self.territory.owners, self.territory.mesh
        owners[site] = i
        front.cells.append(site)
        for b in mesh.links[site]:
            if owners[b] != FREE:
                continue
            touch = sum(owners[j] == i for j in mesh.links[b])
            heappush(front.queue, (-front.score.item(b) - touch * mesh.cell / front.radius, b))

    def compete(self, floor: float) -> None:
        active: list[tuple[float, int]] = []
        for i, front in enumerate(self.fronts):
            if front.queue and i not in self.spent and front.hungry:
                heappush(active, (front.filled, i))
        while active:
            _, i = heappop(active)
            if self.claim(i, floor) and self.fronts[i].hungry:
                heappush(active, (self.fronts[i].filled, i))

    def unplaced(self) -> float:
        """Sites stopped fronts could not fill. Each settles for what it has."""
        left = 0.0
        for i, front in enumerate(self.fronts):
            if front.queue and i not in self.spent:
                continue
            left += max(0.0, front.target - len(front.cells))
            front.target = min(front.target, len(front.cells))
        return left

    def flood(self) -> None:
        """Pass unfilled shares on until all the land is placed or no ground is good enough."""
        floor = -1.5
        while True:
            self.compete(floor)
            # Transfer only the unplaced share, in proportion to original physical area.
            unplaced = self.unplaced()
            if unplaced < 1:
                return
            growing = [f for i, f in enumerate(self.fronts) if f.queue and i not in self.spent]
            if not growing:
                floor -= 0.25
                if floor < FLOOD_FLOOR:
                    return
                self.spent.clear()
                growing = [f for f in self.fronts if f.queue]
            total = sum(f.radius**2 for f in growing)
            if total <= 0:
                return
            for front in growing:
                front.target += unplaced * front.radius**2 / total
