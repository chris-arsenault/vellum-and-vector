"""Shape specifications shared by catalogues. Only this layer packs curves and primitives."""

from dataclasses import dataclass, replace
from itertools import pairwise
from typing import Literal, Self

import atlas_native as native
from pydantic import GetCoreSchemaHandler
from pydantic_core import CoreSchema, core_schema

from .arrays import XY, Field, unpack

type Points = tuple[XY, ...]
type Profile = tuple[
    tuple[Points, ...],
    tuple[float, ...],
    tuple[Points, ...],
    tuple[Points, ...],
    tuple[Points, ...],
    XY,
]
type Layout = tuple[Profile, bool, XY, tuple[float, float, float, float], Points, Points, float]
# Sizes of feature which a trait is named for, in metres.
FINE_M, MIDDLING_M, BROAD_M, GRAND_M = 300.0, 3000.0, 20000.0, 64000.0
# Real outlines are measured on a detailed local map and on a map of the whole region.
CLOSEST_SURVEY_M = 125.0
NEAR_SURVEY_M = (500.0, 2000.0, 8000.0, 16000.0)
FAR_SURVEY_M = (32000.0, 128000.0, 256000.0)


@dataclass(frozen=True)
class Span:
    """The least and most a trait can be. Each feature draws its own value between them."""

    least: float
    most: float

    @property
    def ends(self) -> XY:
        return self.least, self.most


@dataclass(frozen=True)
class Sized:
    """A trait's value for features of one size."""

    size_m: float | None
    """The size it holds at. Without one it holds at every size."""
    value: float


@dataclass(frozen=True)
class BySize:
    """A trait of an outline which changes with the size of the feature, in metres.

    Values run evenly from one doubling of size to the next, and hold beyond the first and
    last. The shaper which draws the outlines reads them, here as there."""

    points: Points

    @classmethod
    def __get_pydantic_core_schema__(
        cls, source: type["BySize"], handler: GetCoreSchemaHandler
    ) -> CoreSchema:
        """Write each value with the size it belongs to."""
        schema = handler(source)
        schema["serialization"] = core_schema.plain_serializer_function_ser_schema(
            cls.named, return_schema=handler(list[Sized])
        )
        return schema

    def named(self) -> list[Sized]:
        if len(self.points) == 1:
            return [Sized(None, self.points[0][1])]
        return [Sized(size, value) for size, value in self.points]

    def __post_init__(self) -> None:
        sizes = [size for size, _ in self.points]
        if not sizes or sizes[0] <= 0 or any(a >= b for a, b in pairwise(sizes)):
            raise ValueError("A trait needs values at increasing sizes")

    @classmethod
    def steady(cls, value: float) -> Self:
        """The same at every size."""
        return cls(((1.0, value),))

    @classmethod
    def across(
        cls,
        *,
        fine: float | None = None,
        middling: float | None = None,
        broad: float | None = None,
        grand: float | None = None,
    ) -> Self:
        """Named sizes from coves and gullies to gulfs and whole ranges."""
        named = ((FINE_M, fine), (MIDDLING_M, middling), (BROAD_M, broad), (GRAND_M, grand))
        return cls(tuple((size, value) for size, value in named if value is not None))

    @classmethod
    def surveyed(
        cls,
        near: tuple[float, float, float, float],
        far: tuple[float, float, float],
        closest: float | None = None,
    ) -> Self:
        """Fitted to measurements of real outlines, finest first, from both maps."""
        detail = () if closest is None else ((CLOSEST_SURVEY_M, closest),)
        sizes = NEAR_SURVEY_M + FAR_SURVEY_M
        return cls((*detail, *zip(sizes, near + far, strict=True)))

    def value_at(self, size_m: float) -> float:
        return native.value_at_length(self.points, size_m)

    def times(self, strength: float) -> Self:
        return replace(self, points=tuple((size, v * strength) for size, v in self.points))


ZERO = BySize.steady(0.0)
ONE = BySize.steady(1.0)


@dataclass(frozen=True)
class Facet:
    """A direction in which the rock breaks clean."""

    bearing_rad: float


CRYSTAL_CLEAVAGE = (Facet(0.0), Facet(1.309))


@dataclass(frozen=True)
class Roughness:
    """How far the outline strays from a smooth line."""

    amplitude: BySize
    """Departure as a share of the length over which it happens."""
    cusp: float = 0.0
    """How far its swells sharpen into points, from 0 to 1."""
    skew: float = 0.0
    """How far its outward swings outweigh its inward ones, from -1 to 1."""
    patchiness: float = 0.0
    """How unevenly rough and smooth stretches alternate."""
    grain: float = 0.0
    """Length of its swells along the grain of the rock, as a multiple of that across it."""
    facet: BySize = ZERO
    """How strongly the outline is straightened onto its facets."""
    facets: tuple[Facet, ...] = ()

    def to_packed(self, strength: float) -> tuple[Points, ...]:
        return (
            self.amplitude.times(strength).points,
            BySize.steady(self.cusp).points,
            BySize.steady(self.skew).points,
            BySize.steady(self.patchiness).points,
            BySize.steady(self.grain).points,
            self.facet.points,
        )


@dataclass(frozen=True)
class Motif:
    """Features which repeat along the outline, such as its inlets or its capes."""

    rate: BySize = ZERO
    """Share of the outline along which they open, by the width of the mouth."""
    aspect: BySize = ONE
    """Length as a multiple of the width of the mouth."""
    spread: float = 0.0
    """How widely that multiple varies."""
    taper: float = 1.0
    """Width at the far end as a share of the width at the mouth."""
    wander: float = 0.0
    """How far each turns from its course, in radians over the width of its mouth."""
    lean: float = 0.0
    """How far each leans from square to the outline, in radians."""
    grain: float = 0.0
    """How closely each follows the grain of the rock, from 0 to 1."""

    def to_packed(self, strength: float) -> tuple[Points, ...]:
        return (
            self.rate.times(strength).points,
            self.aspect.points,
            BySize.steady(self.spread).points,
            BySize.steady(self.taper).points,
            BySize.steady(self.wander).points,
            BySize.steady(self.lean).points,
            BySize.steady(self.grain).points,
        )


@dataclass(frozen=True)
class Bodies:
    """Pieces which stand apart from the outline."""

    rate: BySize
    """Clusters along a stretch of outline as long as one piece, by its length."""
    members: float
    """How many stand together in a cluster."""
    offset: BySize
    """Distance of a cluster from the outline, in lengths of a piece."""
    spread: float
    """Breadth of a cluster, in lengths of a piece."""
    elongation: BySize
    """Length as a multiple of breadth."""
    parallel: float = 0.0
    """How closely they lie along the outline, from 0 to 1."""
    grain: float = 0.0
    """How closely they follow the grain of the rock, from 0 to 1."""

    def to_packed(self, strength: float) -> tuple[Points, ...]:
        return (
            self.rate.times(strength).points,
            BySize.steady(self.members).points,
            self.offset.points,
            BySize.steady(self.spread).points,
            self.elongation.points,
            BySize.steady(self.parallel).points,
            BySize.steady(self.grain).points,
        )


@dataclass(frozen=True)
class Character:
    """The figures from which an outline is drawn."""

    roughness: Roughness
    bodies: Bodies
    spread: float
    """How far one feature's figures stray from these."""
    coupling: float
    """How strongly the features of one outline vary together."""
    inlets: Motif = Motif()
    capes: Motif = Motif()

    def to_packed(self, strength: float, *, detached: bool = False) -> Profile:
        return (
            self.roughness.to_packed(strength),
            tuple(facet.bearing_rad for facet in self.roughness.facets),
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
