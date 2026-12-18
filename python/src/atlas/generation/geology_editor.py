"""Translate atlas controls into the existing geological instructions."""

from dataclasses import replace
from math import atan2, copysign
from uuid import UUID, uuid4

import shapely as geo
from pydantic import BaseModel, ConfigDict, Field, JsonValue
from shapely.affinity import translate

from atlas.contracts import MapRef
from atlas.generation.candidates import CopperDraft, Settings
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.landforms.mountains import Crests
from atlas.generation.copperhead.families.landforms import feature, outline
from atlas.generation.copperhead.processes import provinces
from atlas.generation.copperhead.processes.coherence import Anchor
from atlas.generation.copperhead.processes.geology import Geology
from atlas.generation.copperhead.products.landforms import Feature
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.geology_features import clipped, kind
from atlas.generation.geology_rasters import coverage
from atlas.generation.materials.crust import Crust
from atlas.generation.requests import Controls, Source
from atlas.generation.schedule import GEOLOGY_OWNERS, Schedule
from atlas.gis.database import RECORD, Record


def preview(draft: CopperDraft, published: MapRef | None) -> Record:
    g = draft.result
    assert g is not None
    features: list[JsonValue] = []

    def add(
        uid: UUID,
        owner: int,
        label: str,
        shape: Geometry,
        pinned: bool,
        dims: list[JsonValue] | None = None,
    ) -> None:
        area = clipped(g, shape)
        if not area.is_empty:
            features.append(
                {
                    "id": str(uid),
                    "owner": str(GEOLOGY_OWNERS[owner]),
                    "kind": label,
                    "geometry": RECORD.validate_json(geo.to_geojson(area)),
                    "pinned": pinned,
                    "dimensions": dims,
                }
            )

    for m in g.land.land:
        add(
            m.id,
            0,
            "landmass" if m.origin.kind == "continental" else "island",
            m.geometry,
            m.pinned,
        )
    for b in g.structure.blocks:
        add(b.id, 1, b.domain.crust.value, b.geometry, b.pinned)
    for f in g.forms.formations:
        add(
            f.id,
            2,
            kind(f.domain.kind),
            f.geometry,
            f.pinned,
            [abs(f.domain.relief), f.domain.width],
        )
    s = g.land.scale
    terrain = g.terrain.heights
    mask = coverage(g)
    parent = draft.settings.parent
    lineage: list[JsonValue] = []
    strategies = (
        "regional-coast" if parent else "continental-coast",
        "geological-structure",
        "landforms",
        "coherence",
    )
    for i, owner in enumerate(GEOLOGY_OWNERS):
        uid = str(identity(g.seed, f"{owner}/{draft.settings.edits.rolls[i]}"))
        lineage.append(
            {
                "id": uid,
                "origin": {
                    "owner": str(owner),
                    "producer": "Copperhead",
                    "strategy": strategies[i],
                    "inputs": [str(o) for o in GEOLOGY_OWNERS[:i]],
                    "base": str(parent.revision) if parent else None,
                    "cause": None,
                    "instructions": str(len(draft.history)),
                },
            }
        )
    return RECORD.validate_python(
        {
            "generatorVersion": 3,
            "seed": g.seed,
            "controls": g.controls.model_dump(mode="json"),
            "published": published.model_dump(mode="json") if published else None,
            "stages": draft.schedule.stages(0),
            "scale": {"quality": s.quality, "level": draft.settings.level, "adaptive": s.adaptive},
            "bounds": list(s.bounds),
            "height": terrain.shape[0],
            "width": terrain.shape[1],
            "heights": terrain[::-1].ravel().tolist(),
            "coverage": [bool(v) for v in mask] if mask else None,
            "features": features,
            "prior": [str(k) for k, _ in draft.history],
            "lineage": lineage,
            "corridors": [],
            "materialization": {"tiles": 1, "sharedTiles": 0, "sampleBytes": terrain.nbytes},
            "geography": {
                "cylindrical": s.cylindrical,
                "south": s.latitudes[0],
                "north": s.latitudes[1],
                "projection": "equalArea" if s.equal_area else "evenDegrees",
            }
            if s.latitudes
            else None,
            "latitudeBounds": list(s.latitudes) if s.latitudes else None,
        }
    )


class Height(BaseModel):
    model_config = ConfigDict(allow_inf_nan=False)
    point: tuple[float, float]
    height: float
    radius: float = Field(gt=0)


class ShapeEdit(BaseModel):
    model_config = ConfigDict(allow_inf_nan=False)
    feature: UUID
    points: list[tuple[float, float]] = Field(default_factory=list[tuple[float, float]])
    height: float | None = Field(default=None, gt=0)
    width: float | None = Field(default=None, gt=0)
    geometry: Record | None = None


