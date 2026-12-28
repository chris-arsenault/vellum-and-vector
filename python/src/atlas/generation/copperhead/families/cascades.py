"""Resolve steep river intervals through the shared family step."""

from collections import defaultdict
from collections.abc import Iterator
from dataclasses import dataclass, replace
from math import sqrt, tanh
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues.river_work import (
    GRADE,
    HORSESHOE,
    KNICKZONE,
    Geology,
    drop_form,
)
from atlas.generation.copperhead.catalogues.water import RequiredFall
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.products.water import Cascade, Profile, River
from atlas.generation.copperhead.subjects import (
    Distribution,
    Effect,
    Family,
    Member,
    Radii,
    Subject,
)

from . import population
from .resolution import Localization, Search, Site, View, resolve


def available(r: River) -> float:
    p = r.profile
    if r.regime != "perennial" or np.any(p.frozen | p.fixed) or not r.forming:
        return 0.0
    # A bend crossing a hill and a join with a deeply incised trunk cannot
    # independently add head. Keep the ordinary downstream grade.
    natural = p.original.item(0) - max(0.0, p.original.item(-1))
    return 0.8 * max(0.0, min(p.descent, natural) - GRADE * p.along.item(-1))


def reach_at(r: River, point: geo.Point) -> float:
    return float(geo.LineString(r.profile.xy).project(point))


def crest(site: geo.Point, r: River, feature: Cascade) -> geo.LineString:
    line = geo.LineString(r.profile.xy)
    at, width = feature.station, feature.width
    before = line.interpolate(max(0.0, at - width))
    after = line.interpolate(at + width)
    heading = np.array([after.x - before.x, after.y - before.y])
    heading /= np.linalg.norm(heading)
    cross = np.linspace(-0.5, 0.5, 61) * feature.frontage
    notch = feature.brink(cross, line.length)
    return geo.LineString(
        np.array([site.x, site.y])
        + cross[:, None] * np.array([-heading[1], heading[0]])
        + notch[:, None] * heading
    )


def render(s: Subject[Cascade], river: Subject[River], view: View) -> Subject[Cascade]:
    fall = s.domain
    course = river.domain
    half = fall.width / 2
    spray = fall.drop_m * 1.7 + half
    body: geo.Point | geo.LineString = s.centre
    if fall.frontage >= view.scale.resolve_m:
        body = crest(s.centre, river.domain, fall)
    elif fall.form.kind != "waterfall":
        line = geo.LineString(course.profile.xy)
        run = half * fall.form.run
        body = geo.LineString(
            [
                line.interpolate(max(0.0, fall.station - run)),
                s.centre,
                line.interpolate(fall.station + run),
            ]
        )
    wet = course.regime != "dry"
    effects = (Effect(spray, "spray", s.centre.buffer(spray)),) if wet else ()
    return replace(s, body=body, effects=effects)


