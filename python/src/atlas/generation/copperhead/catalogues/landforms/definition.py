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
from atlas.generation.copperhead.grid import smoothstep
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
        from .sections import section

        f = frame.subject.domain
        z = section(f, frame.u, frame.v, dx=frame.dx, dy=frame.dy, step=frame.step, seed=frame.seed)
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
