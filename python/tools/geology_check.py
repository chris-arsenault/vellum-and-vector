"""Exercise the atlas API, worker and private checkpoint against disposable PostGIS."""

from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
from uuid import UUID

import shapely as geo
from pydantic import JsonValue

from atlas.contracts import MapRef
from atlas.generation.candidates import restore
from atlas.generation.manifest import manifest_key
from atlas.generation.worker import Event, Worker
from atlas.generation.workspace import Workspace
from atlas.gis.database import RECORD, Hosted, Lan, Maps, Record
from atlas.gis.description import describe
from atlas.gis.inspection import readings
from atlas.gis.library import SaveRequest, find, save
from atlas.gis.navigation import State
from atlas.gis.storage import Files
from atlas.hosts.application import Application
from atlas.hosts.generation import Generation
from atlas.hosts.mcp import Tools
from tools.postgis import database


class LocalExecution:
    def start(self, identity: UUID) -> str:
        return str(identity)

    def stop(self, arn: str) -> None:
        raise AssertionError(arn)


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

        def action(action: str, **payload: JsonValue) -> Record:
            return RECORD.validate_python(
                mcp.run("geology", {"action": {"action": action, **payload}})
            )

        assert action("estimate", adaptive=1)["level"] == 0
        assert hosted.geology({"action": "estimate", "adaptive": 1}) == action(
            "estimate", adaptive=1
        )
        job = hosted.jobs.create({"name": "World", "seed": 7, "adaptive": 1})
        result = Worker(db, store, assets).step(Event(job_id=UUID(str(job["jobId"]))))
        assert result.done and result.status == "succeeded" and result.stage_through == 0
        assert result.published_map_id and result.published_revision
        parent = MapRef(map_id=result.published_map_id, revision=result.published_revision)
        print("World", result.timings_ms, flush=True)
        wire = parent.model_dump(mode="json")
        path = store.path(manifest_key(parent))
        held = path.with_suffix(".held")
        path.rename(held)
        t = perf_counter()
        desc = describe(hosted.maps, parent)
        assert desc["generatorVersion"] == 3
        space = UUID(str(desc["primarySpaceId"]))
        fields = readings(hosted.maps, parent, space, [[1e6, 1e6]], None)[0]
        assert len([r for r in fields if str(r["layerId"]).endswith(":coverage")]) == 7
        assert all(r["category"] for r in fields if r["layerId"] in ("raster:rock", "raster:crust"))
        assert not lan.geology({"action": "available", "map": wire})
        print("GIS open and inspect without checkpoint", perf_counter() - t, flush=True)
        save(
            hosted.maps,
            SaveRequest(reference=parent, expected_version=None, navigation=State(), settings={}),
        )
        document = find(hosted.maps, parent.map_id)
        assert document and document.generator_version == 3 and document.reference == parent
        held.rename(path)
        t = perf_counter()
        view = action("start", map=wire, viewer=True)
        print("Editor reopen", perf_counter() - t, flush=True)
        assert view["published"] == wire
        saved = restore(store, parent)
        # Crop through a real source just beyond its centre. Its contribution must
        # survive the parent checkpoint and clipped child publication.
        fire = saved.geology.magic.fire
        source = max(fire.values(), key=lambda v: v.subject.geometry.area).subject
        x, y = source.centre.x, source.centre.y
        span = 500000
        west = x + 100 if x + span + 100 < saved.settings.scale.width else x - span - 100
        south = max(0, min(y - span / 2, saved.settings.scale.height - span))
        shape = geo.box(west, south, west + span, south + span)
        assert not shape.covers(source.centre) and shape.intersects(source.geometry)
        selection: Record = {
            "parent": wire,
            "spaceId": str(space),
            "geometry": RECORD.validate_json(geo.to_geojson(shape)),
            "featureIds": [],
            "regionPath": [],
        }
        lan.generation.workspace = Workspace(root)
        child = action("start", selection=selection, adaptive=1)
        ref = MapRef.model_validate(action("accept", candidate=child["candidate"], name="Region"))
        regional = restore(store, ref)
        assert regional.settings.parent == parent
        layer = regional.geology.magic.fire
        assert (
            source.id in layer
            and layer.sample(regional.geology.terrain.grid, "energy", ids=[source.id]).max() > 0
        )
        print("Child inherited offscreen Fire", source.id, flush=True)
        view = action("start", map=wire, viewer=True)
        terrain = saved.geology.terrain
        row, col = divmod(int(terrain.heights.argmax()), len(terrain.grid.x))
        point: list[JsonValue] = [terrain.grid.x.item(col), terrain.grid.y.item(row)]
        changed_height = action(
            "vary",
            candidate=view["candidate"],
            change={
                "kind": "height",
                "point": point,
                "height": 100.0,
                "radius": terrain.grid.step * 2,
            },
        )
        assert changed_height["prior"]
        heights = changed_height["heights"]
        assert isinstance(heights, list)
        edited = heights[(len(terrain.grid.y) - 1 - row) * len(terrain.grid.x) + col]
        assert isinstance(edited, (float, int)) and edited < terrain.heights.item(row, col)
        lan.geology({"action": "discard", "candidates": [changed_height["candidate"]]})
        pinned = action(
            "vary",
            candidate=view["candidate"],
            change={"kind": "pin", "feature": str(saved.geology.land.land[0].id)},
        )
        lan.geology({"action": "discard", "candidates": [view["candidate"]]})
        changed = action(
            "vary",
            candidate=pinned["candidate"],
            change={"kind": "reroll", "owner": "elevation"},
            publishAs="World",
        )
        revised = MapRef.model_validate(changed["published"])
        assert revised.map_id == parent.map_id and revised.revision != parent.revision
        assert restore(store, revised).settings.edits.coasts.pins
        document = find(hosted.maps, parent.map_id)
        assert document and document.reference == revised
        print("Pin, discard and reroll published", flush=True)


if __name__ == "__main__":
    with TemporaryDirectory() as tmp:
        check(Path(tmp))