def reshape(original: Feature, change: ShapeEdit) -> Feature:
    f = original.domain
    if change.height is None:
        raise ValueError("Supply a height")
    f = replace(f, width=change.width or f.width, relief=copysign(change.height, f.relief))
    centre = original.centre
    if change.points:
        if len(change.points) < 2:
            raise ValueError("Click at least two points")
        line = geo.LineString(change.points)
        if line.length <= 0:
            raise ValueError("Draw a nonempty line")
        a, b = change.points[0], change.points[-1]
        linear = kind(f.kind) in ("range", "escarpment", "valley")
        centre = line.interpolate(0.5, normalized=True) if linear else geo.Point(a)
        axis = translate(line, xoff=-centre.x, yoff=-centre.y) if linear else None
        f = replace(
            f,
            length=line.length if linear else 2 * geo.Point(a).distance(geo.Point(b)),
            bearing=atan2(b[1] - a[1], b[0] - a[0]),
            axis=axis,
            half_widths=(),
            crests=Crests(),
        )
    if not change.points and f.width == original.domain.width:
        return replace(original, domain=f, pinned=True)
    new = feature(original.id, centre, f)
    return replace(new, body=outline(new), pinned=True, parent=original.parent)


def edit(s: Settings, g: Geology, change: Record) -> Settings:
    op = change.get("kind")
    edits = s.edits
    if op == "seed":
        seed = Source.model_validate({"seed": change.get("seed")}).seed
        if seed is None or s.parent:
            raise ValueError("Set the seed on the world")
        return replace(s, seed=seed)
    if op == "controls":
        controls = Controls.model_validate({k: v for k, v in change.items() if k != "kind"})
        return replace(s, controls=controls)
    if op in ("reroll", "rerollStage", "rerun"):
        schedule = Schedule(None, bool(s.parent), (), 0)
        name = str(change.get({"reroll": "owner", "rerollStage": "stage"}.get(str(op), "from")))
        if change.get("through"):
            schedule.group(str(change["through"]))
        if name in GEOLOGY_OWNERS:
            first = GEOLOGY_OWNERS.index(name)
        elif op == "reroll":
            raise ValueError("Choose a geology process")
        else:
            schedule.group(name)
            first = 0
        if op == "rerun" and not change.get("reroll"):
            return s
        a, b, c, d = edits.rolls
        rolls = [a, b, c, d]
        for i in range(first, first + 1 if op == "reroll" else 4):
            rolls[i] += 1
        return replace(s, edits=replace(edits, rolls=(rolls[0], rolls[1], rolls[2], rolls[3])))
    if op == "height":
        h = Height.model_validate(change)
        point = geo.Point(h.point)
        if not g.land.domain.covers(point):
            raise ValueError("Choose a point on this map")
        anchors = (*s.constraints.anchors, Anchor(point, h.height, h.radius))
        return replace(s, constraints=replace(s.constraints, anchors=anchors))
    if op not in ("pin", "coast", "structure", "landform", "keepHeight"):
        raise ValueError("Copperhead supports continental geology only")
    request = ShapeEdit.model_validate(change)
    uid = request.feature
    for m in g.land.land:
        if m.id != uid or op not in ("coast", "pin"):
            continue
        if op == "coast":
            import json

            shape = geo.from_geojson(json.dumps(request.geometry))
            if not shape.is_valid or shape.area <= 0 or not g.land.domain.covers(shape):
                raise ValueError("Draw a valid coast on this map")
            m = replace(m, geometry=shape, reaches=(), margins=(), detached=None)
        pins = (*(p for p in edits.coasts.pins if p.id != uid), replace(m, pinned=True))
        return replace(s, edits=replace(edits, coasts=replace(edits.coasts, pins=pins)))
    for block in g.structure.blocks:
        if block.id != uid or op not in ("structure", "pin"):
            continue
        structure = edits.structure
        if op == "pin":
            structure = replace(structure, pins=(*structure.pins, block))
        else:
            if not request.points or not all(
                block.geometry.covers(geo.Point(p)) for p in request.points
            ):
                raise ValueError("Place a hotspot or course inside the province")
            width = g.terrain.grid.step
            shape = (
                geo.LineString(request.points)
                if len(request.points) > 1
                else geo.Point(request.points[0]).buffer(width).intersection(block.geometry)
            )
            dec = provinces.Declaration(uuid4(), Crust.VOLCANIC, shape, width)
            structure = replace(structure, declarations=(*structure.declarations, dec))
        return replace(s, edits=replace(edits, structure=structure))
    for original in g.original_forms.formations:
        if original.id != uid or op not in ("landform", "keepHeight", "pin"):
            continue
        pinned = original if op == "pin" else reshape(original, request)
        forms = (*(p for p in edits.formations if p.id != uid), pinned)
        return replace(s, edits=replace(edits, formations=forms))
    raise ValueError("Choose a feature from the matching geology step")
