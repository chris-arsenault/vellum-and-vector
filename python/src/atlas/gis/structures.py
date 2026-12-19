"""Published building context and connections across levels and maps."""

import re
from typing import Annotated, Literal
from uuid import UUID

from atlas_native import structure_vocabulary
from pydantic import BeforeValidator, JsonValue, TypeAdapter

from atlas.contracts import Contract, Identity, MapRef, Record, ReferenceRead, arguments
from atlas.gis.database import Maps, first
from atlas.gis.inspection import bands, readings
from atlas.maps.geometry import Bounds, Position

CORNERS = TypeAdapter(list[Position])


class Site(ReferenceRead):
    method: Literal["site"]

    def answer(self, maps: Maps) -> object:
        return site(maps, *self.args)


class Connections(Contract):
    method: Literal["connections"]
    args: Annotated[tuple[MapRef, Identity], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> object:
        return connections(maps, *self.args)


class LevelNames(Contract):
    names: dict[str, str]
    cellar: str
    floor: str
    lowest: int
    highest: int
    about: str

    def label(self, number: int) -> str:
        pattern = self.cellar if number < 0 else self.floor
        return self.names.get(str(number), pattern.replace("{n}", str(abs(number))))


class Rules(Contract):
    kinds: list[str]
    landings: list[str]
    reaches_layers: list[str]
    reaches_structures: list[str]
    about: str


class Vocabulary(Contract):
    levels: LevelNames
    connections: Rules
    shell: Record


VOCABULARY = Vocabulary.model_validate_json(structure_vocabulary())


class Building(Contract):
    building_id: Identity
    name: str | None
    use: str | None
    address: str | None


class Context(Contract):
    primary: Identity
    name: str
    bounds: Bounds
    parent: MapRef | None
    site: Building | None
    structure: bool


def context(maps: Maps, ref: MapRef) -> Context:
    maps.require(ref.map_id)
    row = first(
        maps.revision(
            """
        SELECT jsonb_build_object('name',name,'primary',primary_space_id,'bounds',bounds,
        'site',real_scale->'site','structure',coalesce(real_scale->>'kind'='structure',false),
        'parent',CASE WHEN h.revision IS NOT NULL THEN jsonb_build_object(
          'mapId',parent_map_id,'revision',h.revision) END)
        FROM map.revisions r LEFT JOIN map.heads h ON h.map_id=r.parent_map_id
        WHERE r.map_id=%s AND r.revision=%s""",
            ref,
        )
    )
    return Context.model_validate(row)


class Target(Contract):
    id: Identity
    space: Identity
    name: str | None
    kind: str
    family: str
    floor: str | None

    def label(self, owner: Context) -> str:
        if owner.structure and self.space == owner.primary:
            return VOCABULARY.levels.label(0)
        if owner.structure and self.floor and re.fullmatch(r"level:-?[0-9]+", self.floor):
            return VOCABULARY.levels.label(int(self.floor[6:]))
        if owner.primary == self.space:
            return "surface"
        return "caves" if self.floor == "underground" else "another level"


def targets(maps: Maps, ref: MapRef, bounds: Bounds, families: list[str]) -> list[Target]:
    maps.require(ref.map_id)
    rows = maps.records(
        """SELECT jsonb_build_object('id',f.id,'space',space_id,'name',f.name,
        'kind',kind,'family',split_part(regexp_replace(layer_id,'^vector:',''),'@',1),'floor',s.floor)
        FROM map.features f JOIN map.spaces s ON (f.map_id,f.revision,f.space_id)=(s.map_id,s.revision,s.id)
        WHERE f.map_id=%s AND f.revision=%s AND f.geometry && ST_MakeEnvelope(%s,%s,%s,%s,0)
        AND split_part(regexp_replace(layer_id,'^vector:',''),'@',1)=ANY(%s)
        ORDER BY s.ordinal,f.id""",
        ref.map_id,
        ref.revision,
        *bounds,
        families,
    )
    return [Target.model_validate(r) for r in rows]


def connections(maps: Maps, ref: MapRef, feature_id: UUID) -> list[Record]:
    own = context(maps, ref)
    local = targets(maps, ref, own.bounds, ["structures"])
    source = next((t for t in local if t.id == feature_id), None)
    if not source:
        raise ValueError("Choose a stair, ladder or trapdoor on this map")
    rules = VOCABULARY.connections
    result: list[Record] = [
        {
            "featureId": str(target.id),
            "label": f"{target.name or target.kind} · {target.label(own)}",
        }
        for target in local
        if target.space != source.space and target.kind in rules.landings
    ]
    if own.parent and maps.allows(own.parent.map_id):
        parent = context(maps, own.parent)
        reached = ["structures", *rules.reaches_layers]
        for target in targets(maps, own.parent, own.bounds, reached):
            if own.site and target.id == own.site.building_id:
                continue
            if target.family in rules.reaches_layers or target.kind in rules.reaches_structures:
                result.append(
                    {
                        "featureId": str(target.id),
                        "mapId": str(own.parent.map_id),
                        "label": f"{target.name or target.kind} · {parent.name}, {target.label(parent)}",
                    }
                )
    return result


def shares(values: list[list[Record]]) -> list[JsonValue]:
    totals: dict[str, float] = {}
    active = [v for v in values if v]
    for row in active:
        for band in row:
            match = re.fullmatch(
                r"raster:magic:((?:confluence:)?[^:]+):coverage", str(band["layerId"])
            )
            value = band["value"]
            if match and isinstance(value, (float, int)) and value > 0:
                key = match[1]
                totals[key] = totals.get(key, 0) + min(1.0, value)
    return [
        {
            "system": key,
            "label": key[0].upper() + key[1:].replace(":", " "),
            "share": totals[key] / len(active),
        }
        for key in sorted(totals, key=lambda k: (-totals[k], k))
    ]


def building_record(
    maps: Maps, ref: MapRef, own: Context, site: Building
) -> tuple[Record, list[Position]]:
    maps.require(ref.map_id)
    rows = maps.records(
        """SELECT jsonb_build_object('name',name,'use',attributes->>'use',
        'address',attributes->>'address','street',attributes->>'street','ward',attributes->>'ward',
        'settlement',attributes->>'settlement','corners',ARRAY(SELECT ARRAY[ST_X(geom),ST_Y(geom)]
          FROM ST_DumpPoints(ST_ExteriorRing(ST_GeometryN(geometry,1)))))
        FROM map.features WHERE map_id=%s AND revision=%s AND space_id=%s AND id=%s""",
        ref.map_id,
        ref.revision,
        own.primary,
        site.building_id,
    )
    place: Record = {
        "name": site.name,
        "use": site.use,
        "address": site.address,
        "street": None,
        "ward": None,
        "settlement": None,
    }
    w, s, e, n = own.bounds
    corners: list[Position] = [[w, s], [e, s], [e, n], [w, n], [w, s]]
    if rows:
        building = rows[0]
        corners = CORNERS.validate_python(building.pop("corners"), strict=True) or [[0.0, 0.0]]
        place.update({k: v for k, v in building.items() if v is not None})
    cx = sum(p[0] for p in corners) / len(corners)
    cy = sum(p[1] for p in corners) / len(corners)
    return place, [[cx, cy], *[[x + (cx - x) * 0.2, y + (cy - y) * 0.2] for x, y in corners]]


def site(maps: Maps, ref: MapRef) -> Record:
    own = context(maps, ref)
    if own.site is None or own.parent is None:
        raise ValueError("Only a building's floors map has a site")
    place, points = building_record(maps, own.parent, own, own.site)
    x, y = points[0]
    values: list[list[Record]] = []
    nearby: list[Record] = []
    ancestor: MapRef | None = own.parent
    for _ in range(4):
        if not ancestor or not maps.allows(ancestor.map_id):
            break
        if not any(values):
            magic = [
                band
                for band in bands(maps, ancestor, own.primary)
                if band.layer.startswith("raster:magic:")
            ]
            values = readings(maps, ancestor, points, magic)
        nearby.extend(
            maps.records(
                """
          WITH probe AS (SELECT ST_Point(%s,%s) p)
          SELECT jsonb_build_object('mapId',f.map_id,'featureId',f.id,'spaceId',space_id,
          'name',coalesce(f.name,kind),'kind',kind,'distance',round((SELECT min(ST_Distance(geom,p))
             FROM ST_DumpPoints(f.geometry))::numeric,1))
          FROM map.features f JOIN map.spaces s ON (f.map_id,f.revision,f.space_id)=(s.map_id,s.revision,s.id)
          CROSS JOIN probe WHERE f.map_id=%s AND f.revision=%s AND f.space_id=%s
          AND regexp_replace(layer_id,'^vector:','') LIKE 'magic%%'
          AND geometry && ST_Expand(p,150/metres_per_unit) ORDER BY f.id""",
                x,
                y,
                ancestor.map_id,
                ancestor.revision,
                own.primary,
            )
        )
        try:
            ancestor = context(maps, ancestor).parent
        except LookupError:
            break
    nearby.sort(key=lambda f: float(str(f["distance"])))
    return {"place": place, "magic": shares(values), "features": list[JsonValue](nearby)}
