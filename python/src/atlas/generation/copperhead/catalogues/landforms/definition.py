"""One physical definition per formation. Embedded parts share their host's relief."""

from collections.abc import Callable
from dataclasses import dataclass, field
from enum import StrEnum
from math import atan2, ceil, cos, hypot, pi, sin
from typing import Protocol, Self, override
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
from atlas.generation.copperhead.subjects import Subject
from atlas.generation.materials.rock import ROCKS, Rock

from . import terrain
from .sampling import Frame, Model


class Group(StrEnum):
    OROGEN = "orogens"
    PLATFORM = "platforms"
    VOLCANO = "volcanics"
    IMPACT = "impacts"
    STRUCTURE = "structural"


type Sites = tuple[float, list[tuple[float, float, float]]]
type Placement = Callable[[Formation, LineString, Stream], Sites]


def terminal(_f: "Formation", _line: LineString, _rng: Stream) -> Sites:
    return 0.0, []


def axial(f: "Formation", line: LineString, rng: Stream) -> Sites:
    hw = f.width / 2
    mountain = f.group == Group.OROGEN
    spacing = (0.72 if mountain else 1.55) * hw
    places: list[tuple[float, float, float]] = []
    count = ceil(line.length / spacing)
    for i in range(count):
        start = line.interpolate(i / count, normalized=True)
        end = line.interpolate((i + 1) / count, normalized=True)
        mid = line.interpolate((i + 0.5) / count, normalized=True)
        along = atan2(end.y - start.y, end.x - start.x)
        for side in (-1, 1) if mountain else (1,):
            angle = along + side * (rng.uniform(1.05, 1.48) if mountain else pi / 2)
            r = hw * (rng.uniform(0.55, 1.85) if mountain else rng.uniform(0.95, 1.4))
            places.append(
                (mid.x + r * cos(angle), mid.y + r * sin(angle), angle if mountain else along)
            )
    return spacing, places


def sector(f: "Formation", _line: LineString, rng: Stream) -> Sites:
    hw = f.width / 2
    places: list[tuple[float, float, float]] = []
    face = f.bearing + pi / 2 + rng.uniform(-0.75, 0.75)
    sweep = rng.uniform(0.95, 1.75)
    for i in range(5):
        angle = face + (i / 4 - 0.5) * sweep
        theta = angle - f.bearing
        r = rng.uniform(1.18, 1.54) / hypot(2 * cos(theta) / f.length, sin(theta) / hw)
        places.append((r * cos(angle), r * sin(angle), f.bearing))

    return 1.55 * hw, places


def natural(f: "Formation", line: LineString, rng: Stream) -> Sites:
    """Default for authored forms that supply geometry without a specific recipe."""
    place = axial if isinstance(f.model, MountainStyle) else sector
    return place(f, line, rng)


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


class ReliefForm(StrEnum):
    """Select placement and margin together. The stored display label never drives refinement."""

    place: Placement

    margin: str
    section: Section | None

    def __new__(
        cls, label: str, place: Placement, margin: str = "plateau", section: Section | None = None
    ) -> Self:
        entry = str.__new__(cls, label)
        entry._value_ = label
        entry.place = place
        entry.margin = margin
        entry.section = section
        return entry

    CORDILLERA = "cordillera", axial
    FOLD_BELT = "fold belt", axial
    FAULT_BLOCK = "fault block", axial
    UPLAND_DOME = "upland dome", terminal
    SPUR = "foothill spur", terminal
    BASIN = "basin", terminal, "basin", Section.BASIN
    TABLELAND = "tableland", sector
    RIM_SCARP = "rim scarp", axial
    MESA = "mesa", sector
    OUTCROP = "outcrop", terminal
    CUESTA = "cuesta", axial
    LAVA_PLATEAU = "lava plateau", sector, "lava_plateau"
    BUTTE = "butte", sector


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
    placement: Placement = natural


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


type Feature = Subject[Formation]


class Landforms(Protocol):
    @property
    def formations(self) -> tuple[Feature, ...]: ...
