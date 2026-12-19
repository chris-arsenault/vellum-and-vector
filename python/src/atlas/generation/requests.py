"""Generation inputs shared between interactive drafts and hosted jobs."""

from typing import Annotated, Literal

from pydantic import Field

from atlas.contracts import Contract, GeneratorVersion, MapId, MapRef
from atlas.generation.copperhead.controls import Coasts, Controls, Landforms, Tectonics
from atlas.gis.database import Record
from atlas.gis.layout import Outline
from atlas.gis.navigation import Region
from atlas.gis.queries import Bounds, Identity

__all__ = [
    "City",
    "Coasts",
    "Controls",
    "Defaults",
    "Detail",
    "Geography",
    "Ground",
    "Job",
    "Landforms",
    "LocalScale",
    "Progress",
    "Selection",
    "Source",
    "Tectonics",
]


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


class Defaults(Contract):
    action: Literal["defaults"]
    local: LocalScale | None = None

    def controls(self) -> Controls:
        controls = Controls.standard()
        return (
            controls.model_copy(update={"landforms": Landforms(prominence=4.0)})
            if self.local
            else controls
        )


class Selection(Contract):
    parent: MapRef
    space_id: Identity
    geometry: Outline
    feature_ids: list[Identity]
    region_path: list[Region]

    @property
    def parent_id(self) -> MapId:
        return self.parent.map_id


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


class Progress(Contract):
    empty: bool
    through: int
    parent: MapRef | None
    base: MapRef | None
    active: list[str]
