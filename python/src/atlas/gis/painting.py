"""Apply height-grid edits, including undo across stateless server requests."""

import json
from typing import Annotated, Literal
from uuid import uuid4

import atlas_native
from pydantic import BeforeValidator, Field, TypeAdapter

from atlas.contracts import Contract, Identity, MapRef, Record, ReferenceRead, arguments
from atlas.gis.assets import lookup
from atlas.gis.database import Maps, first, lock
from atlas.gis.description import describe
from atlas.gis.publication import head
from atlas.maps.layout import Descriptor, Fraction, Raster

type XY = Annotated[list[float], Field(min_length=2, max_length=2)]


PATCH = TypeAdapter(bytes)


class Brush(Contract):
    points: list[XY]
    radius: float
    strength: Fraction
    mode: Literal["raise", "lower", "smooth", "flatten", "set"]
    target: float
    step_height: float


class Line(Contract):
    points: list[XY]
    heights: list[float]
    half_width: float


class Area(Contract):
    rings: list[list[XY]]
    height: float
    feather: float


class Peak(Contract):
    at: XY
    height: float
    radius: float


class StrokeEdit(Contract):
    type: Literal["stroke"]
    value: Brush


class LineEdit(Contract):
    type: Literal["line"]
    value: Line


class AreaEdit(Contract):
    type: Literal["area"]
    value: Area


class PeakEdit(Contract):
    type: Literal["peak"]
    value: Peak


class Conform(Contract):
    type: Literal["conform"] = "conform"


type Edit = Annotated[
    StrokeEdit | LineEdit | AreaEdit | PeakEdit | Conform, Field(discriminator="type")
]


class Terrain(Contract):
    method: Literal["terrain"]
    args: Annotated[tuple[MapRef, Edit], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> Record:
        return paint(maps, *self.args)


class Step(ReferenceRead):
    method: Literal["undoTerrain", "redoTerrain"]

    def answer(self, maps: Maps) -> Record:
        return paint(maps, *self.args, self.method)


class Rect(Contract):
    row0: int
    row1: int
    col0: int
    col1: int


class TerrainOutcome(Contract):
    rect: Rect | None
    version: int
    can_undo: bool
    can_redo: bool


def coast(maps: Maps, r: MapRef, space: Identity) -> str:
    row = first(
        maps.records(
            """SELECT jsonb_build_object('coasts',coalesce(jsonb_agg(
        ST_AsGeoJSON(ST_Force2D(d.geom),17)::jsonb->'coordinates' ORDER BY f.id,d.path),'[]'::jsonb))
        FROM map.features f CROSS JOIN LATERAL ST_Dump(f.geometry) d
        WHERE f.map_id=%s AND f.revision=%s AND f.space_id=%s AND f.layer_id='vector:landmasses'
        AND GeometryType(d.geom)='POLYGON'""",
            r.map_id,
            r.revision,
            space,
        )
    )
    return json.dumps(row["coasts"])


def status(maps: Maps, r: MapRef, rect: Rect | None) -> Record:
    result = first(
        maps.revision(
            """SELECT jsonb_build_object('canUndo',count(*) FILTER(WHERE NOT undone)>0,
        'canRedo',count(*) FILTER(WHERE undone)>0,
        'version',coalesce(max(sequence),0)*2+count(*) FILTER(WHERE undone))
        FROM map.terrain_history WHERE map_id=%s AND revision=%s""",
            r,
        )
    )
    result["rect"] = rect.model_dump(mode="json") if rect else None
    return TerrainOutcome.model_validate(result).model_dump(mode="json")


def paint(maps: Maps, r: MapRef, action: Edit | Literal["undoTerrain", "redoTerrain"]) -> Record:
    maps.require(r.map_id)
    lock(maps, r.map_id)
    m = Descriptor.model_validate(describe(maps, r))
    if (
        m.state != "complete"
        or head(maps, r.map_id) != r.revision
        or not m.real_scale
        or m.real_scale.get("kind") != "authored"
    ):
        raise ValueError("Select a completed authored map")
    layer = next((item for item in m.layers if item.id == "terrain"), None)
    if layer is None or not isinstance(layer.source, Raster):
        raise ValueError("Missing editable terrain")
    source = layer.source.data
    grid = json.dumps({"width": source.width, "height": source.height, "bounds": layer.bounds})
    asset = lookup(maps, r, source.asset_id)
    key = (r.map_id, r.revision)
    if isinstance(action, str):
        redo = action == "redoTerrain"
        row = maps.db.execute(
            """SELECT sequence,patch FROM map.terrain_history
            WHERE map_id=%s AND revision=%s AND undone=%s
            ORDER BY CASE WHEN undone THEN sequence ELSE -sequence END LIMIT 1 FOR UPDATE""",
            (*key, redo),
        ).fetchone()
        if row is None:
            return status(maps, r, None)
        patch = PATCH.validate_python(row[1], strict=True)
        rect, data = atlas_native.restore_terrain(
            grid, asset.read(maps.storage, 0, asset.byte_length), patch, redo
        )
        maps.db.execute(
            "UPDATE map.terrain_history SET undone=%s WHERE map_id=%s AND revision=%s AND sequence=%s",
            (not redo, *key, row[0]),
        )
    else:
        rect, data, patch = atlas_native.paint_terrain(
            grid,
            asset.read(maps.storage, 0, asset.byte_length),
            action.model_dump_json(),
            coast(maps, r, m.primary_space_id),
        )
        maps.db.execute(
            "DELETE FROM map.terrain_history WHERE map_id=%s AND revision=%s AND undone", key
        )
        maps.db.execute(
            """INSERT INTO map.terrain_history(map_id,revision,sequence,undone,patch)
            SELECT %s,%s,coalesce(max(sequence),0)+1,false,%s FROM map.terrain_history
            WHERE map_id=%s AND revision=%s""",
            (*key, patch, *key),
        )
    name = f"{uuid4()}.tiff"
    maps.storage.put(name, data, asset.media_type)
    maps.db.execute(
        """UPDATE map.assets SET location=%s,byte_length=%s WHERE map_id=%s AND revision=%s AND id=%s""",
        (name, len(data), *key, source.asset_id),
    )
    maps.db.execute(
        "UPDATE map.revisions SET updated_at=now() WHERE map_id=%s AND revision=%s", key
    )
    if not maps.db.execute(
        "SELECT 1 FROM map.assets WHERE location=%s LIMIT 1", (asset.location,)
    ).fetchone():
        maps.storage.remove(asset.location)
    return status(maps, r, Rect.model_validate_json(rect))
