"""Exercise the atlas API, worker and private checkpoint against disposable PostGIS."""

from math import isfinite
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
from uuid import UUID

import shapely as geo
from pydantic import JsonValue

from atlas.contracts import RECORD, MapRef, Record
from atlas.generation import copperhead
from atlas.generation.candidates import Saved, restore
from atlas.generation.copperhead.families.resolution import Subject
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.magic import Source
from atlas.generation.copperhead.products.realms import Realms
from atlas.generation.copperhead.products.settlements import Settlements
from atlas.generation.packs import Disk, manifest_key
from atlas.generation.workspace import Workspace
from atlas.gis.database import Hosted, Lan, Maps
from atlas.gis.description import describe
from atlas.gis.inspection import bands, readings
from atlas.gis.library import SaveRequest, find, save
from atlas.gis.navigation import State
from atlas.gis.queries import FeatureQuery, collect, entities
from atlas.gis.search import settlement as search_settlement
from atlas.gis.storage import Files
from atlas.hosts.application import Application
from atlas.hosts.generation import Generation
from atlas.hosts.mcp import Tools
from atlas.hosts.worker import Event, Worker
from atlas.maps.layout import Descriptor
from tools.postgis import database

MAGIC_SYSTEM_COUNT = 7
CIVILIZATION_LAYERS = frozenset(
    {"vector:cultures", "vector:settlements", "vector:roads", "vector:realms"}
)
SOCIAL_RASTERS = frozenset({"raster:culture:dominant", "raster:religion:dominant"})
CIVILIZATION_ENTITY_KINDS = frozenset({"culture", "faith", "settlement", "realm"})
ENTITY_SAMPLE_LIMIT = 8


class LocalExecution:
    def start(self, identity: UUID) -> str:
        return str(identity)

    def stop(self, arn: str) -> None:
        raise AssertionError(arn)


def geology(mcp: Tools, action: str, **payload: JsonValue) -> Record:
    return RECORD.validate_python(mcp.run("geology", {"action": {"action": action, **payload}}))


def check_settlement_search(maps: Maps, ref: MapRef, space: UUID) -> None:
    rows = collect(maps, ref, FeatureQuery(space_id=space, layer_ids=["vector:settlements"]))
    assert rows
    found_way_and_realm = False
    for row in rows:
        answer = search_settlement(maps, ref, UUID(str(row["id"])))
        assert answer is not None
        related = answer.get("related")
        assert isinstance(related, list)
        rel_layers = {
            str(item["layerId"]) for item in related if isinstance(item, dict) and "layerId" in item
        }
        if {"vector:roads", "vector:realms"} <= rel_layers:
            found_way_and_realm = True
            break
    assert found_way_and_realm


def check_realm_polygons(maps: Maps, ref: MapRef, space: UUID) -> None:
    rows = collect(maps, ref, FeatureQuery(space_id=space, layer_ids=["vector:realms"]))
    assert rows
    for row in rows:
        attrs = row.get("attributes")
        assert isinstance(attrs, dict)
        area = attrs.get("areaKm2")
        assert isinstance(area, (int, float))
        assert isfinite(area)
        assert area > 0


def check_civilization_entities(maps: Maps, ref: MapRef) -> None:
    rows = maps.records(
        "SELECT data FROM map.entities WHERE map_id=%s AND revision=%s ORDER BY id",
        ref.map_id,
        ref.revision,
    )
    assert rows
    kinds = {str(row["kind"]) for row in rows}
    assert kinds >= CIVILIZATION_ENTITY_KINDS
    sample_ids = [UUID(str(row["id"])) for row in rows[:ENTITY_SAMPLE_LIMIT]]
    fetched = entities(maps, ref, sample_ids)
    assert len(fetched) == len(sample_ids)


def check_civilization_gis(maps: Maps, ref: MapRef, descriptor: Descriptor, space: UUID) -> None:
    by_id = {layer.id: layer for layer in descriptor.layers}
    assert by_id.keys() >= CIVILIZATION_LAYERS
    assert by_id.keys() >= SOCIAL_RASTERS
    for layer_id in CIVILIZATION_LAYERS:
        catalog = by_id[layer_id].catalog
        assert catalog is not None
        assert any(t.count > 0 for t in catalog.feature_types)
    check_settlement_search(maps, ref, space)
    check_realm_polygons(maps, ref, space)
    check_civilization_entities(maps, ref)


