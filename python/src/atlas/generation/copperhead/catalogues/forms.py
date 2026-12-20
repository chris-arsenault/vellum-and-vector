"""Batch realization of selected forms. The shaper sees only physical specifications."""

from dataclasses import dataclass

import atlas_native as native
import numpy as np
from shapely import LineString

from atlas.generation.copperhead.arrays import XY, Field, buffer, unpack
from atlas.generation.copperhead.forms import Batch, Outline

from .chains import CHAINS, ChainForm
from .coasts import BY_KEY as COAST_BY_KEY
from .coasts import COASTS, Causes
from .kinds import CoastKind
from .plans import PLANS, Ground, Plan
from .selection import choose


@dataclass(frozen=True)
class Body:
    plan: str
    score: Field
    reach: Field
    limbs: Field

    def below(self, cell: int, threshold: float) -> bool:
        return self.score.item(cell) < threshold


@dataclass(frozen=True)
class GrowthMesh:
    grid: tuple[tuple[float, float, float, float], int, bool]
    sites: Field
    room: Field


def body(
    seed: int,
    causes: tuple[float, float, float],
    core: XY,
    area: float,
    mesh: GrowthMesh,
) -> Body:
    plan = choose(seed, "continent.plan", PLANS, [(seed, Ground(*causes))], Plan.weight)[0]
    if plan is None:
        raise ValueError("No eligible body plan")
    scores, reach, limbs = native.grow_skeleton(
        (seed, "continent.body", core, area),
        plan.shape.to_packed(),
        mesh.grid,
        buffer(mesh.sites),
        buffer(mesh.room),
    )
    return Body(plan.key, np.frombuffer(scores), np.frombuffer(reach), unpack(limbs, 6))


def coasts(seed: int, shores: list[tuple[int, Causes]]) -> list[CoastKind | None]:
    return [
        item.key if item else None
        for item in choose(seed, "coast.reach", COASTS, shores, lambda item, c: item.weight(c))
    ]


@dataclass(frozen=True)
class Reach:
    start: float
    end: float
    form: CoastKind
    key: int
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
        COAST_BY_KEY[form].character.to_packed(strength, detached=detached)
        for form, detached in variants
    ]
    outlines: list[Outline] = [
        (
            c.points,
            c.closed,
            [
                (r.start, r.end, index[r.form, c.detached], r.key, r.causes.grain_rad)
                for r in c.runs
            ],
        )
        for c in courses
    ]
    batch = Batch(outlines, profiles, bands, fences)
    return batch.draw(seed, ("coast.reach.character", "coast.regional.field"))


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
    index: dict[str, int] = {c.key: i for i, c in enumerate(CHAINS)}
    groups = native.lay_bodies(
        seed,
        "island.satellites",
        [c.to_packed(strength) for c in CHAINS],
        [(p.key, index[p.form], p.closed, p.head, p.least, buffer(p.course)) for p in placements],
    )
    return [unpack(g, 5) for g in groups]


__all__ = [
    "COAST_BY_KEY",
    "Body",
    "Causes",
    "Chain",
    "Course",
    "CoursePlan",
    "GrowthMesh",
    "Placement",
    "Reach",
    "body",
    "chains",
    "coasts",
    "lay",
    "shores",
]
