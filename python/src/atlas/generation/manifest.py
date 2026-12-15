"""Typed checkpoint references. Numerical products stay in their separate packs."""

from typing import Annotated, Literal, NewType
from uuid import UUID

from pydantic import BeforeValidator, Field, JsonValue, TypeAdapter

from atlas.contracts import Contract, MapRef, decode_cbor, identifier
from atlas.generation.packs import Pack, Store
from atlas.generation.requests import Coasts, Geography, Landforms, LocalScale, Structure
from atlas.gis.database import Record

ProductId = NewType("ProductId", UUID)
CheckpointId = NewType("CheckpointId", UUID)
type Id = Annotated[ProductId, BeforeValidator(identifier)]
type Checkpoint = Annotated[CheckpointId, BeforeValidator(identifier)]


class Scale(Contract):
    quality: Literal["draft", "standard", "fine"]
    level: int
    adaptive: int | None


class Settings(Contract):
    processes: Record
    scale: Scale
    geography: Geography | None
    local: LocalScale | None
    seed: int
    rolls: list[int] = Field(min_length=4, max_length=4)
    coasts: Coasts
    structure: Structure
    landforms: Landforms
    roughness: float
    instructions: Record
    through: int = Field(ge=0)


class Reference(Contract):
    revision_id: Id = Field(alias="revision_id")
    key: str
    kind: int = Field(ge=1, le=6)


class Origin(Contract):
    notices: dict[str, str] = Field(default_factory=dict[str, str])
    owner: str
    producer: str
    strategy: str
    seed: int
    instructions: str
    inputs: list[str]
    base: str | None
    cause: str | None
    change: Literal["Whole"] | dict[Literal["Local"], list[float]]


class Product(Contract):
    id: Id
    origin: Origin
    pack: Reference


class Prior(Contract):
    checkpoint: Checkpoint
    reference: MapRef


class Manifest(Contract):
    frame: list[float] = Field(min_length=4, max_length=4)
    space: str
    world: str
    parent: MapRef | None
    footprint: JsonValue
    settings: Settings
    checkpoint: Checkpoint
    products: dict[str, Product]
    prior: list[Prior] = Field(default_factory=list[Prior])
    surface: str | None


MANIFEST = TypeAdapter(Manifest)


def read(store: Store, ref: MapRef) -> Manifest:
    document = Pack.open(store, f"{ref.map_id}/manifests/{ref.revision}.avpk", 6)
    if len(document.spans) != 1:
        raise ValueError("Expected a checkpoint document")
    return decode_cbor(document.chunk(0), MANIFEST)
