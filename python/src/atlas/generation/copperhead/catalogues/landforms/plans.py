"""How the crests of a range are laid out. Each plan owns its measurements and its growth."""

from __future__ import annotations

import math
from abc import ABC, abstractmethod
from collections.abc import Iterable, Iterator
from dataclasses import dataclass, replace
from typing import ClassVar, Self, override

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.skeletons import Accretion, Segment

from .belts import TH, Lane, N, Uplift, axis_v

BRANCH_LIMIT = 0.92
ALTERNATE_SIDE = 0.85

type Junction = tuple[float, float, float]


@dataclass(frozen=True)
class Skeleton:
    """Weighted crest segments and the junctions where spurs leave them, in cells."""

    segments: tuple[Segment, ...] = ()
    junctions: tuple[Junction, ...] = ()

    @classmethod
    def joined(cls, parts: Iterable[Skeleton]) -> Self:
        held = tuple(parts)
        return cls(
            tuple(s for part in held for s in part.segments),
            tuple(j for part in held for j in part.junctions),
        )


@dataclass(frozen=True)
class Limb:
    """A crest at the point it has reached. Generation zero is a trunk."""

    at: Field
    heading: float
    weight: float
    generation: int = 0
    length: float = 0.0

    def to(self, tip: Limb) -> Segment:
        p, q = self.at, tip.at
        return p.item(0), p.item(1), q.item(0), q.item(1), self.weight, tip.weight


@dataclass(frozen=True)
class Spurs:
    """Spurs branch, persist and lengthen down dip."""

    spacing: tuple[float, ...]
    generations: int
    angle: tuple[float, float]
    length: tuple[float, float]
    share: float
    drape: float
    wander: float
    edge: float

    def gap(self, generation: int, spread: float) -> float:
        return self.spacing[min(generation, len(self.spacing) - 1)] * spread

    def fork(self, uplift: Uplift, limb: Limb, side: int, rng: Stream) -> Skeleton:
        heading = limb.heading + side * math.radians(rng.uniform(*self.angle))
        length = (
            rng.uniform(*self.length)
            if limb.generation == 0
            else limb.length * rng.uniform(0.35, 0.5)
        )
        gentle = uplift.offset(uplift.ahead(limb.at, heading, 10.0)) > uplift.offset(limb.at)
        length *= (1.0 + 0.5 * uplift.lean) if gentle else (1.0 - 0.4 * uplift.lean)
        grown = self.grow(
            uplift,
            Limb(limb.at, heading, limb.weight * self.share, limb.generation + 1, length),
            rng,
        )
        junction = (limb.at.item(0), limb.at.item(1), limb.weight)
        return Skeleton(grown.segments, (junction, *grown.junctions))

    def grow(self, uplift: Uplift, root: Limb, rng: Stream) -> Skeleton:
        s, side = 0.0, int(rng.choice([-1, 1]))
        forks_at = self.gap(root.generation, rng.uniform(0.5, 1.3))
        limb = root
        parts: list[Skeleton] = []
        for _ in range(int(root.length / uplift.stride)):
            heading = limb.heading
            heading += self.drape * uplift.drape(limb.at, heading) + rng.normal(0.0, self.wander)
            heading += 0.14 * (root.heading - heading)
            q = uplift.ahead(limb.at, heading, uplift.stride)
            if not uplift.carries(q, self.edge):
                break
            s += uplift.stride
            fraction = s / max(root.length, 1e-6)
            tip = replace(limb, at=q, heading=heading, weight=root.weight * (1.0 - 0.7 * fraction))
            parts.append(Skeleton((limb.to(tip),)))
            limb = tip
            if root.generation < self.generations and s >= forks_at and fraction < BRANCH_LIMIT:
                parts.append(self.fork(uplift, limb, side, rng))
                side = -side if rng.unit() < ALTERNATE_SIDE else side
                forks_at = s + self.gap(root.generation, rng.uniform(0.6, 1.4))
        return Skeleton.joined(parts)


@dataclass(frozen=True)
class Trunk:
    """A trunk holds its lane across the belt while draping toward high ground."""

    hold: float
    turn: float
    drape: float
    wander: float
    spurs: Spurs

    def aim(self, uplift: Uplift, p: Field, lane: Lane) -> float:
        u = uplift.along(p)
        slope = (axis_v(u + 1e-3) - axis_v(u - 1e-3)) / 2e-3
        drift = self.hold * (uplift.offset(p) - lane.offset)
        return TH + math.atan(slope) - max(-0.9, min(0.9, drift))

    def grow(self, uplift: Uplift, lane: Lane, rng: Stream) -> Skeleton:
        start = uplift.entry(lane)
        if start is None:
            return Skeleton()
        limb = Limb(start, self.aim(uplift, start, lane), 1.0)
        s, side = 0.0, int(rng.choice([-1, 1]))
        forks_at = self.spurs.gap(0, rng.uniform(0.5, 1.3))
        parts: list[Skeleton] = []
        while s < 2.0 * N:
            heading = limb.heading
            heading += self.turn * (self.aim(uplift, limb.at, lane) - heading)
            heading += self.drape * uplift.drape(limb.at, heading) + rng.normal(0.0, self.wander)
            q = uplift.ahead(limb.at, heading, uplift.stride)
            if not uplift.holds(q) or uplift.along(q) > lane.stop:
                break
            tip = replace(limb, at=q, heading=heading)
            parts.append(Skeleton((limb.to(tip),)))
            limb, s = tip, s + uplift.stride
            if self.spurs.generations > 0 and s >= forks_at:
                parts.append(self.spurs.fork(uplift, limb, side, rng))
                side = -side if rng.unit() < ALTERNATE_SIDE else side
                forks_at = s + self.spurs.gap(0, rng.uniform(0.6, 1.4))
        return Skeleton.joined(parts)


