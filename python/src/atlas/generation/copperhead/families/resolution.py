"""Shared physical resolution. A population persists even when none of it can yet be placed."""

from collections.abc import Callable, Iterator
from dataclasses import dataclass, replace
from math import hypot, sqrt
from typing import Protocol
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import Point
from shapely.affinity import translate

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.chance import keyed, ranked
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, union

from .population import Distribution, Member


@dataclass(frozen=True)
class Radii:
    extent_m: float
    localize_m: float
    constituent_m: float | None = None
    # How far a yet-unresolved part can extend beyond the host.
    flank_m: float = 0.0


@dataclass(frozen=True)
class Effect:
    reach_m: float
    kind: str
    footprint: Geometry | None = None
    from_body: bool = False


@dataclass(frozen=True)
class Subject[D]:
    id: UUID
    centre: Point
    radii: Radii
    domain: D
    uncertainty_m: float = 0.0
    pinned: bool = False
    parent: UUID | None = None
    body: Geometry | None = None
    decomposed: bool = False
    effects: tuple[Effect, ...] = ()

    @property
    def geometry(self) -> Geometry:
        if self.body is None:
            raise ValueError("Unrealized subject")
        return self.body

    def body_reaches(self, frame: Geometry) -> bool:
        if self.body is not None:
            return self.body.intersects(frame) or frame.covers(self.centre)
        # A narrow body can cross the frame along its long axis before it has an outline.
        span = max(self.radii.extent_m, self.radii.localize_m)
        return frame.distance(self.centre) <= self.uncertainty_m + span / 2

    def parts_reach(self, frame: Geometry) -> bool:
        return (
            self.body is not None
            and not self.decomposed
            and self.radii.flank_m > 0
            and self.body.distance(frame) <= self.radii.flank_m
        )

    def reaches(self, frame: Geometry) -> bool:
        return (
            self.body_reaches(frame)
            or self.parts_reach(frame)
            or any(
                e.footprint.intersects(frame)
                if e.footprint is not None
                else frame.distance(
                    self.geometry if self.body is not None and e.from_body else self.centre
                )
                <= e.reach_m
                for e in self.effects
            )
        )

    def shifted(self, dx: float) -> "Subject[D]":
        if dx == 0:
            return self
        return replace(
            self,
            centre=Point(self.centre.x + dx, self.centre.y),
            body=translate(self.body, xoff=dx) if self.body is not None else None,
            effects=tuple(
                replace(e, footprint=translate(e.footprint, xoff=dx))
                if e.footprint is not None
                else e
                for e in self.effects
            ),
        )


@dataclass(frozen=True)
class Family[D]:
    distributions: tuple[Distribution, ...] = ()
    subjects: tuple[Subject[D], ...] = ()
    resolve_m: float | None = None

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
                shifted = s.shifted(dx)
                if shifted.reaches(frame):
                    held.append(shifted)
                    break
        supports: list[Distribution] = []
        for d in self.distributions:
            for dx in shifts:
                line = translate(d.support, xoff=dx) if dx else d.support
                if frame.distance(line) <= d.uncertainty_m:
                    supports.append(replace(d, support=line))
        return replace(self, distributions=tuple(supports), subjects=tuple(held))


@dataclass(frozen=True)
class Search:
    id: UUID
    at: Point
    within_m: float
    extent_m: float
    bearing: float = 0.0
    carrier: UUID | None = None


@dataclass(frozen=True)
class Site:
    point: Point
    weight: float
    bearing: float
    route: UUID | None = None
    junction: float = 0.0


@dataclass(frozen=True)
class Articulation[D, G]:
    subject: Subject[D]
    ground: G


class Population[D](Protocol):
    """A family chooses its population law and how to find eligible sites."""

    def distributions(self) -> list[Distribution]: ...
    def members(self, distribution: Distribution) -> Iterator[Member]: ...
    def largest_span(self, magnitude: float) -> float: ...
    def sites(self, searches: list[Search]) -> list[list[Site]]: ...
    def localize(self, choices: list[tuple[Member, Site]]) -> list[Subject[D]]: ...


class Settlement[D](Protocol):
    def search(self, s: Subject[D]) -> Search: ...
    def sites(self, searches: list[Search]) -> list[list[Site]]: ...
    def settle(self, s: Subject[D], site: Site) -> Subject[D]: ...


@dataclass(frozen=True)
class Claim:
    """A directional footprint before margin detail, and capacity spent on the support."""

    footprint: Geometry
    cost: float


