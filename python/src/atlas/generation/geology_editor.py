"""Translate atlas controls into the existing geological instructions."""

from __future__ import annotations

import json
from collections.abc import Iterator
from dataclasses import dataclass, replace
from math import atan2, copysign
from typing import TYPE_CHECKING, Protocol
from uuid import UUID, uuid4

import shapely as geo
from pydantic import BaseModel, ConfigDict, Field, JsonValue
from shapely.affinity import translate

from atlas.contracts import RECORD, MapRef, Record
from atlas.generation.controls import (
    MODELS,
    Ice,
    Moisture,
    OceanCirculation,
    RiversLakes,
    Temperature,
    Wind,
    WorldPast,
)
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues import ecosystems, glaciers, water
from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls
from atlas.generation.copperhead.catalogues.realms import RealmsControls
from atlas.generation.copperhead.catalogues.settlements import SettlementControls
from atlas.generation.copperhead.catalogues.street.controls import (
    LocalHoldingsControls,
    LocalWorksControls,
    PremisesControls,
    StreetLayoutControls,
)
from atlas.generation.copperhead.catalogues.street.tiers import street_tier_spec
from atlas.generation.copperhead.catalogues.urban.controls import (
    CityLayoutControls,
    CityProgramControls,
)
from atlas.generation.copperhead.families.landforms import feature, outline
from atlas.generation.copperhead.families.resolution import Subject, addressable
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.processes.coherence import Anchor
from atlas.generation.copperhead.processes.provinces import Declaration
from atlas.generation.copperhead.processes.world import Run, World
from atlas.generation.copperhead.products.climate import (
    CurrentControls,
    MoistureControls,
    ThermalControls,
    WindControls,
)
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.ice import Ice as IceProduct
from atlas.generation.copperhead.products.ice import Instructions, Pin
from atlas.generation.copperhead.products.landforms import Feature
from atlas.generation.copperhead.products.monuments import Monuments
from atlas.generation.copperhead.products.origins import Island
from atlas.generation.copperhead.products.realms import Realms, Ways
from atlas.generation.copperhead.products.settlements import Settlements
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Holdings,
    LocalWorks,
    Premises,
)
from atlas.generation.copperhead.products.urban import CityLayout, WorkKind
from atlas.generation.copperhead.products.water import Cascade, Lake, Shaping, Spring, Water
from atlas.generation.copperhead.products.wonders import LakeIsland, NaturalWonders
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.geology_features import clipped
from atlas.generation.geology_rasters import coverage
from atlas.generation.marks import kind
from atlas.generation.materials.crust import Crust
from atlas.generation.processes import Owner
from atlas.generation.requests import Controls, Source
from atlas.generation.schedule import GEOLOGY_OWNERS, Schedule

MIN_LINE_POINTS = 2
# The process that settles living cover, soil and landscapes together.
ECOSYSTEMS = "ecosystems"

if TYPE_CHECKING:
    from atlas.generation.candidates import CopperDraft


class _Previewable(Protocol):
    @property
    def id(self) -> UUID: ...
    @property
    def geometry(self) -> Geometry: ...
    @property
    def pinned(self) -> bool: ...


@dataclass(frozen=True)
class _PreviewItem:
    id: UUID
    geometry: Geometry
    pinned: bool = False


_URBAN_WORK_PREVIEW: dict[WorkKind, str] = {
    WorkKind.PRINCIPAL_WAY: "thoroughfare",
    WorkKind.WALL: "cityWall",
    WorkKind.PARK: "park",
    WorkKind.CANAL: "canal",
    WorkKind.RESERVATION: "cityPlace",
    WorkKind.MONUMENT: "great-work",
}


def preview_features(w: World) -> list[JsonValue]:
    features: list[JsonValue] = []

    def add(
        feature: _Previewable,
        owner: int | str,
        label: str,
        dims: list[JsonValue] | None = None,
    ) -> None:
        area = clipped(w, feature.geometry)
        if not area.is_empty:
            features.append(
                {
                    "id": str(feature.id),
                    "owner": str(GEOLOGY_OWNERS[owner]) if isinstance(owner, int) else owner,
                    "kind": label,
                    "geometry": RECORD.validate_json(geo.to_geojson(area)),
                    "pinned": feature.pinned,
                    "dimensions": dims,
                }
            )

    for m in w.land.land:
        add(
            m,
            0,
            "island" if isinstance(m.origin, Island) else "landmass",
        )
    for b in w.structure.blocks:
        add(b, 1, b.domain.crust)
    for f in w.forms.formations:
        add(
            f,
            2,
            kind(f.domain.kind),
            dims=[abs(f.domain.relief), f.domain.width],
        )
    for item, owner, label, dims in stage_preview_features(w):
        add(item, owner, label, dims)
    return features


