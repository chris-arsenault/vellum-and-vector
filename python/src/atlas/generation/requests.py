"""Generation inputs shared between interactive drafts and hosted jobs."""

from typing import Annotated, Literal

from pydantic import Field

from atlas.contracts import Contract, GeneratorVersion, MapRef
from atlas.gis.database import Record
from atlas.gis.layout import Outline
from atlas.gis.navigation import Region
from atlas.gis.queries import Bounds, Identity


class City(Contract):
    kind: Literal["city"]


class Detail(Contract):
    kind: Literal["street", "ground"]
    hex_size: Literal["1.5m", "3m", "10m", "30m", "100m", "300m"]


type LocalScale = Annotated[City | Detail, Field(discriminator="kind")]


class Geography(Contract):
    cylindrical: bool
    south: float
    north: float
    projection: Literal["equalArea", "evenDegrees"]


class Coasts(Contract):
    count: int = Field(default=5, ge=0, le=65535)
    size_variation: float = 0.65
    land_fraction: float = 0.46
    fragmentation: float = 0.36
    roughness: float = 0.55


class Structure(Contract):
    orientation: float = 0.4
    activity: float = 0.5
    diversity: float = 0.75
    spacing: float = 0.3


class Landforms(Contract):
    rarity: float = 0.35
    asymmetry: float = 0.5
    prominence: float = 2200.0
    width: float = 0.32
    branching: int = Field(default=3, ge=0, le=255)
    density: float = 0.8


class Controls(Contract):
    coasts: Coasts
    structure: Structure
    landforms: Landforms
    roughness: float


class Defaults(Contract):
    action: Literal["defaults"]
    local: LocalScale | None = None

    def controls(self) -> Controls:
        forms = Landforms(prominence=4.0) if self.local else Landforms()
        return Controls(coasts=Coasts(), structure=Structure(), landforms=forms, roughness=0.65)


class Selection(Contract):
    parent: MapRef
    space_id: Identity
    geometry: Outline
    feature_ids: list[Identity]
    region_path: list[Region]


class Ground(Contract):
    generator_version: GeneratorVersion | None = None
    quality: Literal["draft", "standard", "fine"] | None = None
    adaptive: Annotated[int, Field(ge=0, le=255)] | None = None
    selection: Selection | None = None
    local: LocalScale | None = None
    adopt: MapRef | None = None
    centered_width: float | None = None
    framing: Literal["auto", "sheet", "outline"] = "auto"
    frame: Bounds | None = None


class Source(Ground):
    map: MapRef | None = None
    controls: Controls | None = None
    geography: Geography | None = None
    seed: Annotated[int, Field(ge=-(2**31), lt=2**31)] | None = None


class Job(Source):
    name: str
    edit: Record | None = None
    target_through: Annotated[int, Field(ge=0)] | None = None

    @property
    def kind(self) -> Literal["world", "refine", "advance", "adopt", "vary"]:
        if self.selection:
            return "refine"
        if self.edit is not None:
            return "vary"
        if self.map:
            return "advance"
        return "adopt" if self.adopt else "world"