class Occupied:
    def __init__(self) -> None:
        self.discs: dict[UUID, tuple[float, float, float]] = {}
        self.bodies: dict[UUID, tuple[tuple[float, float, float, float], Geometry]] = {}

    def hold(self, uid: UUID, p: Point, extent: float, claim: Claim | None = None) -> None:
        if claim:
            self.bodies[uid] = (claim.footprint.bounds, claim.footprint)
        else:
            self.discs[uid] = (p.x, p.y, extent / 2)

    def blocked(self, uid: UUID, p: Point, extent: float, claim: Claim | None = None) -> bool:
        x, y = p.x, p.y
        for other, (a, b, r) in self.discs.items():
            if other != uid and hypot(x - a, y - b) < r + extent / 2:
                return True
        if not self.bodies:
            return False
        body = claim.footprint if claim else p.buffer(extent / 2)
        left, bottom, right, top = body.bounds
        for other, ((a, b, c, d), held) in self.bodies.items():
            if other == uid or c <= left or a >= right or d <= bottom or b >= top:
                continue
            if held.intersects(body):
                return True
        return False


def site_orders(
    frame: Geometry, searches: list[Search], groups: list[list[Site]]
) -> list[list[Site]]:
    rows: list[tuple[int, dict[int, tuple[Site, float]]]] = []
    for q, sites in zip(searches, groups, strict=True):
        options: dict[int, tuple[Site, float]] = {}
        for site in sites:
            p = site.point
            if not frame.covers(p) or p.distance(q.at) > q.within_m:
                continue
            nearness = max(0.0, 1 - (p.distance(q.at) / q.within_m) ** 2)
            options[key(q.id, p.wkb_hex)] = (site, site.weight * nearness)
        rows.append((key(q.id, "site"), options))
    return ranked(0, "settle a place", rows)


def open_distributions(
    prior: tuple[Distribution, ...],
    fresh: list[Distribution],
    claims: tuple[tuple[Point, float], ...] = (),
    incoming: tuple[tuple[Point, float], ...] = (),
) -> list[Distribution]:
    def charged(d: Distribution, items: tuple[tuple[Point, float], ...]) -> float:
        return sum(cost for point, cost in items if point.distance(d.support) <= d.uncertainty_m)

    result = (
        [replace(d, reserved=d.reserved + charged(d, incoming)) for d in prior]
        if incoming
        else list(prior)
    )
    ids = {d.id for d in prior}
    for spec in sorted(fresh, key=lambda s: s.id):
        if spec.id in ids:
            continue
        d = spec.uncovered(tuple(p for p in prior if p.carrier == spec.carrier))
        # Debit existing independent hosts once when a support first opens.
        # Its persisted ranks already account for members placed on that support.
        if claims and d.budget > 0:
            d = replace(d, budget=max(0.0, d.budget - charged(d, claims)))
        if d.budget > 0:
            result.append(d)
    return result


# A lone rank has 1:9 odds in quiet ground. A dense support shares
# the opportunity for a surprise across its ranks.
BACKGROUND_ODDS_AGAINST = 9.0
NEIGHBOUR_SPANS = 2.0


def discoveries[D](
    candidates: list[Member], parent: Family[D], period: float | None
) -> list[Member]:
    """Thin independent ranks using local evidence from the full parent."""
    if not candidates:
        return []
    supports = {m.source.id: m.source for m in candidates}
    background = {
        uid: 1 / (BACKGROUND_ODDS_AGAINST + d.spacings(d.spacing_m)) for uid, d in supports.items()
    }
    absent = np.array([1 - background[m.source.id] for m in candidates])
    # A sparse population leaves evidence over more ground than a tight
    # cluster of the same physical size. Unranked hosts use their own span.
    spacing = {uid: d.spacing_m for d in parent.distributions for uid in d.placed}
    points = np.array([m.nominal for m in candidates], dtype=object)
    if period is not None:
        xy = geo.get_coordinates(points)
        offset = np.array([period, 0.0])
        points = np.asarray(geo.points(np.concatenate((xy, xy - offset, xy + offset))))
    tree = geo.STRtree(points)
    for s in parent.subjects:
        span = sqrt(s.radii.extent_m * s.radii.localize_m)
        reach = NEIGHBOUR_SPANS * sqrt(span * (span + spacing.get(s.id, 0.0))) + s.uncertainty_m
        body = s.body if s.body is not None else s.centre
        hits = tree.query(body, predicate="dwithin", distance=reach)
        if reach > 0 and len(hits):
            distances = body.distance(points[hits])
            influence = (1 - (distances / reach) ** 2) ** 3
            np.multiply.at(absent, hits % len(candidates), 1 - influence)
    draws = keyed(0, "family discovery", [key(m.id, "admission") for m in candidates])
    return [m for i, m in enumerate(candidates) if draws.item(i) < 1 - absent.item(i)]


