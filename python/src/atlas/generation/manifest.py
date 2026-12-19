"""Typed checkpoint references. Numerical products stay in their separate packs."""

from typing import Annotated, Literal, NewType
from uuid import UUID

from pydantic import BeforeValidator, Field, TypeAdapter

from atlas.contracts import Contract, MapId, MapRef, decode_cbor, identifier
from atlas.generation.packs import Pack, Store, manifest_key
from atlas.generation.requests import Coasts, Geography, Landforms, LocalScale, Tectonics
from atlas.gis.database import Record

ProductId = NewType("ProductId", UUID)
CheckpointId = NewType("CheckpointId", UUID)
type Id = Annotated[ProductId, BeforeValidator(identifier)]
type Checkpoint = Annotated[CheckpointId, BeforeValidator(identifier)]


class Scale(Contract):
    quality: Literal["draft", "standard", "fine"]
    level: int
    adaptive: int | None


# Private CBOR includes packed geometry and UUID bytes in pins and declarations.
# Keep their wire representation intact until the owning kernel decodes it.
type StoredValue = (
    bool | int | float | str | bytes | list[StoredValue] | dict[str, StoredValue] | None
)
type Pin = dict[str, StoredValue]


class Instructions(Contract):
    declarations: list[Pin]
    inherited: list[Pin]
    adopted_coasts: MapRef | None
    adopted_region: bool
    land: list[Pin]
    provinces: list[Pin]
    forms: list[Pin]
    heights: list[Pin]


class Settings(Contract):
    processes: Record
    scale: Scale
    geography: Geography | None
    local: LocalScale | None
    seed: int
    rolls: list[int] = Field(min_length=4, max_length=4)
    coasts: Coasts
    structure: Tectonics
    landforms: Landforms
    roughness: float
    instructions: Instructions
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

    @property
    def recipe(self) -> tuple[str, int, str]:
        return self.strategy, self.seed, self.instructions

    def satisfies(self, planned: "Origin") -> bool:
        """A planned origin names leading parent inputs. The stored one also holds its reads."""
        leading = self.inputs[: len(planned.inputs)]
        return self.recipe == planned.recipe and leading == planned.inputs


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
    parent: Annotated[MapId, BeforeValidator(identifier)] | None
    footprint: StoredValue
    settings: Settings
    checkpoint: Checkpoint
    products: dict[str, Product]
    parent_inputs: dict[str, Id]
    prior: list[Prior]
    surface: str | None


MANIFEST = TypeAdapter(Manifest)
HEAD = TypeAdapter(MapRef)


def live_head(store: Store, map_id: MapId) -> MapRef:
    key = f"{map_id}/head.avpk"
    if not store.exists(key):
        raise LookupError(f"Missing map head {key}")
    document = Pack.open(store, key, 6)
    if len(document.spans) != 1:
        raise ValueError("Expected a map head document")
    resolved = decode_cbor(document.chunk(0), HEAD)
    if resolved.map_id != map_id:
        raise ValueError("Map head identity mismatch")
    if not store.exists(manifest_key(resolved)):
        raise LookupError(f"Missing head manifest for map {map_id}")
    return resolved


def read(store: Store, ref: MapRef) -> Manifest:
    document = Pack.open(store, manifest_key(ref), 6)
    if len(document.spans) != 1:
        raise ValueError("Expected a checkpoint document")
    return decode_cbor(document.chunk(0), MANIFEST)