@dataclass(frozen=True)
class Plan(ABC):
    """Breadth and reach are in belt widths. Summit spacing is in reference cells."""

    name: ClassVar[str]

    half_width: float
    reach: float
    stretch: float
    summit_spacing: float

    @abstractmethod
    def grow(self, uplift: Uplift, seed: int) -> Skeleton: ...

    def elongation(self, roll: float) -> float:
        """Variation in a range's length for its breadth."""
        return 0.48 + 1.45 * roll**2


SPINE_TRUNK = Trunk(
    hold=6.5,
    turn=0.16,
    drape=1.8,
    wander=0.05,
    spurs=Spurs(
        spacing=(24, 15, 9, 6),
        generations=3,
        angle=(48, 75),
        length=(80, 120),
        share=0.72,
        drape=0.9,
        wander=0.07,
        edge=0.06,
    ),
)
FOLD_TRUNK = Trunk(
    hold=10.0,
    turn=0.2,
    drape=0.5,
    wander=0.02,
    spurs=Spurs(
        spacing=(34, 99),
        generations=1,
        angle=(62, 88),
        length=(10, 24),
        share=0.6,
        drape=0.3,
        wander=0.05,
        edge=0.0,
    ),
)


DIVIDE = Lane(0.0, -0.43, 0.45)


@dataclass(frozen=True)
class Spine(Plan):
    """One divide along the belt, with spurs branching down both flanks."""

    name: ClassVar[str] = "spine"

    half_width: float = 0.19
    reach: float = 0.56
    stretch: float = 0.55
    summit_spacing: float = 44.0
    trunk: Trunk = SPINE_TRUNK
    lane: Lane = DIVIDE

    @classmethod
    def branching(cls, generations: int) -> Self:
        spurs = replace(SPINE_TRUNK.spurs, generations=generations)
        return cls(trunk=replace(SPINE_TRUNK, spurs=spurs))

    @override
    def grow(self, uplift: Uplift, seed: int) -> Skeleton:
        return self.trunk.grow(uplift, self.lane, Stream(seed))


@dataclass(frozen=True)
class Folds(Plan):
    """Parallel ridges in lanes across the belt. Some are broken and stepped en echelon."""

    name: ClassVar[str] = "folds"

    half_width: float = 0.30
    reach: float = 0.58
    stretch: float = 0.3
    summit_spacing: float = 72.0
    trunk: Trunk = FOLD_TRUNK
    lanes: int = 6
    breadth: float = 0.85
    broken: float = 0.5
    echelon: float = 0.025

    @override
    def grow(self, uplift: Uplift, seed: int) -> Skeleton:
        rng = Stream(seed)
        return Skeleton.joined(
            self.trunk.grow(uplift, lane, rng) for lane in self.ridges(uplift.lean, rng)
        )

    def ridges(self, lean: float, rng: Stream) -> Iterator[Lane]:
        for j in range(self.lanes):
            t = -1 + j * (2 / (self.lanes - 1))
            offset = t * self.breadth * self.half_width * (1.0 + lean * math.copysign(1, t))
            start, stop = rng.uniform(-0.52, -0.3), rng.uniform(0.3, 0.52)
            if rng.unit() < self.broken:
                at = rng.uniform(-0.1, 0.1)
                step = rng.choice([-1, 1]) * self.echelon
                yield Lane(offset, start, at + 0.05)
                yield Lane(offset + step, at - 0.05, stop)
            else:
                yield Lane(offset, start, stop)


@dataclass(frozen=True)
class Massif(Plan):
    """Ridges branching outward in every direction from a high core."""

    name: ClassVar[str] = "massif"

    half_width: float = 0.25
    reach: float = 0.40
    stretch: float = 1.0
    summit_spacing: float = 44.0
    core: float = 0.08
    cells: int = 128
    particles: int = 1900

    @override
    def grow(self, uplift: Uplift, seed: int) -> Skeleton:
        core = (np.abs(uplift.belt.along) < self.core).astype(float)
        cells = min(uplift.cells, self.cells)
        tree = Accretion(cells, round(self.particles * math.pow(cells / self.cells, 2)))
        segments, nodes = tree.grow(uplift.height, uplift.envelope, core, seed)
        return Skeleton(
            tuple(segments),
            tuple(
                (nodes.item(i, 0), nodes.item(i, 1), nodes.item(i, 2)) for i in range(len(nodes))
            ),
        )

    @override
    def elongation(self, roll: float) -> float:
        return 0.85 + 0.35 * roll