@dataclass
class Placement[D]:
    """The shared occupancy and identity index for one pass over a family."""

    scale: Scale
    frame: Geometry
    held: dict[UUID, Subject[D]]
    existing: set[UUID]
    occupied: Occupied
    claim: Callable[[Subject[D]], Claim] | None

    def candidates(self, model: Population[D], distributions: list[Distribution]) -> list[Member]:
        candidates: list[Member] = []
        for d in distributions:
            for m in model.members(d):
                span = model.largest_span(m.magnitude)
                if span < self.scale.resolve_m:
                    break  # The population supplies descending magnitudes.
                if m.id in d.placed or m.id in self.existing or not self.frame.covers(m.nominal):
                    continue
                candidates.append(m)
        return candidates

    def localize(
        self,
        model: Population[D],
        distributions: list[Distribution],
        parent: Family[D],
        period: float | None,
    ) -> None:
        candidates = self.candidates(model, distributions)
        scale, frame = self.scale, self.frame
        occupied, claim, held = self.occupied, self.claim, self.held
        if parent.resolve_m is not None and scale.resolve_m <= parent.resolve_m:
            candidates = discoveries(candidates, parent, period)
        searches = [
            Search(
                m.id,
                m.nominal,
                m.source.uncertainty_m,
                model.largest_span(m.magnitude),
                carrier=m.source.carrier,
            )
            for m in candidates
        ]
        if not searches:
            return
        orders = site_orders(frame, searches, model.sites(searches))
        # Prepare common choices across all members. Grow batches of alternatives
        # only for blocked sites, preserving rank priority even on long fractures.
        options = [
            (m, site) for m, order in zip(candidates, orders, strict=True) for site in order[:2]
        ]
        first = iter(model.localize(options))
        placed: dict[UUID, set[UUID]] = {}
        for m, order in zip(candidates, orders, strict=True):
            prepared = [next(first) for _ in order[:2]]
            for j in range(len(order)):
                if j == len(prepared):
                    prepared.extend(model.localize([(m, alt) for alt in order[j : 2 * j]]))
                subject = prepared[j]
                reservation = claim(subject) if claim else None
                if occupied.blocked(m.id, subject.centre, subject.radii.extent_m, reservation):
                    continue
                if subject.radii.localize_m >= scale.resolve_m:
                    placed.setdefault(m.source.id, set()).add(m.id)
                    held[m.id] = replace(
                        subject, uncertainty_m=min(scale.detail, m.source.uncertainty_m)
                    )
                    occupied.hold(m.id, subject.centre, subject.radii.extent_m, reservation)
                break
        for i, d in enumerate(distributions):
            if d.id in placed:
                distributions[i] = replace(d, placed=d.placed | placed[d.id])


