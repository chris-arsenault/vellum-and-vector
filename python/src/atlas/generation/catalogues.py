"""Read the same authored data and weight functions as generation and naming."""

from typing import Annotated, Literal

import atlas_native
from pydantic import Field, JsonValue, TypeAdapter

from atlas.contracts import Contract
from atlas.gis.database import Record


class ListCatalogues(Contract):
    method: Literal["list"]


class Odds(Contract):
    catalogue: str
    inputs: str
    values: JsonValue


class Weigh(Contract):
    method: Literal["odds"]
    request: Odds


class Item(Contract):
    id: str
    facts: Record


class Inputs(Contract):
    id: str
    definition: Record = Field(alias="schema")
    typical: JsonValue


class Catalogue(Contract):
    id: str
    name: str
    about: str
    group: Literal["ground", "generation", "life", "peoples", "cities", "streets", "towns", "maps"]
    key: str
    definition: Record = Field(alias="schema")
    items: list[Item]
    weighed_by: list[Inputs]


class Weight(Contract):
    id: str
    weight: float
    share: float


COMMAND = TypeAdapter(Annotated[ListCatalogues | Weigh, Field(discriminator="method")])
CATALOGUES = TypeAdapter(list[Catalogue])
WEIGHTS = TypeAdapter(list[Weight])


def query(payload: Record) -> JsonValue:
    command = COMMAND.validate_python(payload)
    if isinstance(command, Weigh):
        raw = atlas_native.catalogue_odds(command.request.model_dump_json())
        return [
            weight.model_dump(mode="json") for weight in WEIGHTS.validate_json(raw, strict=True)
        ]
    rows = CATALOGUES.validate_json(atlas_native.catalogue_items(), strict=True)
    return [row.model_dump(mode="json") for row in rows]
