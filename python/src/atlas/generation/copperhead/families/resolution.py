"""Shared physical resolution. A population persists even when none of it can yet be placed."""

from dataclasses import dataclass, replace
from math import hypot
from typing import Protocol
from uuid import UUID

from shapely import Point
from shapely.affinity import translate

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.chance import ranked
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry

from .population import Distribution, Member, members


@dataclass(frozen=True)
class Radii:
    extent_m: float
    localize_m: float
    constituent_m: float | None = None


@dataclass(frozen=True)
class Effect:
    reach_m: float
    kind: str
    footprint: Geometry | None = None


@dataclass(frozen=True)
class Anchor:
    host: UUID
    azimuth: float
    radial_share: float


@dataclass(frozen=True)
class Subject[D]:
    id: UUID
    centre: Point
    radii: Radii
    domain: D
    uncertainty_m: float = 0.0
    landmark: bool = False
    pinned: bool = False
    parent: UUID | None = None
    anchor: Anchor | None = None
    body: Geometry | None = None
    decomposed: bool = False
    effects: tuple[Effect, ...] = ()

    def reaches(self, frame: Geometry) -> bool:
        return (self.body is not None and self.body.intersects(frame)) or frame.distance(
            self.centre
        ) <= max(self.radii.extent_m, self.uncertainty_m, *(e.reach_m for e in self.effects))


@dataclass(frozen=True)
class Family[D]:
    distributions: tuple[Distribution, ...] = ()
    subjects: tuple[Subject[D], ...] = ()

    @property
    def resolved(self) -> tuple[Subject[D], ...]:
        return tuple(s for s in self.subjects if s.body is not None)

    @property
    def pending(self) -> tuple[Subject[D], ...]:
        return tuple(s for s in self.subjects if s.body is None)

    def within(self, frame: Geometry, period: float | None = None) -> "Family[D]":
        # Keep whole supports. Recomputing ranks on a clipped carrier changes their identities.
        shifts = (0.0,) if period is None else (0.0, -period, period)
        held: list[Subject[D]] = []
        for s in self.subjects:
            for dx in shifts:
                shifted = (
                    s
                    if not dx
                    else replace(
                        s,
                        centre=Point(s.centre.x + dx, s.centre.y),
                        body=translate(s.body, xoff=dx) if s.body is not None else None,
                    )
                )
                if shifted.reaches(frame):
                    held.append(shifted)
                    break
        supports: list[Distribution] = []
        for d in self.distributions:
            for dx in shifts:
                line = translate(d.support, xoff=dx) if dx else d.support
                if frame.distance(line) <= d.uncertainty_m:
                    supports.append(replace(d, support=line))
        return Family(tuple(supports), tuple(held))


@dataclass(frozen=True)
class Search:
    id: UUID
    at: Point
    within_m: float
    extent_m: float
    bearing: float = 0.0


@dataclass(frozen=True)
class Site:
    point: Point
    weight: float
    bearing: float


@dataclass(frozen=True)
class Articulation[D, G]:
    subject: Subject[D]
    ground: G


class Model[D, G](Protocol):
    def distributions(self) -> list[Distribution]: ...
    def known(self) -> list[Subject[D]]: ...
    def accounted_budget(self, s: Subject[D]) -> float: ...
    def radii(self, magnitude: float) -> Radii: ...
    def sites(self, searches: list[Search]) -> list[list[Site]]: ...
    def localize(self, choices: list[tuple[Member, Site]]) -> list[Subject[D]]: ...
    def search(self, s: Subject[D]) -> Search: ...
    def settle(self, s: Subject[D], site: Site) -> Subject[D]: ...
    def articulate(self, subjects: list[Subject[D]]) -> list[Articulation[D, G]]: ...
    def decompose(self, subjects: list[Subject[D]]) -> list[list[Subject[D]]]: ...
    def effects(self, s: Subject[D]) -> tuple[Effect, ...]: ...
    def footprint(self, s: Subject[D], e: Effect) -> Geometry | None: ...


class Occupied:
    def __init__(self) -> None:
        self.claims: dict[UUID, tuple[float, float, float]] = {}

    def hold(self, uid: UUID, p: Point, extent: float) -> None:
        self.claims[uid] = (p.x, p.y, extent * 0.5)

    def blocked(self, uid: UUID, p: Point, extent: float) -> bool:
        x, y = p.x, p.y
        return any(
            other != uid and hypot(x - u, y - v) < radius + extent * 0.5
            for other, (u, v, radius) in self.claims.items()
        )


def site_orders(
    frame: Geometry, searches: list[Search], groups: list[list[Site]], nearest: bool = False
) -> list[list[Site]]:
    if nearest:
        return [
            sorted(
                (s for s in sites if frame.covers(s.point)),
                key=lambda s, q=q: s.point.distance(q.at),
            )
            for q, sites in zip(searches, groups, strict=True)
        ]
    rows: list[tuple[int, dict[int, tuple[Site, float]]]] = []
    for q, sites in zip(searches, groups, strict=True):
        options: dict[int, tuple[Site, float]] = {}
        for site in sites:
            p = site.point
            if not frame.covers(p):
                continue
            nearness = max(0.0, 1 - (p.distance(q.at) / q.within_m) ** 2)
            options[key(q.id, p.wkb_hex)] = (site, site.weight * nearness)
        rows.append((key(q.id, "site"), options))
    return ranked(0, "settle a place", rows)