def settle[D](
    model: Settlement[D],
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
    if not searches:
        return
    orders = site_orders(frame, searches, model.sites(searches))
    for q, order in zip(searches, orders, strict=True):
        old = held[q.id]
        for site in order:
            # The child's remaining search area must fit inside the parent's.
            remaining = old.uncertainty_m - old.centre.distance(site.point)
            if remaining < 0 or occupied.blocked(q.id, site.point, q.extent_m):
                continue
            held[q.id] = replace(
                model.settle(old, site),
                centre=site.point,
                uncertainty_m=min(scale.detail, remaining),
            )
            occupied.hold(q.id, site.point, q.extent_m)
            break


@dataclass(frozen=True)
class Realization[D, G]:
    """Optional independent operations on established subjects and their children."""

    articulate: Callable[[list[Subject[D]]], list[Articulation[D, G]]] | None = None
    decompose: Callable[[list[Subject[D]]], list[list[Subject[D]]]] | None = None
    footprint: Callable[[Subject[D], Effect], Geometry | None] | None = None

    def effects(self, work: list[UUID], held: dict[UUID, Subject[D]], scale: Scale) -> None:
        if (footprint := self.footprint) is not None:
            for uid in work:
                s = held[uid]
                held[uid] = replace(
                    s,
                    effects=tuple(
                        replace(e, footprint=footprint(s, e))
                        if e.footprint is None and e.reach_m >= scale.detail
                        else e
                        for e in s.effects
                    ),
                )

    def apply(
        self, scale: Scale, frame: Geometry, held: dict[UUID, Subject[D]], existing: set[UUID]
    ) -> list[G]:
        articulate, decompose = self.articulate, self.decompose
        ground: list[G] = []
        work: list[UUID] = list(held)
        while work:
            ready = [
                s
                for uid in work
                if (s := held[uid]).body is None
                and s.radii.extent_m >= scale.detail
                and s.body_reaches(frame)
            ]
            if ready and articulate is not None:
                for made in articulate(ready):
                    held[made.subject.id] = made.subject
                    ground.append(made.ground)
            self.effects(work, held, scale)
            if decompose is None:
                break
            wholes = [
                s
                for uid in work
                if (s := held[uid]).body is not None
                and not s.decomposed
                and s.radii.constituent_m is not None
                and s.radii.constituent_m >= scale.resolve_m
                and (s.body_reaches(frame) or s.parts_reach(frame))
            ]
            if not wholes:
                break
            work = []
            for whole, children in zip(wholes, decompose(wholes), strict=True):
                held[whole.id] = replace(whole, decomposed=True)
                for child in children:
                    # A slot belongs to the original layout, before any crop or clearance filter.
                    if child.id in existing or child.id in held:
                        continue
                    held[child.id] = replace(child, parent=whole.id)
                    work.append(child.id)
        return ground


@dataclass(frozen=True)
class Localization[D]:
    """Policies for discovering subjects and settling their positions."""

    population: Population[D] | None = None
    claim: Callable[[Subject[D]], Claim] | None = None
    settlement: Settlement[D] | None = None


def resolve[D, G](
    scale: Scale,
    frame: Geometry,
    parent: Family[D],
    *,
    known: tuple[Subject[D], ...] = (),
    period: float | None = None,
    localization: Localization[D] | None = None,
    realization: Realization[D, G] | None = None,
) -> tuple[Family[D], list[G]]:
    """Refine established geography. Each operation is independently supplied.

    Known subjects can come directly from authors or from delineated ground.
    A population is needed only to discover additional occurrences.
    """
    policies = localization or Localization[D]()
    population, claim, settlement = policies.population, policies.claim, policies.settlement
    carried = parent.within(frame, period)
    held = {s.id: s for s in carried.subjects}
    existing = {s.id for s in parent.subjects}
    for s in known:
        old = held.get(s.id)
        if old is None or s.pinned or not old.pinned:
            held[s.id] = s
    incoming: list[tuple[Point, float]] = []
    occupied = Occupied()
    claims: list[tuple[Point, float]] = []
    for s in held.values():
        if claim and s.parent is None:
            reservation = claim(s)
            claims.append((s.centre, reservation.cost))
            if s.id not in existing:
                incoming.append((s.centre, reservation.cost))
            occupied.hold(s.id, s.centre, s.radii.extent_m, reservation)
        elif not claim and frame.covers(s.centre):
            occupied.hold(s.id, s.centre, s.radii.extent_m)
    existing.update(held)
    distributions = list(carried.distributions)
    if settlement is not None:
        settle(settlement, scale, frame, held, occupied)
    if population is not None:
        distributions = open_distributions(
            carried.distributions, population.distributions(), tuple(claims), tuple(incoming)
        )
        placement = Placement(scale, frame, held, existing, occupied, claim)
        placement.localize(population, distributions, parent, period)

    ground: list[G] = realization.apply(scale, frame, held, existing) if realization else []
    return Family(tuple(distributions), tuple(held.values()), scale.resolve_m), ground


def refine[D](
    parent: Family[D],
    scale: Scale,
    frame: Geometry,
    period: float | None,
    localize_body: Callable[[Subject[D], Geometry], Geometry],
    develop: Callable[[Subject[D]], tuple[Geometry, list[Subject[D]]]],
) -> Family[D]:
    """Resolve established mosaics and networks one generation at a time.

    A new part may take area from its host or leave the original trace intact.
    A crop can see several images of one body across the chart cut.
    """

    result: list[Subject[D]] = []
    offsets = (0.0,) if period is None else (0.0, -period, period)
    for s in parent.resolved:
        images = [image for dx in offsets if (image := s.shifted(dx)).reaches(frame)]
        bodies = [i.body for i in images if i.body is not None]
        if not bodies:
            continue
        body = localize_body(s, bodies[0] if len(bodies) == 1 else union(bodies))
        if body.is_empty:
            continue
        local = replace(s, body=body, centre=body.representative_point())
        if (
            not s.pinned
            and s.radii.constituent_m is not None
            and s.radii.constituent_m >= scale.resolve_m
            and body.intersects(frame)
        ):
            body, children = develop(local)
            result.extend(replace(child, parent=s.id) for child in children)
        if not body.is_empty:
            result.append(replace(local, body=body, centre=body.representative_point()))
    return Family(subjects=tuple(result))
