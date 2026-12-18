"""Localize populations on province interiors and established tectonic paths."""

from collections import Counter
from collections.abc import Callable, Iterator
from dataclasses import dataclass, replace
from math import atan2, cos, pi, sin, sqrt
from typing import override
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, Point
from shapely.affinity import rotate, scale, translate
from shapely.ops import substring

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues.landforms import settings as rules
from atlas.generation.copperhead.catalogues.tectonics import Role
from atlas.generation.copperhead.chance import Stream, keyed
from atlas.generation.copperhead.controls import Landforms as Controls
from atlas.generation.copperhead.products.landforms import Feature, Formation, Group
from atlas.generation.copperhead.products.provinces import ROCK_KEYS, Structure, Trace
from atlas.generation.copperhead.spatial import Geometry, parts
from atlas.generation.materials.crust import CRUSTS, Crust
from atlas.generation.materials.rock import ROCKS

from .population import Distribution, Member, members
from .resolution import Claim, Effect, Radii, Search, Site, Subject

JUNCTION_DEGREE = 3


@dataclass(frozen=True)
class Law:
    group: Group
    aspect: Callable[[Controls], float]
    define: Callable[[rules.Ground, Controls, Stream], Formation]
    share: float
    spacing: float
    search: float
    concentration: float
    clustering: float
    constituent: float
    routes: tuple[Role, ...]
    fertility: Callable[[Crust], float]
    activity: Callable[[Controls, bool], float] = lambda _controls, _deformed: 1.0
    follows_axis: bool = False


OROGENS = Law(
    group=Group.OROGEN,
    aspect=lambda c: 1 + (5.2 * 1.93 - 1) * 0.64 / (0.32 + c.width),
    follows_axis=True,
    define=rules.orogen,
    share=0.085,
    spacing=0.045,
    search=0.16,
    concentration=0.46,
    clustering=0.55,
    constituent=0.22,
    routes=(Role.FAULT, Role.RIFT, Role.SUTURE, Role.ARC),
    fertility=lambda k: {
        Crust.SHIELD: 0.32,
        Crust.METAMORPHIC: 1.0,
        Crust.VOLCANIC: 0.55,
        Crust.SEDIMENTARY: 0.22,
    }.get(k, 0.0),
)
PLATFORMS = Law(
    group=Group.PLATFORM,
    aspect=lambda c: 3.1 * (0.68 + c.width),
    follows_axis=True,
    define=rules.platform,
    share=0.12,
    spacing=0.12,
    search=0.15,
    concentration=0.66,
    clustering=0.42,
    constituent=0.20,
    routes=(Role.FAULT,),
    fertility=lambda k: CRUSTS[k].escarpment_exposure,
)
VOLCANICS = Law(
    group=Group.VOLCANO,
    aspect=lambda c: 3.2 * (0.68 + c.width),
    define=rules.volcano,
    share=0.01,
    spacing=0.12,
    search=0.14,
    concentration=0.40,
    clustering=0.60,
    constituent=0.10,
    routes=(Role.RIFT, Role.ARC, Role.TRACK, Role.RIDGE),
    fertility=lambda k: float(k == Crust.VOLCANIC),
)
IMPACTS = Law(
    group=Group.IMPACT,
    aspect=lambda _c: 1.26,
    activity=lambda c, deformed: (
        (0.20 + 1.55 * c.rarity) / (0.20 + 1.55 * USUAL.rarity) * (0.52 if deformed else 1.0)
    ),
    define=rules.impact,
    share=0.0078,
    spacing=0.16,
    search=0.28,
    concentration=0.62,
    clustering=0.12,
    constituent=0.24,
    routes=(),
    fertility=lambda k: rules.SURVIVAL.get(k, (0.0, 0.0, 0.0))[0],
)


def axis_at(line: Geometry, centre: Point, span: float) -> LineString | None:
    lines = [p for p in parts(geo.get_parts(line)) if isinstance(p, LineString)]
    if not lines:
        return None
    path = min(lines, key=lambda p: p.distance(centre))
    station = path.project(centre)
    segment = substring(path, max(0.0, station - span / 2), min(path.length, station + span / 2))
    if not isinstance(segment, LineString):
        return None
    anchor = path.interpolate(station)
    return translate(segment, xoff=-anchor.x, yoff=-anchor.y)


def outline(s: Feature) -> Geometry:
    f = s.domain
    if f.axis is not None:
        return translate(f.axis, xoff=s.centre.x, yoff=s.centre.y).buffer(
            0.5 * f.width, quad_segs=6
        )
    ellipse = scale(s.centre.buffer(1.0, quad_segs=8), f.length / 2, f.width / 2)
    return rotate(ellipse, f.bearing, use_radians=True)


def feature(uid: UUID, centre: Point, f: Formation, share: float | None = None) -> Feature:
    effects = tuple(Effect(reach, kind) for kind, reach in f.model.effects(f))
    return Subject(
        uid,
        centre,
        Radii(
            f.width,
            f.length,
            share * f.width if share else None,
            f.width if share and f.group in (Group.PLATFORM, Group.OROGEN) else 0.0,
        ),
        f,
        effects=effects,
    )


