"""Read the same authored data and weight functions as generation and naming."""

import json
from functools import cache
from typing import Annotated, Literal

import atlas_native
from pydantic import Field, JsonValue, TypeAdapter

from atlas.contracts import Contract
from atlas.gis.database import Record


class ListCatalogues(Contract):
    method: Literal["list"]


class OddsRequest(Contract):
    catalogue: str
    inputs: str
    values: JsonValue


class Weigh(Contract):
    method: Literal["odds"]
    request: OddsRequest


class ListedItem(Contract):
    id: str = Field(description="The item's id in the form used by references.")
    facts: Record = Field(description="The item's key, name, description and authored facts.")


class CatalogueInputs(Contract):
    id: str = Field(description="The name of the input type, unique within this catalogue.")
    definition: Record = Field(
        alias="schema", description="The inputs' JSON schema and field descriptions."
    )
    typical: JsonValue = Field(description="A typical case for a reader to start with.")


class CatalogueListing(Contract):
    id: str
    name: str
    about: str
    group: Literal["ground", "generation", "life", "peoples", "cities", "streets", "towns", "maps"]
    key: str = Field(
        description="A schema definition with this name refers to keys of this catalogue."
    )
    definition: Record = Field(
        alias="schema",
        description="The items' JSON schema, including named definitions under $defs.",
    )
    items: list[ListedItem] = Field(description="Items in key order.")
    weighed_by: list[CatalogueInputs] = Field(
        description="Inputs that a reader can supply to explore the odds."
    )


class NativeCatalogue(CatalogueListing):
    key_schema: Record = Field(exclude=True)


class ItemOdds(Contract):
    id: str
    weight: float
    share: float = Field(description="The item's fraction of the total weight for these inputs.")


COMMAND = TypeAdapter(Annotated[ListCatalogues | Weigh, Field(discriminator="method")])
CATALOGUES = TypeAdapter(list[NativeCatalogue])


@cache
def catalogues() -> list[NativeCatalogue]:
    """The compiled catalogue definitions are fixed for the life of the process."""
    return CATALOGUES.validate_json(atlas_native.catalogue_items(), strict=True)


def query(payload: Record) -> JsonValue:
    command = COMMAND.validate_python(payload)
    if isinstance(command, Weigh):
        request = command.request
        weights = atlas_native.catalogue_weights(
            request.catalogue, request.inputs, json.dumps(request.values)
        )
        return [
            ItemOdds(id=key, weight=weight, share=share).model_dump(mode="json")
            for key, weight, share in weights
        ]
    return [row.model_dump(mode="json") for row in catalogues()]
