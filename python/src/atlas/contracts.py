"""Public map commands. JSON and CBOR use the same camel-case wire keys."""

from io import BytesIO
from typing import Annotated, Literal, NewType, TypeGuard
from uuid import UUID

import cbor2
from pydantic import BaseModel, BeforeValidator, ConfigDict, Field, JsonValue, TypeAdapter
from pydantic.alias_generators import to_camel

GeneratorVersion = Literal[2, 3]
GENERATOR_VERSION = TypeAdapter(GeneratorVersion | None)

MapId = NewType("MapId", UUID)
RevisionId = NewType("RevisionId", UUID)


class Contract(BaseModel):
    model_config = ConfigDict(
        strict=True,
        extra="forbid",
        frozen=True,
        alias_generator=to_camel,
        validate_by_name=True,
        serialize_by_alias=True,
        allow_inf_nan=False,
    )


def identifier(value: object) -> UUID:
    if isinstance(value, UUID):
        identity = value
    elif isinstance(value, bytes):
        identity = UUID(bytes=value)
    elif isinstance(value, str) and len(value.replace("-", "")) == 32:
        identity = UUID(hex=value)
    else:
        raise ValueError("Expected a UUID")
    if not identity.int:
        raise ValueError("Choose a map revision")
    return identity


type Identity = Annotated[UUID, BeforeValidator(identifier)]
type Record = dict[str, JsonValue]


RECORD = TypeAdapter(Record)


class MapRef(Contract):
    map_id: Annotated[MapId, BeforeValidator(identifier)]
    revision: Annotated[RevisionId, BeforeValidator(identifier)]


def _array(value: object) -> TypeGuard[list[object]]:
    return isinstance(value, list)


def arguments(value: object) -> object:
    # CBOR arrays decode as lists. Keep tuple arity checks and strict field types.
    if _array(value):
        return tuple(value)
    return value


class ReferenceRead(Contract):
    args: Annotated[tuple[MapRef], BeforeValidator(arguments)]


class Open(ReferenceRead):
    method: Literal["open"]


class Layers(ReferenceRead):
    method: Literal["layers"]


type Read = Open | Layers
READ = TypeAdapter(Annotated[Read, Field(discriminator="method")])


def decode_cbor[T](payload: bytes, contract: TypeAdapter[T]) -> T:
    stream = BytesIO(payload)
    try:
        result = contract.validate_python(
            cbor2.load(stream, allow_duplicate_keys=False), by_alias=True, by_name=False
        )
    except cbor2.CBORDecodeError as exc:
        raise ValueError("Invalid CBOR") from exc
    if stream.read(1):
        raise ValueError("Unexpected data after CBOR command")
    return result


def decode_json[T](payload: bytes, contract: TypeAdapter[T]) -> T:
    return contract.validate_json(payload, by_alias=True, by_name=False)


def optional(value: object) -> object:
    return None if value is cbor2.undefined else value


# JavaScript facades can send an explicitly unset filter as CBOR undefined.
type Filter[T] = Annotated[T | None, BeforeValidator(optional)]
