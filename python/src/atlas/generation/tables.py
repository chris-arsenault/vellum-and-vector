"""How an authored table is shown to a reader: its facts, their meaning and its odds."""

from collections.abc import Callable, Iterable
from dataclasses import dataclass, is_dataclass
from enum import StrEnum
from functools import cached_property
from typing import Literal, Protocol

from pydantic import ConfigDict, Field, JsonValue, TypeAdapter
from pydantic.alias_generators import to_camel
from pydantic.json_schema import JsonSchemaMode

from atlas.contracts import RECORD, Contract, Record

Group = Literal[
    "ground",
    "continents",
    "landforms",
    "magic",
    "peoples",
    "towns",
    "realms",
    "maps",
    "v2",
]

DEFINITIONS = TypeAdapter(dict[str, Record])
RECORDS = TypeAdapter(list[Record])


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
    group: Group
    key: str | None = Field(
        description="The name of a schema definition which refers to keys of this catalogue, if any do."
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
    key_schema: Record | None = Field(exclude=True)


class ItemOdds(Contract):
    id: str
    weight: float
    share: float = Field(description="The item's fraction of the total weight for these inputs.")


class Item(Protocol):
    @property
    def key(self) -> str: ...


class Reading[T]:
    """One kind of record, read and written by its own fields. The text under a field is its
    meaning."""

    def __init__(self, form: type[T]) -> None:
        self.form: type[T] = form
        # Pydantic takes settings for plain dataclasses only through a type which holds them.
        held: type[list[T]] = list[form]
        self.adapter: TypeAdapter[list[T]] = TypeAdapter(
            held,
            config=ConfigDict(
                extra="forbid",
                alias_generator=to_camel,
                serialize_by_alias=True,
                use_attribute_docstrings=True,
                arbitrary_types_allowed=True,
                allow_inf_nan=False,
            ),
        )

    def definitions(self, mode: JsonSchemaMode) -> dict[str, Record]:
        """This kind of record and every kind within it, by name."""
        definitions = DEFINITIONS.validate_python(self.adapter.json_schema(mode=mode)["$defs"])
        properties = RECORD.validate_python(definitions[self.form.__name__]["properties"])
        for name, meaning in self.inherited(mode).items():
            field = RECORD.validate_python(properties[name])
            properties[name] = {"description": meaning, **field}
        definitions[self.form.__name__]["properties"] = properties
        return definitions

    def inherited(self, mode: JsonSchemaMode) -> Record:
        """What the kinds it extends say of their fields. Pydantic reads only a record's own."""
        found: Record = {}
        for parent in reversed(self.form.__mro__[1:]):
            if is_dataclass(parent):
                fields = Reading(parent).definitions(mode)[parent.__name__]["properties"]
                for name, field in RECORD.validate_python(fields).items():
                    if meaning := RECORD.validate_python(field).get("description"):
                        found[name] = meaning
        return found

    def facts(self, item: T, *, unset: bool) -> Record:
        (written,) = RECORDS.validate_python(
            self.adapter.dump_python([item], mode="json", exclude_none=not unset)
        )
        return written

    def read(self, values: JsonValue) -> T:
        (item,) = self.adapter.validate_python([values])
        return item


def shown(kinds: Iterable[type], definitions: dict[str, Record]) -> Record:
    """A schema for a record of any of these kinds."""
    refs: list[JsonValue] = [{"$ref": f"#/$defs/{kind.__name__}"} for kind in kinds]
    return RECORD.validate_python({"$defs": definitions, "anyOf": refs})


class Odds[T](Protocol):
    """Anything which weighs every row of a table for causes a reader sets."""

    @property
    def id(self) -> str: ...
    def inputs(self) -> CatalogueInputs: ...
    def weights(self, rows: tuple[T, ...], values: JsonValue, /) -> list[float]: ...


@dataclass(frozen=True)
class Weighing[T, I]:
    """The rule by which the generator weighs an item against its causes."""

    typical: I
    weight: Callable[[T, I], float]

    @property
    def id(self) -> str:
        return type(self.typical).__name__

    @cached_property
    def reading(self) -> Reading[I]:
        return Reading(type(self.typical))

    def inputs(self) -> CatalogueInputs:
        reading = self.reading
        return CatalogueInputs(
            id=self.id,
            schema=shown([reading.form], reading.definitions("validation")),
            typical=reading.facts(self.typical, unset=True),
        )

    def weights(self, rows: tuple[T, ...], values: JsonValue, /) -> list[float]:
        causes = self.reading.read(values)
        return [self.weight(row, causes) for row in rows]


@dataclass(frozen=True, kw_only=True)
class Table[T: Item]:
    """An authored table, listed straight from the rows the generator draws on."""

    id: str
    name: str
    about: str
    group: Group
    rows: tuple[T, ...]
    key: type[StrEnum] | None = None
    odds: Odds[T] | None = None

    def listing(self) -> Catalogue:
        # Rows of one table can be of several kinds, each with facts of its own.
        kinds = {type(row): Reading(type(row)) for row in self.rows}
        definitions: dict[str, Record] = {}
        for kind in kinds.values():
            definitions |= kind.definitions("serialization")
        return Catalogue(
            id=self.id,
            name=self.name,
            about=self.about,
            group=self.group,
            key=self.key.__name__ if self.key else None,
            key_schema=(
                RECORD.validate_python(TypeAdapter(self.key).json_schema()) if self.key else None
            ),
            schema=shown(kinds, definitions),
            items=[
                ListedItem(
                    id=str(row.key),
                    facts=kinds[type(row)].facts(row, unset=False),
                )
                for row in self.rows
            ],
            weighed_by=[self.odds.inputs()] if self.odds else [],
        )

    def weigh(self, inputs: str, values: JsonValue) -> list[ItemOdds]:
        if self.odds is None or self.odds.id != inputs:
            raise ValueError(f"{self.id} is not weighed by {inputs}")
        weights = self.odds.weights(self.rows, values)
        total = sum(weights)
        return [
            ItemOdds(id=str(row.key), weight=weight, share=weight / total if total else 0.0)
            for row, weight in zip(self.rows, weights, strict=True)
        ]