def _social_preview_features(w: World) -> Iterator[tuple[_Previewable, str, str]]:
    yield from civilization_features(w)
    yield from urban_features(w)
    yield from street_features(w)
    if monuments := w.find(Monuments):
        for item in addressable(monuments.places):
            yield item, str(Owner.REGIONAL_PLACES), "great-work"


def stage_preview_features(
    w: World,
) -> Iterator[tuple[_Previewable, str, str, list[JsonValue] | None]]:
    """Expose hydrology, ice and M1-M6 civilization features when present on the world."""
    if sheet := w.find(IceProduct):
        for body in addressable(sheet.glaciers):
            yield body, "ice", body.domain.key, None
    if network := w.find(Water):
        for river in addressable(network.rivers):
            yield river, "rivers-lakes", "river", list(river.domain.dimensions)
    for item, label in water_features(w):
        yield item, "rivers-lakes", label, None
    for item, owner, label in _social_preview_features(w):
        yield item, owner, label, None


def water_features(
    w: World,
) -> Iterator[tuple[Subject[Cascade] | Subject[Spring] | Subject[Lake] | Subject[LakeIsland], str]]:
    if network := w.find(Water):
        for fall in addressable(network.cascades):
            if fall.effects:
                yield fall, fall.domain.kind
        for spring in addressable(network.springs):
            yield spring, "spring"
        for lake in addressable(network.lakes):
            yield lake, "lake"
    if wonders := w.find(NaturalWonders):
        for island in addressable(wonders.islands):
            yield island, "lake-island"


def civilization_features(w: World) -> Iterator[tuple[_Previewable, str, str]]:
    """Expose M1 cultural origins, M2 settlements and M3 ways and realms when present."""
    if cultures := w.find(Cultures):
        for origin in addressable(cultures.origins):
            yield origin, str(Owner.CULTURES), "cultural-origin"
    if settlements := w.find(Settlements):
        for place in addressable(settlements.places):
            yield place, str(Owner.SETTLEMENTS), str(place.domain.tier)
    if ways := w.find(Ways):
        for route in addressable(ways.routes):
            yield route, str(Owner.REALMS), str(route.domain.kind)
    if realms := w.find(Realms):
        for polity in addressable(realms.polities):
            yield polity, str(Owner.REALMS), str(polity.domain.form)


def urban_features(w: World) -> Iterator[tuple[_Previewable, str, str]]:
    """Expose M5 city districts and principal civic works when present."""
    if layout := w.find(CityLayout):
        city_owner = str(Owner.CITY_LAYOUT)
        for district in layout.districts:
            yield _PreviewItem(district.id, district.geometry), city_owner, "district"
        for work in layout.works:
            if label := _URBAN_WORK_PREVIEW.get(work.kind):
                yield _PreviewItem(work.id, work.geometry), city_owner, label


def _street_network_features(network: AccessNetwork) -> Iterator[tuple[_Previewable, str, str]]:
    street_owner = str(Owner.STREET_LAYOUT)
    for canal in network.carved_waters:
        yield _PreviewItem(canal.id, canal.geometry), street_owner, "channel-surface"
    for link in network.links:
        kind_label = street_tier_spec(link.kind).catalogue_kind
        yield _PreviewItem(link.id, link.axis()), street_owner, kind_label
    for crossing in network.crossings:
        yield (
            _PreviewItem(crossing.id, crossing.geometry),
            street_owner,
            "bridge" if crossing.bridge else "ford",
        )
    for sq in network.squares:
        yield _PreviewItem(sq.id, sq.geometry), street_owner, "square"


def _local_works_features(works: LocalWorks) -> Iterator[tuple[_Previewable, str, str]]:
    work_owner = str(Owner.LOCAL_WORKS)
    for fac in works.sites:
        yield _PreviewItem(fac.id, fac.published_geometry()), work_owner, fac.service.value
    for race in works.millraces:
        yield (
            _PreviewItem(identity(race.mill_id, "millrace"), race.channel),
            work_owner,
            "mill-intake",
        )


