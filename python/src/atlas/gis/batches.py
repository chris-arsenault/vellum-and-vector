"""Write bounded batches of published records. Use set operations for geometry and relations."""

from typing import Self

from pydantic import Field, TypeAdapter, model_validator

from atlas.contracts import Contract, MapRef
from atlas.gis.database import Maps, Record
from atlas.gis.layout import Fraction, Name, Outline, Positive, check_bounds
from atlas.gis.queries import Bounds, Geometry, Identity, Position
from atlas.gis.storage import location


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


class Feature(Contract):
    id: Identity
    space_id: Identity
    entity_id: Identity | None = None
    place_id: Identity | None = None
    layer_id: str
    name: str | None = None
    kind: str
    type_id: str
    catalog: CatalogValues
    geometry: Geometry
    footprint: Outline | None = None
    attributes: Record
    relations: list[Relation]
    causes: list[str]

    @model_validator(mode="after")
    def check_people(self) -> Self:
        if "groups" in self.attributes:
            GROUPS.validate_python(self.attributes["groups"], strict=True)
        return self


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


class Sample(Contract):
    id: Name
    space_id: Identity
    footprint: Outline
    window: Window
    cell_span: Positive
    center: Position
    measure: float = Field(ge=0)
    active: bool
    sections: list[Section]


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


class Batch(Contract):
    features: list[Feature] = Field(default_factory=list[Feature])
    samples: list[Sample] = Field(default_factory=list[Sample])
    entities: list[Entity] = Field(default_factory=list[Entity])
    history: list[History] = Field(default_factory=list[History])
    assets: list[Asset] = Field(default_factory=list[Asset])
    columns: list[Column] = Field(default_factory=list[Column])


FEATURES = TypeAdapter(list[Feature])
SAMPLES = TypeAdapter(list[Sample])


def write_features(maps: Maps, r: MapRef, features: list[Feature]) -> None:
    if not features:
        return
    raw = FEATURES.dump_json(features, exclude_none=True, by_alias=True).decode()
    result = maps.db.execute(
        """INSERT INTO map.features(map_id,revision,id,space_id,layer_id,type_id,kind,
        name,entity_id,place_id,origin,map_only,geometry,footprint,attributes,catalog,causes)
        SELECT l.map_id,l.revision,(f->>'id')::uuid,l.space_id,l.id,t.id,f->>'kind',f->>'name',
        (f->>'entityId')::uuid,(f->>'placeId')::uuid,f#>>'{catalog,origin}',(f#>>'{catalog,mapOnly}')::boolean,
        ST_SetSRID(ST_GeomFromGeoJSON(f->'geometry'),0),ST_SetSRID(ST_GeomFromGeoJSON(f->'footprint'),0),
        f->'attributes',jsonb_build_object('values',f#>'{catalog,values}'),
        ARRAY(SELECT jsonb_array_elements_text(f->'causes'))
        FROM jsonb_array_elements(%s::jsonb) f
        JOIN map.layers l ON l.id=f->>'layerId' AND l.space_id=(f->>'spaceId')::uuid AND l.source=1
        JOIN map.feature_types t ON (t.map_id,t.revision,t.layer)=(l.map_id,l.revision,l.ordinal)
         AND t.id=f->>'typeId' WHERE l.map_id=%s AND l.revision=%s""",
        (raw, r.map_id, r.revision),
    )
    if result.rowcount != len(features):
        raise ValueError("Feature must belong to a published vector type in its space")
    if any(f.relations for f in features):
        maps.db.execute(
            """INSERT INTO map.relations
            SELECT %s,%s,(f->>'id')::uuid,i-1,v->>'kind',(v->>'targetId')::uuid,
            (v->>'targetMapId')::uuid,v->>'targetName' FROM jsonb_array_elements(%s::jsonb) f
            CROSS JOIN LATERAL jsonb_array_elements(f->'relations') WITH ORDINALITY rel(v,i)""",
            (r.map_id, r.revision, raw),
        )


def write_samples(maps: Maps, r: MapRef, samples: list[Sample]) -> None:
    if not samples:
        return
    raw = SAMPLES.dump_json(samples, by_alias=True).decode()
    result = maps.db.execute(
        """INSERT INTO map.samples
        SELECT s.map_id,s.revision,v->>'id',s.id,ST_SetSRID(ST_GeomFromGeoJSON(v->'footprint'),0),
        (v#>>'{window,bounds,0}')::float8,(v#>>'{window,bounds,1}')::float8,
        (v#>>'{window,bounds,2}')::float8,(v#>>'{window,bounds,3}')::float8,
        (v#>>'{window,closedEast}')::bool,(v#>>'{window,closedNorth}')::bool,
        (v->>'cellSpan')::float8,(v#>>'{center,0}')::float8,(v#>>'{center,1}')::float8,
        (v#>>'{center,2}')::float8,(v->>'measure')::float8,(v->>'active')::bool,
        nullif(v->'sections','[]'::jsonb)
        FROM jsonb_array_elements(%s::jsonb) v JOIN map.spaces s ON s.id=(v->>'spaceId')::uuid
        WHERE s.map_id=%s AND s.revision=%s""",
        (raw, r.map_id, r.revision),
    )
    if result.rowcount != len(samples):
        raise ValueError("Sample is outside the map's coordinate spaces")


def write_asset(maps: Maps, r: MapRef, asset: Asset) -> None:
    if maps.storage.size(location(asset.location)) != asset.byte_length:
        raise ValueError("Published asset length mismatch")
    maps.db.execute(
        "INSERT INTO map.assets VALUES(%s,%s,%s,%s,%s,%s,%s)",
        (
            r.map_id,
            r.revision,
            asset.id,
            asset.media_type,
            asset.location,
            asset.byte_length,
            asset.illustration,
        ),
    )


def write_batch(maps: Maps, r: MapRef, batch: Batch) -> None:
    key = (r.map_id, r.revision)
    for col in batch.columns:
        maps.db.execute(
            """INSERT INTO map.registry_columns VALUES(%s,%s,%s,%s,%s,
            (SELECT count(*) FROM map.registry_columns WHERE map_id=%s AND revision=%s))
            ON CONFLICT(map_id,revision,key) DO UPDATE SET numeric=map.registry_columns.numeric OR excluded.numeric""",
            (*key, col.key, col.label, col.numeric, *key),
        )
    write_features(maps, r, batch.features)
    write_samples(maps, r, batch.samples)
    for entity in batch.entities:
        maps.db.execute(
            "INSERT INTO map.entities VALUES(%s,%s,%s,%s::jsonb)",
            (*key, entity.id, entity.model_dump_json()),
        )
    for event in batch.history:
        maps.db.execute(
            """INSERT INTO map.history VALUES(%s,%s,%s,%s::jsonb,
            (SELECT count(*) FROM map.history WHERE map_id=%s AND revision=%s))""",
            (*key, event.id, event.model_dump_json(), *key),
        )
        if event.feature_ids:
            maps.db.execute(
                "INSERT INTO map.history_features SELECT %s,%s,%s,unnest(%s::uuid[])",
                (*key, event.id, list(set(event.feature_ids))),
            )
    for asset in batch.assets:
        write_asset(maps, r, asset)
