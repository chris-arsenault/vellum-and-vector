"""One physical definition per formation. Embedded parts share their host's relief."""

from dataclasses import dataclass, field
from enum import StrEnum
from uuid import UUID

import numpy as np
from shapely import LineString

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.landforms.impacts import ImpactStyle
from atlas.generation.copperhead.catalogues.landforms.mountains import Crests, MountainStyle
from atlas.generation.copperhead.catalogues.landforms.plateaus import PlateauStyle
from atlas.generation.copperhead.catalogues.landforms.profiles import Profile
from atlas.generation.copperhead.catalogues.landforms.volcanics import VolcanicStyle
from atlas.generation.materials.rock import ROCKS, Rock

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
    crests: Crests = field(default_factory=Crests, compare=False, repr=False)
