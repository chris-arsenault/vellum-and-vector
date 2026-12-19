"""Pick published cells and features and read individual GeoTIFF tiles."""

from functools import partial
from typing import Annotated, Literal
from uuid import UUID

from atlas_native import raster_samples
from pydantic import BeforeValidator, Field, JsonValue

from atlas.contracts import Contract, Filter, Identity, MapRef, Record, arguments
from atlas.gis.assets import lookup
from atlas.gis.database import Maps
from atlas.gis.queries import FeatureQuery, collect, space
from atlas.maps.geometry import Bounds, Point, Polygon, Position
from atlas.maps.layout import Space


class InspectionRequest(Contract):
    space_id: Identity
    position: Position
    tolerance: Filter[Annotated[float, Field(ge=0)]] = None
    feature_ids: Filter[list[Identity]] = None
    layer_ids: Filter[list[str]] = None


class Inspect(Contract):
    method: Literal["inspect"]
    args: Annotated[tuple[MapRef, InspectionRequest], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> object:
        return inspect(maps, *self.args)


class Band(Contract):
    layer: str
    asset: str
    bounds: Bounds
    width: int = Field(gt=0)
    height: int = Field(gt=0)
    value: int = Field(gt=0)
    coverage: int | None
    unit: str
    label: str
    display: Record
    categories: dict[str, str]

    def pixel(self, point: Position) -> tuple[int, int] | None:
        x, y = point[:2]
        w, s, e, n = self.bounds
        if not (w <= x <= e and s <= y <= n and w < e and s < n):
            return None
        return min(int((x - w) / (e - w) * self.width), self.width - 1), min(
            int((n - y) / (n - s) * self.height), self.height - 1
        )

    def reading(self, value: float) -> Record:
        return {
            "layerId": self.layer,
            "bandId": "value",
            "value": value,
            "label": self.label,
            "unit": self.unit,
            "display": self.display,
            "category": self.categories.get(str(int(value))) if value.is_integer() else None,
        }

    def sample(
        self, maps: Maps, ref: MapRef, points: list[Position], result: list[list[Record]]
    ) -> None:
        indices: list[tuple[int, int, int]] = []
        positions: list[int] = []
        for i, point in enumerate(points):
            if at := self.pixel(point):
                positions.append(i)
                indices.append((self.value, *at))
                if self.coverage:
                    indices.append((self.coverage, *at))
        if indices:
            asset = lookup(maps, ref, self.asset)
            values = iter(
                raster_samples(asset.byte_length, partial(asset.read, maps.storage), indices)
            )
            for j in positions:
                value = next(values)
                if not self.coverage or next(values) > 0:
                    result[j].append(self.reading(value))


def bands(maps: Maps, ref: MapRef, space_id: UUID) -> list[Band]:
    """Every measured layer of a space, in display order."""
    maps.require(ref.map_id)
    rows = maps.records(
        """
        SELECT jsonb_build_object('layer',l.id,'asset',l.asset_id,'width',width,'height',height,'bounds',bounds,
          'value',band_indices[b.ordinal+1],'coverage',band_indices[c.ordinal+1],
          'unit',b.unit,'label',b.name,'display',jsonb_build_object('unit',b.display_unit,'factor',b.display_factor),
          'categories',coalesce((SELECT jsonb_object_agg(value,label) FROM map.categories cat
            WHERE (cat.map_id,cat.revision,cat.layer,cat.band)=(b.map_id,b.revision,b.layer,b.ordinal)),'{}'))
        FROM map.layers l JOIN map.bands b ON (l.map_id,l.revision,l.ordinal)=(b.map_id,b.revision,b.layer) AND b.id='value'
        LEFT JOIN map.bands c ON (l.map_id,l.revision,l.ordinal)=(c.map_id,c.revision,c.layer) AND c.id='coverage'
        WHERE l.map_id=%s AND l.revision=%s AND l.space_id=%s AND l.source IN (0,2)
        ORDER BY l.ordinal""",
        ref.map_id,
        ref.revision,
        space_id,
    )
    return [Band.model_validate(row) for row in rows]


def readings(
    maps: Maps, ref: MapRef, points: list[Position], measured: list[Band]
) -> list[list[Record]]:
    result: list[list[Record]] = [[] for _ in points]
    for band in measured:
        band.sample(maps, ref, points, result)
    return result


def samples(maps: Maps, ref: MapRef, space_id: UUID, frame: Space, point: Position) -> list[Record]:
    return maps.records(
        """
        WITH input AS (SELECT ST_Point(%s,%s) pt,%s::float8 p,%s::float8 periodic),
        hits AS (SELECT s.*,p,ST_Y(pt) y,CASE WHEN periodic IS NOT NULL AND
           ST_X(pt) NOT BETWEEN window_west AND window_east
           THEN ST_X(pt)+floor(((window_west+window_east)/2-ST_X(pt))/periodic+0.5)*periodic
           ELSE ST_X(pt) END x FROM map.samples s CROSS JOIN input
           WHERE map_id=%s AND revision=%s AND space_id=%s AND ST_Covers(geometry,pt))
        SELECT jsonb_build_object('id',id,'spaceId',space_id,'footprint',ST_AsGeoJSON(geometry,17)::jsonb,
          'window',jsonb_build_object('bounds',ARRAY[window_west,window_south,window_east,window_north],
          'closedEast',closed_east,'closedNorth',closed_north),'cellSpan',cell_span,
          'center',CASE WHEN center_z IS NULL THEN ARRAY[center_x,center_y] ELSE ARRAY[center_x,center_y,center_z] END,
          'measure',measure,'active',active,'sections',coalesce(sections,'[]'))
        FROM hits WHERE floor(x/p+0.5)>=floor(window_west/p+0.5) AND floor(y/p+0.5)>=floor(window_south/p+0.5)
          AND floor(x/p+0.5)<floor(window_east/p+0.5)+closed_east::integer
          AND floor(y/p+0.5)<floor(window_north/p+0.5)+closed_north::integer ORDER BY id""",
        point[0],
        point[1],
        frame.precision,
        frame.periodic_width,
        ref.map_id,
        ref.revision,
        space_id,
    )


def rank(row: Record) -> tuple[int, str]:
    geometry = row["geometry"]
    kind = str(geometry["type"]) if isinstance(geometry, dict) else ""
    order = {"Point": 0, "MultiPoint": 0, "LineString": 1, "MultiLineString": 1}
    return order.get(kind, 2), str(row["name"] or "")


def inspect(maps: Maps, ref: MapRef, q: InspectionRequest) -> Record:
    frame = space(maps, ref, q.space_id)
    point = q.position.copy()
    if frame.periodic_width:
        point[0] = frame.bounds[0] + (point[0] - frame.bounds[0]) % frame.periodic_width
    cells = samples(maps, ref, q.space_id, frame, point)
    tolerance = q.tolerance
    if tolerance is None:
        tolerance = min(
            (v / 2 for c in cells if isinstance(v := c["cellSpan"], (int, float))), default=0.0
        )
    x, y = point[:2]
    w, s, e, n = x - tolerance, y - tolerance, x + tolerance, y + tolerance
    picker = (
        Polygon(type="Polygon", coordinates=[[[w, s], [e, s], [e, n], [w, n], [w, s]]])
        if tolerance
        else Point(type="Point", coordinates=point)
    )
    candidates = collect(
        maps,
        ref,
        FeatureQuery(
            space_id=q.space_id, geometry=picker, layer_ids=q.layer_ids, feature_ids=q.feature_ids
        ),
    )
    ids = [UUID(str(f["id"])) for f in candidates]
    hits = maps.records(
        """SELECT jsonb_build_object('id',id) FROM map.features
        WHERE map_id=%s AND revision=%s AND id=ANY(%s::uuid[]) AND
         (GeometryType(geometry) NOT IN ('POLYGON','MULTIPOLYGON') OR ST_Covers(coalesce(footprint,geometry),ST_Point(%s,%s)))""",
        ref.map_id,
        ref.revision,
        ids,
        x,
        y,
    )
    visible = {str(row["id"]) for row in hits}
    found = sorted((row for row in candidates if row["id"] in visible), key=rank)
    causes = maps.records(
        """SELECT data FROM map.history h WHERE map_id=%s AND revision=%s AND EXISTS(
        SELECT 1 FROM map.history_features f WHERE (f.map_id,f.revision,f.history_id)=(h.map_id,h.revision,h.id)
        AND f.feature_id=ANY(%s::uuid[])) ORDER BY ordinal""",
        ref.map_id,
        ref.revision,
        [UUID(v) for v in visible],
    )
    measured = [
        band
        for band in bands(maps, ref, q.space_id)
        if q.layer_ids is None or band.layer in q.layer_ids
    ]
    return {
        "reference": ref.model_dump(mode="json"),
        "spaceId": str(q.space_id),
        "position": list[JsonValue](point),
        "features": list[JsonValue](found),
        "causes": list[JsonValue](causes),
        "samples": list[JsonValue](cells),
        "values": list[JsonValue](readings(maps, ref, [point], measured)[0]),
    }