USUAL = Controls()


class Population:
    def __init__(self, seed: int, structure: Structure, controls: Controls, law: Law) -> None:
        self.seed = seed
        self.structure = structure
        self.controls = controls
        self.law = law
        self.paths = {t.id: t for t in structure.paths}

    def distributions(self) -> list[Distribution]:
        rows: list[Distribution] = []
        law = self.law

        def add(uid: UUID, g: Geometry, budget: float, span: float, spacing: float) -> None:
            if budget <= 0:
                return
            rows.append(
                Distribution(
                    identity(uid, f"{self.seed}/{law.group}"),
                    uid,
                    g,
                    budget,
                    spacing,
                    law.search * span,
                    law.concentration,
                    law.clustering,
                )
            )

        deformed = {
            t.domain.host
            for t in self.paths.values()
            if t.domain.role in (Role.ARC, Role.RIFT, Role.SUTURE)
        }
        density = self.controls.density / USUAL.density
        for block in self.structure.blocks:
            k = block.domain.crust
            fertility = law.fertility(k)
            if fertility <= 0:
                continue
            g = block.geometry
            span = sqrt(g.area)
            budget = g.area * law.share * fertility * density
            budget *= law.activity(self.controls, block.id in deformed)
            add(block.id, g, budget, span, span * law.spacing)
        for trace in self.paths.values():
            r = trace.domain
            if r.role not in law.routes:
                continue
            g = trace.geometry
            # Width is the transverse catchment of an active belt.
            budget = 2 * g.length * r.width * law.share * density
            add(trace.id, g, budget, g.length, max(r.width, g.length * law.spacing))
        return rows

    def members(self, distribution: Distribution) -> Iterator[Member]:
        # No member can exceed the entire remaining support budget.
        if self.largest_span(distribution.budget) >= self.structure.scale.resolve_m:
            yield from members(distribution)

    def largest_span(self, magnitude: float) -> float:
        return sqrt(4 * self.law.aspect(self.controls) * magnitude / pi)

    @staticmethod
    def claim(s: Feature) -> Claim:
        f = s.domain
        return Claim(outline(s), pi * f.length * f.width / 4)

    def sites(self, searches: list[Search]) -> list[list[Site]]:
        jitter = keyed(
            self.seed, "landform sites", [key(s.id, "position") for s in searches], 2, normal=True
        )
        probes: list[tuple[int, Point]] = []
        for i, s in enumerate(searches):
            path = self.paths.get(s.carrier) if s.carrier else None
            offset = min(s.within_m * 0.35, s.extent_m * 0.22)
            probes.append((i, s.at))
            if path is None:
                probes.append(
                    (
                        i,
                        Point(
                            s.at.x + offset * jitter.item(i, 0), s.at.y + offset * jitter.item(i, 1)
                        ),
                    )
                )
            else:
                g = path.geometry
                station = g.project(s.at)
                probes.append((i, g.interpolate(max(0.0, station + offset * jitter.item(i, 0)))))
        xy = np.array([(p.x, p.y) for _, p in probes])
        st = self.structure
        samples = st.sample(xy)
        hits, _, _ = st.influences(xy)
        count = np.bincount(hits, minlength=len(xy))
        result: list[list[Site]] = [[] for _ in searches]
        for j, (i, p) in enumerate(probes):
            idx = samples.province.item(j)
            if idx < 0:
                continue
            block = st.blocks[idx]
            q = searches[i]
            t = self.paths.get(q.carrier) if q.carrier else None
            if t is None and self.law.fertility(block.domain.crust) <= 0:
                continue
            if t is not None and CRUSTS[block.domain.crust].marine:
                continue
            angle = samples.grain.item(j)
            if t is not None:
                segment = axis_at(t.geometry, p, q.extent_m)
                if segment is not None:
                    a, b = segment.coords[0], segment.coords[-1]
                    angle = atan2(b[1] - a[1], b[0] - a[0])
            weight = 1.0 + count.item(j) if self.law.routes else 1.0
            result[i].append(Site(p, weight, angle))
        return result

    def localize(self, choices: list[tuple[Member, Site]]) -> list[Feature]:
        if not choices:
            return []
        st = self.structure
        xy = np.array([(s.point.x, s.point.y) for _, s in choices])
        delta = np.array([(cos(s.bearing), sin(s.bearing)) for _, s in choices])
        offset = np.sqrt([m.magnitude for m, _ in choices])[:, None] * delta[:, ::-1] * [-0.5, 0.5]
        samples = st.sample(np.vstack((xy, xy + offset, xy - offset)), nearest=True)
        rows, cols, dist = st.influences(xy)
        neighbours: list[list[tuple[float, Trace]]] = [[] for _ in choices]
        for j in range(len(rows)):
            trace = st.paths[cols.item(j)]
            neighbours[rows.item(j)].append((1 - dist.item(j) / trace.domain.width, trace))
        result: list[Feature] = []
        for i, (m, site) in enumerate(choices):
            p = site.point
            path = self.paths.get(site.route or m.source.carrier)
            rock = ROCK_KEYS[samples.rock.item(i)]
            block = st.blocks[samples.province.item(i)].domain
            belt = neighbours[i]
            settings = [(w, t.domain.setting) for w, t in belt]
            compression = max((w * rule.compression for w, rule in settings), default=0.0)
            extension = max((w * rule.extension for w, rule in settings), default=0.0)
            a, b = (ROCKS[ROCK_KEYS[samples.rock.item(i + j * len(choices))]] for j in (1, 2))
            air = st.scale.glacial_air(p.y)
            g = rules.Ground(
                site.route or m.source.carrier,
                m.magnitude,
                block.crust,
                rock,
                site.bearing,
                path.domain.role if path else None,
                path.geometry.project(p, normalized=True) if path else 0.0,
                compression,
                extension,
                ROCKS[rock].bedding,
                abs(a.hardness - b.hardness),
                site.junction,
                air if air is not None else -6.0,
                CRUSTS[block.crust].marine,
            )
            f = self.law.define(g, self.controls, Stream(key(m.id, "construction")))
            f = replace(
                f, relief=f.relief * rules.world_relief_scale(max(st.chart.width, st.chart.height))
            )
            if path and self.law.follows_axis and f.length > 2 * f.width:
                axis = axis_at(path.geometry, p, f.length)
                if axis and axis.length > f.width:
                    f = replace(f, axis=axis, length=axis.length)
            result.append(feature(m.id, p, f, self.law.constituent))
        return result


