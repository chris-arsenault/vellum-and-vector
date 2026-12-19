"""Shape specifications shared by catalogues. Only this layer packs curves and primitives."""

from dataclasses import dataclass
from typing import Literal

import atlas_native as native

from .arrays import XY, Field, unpack

type Curve = tuple[XY, ...]
type Profile = tuple[
    tuple[Curve, ...],
    tuple[float, ...],
    tuple[Curve, ...],
    tuple[Curve, ...],
    tuple[Curve, ...],
    XY,
]
type Layout = tuple[Profile, bool, XY, tuple[float, float, float, float], Curve, Curve, float]
CRYSTAL_CLEAVAGE = (0.0, 1.309)
ZERO: Curve = ((1.0, 0.0),)
ONE: Curve = ((1.0, 1.0),)


def level(value: float) -> Curve:
    """The same value at every size."""
    return ((1.0, value),)


def scale(c: Curve, strength: float) -> Curve:
    return tuple((x, y * strength) for x, y in c)


@dataclass(frozen=True)
class Roughness:
    amplitude: Curve
    cusp: Curve = ZERO
    skew: Curve = ZERO
    patchiness: Curve = ZERO
    grain: Curve = ZERO
    facet: Curve = ZERO
    facets: tuple[float, ...] = ()

    def to_packed(self, strength: float) -> tuple[Curve, ...]:
        return (
            scale(self.amplitude, strength),
            self.cusp,
            self.skew,
            self.patchiness,
            self.grain,
            self.facet,
        )


@dataclass(frozen=True)
class Motif:
    rate: Curve = ZERO
    aspect: Curve = ONE
    spread: Curve = ZERO
    taper: Curve = ONE
    wander: Curve = ZERO
    lean: Curve = ZERO
    grain: Curve = ZERO

    def to_packed(self, strength: float) -> tuple[Curve, ...]:
        return (
            scale(self.rate, strength),
            self.aspect,
            self.spread,
            self.taper,
            self.wander,
            self.lean,
            self.grain,
        )


@dataclass(frozen=True)
class Bodies:
    rate: Curve
    members: Curve
    offset: Curve
    spread: Curve
    elongation: Curve
    parallel: Curve = ZERO
    grain: Curve = ZERO

    def to_packed(self, strength: float) -> tuple[Curve, ...]:
        return (
            scale(self.rate, strength),
            self.members,
            self.offset,
            self.spread,
            self.elongation,
            self.parallel,
            self.grain,
        )


@dataclass(frozen=True)
class Character:
    roughness: Roughness
    bodies: Bodies
    spread: float
    coupling: float
    inlets: Motif = Motif()
    capes: Motif = Motif()

    def to_packed(self, strength: float, *, detached: bool = False) -> Profile:
        return (
            self.roughness.to_packed(strength),
            self.roughness.facets,
            self.inlets.to_packed(strength),
            self.capes.to_packed(strength),
            self.bodies.to_packed(0.0 if detached else strength),
            (self.spread, self.coupling),
        )


@dataclass(frozen=True)
class Frame:
    centre: XY
    radii: XY
    bearing: float
    step: float


@dataclass(frozen=True)
class Primitive:
    frame: Frame
    kind: Literal["oval", "bowed", "arc"] = "oval"
    parameters: tuple[float, float, float] = (0.0, 0.0, 0.0)

    def to_packed(self) -> tuple[str, XY, XY, float, float, tuple[float, float, float]]:
        f = self.frame
        return self.kind, f.centre, f.radii, f.bearing, f.step, self.parameters


def realize(groups: list[list[Primitive]]) -> list[list[Field]]:

    rings = iter(native.planar_rings([p.to_packed() for group in groups for p in group]))
    return [[unpack(next(rings), 2) for _ in group] for group in groups]


@dataclass(frozen=True)
class Lobe:
    centre: XY
    radii: XY
    angle: float
    roughness: float


def lobes(
    stream: str, items: list[tuple[int, Lobe]], spectrum: tuple[int, int, float]
) -> list[Field]:

    return [
        unpack(data, 2)
        for data in native.rough_ovals(
            stream,
            [(uid, lobe.centre, lobe.radii, lobe.angle, lobe.roughness) for uid, lobe in items],
            spectrum,
        )
    ]
