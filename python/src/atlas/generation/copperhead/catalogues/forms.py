"""Array interface to the shared form catalogues. Ordinals stay inside this module."""

from dataclasses import dataclass
from typing import Literal

import atlas_native as native
import numpy as np
from pydantic import BaseModel, ConfigDict
from pydantic.alias_generators import to_camel

from atlas.generation.copperhead.arrays import XY, Field, buffer, unpack


class Named(BaseModel):
    model_config = ConfigDict(alias_generator=to_camel, frozen=True)
    key: str


class Span(BaseModel):
    low: float
    high: float


class Island(Named):
    elongation: float
    stands_alone: bool
    landmark: bool
    oceanic_margin: bool
    satellite_chain: str | None
    offshore_multiples: Span


class Catalogue(BaseModel):
    plans: tuple[Named, ...]
    islands: tuple[Island, ...]
    coasts: tuple[str, ...]
    lowland: tuple[float, ...]
    chains: tuple[str, ...]


FORMS = Catalogue.model_validate_json(native.continental_forms())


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
    plan = native.continental_plans(seed, buffer(np.array(causes, dtype=np.float64)))[0]
    scores, reach, segments = native.continental_body(
        (seed, plan, core, area), grid, buffer(sites), buffer(room)
    )
    return Body(
        FORMS.plans[plan].key, np.frombuffer(scores), np.frombuffer(reach), unpack(segments, 6)
    )


def islands(seed: int, conditions: Field) -> list[Island]:
    if not len(conditions):
        return []
    return [FORMS.islands[i] for i in native.island_forms(seed, buffer(conditions))]


type Margin = Literal["continental", "rifted", "shelf", "oceanic"]
MARGINS: tuple[Margin, ...] = ("continental", "rifted", "shelf", "oceanic")


@dataclass(frozen=True)
class Causes:
    key: int
    cold: float | None
    margin: Margin
    parent: str | None = None
    relief: float | None = None
    concordance: float | None = None
    grain: float | None = None
    wonders: tuple[float, float, float] = (0.0, 0.0, 0.0)


def coasts(seed: int, causes: list[Causes]) -> list[str | None]:
    choices = native.coast_forms(
        seed,
        [
            (
                c.key,
                c.cold,
                c.relief,
                c.concordance,
                MARGINS.index(c.margin),
                FORMS.coasts.index(c.parent) if c.parent else None,
                c.wonders,
            )
            for c in causes
        ],
    )
    return [FORMS.coasts[i] if i is not None else None for i in choices]


@dataclass(frozen=True)
class Reach:
    start: float
    end: float
    form: str
    causes: Causes
    centre: XY


@dataclass(frozen=True)
class Course:
    points: Field
    closed: bool
    runs: tuple[Reach, ...]


def shores(
    seed: int,
    strength: float,
    bands: list[tuple[int, float, float]],
    courses: list[Course],
    fences: list[Field],
) -> tuple[list[Field], list[tuple[int, Field]]]:
    lines, bodies = native.shape_shores(
        seed,
        strength,
        bands,
        [
            (
                buffer(c.points),
                c.closed,
                [
                    (r.start, r.end, FORMS.coasts.index(r.form), r.causes.key, r.causes.grain)
                    for r in c.runs
                ],
            )
            for c in courses
        ],
        [(buffer(f), True) for f in fences],
    )
    return [unpack(line, 2) for line in lines], [(i, unpack(b, 2)) for i, b in bodies]


@dataclass(frozen=True)
class Site:
    key: int
    setting: Literal["continental", "rifted", "oceanic"]
    cold: float | None
    size: float
    length: float
    points: Field
    forced: str | None = None


@dataclass(frozen=True)
class Chain:
    form: str
    track: Field
    bodies: Field
    outlines: list[Field]


def chains(seed: int, strength: float, finest: float, sites: list[Site]) -> list[Chain | None]:
    kinds = ("continental", "rifted", "oceanic")
    results = native.raise_chains_batch(
        seed,
        strength,
        [
            (
                s.key,
                kinds.index(s.setting),
                s.cold,
                (s.size, s.length, finest),
                FORMS.chains.index(s.forced) if s.forced else None,
                buffer(s.points),
            )
            for s in sites
        ],
    )
    return [
        Chain(
            FORMS.chains[r[0]], unpack(r[1], 2), unpack(r[2], 5), [unpack(line, 2) for line in r[3]]
        )
        if r
        else None
        for r in results
    ]


@dataclass(frozen=True)
class Outline:
    form: Island
    key: int
    centre: XY
    radii: XY
    bearing: float
    step: float
    warmth: float
    ruggedness: float


def outlines(specs: list[Outline]) -> list[list[Field]]:
    rings = native.island_outlines(
        [
            (
                FORMS.islands.index(s.form),
                s.key,
                s.centre,
                s.radii,
                s.bearing,
                (s.step, s.warmth, s.ruggedness),
            )
            for s in specs
        ]
    )
    return [[unpack(r, 2) for r in group] for group in rings]
