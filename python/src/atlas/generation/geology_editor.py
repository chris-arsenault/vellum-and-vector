"""Translate atlas controls into the existing geological instructions."""

from __future__ import annotations

import json
from dataclasses import replace
from math import atan2, copysign
from typing import TYPE_CHECKING
from uuid import UUID, uuid4

import shapely as geo
from pydantic import BaseModel, ConfigDict, Field, JsonValue
from shapely.affinity import translate

from atlas.contracts import MapRef
from atlas.generation.controls import OceanCirculation, Temperature, Wind, WorldPast
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.landforms.mountains import Crests
from atlas.generation.copperhead.families.landforms import feature, outline
from atlas.generation.copperhead.families.resolution import Subject
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.processes.geology import Anchor, Geology
from atlas.generation.copperhead.processes.provinces import Declaration
from atlas.generation.copperhead.products.climate import (
    CurrentControls,
    ThermalControls,
    WindControls,
)
from atlas.generation.copperhead.products.continents import Landmass
from atlas.generation.copperhead.products.landforms import Feature
from atlas.generation.copperhead.products.provinces import Province
from atlas.generation.geology_features import clipped, kind
from atlas.generation.geology_rasters import coverage
from atlas.generation.materials.crust import Crust
from atlas.generation.requests import Controls, Source
from atlas.generation.schedule import GEOLOGY_OWNERS, Schedule
from atlas.gis.database import RECORD, Record

MIN_LINE_POINTS = 2

if TYPE_CHECKING:
    from atlas.generation.candidates import CopperDraft, Settings


def preview(draft: CopperDraft, published: MapRef | None) -> Record:
    g = draft.result
    if g is None:
        raise ValueError("Compute the geology before previewing it")
    features: list[JsonValue] = []

    def add(
        feature: Landmass | Subject[Province] | Feature,
        owner: int,
        label: str,
        dims: list[JsonValue] | None = None,
    ) -> None:
        area = clipped(g, feature.geometry)
        if not area.is_empty:
            features.append(
                {
                    "id": str(feature.id),
                    "owner": str(GEOLOGY_OWNERS[owner]),
                    "kind": label,
                    "geometry": RECORD.validate_json(geo.to_geojson(area)),
                    "pinned": feature.pinned,
                    "dimensions": dims,
                }
            )

    for m in g.land.land:
        add(
            m,
            0,
            "landmass" if m.origin.kind == "continental" else "island",
        )
    for b in g.structure.blocks:
        add(b, 1, b.domain.crust)
    for f in g.forms.formations:
        add(
            f,
            2,
            kind(f.domain.kind),
            dims=[abs(f.domain.relief), f.domain.width],
        )
    s = g.land.scale
    terrain = g.terrain.heights
    mask = coverage(g)
    settings = draft.settings
    parent = settings.parent
    lineage: list[JsonValue] = []
    strategies = (
        "regional-coast" if parent else "continental-coast",
        "geological-structure",
        "landforms",
        "coherence",
    )
    for i, owner in enumerate(GEOLOGY_OWNERS):
        uid = str(identity(g.seed, f"{owner}/{settings.edits.rolls[i]}"))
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
            "scale": {"quality": s.quality, "level": settings.level, "adaptive": s.adaptive},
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
        if len(change.points) < MIN_LINE_POINTS:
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


def reroll(s: Settings, change: Record, op: str) -> Settings:
    edits = s.edits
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


