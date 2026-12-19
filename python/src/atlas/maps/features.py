"""Rows of a published map: features, samples, entities, history and files."""

import re
from typing import Self

from pydantic import Field, TypeAdapter, model_validator

from atlas.contracts import Contract, Identity, Record
from atlas.maps.geometry import Bounds, Geometry, Outline, Position
from atlas.maps.layout import Fraction, Name, Positive, check_bounds


def location(name: str) -> str:
    if not re.fullmatch(r"[A-Za-z0-9_-]+\.[a-z]+", name):
        raise ValueError("Invalid map asset location")
    return name


class Asset(Contract):
    id: Name
    media_type: Name
    location: Name
    byte_length: int = Field(ge=0, le=2**53 - 1)
    illustration: bool


class Column(Contract):
    key: str
    label: str
    numeric: bool


class CatalogValues(Contract):
    origin: str
    map_only: bool
    values: Record


class Relation(Contract):
    target_id: Identity
    target_map_id: Identity | None = None
    target_name: str
    kind: str


class LanguageShare(Contract):
    knowledge: Fraction
    use: Fraction


class Group(Contract):
    people: Name
    culture: str | None = None
    languages: list[str]
    naming_language: str | None = None
    language_shares: dict[Name, LanguageShare] | None = None
    religions: list[str]
    practices: list[str]
    practice_shares: dict[Name, Fraction] | None = None
    count: float = Field(ge=0)

    @model_validator(mode="after")
    def check_shares(self) -> Self:
        if self.naming_language is not None and self.naming_language not in self.languages:
            raise ValueError("Unlisted naming language")
        if self.language_shares is not None:
            shares = self.language_shares
            if (
                set(shares) != set(self.languages)
                or any(s.use > s.knowledge + 1e-12 for s in shares.values())
                or sum(s.use for s in shares.values()) > 1 + 1e-12
            ):
                raise ValueError("Invalid language shares")
        if self.practice_shares is not None:
            practices = self.practice_shares
            food = ("farming", "grazing", "gathering", "fishing")
            if (
                set(practices) != set(self.practices)
                or sum(practices.get(k, 0) for k in food) > 1 + 1e-12
            ):
                raise ValueError("Invalid practice shares")
        return self


GROUPS = TypeAdapter(list[Group])


class FeatureFields(Contract):
    id: Identity
    space_id: Identity
    entity_id: Identity | None = None
    place_id: Identity | None = None
    layer_id: str
    name: str | None = None
    kind: str
    type_id: str
    catalog: CatalogValues
    attributes: Record
    relations: list[Relation]
    causes: list[str]

    @model_validator(mode="after")
    def check_people(self) -> Self:
        if "groups" in self.attributes:
            GROUPS.validate_python(self.attributes["groups"], strict=True)
        return self


class Feature(FeatureFields):
    geometry: Geometry
    footprint: Outline | None = None


class PackedFeature(FeatureFields):
    geometry: bytes
    footprint: bytes | None


class Window(Contract):
    bounds: Bounds
    closed_east: bool
    closed_north: bool

    @model_validator(mode="after")
    def check_extent(self) -> Self:
        check_bounds(self.bounds)
        return self


class Section(Contract):
    id: str
    title: str
    records: list[Record]


class SampleFields(Contract):
    id: Name
    space_id: Identity
    window: Window
    cell_span: Positive
    center: Position
    measure: float = Field(ge=0)
    active: bool
    sections: list[Section]


class Sample(SampleFields):
    footprint: Outline


class PackedSample(SampleFields):
    footprint: bytes


class Entity(Contract):
    id: Identity
    name: str
    kind: str
    people: float | None
    places: float | None


class History(Contract):
    id: Identity
    title: str
    description: str
    epoch: float | None
    feature_ids: list[Identity]
    attributes: Record


class BatchFields(Contract):
    entities: list[Entity] = Field(default_factory=list[Entity])
    history: list[History] = Field(default_factory=list[History])
    assets: list[Asset] = Field(default_factory=list[Asset])
    columns: list[Column] = Field(default_factory=list[Column])


class Batch(BatchFields):
    features: list[Feature] = Field(default_factory=list[Feature])
    samples: list[Sample] = Field(default_factory=list[Sample])


class PackedBatch(BatchFields):
    features: list[PackedFeature]
    samples: list[PackedSample]