def check_civilization_refinement(
    parent_world: World, child_world: World, maps: Maps, ref: MapRef
) -> None:
    parent_roster = {p.id for p in parent_world.read(Cultures).roster}
    child_roster = {p.id for p in child_world.read(Cultures).roster}
    assert parent_roster <= child_roster

    frame = child_world.scale.frame
    parent_st_in_frame = {
        s.id for s in parent_world.read(Settlements).places.resolved if s.centre.intersects(frame)
    }
    child_st_ids = {s.id for s in child_world.read(Settlements).places.resolved}
    assert parent_st_in_frame <= child_st_ids

    parent_realm_ids = {
        r.id
        for r in parent_world.read(Realms).polities.resolved
        if any(sid in parent_st_in_frame for sid in r.domain.settlement_ids)
    }
    child_realm_ids = {r.id for r in child_world.read(Realms).polities.resolved}
    assert parent_realm_ids <= child_realm_ids

    child_desc = Descriptor.model_validate(describe(maps, ref))
    child_layers = {layer.id for layer in child_desc.layers}
    assert "vector:cultures" in child_layers
    if child_st_ids:
        assert "vector:settlements" in child_layers
    if child_realm_ids:
        assert "vector:realms" in child_layers
        assert child_layers >= SOCIAL_RASTERS


def published_gis(lan: Application, hosted: Application, store: Disk, parent: MapRef) -> UUID:
    wire = parent.model_dump(mode="json")
    path = store.path(manifest_key(parent))
    held = path.with_suffix(".held")
    path.rename(held)
    t = perf_counter()
    desc = describe(hosted.maps, parent)
    assert desc["generatorVersion"] == copperhead.VERSION
    descriptor = Descriptor.model_validate(desc)
    layers = descriptor.layers
    climate = next(layer for layer in layers if layer.id == "vector:climate")
    assert any(t.kind == "wind-streamline" and t.count > 0 for t in climate.catalog.feature_types)
    ice = next(layer for layer in layers if layer.id == "vector:ice")
    assert any(t.kind == "ice-cap" and t.count > 0 for t in ice.catalog.feature_types)
    assert any(layer.id == "raster:sea-ice" for layer in layers)
    oceans = next(layer for layer in layers if layer.id == "vector:oceans")
    assert any(t.kind == "surface-current" and t.count > 0 for t in oceans.catalog.feature_types)
    space = UUID(str(desc["primarySpaceId"]))
    check_civilization_gis(hosted.maps, parent, descriptor, space)
    sites = [[x * 5e5, y * 5e5] for x in range(1, 12) for y in range(1, 6)]
    measured = bands(hosted.maps, parent, space)
    temperature = [band for band in measured if band.layer == "raster:sea-temperature"]
    sea = readings(hosted.maps, parent, sites, temperature)
    assert any(sea)
    assert not all(sea)
    fields = readings(hosted.maps, parent, [[1e6, 1e6]], measured)[0]
    assert {
        "raster:wind-speed",
        "raster:temperature",
        "raster:seasonal-range",
        "raster:precipitation",
    } <= {str(r["layerId"]) for r in fields}
    assert not {
        "raster:wind-shelter",
        "raster:wind-reversal",
        "raster:deep-pressure",
    }.intersection(layer.id for layer in layers)
    assert len([r for r in fields if str(r["layerId"]).endswith(":coverage")]) == MAGIC_SYSTEM_COUNT
    assert all(r["category"] for r in fields if r["layerId"] in ("raster:rock", "raster:crust"))
    assert not lan.geology({"action": "available", "map": wire})
    print("GIS open and inspect without checkpoint", perf_counter() - t, flush=True)
    save(
        hosted.maps,
        SaveRequest(reference=parent, expected_version=None, navigation=State(), settings={}),
    )
    document = find(hosted.maps, parent.map_id)
    assert document
    assert document.generator_version == copperhead.VERSION
    assert document.reference == parent
    held.rename(path)
    return space


def offscreen_crop(saved: Saved, wire: Record, space: UUID) -> tuple[Subject[Source], Record]:
    # Crop through a real source just beyond its centre. Its contribution must
    # survive the parent checkpoint and clipped child publication.
    fire = saved.world.fire
    source = max(fire.values(), key=lambda v: v.subject.geometry.area).subject
    x, y = source.centre.x, source.centre.y
    span = 500000
    west = x + 100 if x + span + 100 < saved.world.scale.width else x - span - 100
    south = max(0, min(y - span / 2, saved.world.scale.height - span))
    shape = geo.box(west, south, west + span, south + span)
    assert not shape.covers(source.centre)
    assert shape.intersects(source.geometry)
    selection: Record = {
        "parent": wire,
        "spaceId": str(space),
        "geometry": RECORD.validate_json(geo.to_geojson(shape)),
        "featureIds": [],
        "regionPath": [],
    }
    return source, selection