@dataclass
class Stretches:
    rivers: dict[UUID, Subject[River]]
    geology: Geology
    spent: dict[UUID, float]
    step: float
    inherited: dict[UUID, float]

    def remaining(self, r: Subject[River]) -> float:
        local = max(0.0, available(r.domain) - self.spent.get(r.id, 0.0))
        return min(local, self.inherited.get(r.id, local))

    def distributions(self) -> list[Distribution]:
        result: list[Distribution] = []
        for uid, r in self.rivers.items():
            p = r.domain.profile
            head = self.remaining(r)
            if head <= 0:
                continue
            # Weight sites by actual descent, excluding long level approaches.
            active: Field = np.maximum(0.0, -np.diff(p.level) - GRADE * np.diff(p.along))
            if not active.any():
                continue
            indices = np.flatnonzero(active > 0)
            for group in np.split(indices, np.flatnonzero(np.diff(indices) > 1) + 1):
                a, b = group.item(0), group.item(-1) + 1
                line = geo.LineString(p.xy[a : b + 1])
                share = active[group].cumsum().item(-1) / active.cumsum().item(-1)
                span = 6 * r.domain.dimensions[0] + sqrt(line.length * self.step)
                result.append(
                    Distribution(
                        identity(uid, f"descent/{a}"),
                        uid,
                        line,
                        head * share,
                        span,
                        max(span, self.step),
                        0.65,
                        0.28,
                    )
                )
        return result

    def members(self, distribution: Distribution) -> Iterator[Member]:
        return population.members(distribution)

    def largest_span(self, magnitude: float) -> float:
        return magnitude * KNICKZONE

    def sites(self, searches: list[Search]) -> list[list[Site]]:
        return [self.sites_on(q) for q in searches]

    def sites_on(self, q: Search) -> list[Site]:
        if q.carrier is None:
            return []
        r = self.rivers[q.carrier].domain
        p = r.profile
        at = reach_at(r, q.at)
        candidates = np.flatnonzero(
            (np.abs(p.along[:-1] - at) < q.within_m)
            & (np.diff(p.level) < -GRADE * np.diff(p.along))
        )
        if not candidates.size:
            return []
        gradient = -np.diff(p.level) / np.diff(p.along)
        sites: list[Site] = []
        for i in map(int, candidates):
            station = (p.along.item(i) + p.along.item(i + 1)) / 2
            contact = self.geology.contact(r.cell_at(station), q.extent_m / KNICKZONE)
            weight = gradient.item(i) ** 2 * (1 + contact.ledge + contact.undercut)
            pair = p.xy[i : i + 2].mean(axis=0)
            sites.append(Site(geo.Point(pair.item(0), pair.item(1)), weight, 0, q.carrier))
        return sites

    def localize(self, choices: list[tuple[Member, Site]]) -> list[Subject[Cascade]]:
        result: list[Subject[Cascade]] = []
        for member, site in choices:
            uid = member.source.carrier
            r = self.rivers[uid].domain
            at = reach_at(r, site.point)
            width = r.dimensions[0]
            rock = self.geology.contact(r.cell_at(at), member.magnitude)
            draw = keyed(0, "cascade form", [key(member.id, "form")])
            form = drop_form(rock, width, member.magnitude, draw)
            fall = Cascade(uid, form, at, member.magnitude, width, key(member.id, "brink"))
            visibility = (
                KNICKZONE
                * member.magnitude
                * tanh((width / 16) ** 2)
                * (0.32 + 0.48 * rock.ledge + 0.2 * width / (width + 20))
            )
            radii = Radii(width * (1 + form.run), visibility)
            result.append(Subject(member.id, site.point, radii, fall))
        return result

    def try_attach(
        self, request: RequiredFall, old: Subject[Cascade] | None = None
    ) -> Subject[Cascade] | None:
        point = geo.Point(request.point)
        options = [
            r for r in self.rivers.values() if request.river in (None, r.id, r.domain.inherited)
        ]
        options.sort(key=lambda r: r.geometry.distance(point))
        for r in options:
            if r.geometry.distance(point) > request.tolerance_m + 1.0e-7:
                break
            reach = r.domain
            budget = reach.profile.descent if old else available(reach)
            if budget - self.spent.get(r.id, 0.0) + 1.0e-7 < request.drop_m:
                continue
            line = geo.LineString(reach.profile.xy)
            station = float(line.project(point))
            centre = line.interpolate(station)
            width = reach.dimensions[0]
            form = old.domain.form if old else HORSESHOE
            fall = Cascade(r.id, form, station, request.drop_m, width, key(request.id, "brink"))
            radius = old.radii if old else Radii(width, request.drop_m * KNICKZONE)
            self.spent[r.id] = self.spent.get(r.id, 0.0) + request.drop_m
            return Subject(
                request.id, centre, radius, fall, request.tolerance_m, old.pinned if old else True
            )
        return None

    def attach(
        self, request: RequiredFall, old: Subject[Cascade] | None = None
    ) -> Subject[Cascade]:
        attached = self.try_attach(request, old)
        if attached is None:
            raise ValueError(
                f"Fall {request.id} at {request.point} needs {request.drop_m:g} m of available descent on a perennial river within {request.tolerance_m:g} m"
            )
        return attached


def inherit_head(rivers: Family[River], prior: Family[River]) -> dict[UUID, float]:
    """Share unspent descent between splits. A crop can take only its portion."""
    sources = {s.id: s for s in prior.resolved}
    groups: dict[UUID, list[Subject[River]]] = defaultdict(list)
    for r in rivers.resolved:
        if r.domain.inherited is not None and r.domain.inherited in sources:
            groups[r.domain.inherited].append(r)
    budget: dict[UUID, float] = {}
    for uid, parts in groups.items():
        source = sources[uid]
        if source.domain.remaining_m is None:
            continue
        length = max(source.geometry.length, sum(r.geometry.length for r in parts))
        for r in parts:
            budget[r.id] = source.domain.remaining_m * r.geometry.length / length
    return budget


def inherited_hosts(
    rivers: Family[River], prior: Family[Cascade], view: View
) -> tuple[Family[River], dict[int, float]]:
    """Locate the old brink before grading the new confluences on either side."""
    reaches = {r.id: r for r in rivers.resolved}
    reserve: dict[int, float] = defaultdict(float)
    for old in prior.within(view.frame, view.period).resolved:
        if not view.frame.covers(old.centre):
            continue
        options = [r for r in reaches.values() if old.domain.host in (r.id, r.domain.inherited)]
        if not options:
            continue
        r = min(options, key=lambda a: a.geometry.distance(old.centre))
        if r.geometry.distance(old.centre) > old.uncertainty_m and not r.pinned:
            r = through(r, old.centre)
            reaches[r.id] = r
        reserve[r.domain.head] += old.domain.drop_m
    return replace(rivers, subjects=tuple(reaches.values())), dict(reserve)