def climate_controls(s: Settings, change: Record) -> Settings:
    if s.parent:
        raise ValueError("Set planetary conditions on the world")
    if change.get("owner") == "ocean-circulation":
        currents = OceanCirculation.model_validate(change.get("controls"))
        return replace(
            s, currents=CurrentControls.model_validate(currents.model_dump(by_alias=False))
        )
    if change.get("owner") == "temperature":
        air = Temperature.model_validate(change.get("controls"))
        calibration = Planet(warmth_c=air.warmth_c, latitude_contrast_c=air.latitude_contrast_c)
        data = air.model_dump(by_alias=False, exclude={"warmth_c", "latitude_contrast_c"})
        return replace(
            s, thermal=ThermalControls.model_validate({**data, "calibration": calibration})
        )
    if change.get("owner") == "wind":
        wind = Wind.model_validate(change.get("controls"))
        return replace(s, wind=WindControls.model_validate(wind.model_dump(by_alias=False)))
    if change.get("owner") == "world-past":
        past = WorldPast.model_validate(change.get("controls"))
        current = s.chart.planet
        planet = Planet.model_validate({**current.model_dump(), **past.model_dump(by_alias=False)})
        chart = s.chart.model_copy(update={"planet": planet})
        return replace(s, scale=chart, chart=chart)
    raise ValueError("Choose temperature, ocean-circulation, wind or world-past")


def edit(s: Settings, g: Geology, change: Record) -> Settings:
    op = change.get("kind")
    if op == "seed":
        seed = Source.model_validate({"seed": change.get("seed")}).seed
        if seed is None or s.parent:
            raise ValueError("Set the seed on the world")
        return replace(s, seed=seed)
    if op == "controls":
        controls = Controls.model_validate({k: v for k, v in change.items() if k != "kind"})
        return replace(s, controls=controls)
    if op in ("reroll", "rerollStage", "rerun"):
        return reroll(s, change, str(op))
    if op == "height":
        h = Height.model_validate(change)
        point = geo.Point(h.point)
        if not g.domain.covers(point):
            raise ValueError("Choose a point on this map")
        anchors = (*s.constraints.anchors, Anchor(point, h.height, h.radius))
        return replace(s, constraints=replace(s.constraints, anchors=anchors))
    if op not in ("pin", "coast", "structure", "landform", "keepHeight"):
        raise ValueError("Copperhead supports continental geology only")
    request = ShapeEdit.model_validate(change)
    for apply in (edit_coast, edit_block, edit_landform):
        if result := apply(s, g, request, str(op)):
            return result
    raise ValueError("Choose a feature from the matching geology step")


def edit_coast(s: Settings, g: Geology, request: ShapeEdit, op: str) -> Settings | None:
    edits, uid = s.edits, request.feature
    for original in g.land.land:
        m = original
        if m.id != uid or op not in ("coast", "pin"):
            continue
        if op == "coast":
            shape = geo.from_geojson(json.dumps(request.geometry))
            if not shape.is_valid or shape.area <= 0 or not g.domain.covers(shape):
                raise ValueError("Draw a valid coast on this map")
            m = replace(m, geometry=shape, reaches=(), margins=(), detached=None)
        pins = (*(p for p in edits.coasts.pins if p.id != uid), replace(m, pinned=True))
        return replace(s, edits=replace(edits, coasts=replace(edits.coasts, pins=pins)))
    return None


def edit_block(s: Settings, g: Geology, request: ShapeEdit, op: str) -> Settings | None:
    edits, uid = s.edits, request.feature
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
            width = g.terrain.step
            shape = (
                geo.LineString(request.points)
                if len(request.points) > 1
                else geo.Point(request.points[0]).buffer(width).intersection(block.geometry)
            )
            dec = Declaration(uuid4(), Crust.VOLCANIC, shape, width)
            structure = replace(structure, declarations=(*structure.declarations, dec))
        return replace(s, edits=replace(edits, structure=structure))
    return None


def edit_landform(s: Settings, g: Geology, request: ShapeEdit, op: str) -> Settings | None:
    edits, uid = s.edits, request.feature
    for original in g.original_forms.formations:
        if original.id != uid or op not in ("landform", "keepHeight", "pin"):
            continue
        pinned = original if op == "pin" else reshape(original, request)
        forms = (*(p for p in edits.formations if p.id != uid), pinned)
        return replace(s, edits=replace(edits, formations=forms))
    return None
