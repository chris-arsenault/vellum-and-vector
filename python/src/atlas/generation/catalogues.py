"""Read the same authored data and weight functions as generation and naming."""

import json
from collections.abc import Mapping
from enum import StrEnum
from functools import cache
from typing import Annotated, Literal

import atlas_native
from pydantic import Field, JsonValue, TypeAdapter

from atlas.contracts import Contract
from atlas.gis.database import RECORD, Record

from .materials import MaterialFacts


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


class Catalogue(CatalogueListing):
    key_schema: Record = Field(exclude=True)


class ItemOdds(Contract):
    id: str
    weight: float
    share: float = Field(description="The item's fraction of the total weight for these inputs.")


COMMAND = TypeAdapter(Annotated[ListCatalogues | Weigh, Field(discriminator="method")])
CATALOGUES = TypeAdapter(list[Catalogue])


def ground_catalogue[K: StrEnum](
    key: type[K],
    model: type[MaterialFacts[K]],
    name: str,
    about: str,
    rows: Mapping[K, MaterialFacts[K]],
) -> Catalogue:
    return Catalogue(
        id=key.__name__.lower(),
        name=name,
        about=about,
        group="ground",
        key=key.__name__,
        key_schema=RECORD.validate_python(TypeAdapter(key).json_schema()),
        schema=RECORD.validate_python(model.model_json_schema(mode="serialization")),
        items=[
            ListedItem(id=k.value, facts=RECORD.validate_python(rows[k].model_dump(mode="json")))
            for k in key
        ],
        weighed_by=[],
    )


@cache
def catalogues() -> list[Catalogue]:
    """Preserve listing order and reference schemas across both languages."""
    from .materials import crust, rock

    return [
        ground_catalogue(rock.Rock, rock.RockFacts, rock.NAME, rock.ABOUT, rock.ROCKS),
        ground_catalogue(crust.Crust, crust.CrustFacts, crust.NAME, crust.ABOUT, crust.CRUSTS),
        *(
            CATALOGUES.validate_json(atlas_native.catalogue_items(), strict=True)
            if hasattr(atlas_native, "catalogue_items")
            else []
        ),
    ]


def query(payload: Record) -> JsonValue:
    command = COMMAND.validate_python(payload)
    if isinstance(command, Weigh):
        if not hasattr(atlas_native, "catalogue_weights"):
            raise ValueError("This host has no weighted catalogues")
        request = command.request
        weights = atlas_native.catalogue_weights(
            request.catalogue, request.inputs, json.dumps(request.values)
        )
        return [
            ItemOdds(id=key, weight=weight, share=share).model_dump(mode="json")
            for key, weight, share in weights
        ]
    return [row.model_dump(mode="json") for row in catalogues()]
