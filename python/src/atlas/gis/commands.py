"""Vector editing commands accepted on the existing CBOR editing route."""

from typing import Annotated, Literal

from pydantic import BeforeValidator, Field

from atlas.contracts import (
    Contract,
    Identity,
    MapId,
    MapRef,
    Record,
    ReferenceRead,
    arguments,
    identifier,
)
from atlas.gis.painting import XY
from atlas.maps.geometry import Geometry


class Drawing(Contract):
    creator_layer: Identity | None = None


class Create(Drawing):
    command: Literal["create"]
    layer_id: str
    kind: str
    name: str | None = None
    geometry: Geometry
    attributes: Record


class Reshape(Contract):
    command: Literal["reshape"]
    id: Identity
    geometry: Geometry


class Selection(Contract):
    ids: list[Identity]


class Transform(Contract):
    translate: XY
    rotate: float
    scale: float
    about: XY


class Apply(Selection):
    command: Literal["transform"]
    transform: Transform


class Duplicate(Selection):
    command: Literal["duplicate"]
    offset: XY


class Delete(Selection):
    command: Literal["delete"]


class Attributes(Selection):
    command: Literal["setAttributes"]
    name: str | None = None
    attributes: Record


class Style(Selection):
    command: Literal["pasteStyle"]
    source: Identity


class AddLayer(Contract):
    command: Literal["addLayer"]
    name: str


class Rename(Contract):
    command: Literal["renameLayer"]
    id: Identity
    name: str


class Lock(Contract):
    command: Literal["lockLayer"]
    id: Identity
    locked: bool


class Move(Selection):
    command: Literal["moveToLayer"]
    layer: Identity


class RemoveLayer(Contract):
    command: Literal["mergeDown", "deleteLayer"]
    id: Identity


class Place(Drawing):
    command: Literal["place"]
    layer_id: str
    kind: str
    name: str | None = None
    at: XY
    rotation: float
    scale: float


class Scatter(Drawing):
    command: Literal["scatter"]
    layer_id: str
    kind: str
    outline: Geometry
    spacing: float
    seed: int = Field(ge=0, le=2**32 - 1)


class Street(Drawing):
    command: Literal["drawStreet"]
    road_class: str
    geometry: Geometry
    name: str | None = None


class Building(Drawing):
    command: Literal["placeBuilding"]
    building_use: str
    at: XY
    name: str | None = None


class AddLevel(Contract):
    command: Literal["addLevel"]
    below: bool


class RemoveLevel(Contract):
    command: Literal["removeLevel"]
    space_id: Identity


class Target(Contract):
    map_id: Annotated[MapId, BeforeValidator(identifier)] | None = None
    feature_id: Identity


class Connect(Contract):
    command: Literal["connect", "disconnect"]
    id: Identity
    target: Target


type Command = Annotated[
    Create
    | Reshape
    | Apply
    | Duplicate
    | Delete
    | Attributes
    | Style
    | AddLayer
    | Rename
    | Lock
    | Move
    | RemoveLayer
    | Place
    | Scatter
    | Street
    | Building
    | AddLevel
    | RemoveLevel
    | Connect,
    Field(discriminator="command"),
]


class Edit(Contract):
    method: Literal["edit"]
    args: Annotated[tuple[MapRef, Command], BeforeValidator(arguments)]


class Replay(ReferenceRead):
    method: Literal["history", "undo", "redo"]