def verify_height(lan: Application, mcp: Tools, saved: Saved, view: Record) -> None:
    terrain = saved.world.terrain
    row, col = divmod(int(terrain.heights.argmax()), len(terrain.grid.x))
    point: list[JsonValue] = [terrain.grid.x.item(col), terrain.grid.y.item(row)]
    changed_height = geology(
        mcp,
        "vary",
        candidate=view["candidate"],
        change={"kind": "height", "point": point, "height": 100.0, "radius": terrain.grid.step * 2},
    )
    assert changed_height["prior"]
    heights = changed_height["heights"]
    assert isinstance(heights, list)
    edited = heights[(len(terrain.grid.y) - 1 - row) * len(terrain.grid.x) + col]
    assert isinstance(edited, (float, int))
    assert edited < terrain.heights.item(row, col)
    lan.geology({"action": "discard", "candidates": [changed_height["candidate"]]})


def check_climate(world: World, regional: World) -> None:
    assert regional.atmosphere.past == world.atmosphere.past
    assert regional.atmosphere.wind.surface.speed.max() > 0
    assert world.ocean.surface.speed.max() > 0
    assert regional.thermal.seasonal_range_c.max() > 0
    assert regional.moisture.annual_mm.min() > 0
    assert world.ice.thickness.max() > 0
    assert regional.ice.marine.shape == regional.terrain.heights.shape


def check(root: Path) -> None:
    with database(with_fixture=False) as db:
        assets = Files(root / "assets")
        hosted = Application(
            Maps(db, Hosted("owner"), assets), Generation(lan=False), LocalExecution()
        )
        lan = Application(Maps(db, Lan(), assets), Generation(lan=True))
        lan.generation.workspace = Workspace(root)
        store = lan.generation.workspace.store
        mcp = Tools(lan.handle)

        assert geology(mcp, "estimate", adaptive=1)["level"] == 0
        assert hosted.geology({"action": "estimate", "adaptive": 1}) == geology(
            mcp, "estimate", adaptive=1
        )
        job = hosted.jobs.create({"name": "World", "seed": 7, "adaptive": 1})
        result = Worker(db, store, assets).step(Event(job_id=UUID(str(job["jobId"]))))
        assert result.done
        assert result.status == "succeeded"
        assert result.stage_through == 0
        assert result.published_map_id
        assert result.published_revision
        parent = MapRef(map_id=result.published_map_id, revision=result.published_revision)
        print("World", result.timings_ms, flush=True)
        space = published_gis(lan, hosted, store, parent)
        wire = parent.model_dump(mode="json")
        t = perf_counter()
        view = geology(mcp, "start", map=wire, viewer=True)
        print("Editor reopen", perf_counter() - t, flush=True)
        assert view["published"] == wire
        saved = restore(store, parent)
        source, selection = offscreen_crop(saved, wire, space)
        lan.generation.workspace = Workspace(root)
        child = geology(mcp, "start", selection=selection, adaptive=1)
        ref = MapRef.model_validate(
            geology(mcp, "accept", candidate=child["candidate"], name="Region")
        )
        regional = restore(store, ref)
        assert regional.place.parent == parent
        check_climate(saved.world, regional.world)
        check_civilization_refinement(saved.world, regional.world, lan.maps, ref)
        layer = regional.world.fire
        assert source.id in layer
        assert layer.sample(regional.world.terrain.grid, "energy", ids=[source.id]).max() > 0
        print("Child inherited offscreen Fire", source.id, flush=True)
        view = geology(mcp, "start", map=wire, viewer=True)
        verify_height(lan, mcp, saved, view)
        pinned = geology(
            mcp,
            "vary",
            candidate=view["candidate"],
            change={"kind": "pin", "feature": str(saved.world.land.land[0].id)},
        )
        lan.geology({"action": "discard", "candidates": [view["candidate"]]})
        changed = geology(
            mcp,
            "vary",
            candidate=pinned["candidate"],
            change={"kind": "reroll", "owner": "elevation"},
            publishAs="World",
        )
        revised = MapRef.model_validate(changed["published"])
        assert revised.map_id == parent.map_id
        assert revised.revision != parent.revision
        assert restore(store, revised).world.run.edits.coasts.pins
        document = find(hosted.maps, parent.map_id)
        assert document
        assert document.reference == revised
        print("Pin, discard and reroll published", flush=True)


if __name__ == "__main__":
    with TemporaryDirectory() as tmp:
        check(Path(tmp))