def open_distributions[D, G](
    model: Model[D, G], scale: Scale, parent: Family[D], held: dict[UUID, Subject[D]]
) -> list[Distribution]:
    result = list(parent.distributions)
    prior = {d.id for d in result}
    for spec in sorted(model.distributions(), key=lambda s: s.id):
        if spec.id in prior:
            continue
        d = spec.uncovered(parent.distributions)
        if d.budget <= 0:
            continue
        uncertainty = max(scale.resolve_m, d.uncertainty_m)
        claimed = sum(
            model.accounted_budget(s)
            for s in held.values()
            if s.parent is None and d.support.distance(s.centre) <= uncertainty
        )
        result.append(replace(d, uncertainty_m=uncertainty, claimed=min(d.budget, claimed)))
    return result


def localize[D, G](
    model: Model[D, G],
    scale: Scale,
    frame: Geometry,
    distributions: list[Distribution],
    held: dict[UUID, Subject[D]],
    occupied: Occupied,
    existing: set[UUID],
) -> None:
    candidates: list[Member] = []
    searches: list[Search] = []
    for d in distributions:
        for m in members(d):
            size = model.radii(m.magnitude)
            if size.localize_m < scale.resolve_m:
                break
            if m.id in existing or not frame.covers(m.nominal):
                continue
            candidates.append(m)
            searches.append(Search(m.id, m.nominal, d.uncertainty_m, size.extent_m))
    if not searches:
        return
    orders = site_orders(frame, searches, model.sites(searches))
    # Evaluate possible sites in one batch. Admit occurrences in rank order using their
    # actual dimensions, so an ineligible form cannot reserve ground from a later one.
    options = [(m, site) for m, order in zip(candidates, orders, strict=True) for site in order]
    proposed = iter(model.localize(options))
    for m, q, order in zip(candidates, searches, orders, strict=True):
        candidates_here = [next(proposed) for _ in order]
        if m.id in held:
            continue
        for subject in candidates_here:
            if occupied.blocked(q.id, subject.centre, q.extent_m):
                continue
            if subject.radii.localize_m >= scale.resolve_m and not occupied.blocked(
                subject.id, subject.centre, subject.radii.extent_m
            ):
                held[subject.id] = replace(subject, uncertainty_m=scale.detail)
                occupied.hold(subject.id, subject.centre, subject.radii.extent_m)
            break


def settle[D, G](
    model: Model[D, G],
    scale: Scale,
    frame: Geometry,
    held: dict[UUID, Subject[D]],
    occupied: Occupied,
) -> None:
    searches = [
        model.search(s)
        for s in held.values()
        if s.body is None
        and not s.pinned
        and s.uncertainty_m > scale.detail
        and frame.covers(s.centre)
    ]
    nearest = False
    while searches:
        orders = site_orders(frame, searches, model.sites(searches), nearest)
        retry: list[Search] = []
        for q, order in zip(searches, orders, strict=True):
            site = next(
                (site for site in order if not occupied.blocked(q.id, site.point, q.extent_m)), None
            )
            if site:
                held[q.id] = replace(
                    model.settle(held[q.id], site), centre=site.point, uncertainty_m=scale.detail
                )
                occupied.hold(q.id, site.point, q.extent_m)
            elif q.within_m < hypot(scale.width, scale.height):
                retry.append(replace(q, within_m=q.within_m * 2))
        searches = retry
        nearest = True


def resolve[D, G](
    model: Model[D, G],
    scale: Scale,
    frame: Geometry,
    parent: Family[D],
    period: float | None = None,
) -> tuple[Family[D], list[G]]:
    carried = parent.within(frame, period)
    held = {s.id: s for s in carried.subjects}
    existing = {s.id for s in parent.subjects}
    for s in model.known():
        old = held.get(s.id)
        if old is None or (s.pinned and not old.pinned):
            held[s.id] = s
        elif old.body is not None:
            held[s.id] = replace(old, body=s.body)
    existing.update(held)
    occupied = Occupied()
    for s in held.values():
        if frame.covers(s.centre):
            occupied.hold(s.id, s.centre, s.radii.extent_m)
    distributions = open_distributions(model, scale, carried, held)
    localize(model, scale, frame, distributions, held, occupied, existing)
    settle(model, scale, frame, held, occupied)
    ground: list[G] = []
    work: list[UUID] = [s.id for s in held.values() if frame.covers(s.centre)]
    while work:
        ready = [
            held[uid]
            for uid in work
            if held[uid].body is None and held[uid].radii.extent_m >= scale.detail
        ]
        if ready:
            for made in model.articulate(ready):
                held[made.subject.id] = made.subject
                ground.append(made.ground)
        wholes: list[Subject[D]] = []
        for uid in work:
            s = held[uid]
            if (
                not s.decomposed
                and s.radii.constituent_m is not None
                and s.radii.constituent_m >= scale.resolve_m
            ):
                wholes.append(s)
                s = replace(s, decomposed=True)
            effects = tuple(
                replace(e, footprint=model.footprint(s, e)) if e.reach_m >= scale.detail else e
                for e in model.effects(s)
            )
            held[uid] = replace(s, effects=effects)
        work = []
        if wholes:
            for whole, children in zip(wholes, model.decompose(wholes), strict=True):
                for i, child in enumerate(children):
                    uid = identity(whole.id, f"part/{i}")
                    if uid in existing or uid in held:
                        continue
                    held[uid] = replace(child, id=uid, parent=whole.id, uncertainty_m=scale.detail)
                    if frame.covers(child.centre):
                        work.append(uid)
    return Family(tuple(distributions), tuple(held.values())), ground