def through(river: Subject[River], point: geo.Point) -> Subject[River]:
    """Keep both junctions fixed and ease the bend onto an immovable crest."""
    xy = geo.get_coordinates(river.geometry)
    if not xy[1:-1].size:
        xy = np.insert(xy, 1, xy.mean(axis=0), axis=0)
    along: Field = np.concatenate(
        ([0.0], np.cumsum(np.hypot(np.diff(xy[:, 0]), np.diff(xy[:, 1]))))
    )
    i = 1 + int(np.argmin(np.abs(along[1:-1] - geo.LineString(xy).project(point))))
    influence = np.minimum(
        along / along.item(i), (along.item(-1) - along) / (along.item(-1) - along.item(i))
    )
    xy += influence[:, None] * (np.array([point.x, point.y]) - xy[i, :])
    shape = geo.LineString(xy)
    if not shape.is_simple:
        raise ValueError(f"Cannot seat {river.id} at {point} without crossing itself")
    return replace(river, body=shape, centre=shape.representative_point())


def resolve_falls(
    view: View, model: Stretches, parent: Family[Cascade], pins: tuple[RequiredFall, ...]
) -> Family[Cascade]:
    held = {s.id: s for s in parent.resolved}
    known = [
        model.attach(pin, held.get(pin.id))
        for pin in pins
        if view.frame.covers(geo.Point(pin.point))
    ]
    for old in parent.within(view.frame, view.period).resolved:
        if old.id in {s.id for s in known} or not view.frame.covers(old.centre):
            continue
        point = (old.centre.x, old.centre.y)
        pin = RequiredFall(
            id=old.id,
            kind="waterfall",
            point=point,
            river=old.domain.host,
            toleranceM=old.uncertainty_m,
            dropM=old.domain.drop_m,
        )
        attached = model.try_attach(pin, old)
        if attached is not None:
            known.append(replace(attached, uncertainty_m=min(view.scale.detail, old.uncertainty_m)))
    # The new graph partitions each parent reach at fresh joins. Reopen
    # only the head left after established crests have been charged once.
    inherited = Family[Cascade](subjects=tuple(known))
    result: tuple[Family[Cascade], list[object]] = resolve(
        view, inherited, localization=Localization(population=model)
    )
    return replace(
        result[0],
        subjects=tuple(render(s, model.rivers[s.domain.host], view) for s in result[0].subjects),
    )


def refine_profile(p: Profile, drops: list[Cascade]) -> Profile:
    # A brink and pool can be narrower than two drainage samples.
    stations: list[Field] = [p.along]
    for f in drops:
        section = f.descent(p.along.item(-1))
        stations.append(f.station + section.stations())
        stations.append(f.station + section.toe + f.width * np.array([0.24, 0.7, 1.4]))
    along: Field = np.unique(np.clip(np.concatenate(stations), 0.0, p.along.item(-1)))
    xy: Field = np.column_stack(
        (np.interp(along, p.along, p.xy[:, 0]), np.interp(along, p.along, p.xy[:, 1]))
    )
    raw, level, bed = (np.interp(along, p.along, a) for a in (p.original, p.level, p.bed))
    index = np.searchsorted(p.along, along)
    return Profile(xy, along, p.cell_m, raw, level, bed, p.frozen[index], p.fixed[index])


def concentrate(r: River, drops: list[Cascade]) -> River:
    if not drops:
        return r
    p = refine_profile(r.profile, drops)
    total = sum(f.drop_m for f in drops)
    levels = p.level.copy()
    bed = p.bed.copy()
    for fall in drops:
        delta = p.along - fall.station
        section = fall.descent(p.along.item(-1))
        share = section.progress(delta)
        share = (share - share.item(0)) / (share.item(-1) - share.item(0))
        levels -= share * fall.drop_m
        pool = (delta - section.toe) / fall.width
        bed -= fall.pool * share * np.exp(-(((pool - 0.24) / 0.62) ** 2))
    # Return the reserved head to the background slope before spending it.
    levels += total * (p.level.item(0) - p.level) / p.descent
    levels[[0, -1]] = p.level[[0, -1]]
    return replace(r, survey=replace(p, level=levels, bed=bed + (levels - p.level)))


def develop(rivers: Family[River], falls: Family[Cascade], model: Stretches) -> Family[River]:
    grouped: dict[UUID, list[Subject[Cascade]]] = defaultdict(list)
    for site in falls.resolved:
        grouped[site.domain.host].append(site)
    result: list[Subject[River]] = []
    for r in rivers.resolved:
        sites = grouped[r.id]
        reach = concentrate(r.domain, [s.domain for s in sites])
        used = sum(s.domain.drop_m for s in sites) - model.spent.get(r.id, 0.0)
        remaining = max(0.0, model.remaining(r) - used)
        body = r.geometry
        if sites:
            # Interpolated points can miss an exact GIS predicate by a few
            # ulps. Make each surveyed brink a vertex of the published course.
            body = geo.snap(body, geo.MultiPoint([s.centre for s in sites]), 1.0e-7)
        result.append(replace(r, body=body, domain=replace(reach, remaining_m=remaining)))
    return replace(rivers, subjects=tuple(result))
