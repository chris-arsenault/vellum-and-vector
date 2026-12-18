"""One physical definition per formation. Embedded parts share their host's relief."""

from dataclasses import dataclass, field
from enum import StrEnum
from typing import override
from uuid import UUID

import numpy as np
from shapely import LineString

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.landforms.impacts import ImpactStyle
from atlas.generation.copperhead.catalogues.landforms.mountains import Crests, MountainStyle
from atlas.generation.copperhead.catalogues.landforms.plateaus import PlateauStyle
from atlas.generation.copperhead.catalogues.landforms.profiles import Profile
from atlas.generation.copperhead.catalogues.landforms.volcanics import VolcanicStyle
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import Spectrum, fractal2d, smoothstep
from atlas.generation.materials.rock import ROCKS, Rock

from . import terrain
from .sampling import Frame, Model


class Group(StrEnum):
    OROGEN = "orogens"
    PLATFORM = "platforms"
    VOLCANO = "volcanics"
    IMPACT = "impacts"
    STRUCTURE = "structural"


class Section(Model, StrEnum):
    TRENCH = "subduction trench"
    RIDGE = "spreading ridge"
    RIFT = "rift valley"
    TRANSFORM = "transform trough"
    BASIN = "structural basin"

    @property
    def treatment(self) -> terrain.Treatment:
        return terrain.BASIN if self == Section.BASIN else terrain.FAULT

    @staticmethod
    @override
    def coastal_run(f: "Formation") -> float:
        # A narrow, deep section needs room for its flank to reach the shore.
        return max(0.25 * f.width, abs(f.relief) / 0.30) if f.axis is not None else 0.0

    @staticmethod
    @override
    def coverage(frame: Frame) -> Field:
        f = frame.subject.domain
        inside = frame.coverage()
        if f.axis is None:
            return inside
        remaining = (0.5 - np.abs(frame.u)) * f.length
        return inside * smoothstep(0.0, min(0.5 * f.width, 0.4 * f.length), remaining)

    def sample(self, frame: Frame) -> tuple[Field, Field]:
        f = frame.subject.domain
        z = section(f, frame)
        return z, np.full_like(z, ROCKS[f.rock].hardness)


type Construction = MountainStyle | PlateauStyle | VolcanicStyle | ImpactStyle | Section


@dataclass(frozen=True)
class Formation:
    group: Group
    kind: str
    source: UUID
    rock: Rock
    bearing: float
    length: float
    width: float
    relief: float
    model: Construction
    profile: Profile | None
    # Coordinates relative to the subject centre so that chart shifts are lossless.
    axis: LineString | None = None
    marine: bool = False
    age_years: float | None = None
    heat: float = 0.0
    heat_reach: float = 0.0
    embedded: bool = False
    half_widths: tuple[float, ...] = ()
    crests: Crests = field(default_factory=Crests, compare=False, repr=False)


def section(f: Formation, frame: Frame) -> Field:
    u, v = frame.u, frame.v
    dx, dy, step, seed = frame.dx, frame.dy, frame.step, frame.seed
    model = f.model
    hw = 0.5 * f.width
    if f.half_widths:
        # Follow the same physical breadth as the parent tectonic band.
        stations = np.linspace(-0.5, 0.5, len(f.half_widths))
        v = v * hw / np.interp(u, stations, f.half_widths)
    r = 2 * np.abs(v)
    if model == Section.TRENCH:
        # V2 asymmetric foredeep and flexural rise in the oriented path frame.
        tv = fractal2d(
            dx, dy, seed + 2, Spectrum(hw * 0.75, 8, hurst=0.8, mode="billow"), pixel_span=step
        )
        fv = fractal2d(dx, dy, seed + 3, Spectrum(hw * 1.1, 7, hurst=0.82), pixel_span=step)
        foredeep = (1 - smoothstep(0.15, 1.15, np.abs(2 * v + 0.12))) * (
            0.72 + 0.34 * tv + 0.16 * fv
        )
        outer = 0.16 * (1 - smoothstep(0.0, 0.45, np.abs(2 * v - 0.82)))
        return foredeep - outer
    if model == Section.RIDGE:
        # Echelon spreading centres, each split by an axial graben.
        flank = max(0.065 * hw, min(0.40 * hw, f.relief / 0.3))
        n = max(1, round(0.8 * f.length / hw))
        rng = Stream(seed)
        breaks = np.cumsum(0.65 + 0.70 * rng.units(n))
        breaks = breaks / breaks.item(-1)
        starts = np.concatenate((np.zeros(1), breaks[:-1]))
        slot = np.searchsorted(starts[1:], u + 0.5)
        at = (u + 0.5 - starts[slot]) / (breaks[slot] - starts[slot])
        offsets = rng.units(n)
        shift = ((slot % 2) - 0.5) * 0.14 + (offsets[slot] - 0.5) * 0.06
        across = np.abs(v - shift) * f.width / flank
        noise = fractal2d(
            dx, dy, seed + 1, Spectrum(flank * 1.55, 12, hurst=0.85, mode="ridged"), pixel_span=step
        )
        high = np.exp(-across) * smoothstep(0.0, 0.14, np.minimum(at, 1 - at))
        graben = 0.42 * smoothstep(0.68, 0.96, high)
        return np.maximum(0.0, 0.42 * (1 - r) + 0.58 * high + 0.18 * noise - graben)
    if model == Section.BASIN:
        return smoothstep(1.0, 0.25, 2 * np.hypot(u, v)) * (1 + 0.4 * v)
    if model == Section.RIFT:
        return smoothstep(0.64, 0.28, r) - 0.28 * np.exp(-(((r - 0.72) / 0.17) ** 2))
    return np.exp(-((r / 0.23) ** 2))
