"""Batch realization of selected forms. The shaper sees only physical specifications."""

from dataclasses import dataclass

import atlas_native as native
import numpy as np
from shapely import LineString

from atlas.generation.copperhead.arrays import XY, Field, buffer, unpack

from .catalogues.chains import CHAINS, ChainForm
from .catalogues.coasts import BY_KEY as COAST_BY_KEY
from .catalogues.coasts import COASTS, Coast
from .catalogues.coasts import Causes as Causes
from .catalogues.coasts import Margin as Margin
from .catalogues.plans import PLANS, Ground, Plan
from .catalogues.selection import choose
from .shapes import Profile


@dataclass(frozen=True)
class Body:
    plan: str
    score: Field
    reach: Field
    limbs: Field


def body(
    seed: int,
    causes: tuple[float, float, float],
    core: XY,
    area: float,
    grid: tuple[tuple[float, float, float, float], int, bool],
    sites: Field,
    room: Field,
) -> Body:
    plan = choose(seed, "continent.plan", PLANS, [Ground(*causes)], lambda _: seed, Plan.weight)[0]
    if plan is None:
        raise ValueError("No eligible body plan")
    scores, reach, limbs = native.grow_skeleton(
        (seed, "continent.body", core, area), plan.to_packed(), grid, buffer(sites), buffer(room)
    )
    return Body(plan.key, np.frombuffer(scores), np.frombuffer(reach), unpack(limbs, 6))


def coasts(seed: int, causes: list[Causes]) -> list[str | None]:
    return [
        item.key if item else None
        for item in choose(seed, "coast.reach", COASTS, causes, lambda c: c.key, Coast.weight)
    ]


@dataclass(frozen=True)
class Reach:
    start: float
    end: float
    form: str
    causes: Causes
    centre: XY
    line: LineString


@dataclass(frozen=True)
class Course:
    points: Field
    closed: bool
    runs: tuple[Reach, ...]
    detached: bool


def shores(
    seed: int,
    strength: float,
    bands: list[tuple[int, float, float]],
    courses: list[Course],
    fences: list[Field],
) -> tuple[list[Field], list[tuple[int, Field]]]:
    variants = dict.fromkeys((r.form, c.detached) for c in courses for r in c.runs)
    index = {variant: i for i, variant in enumerate(variants)}
    profiles = [
        COAST_BY_KEY[form].to_packed(strength, detached=detached) for form, detached in variants
    ]
    return shape(
        seed,
        ("coast.reach.character", "coast.regional.field"),
        profiles,
        bands,
        [
            (
                c.points,
                c.closed,
                [
                    (r.start, r.end, index[r.form, c.detached], r.causes.key, r.causes.grain)
                    for r in c.runs
                ],
            )
            for c in courses
        ],
        fences,
    )


type Run = tuple[float, float, int, int, float | None]
type Outline = tuple[Field, bool, list[Run]]


def shape(
    seed: int,
    streams: tuple[str, str],
    profiles: list[Profile],
    bands: list[tuple[int, float, float]],
    courses: list[Outline],
    fences: list[Field],
) -> tuple[list[Field], list[tuple[int, Field]]]:
    lines, bodies = native.shape_courses(
        seed,
        streams,
        profiles,
        bands,
        [(buffer(points), closed, runs) for points, closed, runs in courses],
        [(buffer(f), True) for f in fences],
    )
    return [unpack(line, 2) for line in lines], [(i, unpack(b, 2)) for i, b in bodies]


@dataclass(frozen=True)
class Chain:
    form: str
    track: Field
    bodies: Field
    outlines: list[Field]


@dataclass(frozen=True)
class CoursePlan:
    form: ChainForm
    key: int
    size: float
    length: float
    points: Field


def chains(
    seed: int, strength: float, finest: float, plans: list[CoursePlan]
) -> list[Chain | None]:
    batch = [
        (s.key, CHAINS.index(s.form), (s.size, s.length, finest), buffer(s.points)) for s in plans
    ]
    results = iter(
        native.grow_courses(
            seed, "offshore island systems", [c.to_packed(strength) for c in CHAINS], batch
        )
    )
    return [
        Chain(plan.form.key, unpack(r[0], 2), unpack(r[1], 5), [unpack(line, 2) for line in r[2]])
        if r
        else None
        for plan, r in zip(plans, results, strict=True)
    ]


@dataclass(frozen=True)
class Placement:
    key: int
    form: str
    course: Field
    closed: bool
    head: float
    least: float


def lay(seed: int, strength: float, placements: list[Placement]) -> list[Field]:
    index = {c.key: i for i, c in enumerate(CHAINS)}
    groups = native.lay_bodies(
        seed,
        "island.satellites",
        [c.to_packed(strength) for c in CHAINS],
        [(p.key, index[p.form], p.closed, p.head, p.least, buffer(p.course)) for p in placements],
    )
    return [unpack(g, 5) for g in groups]