def street_features(w: World) -> Iterator[tuple[_Previewable, str, str]]:
    """Expose M6 street links, crossings, squares, holdings, buildings, works and millraces."""
    if network := w.find(AccessNetwork):
        yield from _street_network_features(network)
    if holdings := w.find(Holdings):
        lot_owner = str(Owner.LOCAL_HOLDINGS)
        for lot in holdings.lots:
            yield _PreviewItem(lot.id, lot.geometry), lot_owner, lot.use_kind.value
    if premises := w.find(Premises):
        bld_owner = str(Owner.PREMISES)
        for bld in premises.buildings:
            yield _PreviewItem(bld.id, bld.geometry), bld_owner, bld.occupation.value
    if works := w.find(LocalWorks):
        yield from _local_works_features(works)


def preview(draft: CopperDraft, published: MapRef | None) -> Record:
    if draft.progress.empty:
        raise ValueError("Compute the geology before previewing it")
    w = draft.world
    run = w.run
    features = preview_features(w)
    s = w.land.scale
    terrain = w.terrain.heights
    mask = coverage(w)
    place = draft.place
    parent = place.parent
    lineage: list[JsonValue] = []
    strategies = (
        "regional-coast" if parent else "continental-coast",
        "geological-structure",
        "landforms",
        "coherence",
    )
    for i, owner in enumerate(GEOLOGY_OWNERS):
        lineage.append(
            {
                "id": str(run.throw(owner, i)),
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
            "seed": run.seed,
            "controls": run.controls.model_dump(mode="json"),
            "published": published.model_dump(mode="json") if published else None,
            "stages": draft.schedule.stages(0),
            "scale": {"quality": s.quality, "level": place.level, "adaptive": s.adaptive},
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
        )
    if not change.points and f.width == original.domain.width:
        return replace(original, domain=f, pinned=True)
    new = feature(original.id, centre, f)
    return replace(new, body=outline(new), pinned=True, parent=original.parent)


def reroll(run: Run, change: Record, op: str, *, regional: bool) -> Run:
    edits = run.edits
    schedule = Schedule(None, regional, (), 0)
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
        return run
    a, b, c, d = edits.rolls
    rolls = [a, b, c, d]
    for i in range(first, first + 1 if op == "reroll" else 4):
        rolls[i] += 1
    return replace(run, edits=replace(edits, rolls=(rolls[0], rolls[1], rolls[2], rolls[3])))


def process_controls(run: Run, change: Record, *, regional: bool) -> Run:
    if change.get("owner") == ECOSYSTEMS:
        if regional:
            raise ValueError("Choose landscapes on the world. A region keeps the ones it was given")
        return replace(run, ecosystems=ecosystems.Controls.model_validate(change.get("controls")))
    owner = Owner(change.get("owner"))
    if civ := _CIVILIZATION_CONTROLS.get(owner):
        return civ(run, change.get("controls"))
    request = MODELS[owner].model_validate(change.get("controls"))
    if isinstance(request, Ice):
        return ice_controls(run, request)
    if isinstance(request, RiversLakes):
        return water_controls(run, request)
    return climate_controls(run, change, regional=regional)


def culture_controls(run: Run, raw: JsonValue) -> Run:
    chosen = CultureControls.model_validate(raw)
    for origin in chosen.origins:
        if not geo.covers(run.scale.frame, geo.Point(origin.point)):
            raise ValueError("A cultural origin must lie on the map")
    return replace(run, cultures=chosen)


def settlement_controls(run: Run, raw: JsonValue) -> Run:
    chosen = SettlementControls.model_validate(raw)
    for pin in chosen.pins:
        if not geo.covers(run.scale.frame, geo.Point(pin.point)):
            raise ValueError("A settlement pin must lie on the map")
    return replace(run, settlements=chosen)


def realm_controls(run: Run, raw: JsonValue) -> Run:
    chosen = RealmsControls.model_validate(raw)
    for pin in chosen.pins:
        if not geo.covers(run.scale.frame, geo.Point(pin.point)):
            raise ValueError("A realm pin must lie on the map")
    return replace(run, realms=chosen)


def city_program_controls(run: Run, raw: JsonValue) -> Run:
    return replace(run, city_program=CityProgramControls.model_validate(raw))


def city_layout_controls(run: Run, raw: JsonValue) -> Run:
    return replace(run, city_layout=CityLayoutControls.model_validate(raw))


def street_layout_controls(run: Run, raw: JsonValue) -> Run:
    return replace(run, street_layout=StreetLayoutControls.model_validate(raw))


def local_holdings_controls(run: Run, raw: JsonValue) -> Run:
    return replace(run, local_holdings=LocalHoldingsControls.model_validate(raw))


def premises_controls(run: Run, raw: JsonValue) -> Run:
    return replace(run, premises=PremisesControls.model_validate(raw))


def local_works_controls(run: Run, raw: JsonValue) -> Run:
    return replace(run, local_works=LocalWorksControls.model_validate(raw))


_CIVILIZATION_CONTROLS = {
    Owner.CULTURES: culture_controls,
    Owner.SETTLEMENTS: settlement_controls,
    Owner.REALMS: realm_controls,
    Owner.CITY_PROGRAM: city_program_controls,
    Owner.CITY_LAYOUT: city_layout_controls,
    Owner.STREET_LAYOUT: street_layout_controls,
    Owner.LOCAL_HOLDINGS: local_holdings_controls,
    Owner.PREMISES: premises_controls,
    Owner.LOCAL_WORKS: local_works_controls,
}


def ice_controls(run: Run, request: Ice) -> Run:
    data = request.model_dump(by_alias=False, exclude={"pins", "shaping"})

    def shape(raw: JsonValue) -> Geometry:
        geometry = geo.from_geojson(json.dumps(raw))
        if geometry.is_empty or not geometry.is_valid:
            raise ValueError("Choose a valid ice geometry")
        return geometry

    pins: list[Pin] = []
    for raw in request.pins:
        geometry = shape(raw.get("geometry"))
        if (
            not isinstance(geometry, (geo.LineString, geo.Polygon, geo.MultiPolygon))
            or geometry.length <= 0
        ):
            raise ValueError("An ice pin requires an outline or a downhill route")
        if not geo.covers(run.scale.frame, geometry):
            raise ValueError("An ice pin must lie on the map")
        pins.append(Pin(UUID(str(raw.get("id"))), geometry))
    if len({p.id for p in pins}) != len(pins):
        raise ValueError("Each ice pin needs its own identity")
    shaping = request.shaping
    edits = Instructions(
        tuple(pins),
        shape(shaping.footprint) if shaping.footprint else None,
        tuple(shape(p) for p in shaping.protected),
    )
    return replace(run, ice=glaciers.Controls.model_validate(data), ice_instructions=edits)


def water_controls(run: Run, request: RiversLakes) -> Run:
    def area(raw: Record) -> Geometry:
        polygon = geo.from_geojson(json.dumps(raw))
        if (
            not isinstance(polygon, (geo.Polygon, geo.MultiPolygon))
            or polygon.is_empty
            or not polygon.is_valid
        ):
            raise ValueError("River shaping requires a valid polygon")
        return polygon

    edits = request.shaping
    shaping = Shaping(
        area(edits.footprint) if edits.footprint is not None else None,
        tuple(area(p) for p in edits.protected),
    )
    falls = tuple(water.RequiredFall.model_validate(f) for f in request.requirements)
    courses = tuple(water.Course.model_validate(c) for c in request.courses)
    if len({pin.id for pin in (*courses, *falls)}) != len(courses) + len(falls):
        raise ValueError("Each course and waterfall needs its own identity")
    for fall in falls:
        if not geo.covers(run.scale.frame, geo.Point(fall.point)):
            raise ValueError("A required fall must lie on the map")
    for pin in courses:
        if not geo.covers(run.scale.frame, geo.LineString(pin.course)):
            raise ValueError("An authored river must lie on the map")
    return replace(
        run,
        water_shaping=replace(
            shaping,
            work=water.RiverWork(
                falls=falls,
                incision=request.incision,
                floodplains=request.floodplains,
                deltas=request.deltas,
            ),
        ),
        water=water.Controls(
            density=request.density,
            closure=request.closure,
            lakes=request.lakes,
            permanence=request.permanence,
            courses=courses,
        ),
    )


def climate_controls(run: Run, change: Record, *, regional: bool) -> Run:
    if regional:
        raise ValueError("Set planetary conditions on the world")
    if change.get("owner") == "ocean-circulation":
        currents = OceanCirculation.model_validate(change.get("controls"))
        return replace(
            run, currents=CurrentControls.model_validate(currents.model_dump(by_alias=False))
        )
    if change.get("owner") == "temperature":
        air = Temperature.model_validate(change.get("controls"))
        calibration = Planet(warmth_c=air.warmth_c, latitude_contrast_c=air.latitude_contrast_c)
        data = air.model_dump(by_alias=False, exclude={"warmth_c", "latitude_contrast_c"})
        return replace(
            run, thermal=ThermalControls.model_validate({**data, "calibration": calibration})
        )
    if change.get("owner") == "moisture":
        water = Moisture.model_validate(change.get("controls"))
        return replace(
            run, moisture=MoistureControls.model_validate(water.model_dump(by_alias=False))
        )
    if change.get("owner") == "wind":
        wind = Wind.model_validate(change.get("controls"))
        return replace(run, wind=WindControls.model_validate(wind.model_dump(by_alias=False)))
    if change.get("owner") == "world-past":
        past = WorldPast.model_validate(change.get("controls"))
        current = run.scale.planet
        planet = Planet.model_validate({**current.model_dump(), **past.model_dump(by_alias=False)})
        return replace(run, scale=run.scale.model_copy(update={"planet": planet}))
    raise ValueError("Choose moisture, temperature, ocean-circulation, wind or world-past")


def edit(w: World, change: Record, *, regional: bool) -> Run:
    run, op = w.run, change.get("kind")
    if op == "seed":
        seed = Source.model_validate({"seed": change.get("seed")}).seed
        if seed is None or regional:
            raise ValueError("Set the seed on the world")
        return replace(run, seed=seed)
    if op == "controls":
        controls = Controls.model_validate({k: v for k, v in change.items() if k != "kind"})
        return replace(run, controls=controls)
    if op in ("reroll", "rerollStage", "rerun"):
        return reroll(run, change, str(op), regional=regional)
    if op == "height":
        h = Height.model_validate(change)
        point = geo.Point(h.point)
        if not w.domain.covers(point):
            raise ValueError("Choose a point on this map")
        anchors = (*run.constraints.anchors, Anchor(point, h.height, h.radius))
        return replace(run, constraints=replace(run.constraints, anchors=anchors))
    if op not in ("pin", "coast", "structure", "landform", "keepHeight"):
        raise ValueError("Copperhead supports continental geology only")
    request = ShapeEdit.model_validate(change)
    for apply in (edit_coast, edit_block, edit_landform):
        if result := apply(w, request, str(op)):
            return result
    raise ValueError("Choose a feature from the matching geology step")


def edit_coast(w: World, request: ShapeEdit, op: str) -> Run | None:
    edits, uid = w.run.edits, request.feature
    for original in w.land.land:
        m = original
        if m.id != uid or op not in ("coast", "pin"):
            continue
        if op == "coast":
            shape = geo.from_geojson(json.dumps(request.geometry))
            if not shape.is_valid or shape.area <= 0 or not w.domain.covers(shape):
                raise ValueError("Draw a valid coast on this map")
            m = replace(m, geometry=shape, reaches=(), margins=(), detached=None)
        pins = (*(p for p in edits.coasts.pins if p.id != uid), replace(m, pinned=True))
        return replace(w.run, edits=replace(edits, coasts=replace(edits.coasts, pins=pins)))
    return None


def edit_block(w: World, request: ShapeEdit, op: str) -> Run | None:
    edits, uid = w.run.edits, request.feature
    for block in w.structure.blocks:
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
            width = w.terrain.step
            shape = (
                geo.LineString(request.points)
                if len(request.points) > 1
                else geo.Point(request.points[0]).buffer(width).intersection(block.geometry)
            )
            dec = Declaration(uuid4(), Crust.VOLCANIC, shape, width)
            structure = replace(structure, declarations=(*structure.declarations, dec))
        return replace(w.run, edits=replace(edits, structure=structure))
    return None


def edit_landform(w: World, request: ShapeEdit, op: str) -> Run | None:
    edits, uid = w.run.edits, request.feature
    for original in w.placed.formations:
        if original.id != uid or op not in ("landform", "keepHeight", "pin"):
            continue
        pinned = original if op == "pin" else reshape(original, request)
        forms = (*(p for p in edits.formations if p.id != uid), pinned)
        return replace(w.run, edits=replace(edits, formations=forms))
    return None