def stations_along(line: LineString, q: Search, step: float) -> Iterator[tuple[Point, float]]:
    station = line.project(q.at)
    start = max(0.0, station - q.within_m)
    stop = min(line.length, station + q.within_m)
    stations: Field = np.unique(np.append(np.arange(start, stop, step), [station, stop]))
    for k in range(len(stations)):
        at = float(stations.item(k))
        point = line.interpolate(at)
        if point.distance(q.at) > q.within_m:
            continue
        a = line.interpolate(max(0.0, at - step / 2))
        b = line.interpolate(min(line.length, at + step / 2))
        yield point, atan2(b.y - a.y, b.x - a.x)


class VolcanicPopulation(Population):
    """Look along every local fracture, preferring junctions to isolated openings."""

    def junctions(self, eligible: set[UUID]) -> geo.STRtree:
        st = self.structure
        degree = Counter(node for e in st.edges if e.trace in eligible for node in (e.start, e.end))
        return geo.STRtree(
            [Point(e.axis.coords[0]) for e in st.edges if degree[e.start] >= JUNCTION_DEGREE]
            + [Point(e.axis.coords[-1]) for e in st.edges if degree[e.end] >= JUNCTION_DEGREE]
        )

    @override
    def sites(self, searches: list[Search]) -> list[list[Site]]:
        st = self.structure
        detail = st.scale.detail
        paths = self.paths
        eligible = {
            t.id
            for t in paths.values()
            if t.domain.role in self.law.routes or t.domain.role == Role.FAULT
        }
        junctions = self.junctions(eligible)
        result: list[list[Site]] = [[] for _ in searches]
        tree, ids, _ = st.network
        geometries = parts(tree.geometries)
        probes: list[tuple[int, Point, UUID | None, float, float]] = []
        for i, q in enumerate(searches):
            probes.append((i, q.at, None, 0.0, 0.2))
            step = max(detail, q.within_m / 48)
            hits = tree.query(q.at, predicate="dwithin", distance=q.within_m)
            for hit in range(len(hits)):
                ix = int(hits.item(hit))
                t = st.paths[ids.item(int(ix))]
                if t.id not in eligible:
                    continue
                favour = {Role.RIFT: 1.2, Role.ARC: 1.3, Role.FAULT: 0.9}.get(t.domain.role, 1.0)
                for line in parts(geo.get_parts(geometries[int(ix)])):
                    if not isinstance(line, LineString) or line.distance(q.at) > q.within_m:
                        continue
                    probes.extend(
                        (i, point, t.id, angle, favour)
                        for point, angle in stations_along(line, q, step)
                    )
        xy = np.asarray([(p.x, p.y) for _, p, _, _, _ in probes])
        samples = st.sample(xy)
        for j, (i, pt, uid, angle, favour) in enumerate(probes):
            k = samples.province.item(j)
            if k < 0:
                continue
            crust = st.blocks[k].domain.crust
            role = paths[uid].domain.role if uid else None
            if role in (Role.FAULT, None) and crust != Crust.VOLCANIC:
                continue
            if CRUSTS[crust].marine != (role in (Role.TRACK, Role.RIDGE)):
                continue
            junction = float(len(junctions.query(pt, predicate="dwithin", distance=detail)) > 0)
            result[i].append(
                Site(
                    pt,
                    favour * (1 + 1.5 * junction),
                    angle if uid else samples.grain.item(j),
                    uid,
                    junction,
                )
            )
        return result


def populations(seed: int, st: Structure, controls: Controls) -> tuple[Population, ...]:
    return (
        Population(seed, st, controls, OROGENS),
        Population(seed, st, controls, PLATFORMS),
        VolcanicPopulation(seed, st, controls, VOLCANICS),
        Population(seed, st, controls, IMPACTS),
    )
