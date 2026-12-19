"""Integration scenarios called from tools.postgis against its disposable database."""

from array import array
from pathlib import Path
from uuid import UUID, uuid4

import atlas_native
import pytest

from atlas.contracts import MapId, MapRef, RevisionId
from atlas.gis.assets import lookup
from atlas.gis.database import Database, Hosted, Lan, Maps
from atlas.gis.description import describe
from atlas.gis.inventory import map_index
from atlas.gis.layout import write_revision
from atlas.gis.library import SaveRequest, find, related, save
from atlas.gis.navigation import State
from atlas.gis.publication import MAX_PRIOR_REVISIONS, Publisher, head
from atlas.gis.queries import FeatureQuery, features, history
from atlas.gis.storage import Files
from atlas.gis.terrain import publish_terrain
from atlas.maps.features import Asset, Batch
from atlas.maps.geometry import Polygon
from atlas.maps.layout import Descriptor, Raster
from atlas.maps.revisions import JobGuard, Region


def revision(identity: MapId) -> MapRef:
    return MapRef(map_id=identity, revision=RevisionId(uuid4()))


def staged(m: Descriptor, r: MapRef) -> Descriptor:
    return m.model_copy(update={"reference": r, "state": "incomplete"})


def product_roundtrip(db: Database, path: Path) -> None:
    m = Descriptor.model_validate_json(path.read_bytes())
    maps = Maps(db, Lan(), Files(path.parent))
    with db.transaction(force_rollback=True):
        if m.parent:
            write_revision(
                maps,
                m.model_copy(update={"reference": m.parent, "parent": None, "layers": []}),
                None,
            )
            maps.db.execute(
                "INSERT INTO map.heads VALUES(%s,%s)", (m.parent.map_id, m.parent.revision)
            )
        write_revision(maps, m, None)
        result = Descriptor.model_validate(describe(maps, m.reference))
        assert result.layers == m.layers
        assert result.spaces == m.spaces
        assert result.region_scale == m.region_scale
        assert result.parent == m.parent
        print(f"Round-tripped {m.name} with {len(m.layers)} generated layers")


def fixed_generator(maps: Maps, original: MapRef, template: Descriptor) -> None:
    db = maps.db
    with db.transaction(force_rollback=True):
        db.execute(
            "UPDATE map.revisions SET generator_version=2 WHERE map_id=%s", (original.map_id,)
        )
        assert describe(maps, original)["generatorVersion"] == 2
        saved = find(maps, original.map_id)
        assert saved
        assert saved.generator_version == 2
        assert any(
            row["name"] == template.name and row["generatorVersion"] == 2 for row in map_index(maps)
        )
        switched = staged(template, revision(original.map_id)).model_copy(
            update={"generator_version": 3}
        )
        with pytest.raises(ValueError, match="Cannot change the generator"):
            Publisher(maps).begin(switched, original, progressive=False)


def abandoned(maps: Maps, draft: Descriptor) -> None:
    """A revision shown while it is written can be restarted after its writer is gone."""
    r = draft.reference
    publisher = Publisher(maps)
    publisher.begin(draft, None, progressive=True)
    assert head(maps, r.map_id) == r.revision
    assert describe(maps, r)["state"] == "incomplete"
    publisher.discard(r)
    assert describe(maps, r)["state"] == "incomplete"
    publisher.restart(r)
    assert head(maps, r.map_id) is None


def recorded(template: Descriptor, original: MapRef) -> Batch:
    feature_id = str(uuid4())
    entity_id = str(uuid4())
    return Batch.model_validate(
        {
            "features": [
                {
                    "id": feature_id,
                    "spaceId": str(template.primary_space_id),
                    "layerId": "rivers",
                    "typeId": "stream",
                    "kind": "stream",
                    "name": "Beck",
                    "entityId": entity_id,
                    "placeId": str(uuid4()),
                    "catalog": {"values": {"depth": 3}, "origin": "natural", "mapOnly": False},
                    "geometry": {"type": "LineString", "coordinates": [[1, 1, 12.5], [2, 2, -3]]},
                    "footprint": template.footprint,
                    "attributes": {},
                    "relations": [
                        {"targetId": entity_id, "targetName": "Otter", "kind": "feeds"},
                        {
                            "targetId": entity_id,
                            "targetName": "Bank",
                            "targetMapId": str(original.map_id),
                            "kind": "crosses",
                        },
                    ],
                    "causes": ["rain", "runoff"],
                }
            ],
            "columns": [{"key": "depth", "label": "Depth", "numeric": True}],
            "entities": [
                {"id": entity_id, "name": "Otter", "kind": "town", "people": 20, "places": None}
            ],
            "history": [
                {
                    "id": str(uuid4()),
                    "title": "First flood",
                    "description": "Rain",
                    "epoch": None,
                    "featureIds": [feature_id, feature_id],
                    "attributes": {},
                }
            ],
            "samples": [
                {
                    "id": "cell",
                    "spaceId": str(template.primary_space_id),
                    "footprint": template.footprint,
                    "window": {"bounds": template.bounds, "closedEast": True, "closedNorth": True},
                    "cellSpan": 1,
                    "center": [5, 5],
                    "measure": 100,
                    "active": True,
                    "sections": [],
                }
            ],
            "assets": [
                {
                    "id": "water",
                    "mediaType": "application/geo+json",
                    "location": "sea.geojson",
                    "byteLength": 15,
                    "illustration": False,
                }
            ],
        }
    )


def published(maps: Maps, draft: Descriptor, template: Descriptor, batch: Batch) -> None:
    r = draft.reference
    publisher = Publisher(maps)
    publisher.begin(draft.model_copy(update={"layers": [draft.layers[0]]}), None, progressive=False)
    with pytest.raises(ValueError, match="Missing map asset"):
        publisher.finish(r)
    assert head(maps, r.map_id) is None
    raster = Asset(
        id="elevation",
        location="dem.tif",
        media_type="image/tiff",
        byte_length=1194,
        illustration=False,
    )
    with pytest.raises(ValueError, match="length"):
        publisher.add_layers(r, draft.layers[1:], raster.model_copy(update={"byte_length": 1}))
    assert len(Descriptor.model_validate(describe(maps, r)).layers) == 1
    publisher.add_layers(r, draft.layers[1:], raster)
    with pytest.raises(ValueError, match="published vector"):
        publisher.append(
            r,
            batch.model_copy(
                update={"features": [batch.features[0].model_copy(update={"layer_id": "absent"})]}
            ),
        )
    assert not maps.revision(
        "SELECT '{}'::jsonb FROM map.registry_columns WHERE map_id=%s AND revision=%s", r
    )
    publisher.append(r, batch)
    assert publisher.finish(r)
    assert Descriptor.model_validate(describe(maps, r)).layers == template.layers
    assert features(maps, r, FeatureQuery(space_id=template.primary_space_id))["items"] == [
        batch.features[0].model_dump(
            mode="json", exclude_unset=False, exclude={"relations": {0: {"target_map_id"}}}
        )
    ]
    assert maps.db.execute(
        """SELECT ST_Equals(s.geometry,f.footprint),s.center_z,s.sections
           FROM map.samples s JOIN map.features f USING(map_id,revision)
           WHERE s.map_id=%s AND s.revision=%s AND s.id='cell'""",
        (r.map_id, r.revision),
    ).fetchone() == (True, None, None)
    assert history(maps, r, None)["items"] == [batch.history[0].model_dump(mode="json")]


def rivals(maps: Maps, template: Descriptor, r: MapRef) -> None:
    """Of two revisions opened from one head, the first to finish wins."""
    publisher = Publisher(maps)
    second = revision(r.map_id)
    publisher.begin(staged(template, second), r, progressive=True)
    assert head(maps, r.map_id) == second.revision
    publisher.discard(second)
    assert head(maps, r.map_id) == r.revision
    publisher.begin(staged(template, second), r, progressive=False)
    rival = Publisher(maps)
    third = revision(r.map_id)
    rival.begin(staged(template, third).model_copy(update={"layers": []}), r, progressive=False)
    assert rival.finish(third)
    with pytest.raises(ValueError, match="changed"):
        publisher.finish(second)
    publisher.discard(second)
    assert head(maps, r.map_id) == third.revision
    assert describe(maps, r)["state"] == "complete"
    with pytest.raises(ValueError, match="changed"):
        publisher.begin(staged(template, second), r, progressive=False)
    publisher.begin(staged(template, second), third, progressive=False)
    maps.db.execute(
        """UPDATE map.revisions SET real_scale='{"edits":1}' WHERE map_id=%s AND revision=%s""",
        (third.map_id, third.revision),
    )
    with pytest.raises(ValueError, match="hand-edited"):
        publisher.finish(second)
    publisher.discard(second)
    assert head(maps, r.map_id) == third.revision


def publication(db: Database, root: Path) -> None:
    maps = Maps(db, Lan(), Files(root))
    original = MapRef(map_id=MapId(UUID(int=1)), revision=RevisionId(UUID(int=16)))
    template = Descriptor.model_validate(describe(maps, original))
    fixed_generator(maps, original, template)
    r = revision(MapId(uuid4()))
    draft = staged(template, r)
    abandoned(maps, draft)
    published(maps, draft, template, recorded(template, original))
    rivals(maps, template, r)
    generated_terrain(maps, template)
    hosted_jobs(db, root, template, original)
    living_hierarchy_and_bounded_revision_gc(maps, template)


def living_hierarchy_and_bounded_revision_gc(maps: Maps, template: Descriptor) -> None:

    publisher = Publisher(maps)
    parent_id = MapId(uuid4())
    child_id = MapId(uuid4())

    parent_r0 = revision(parent_id)
    publisher.begin(
        staged(template, parent_r0).model_copy(update={"parent": None, "layers": []}),
        None,
        progressive=False,
    )
    assert publisher.finish(parent_r0)

    child_r0 = revision(child_id)
    publisher.begin(
        staged(template, child_r0).model_copy(update={"parent": parent_r0, "layers": []}),
        None,
        progressive=False,
    )
    assert publisher.finish(child_r0)

    # Attach child to a region on parent and save navigation.
    nav = State(
        version=1,
        regions=[
            Region(
                id="reach-1",
                name="Western Reach",
                space_id=template.primary_space_id,
                parent_id=None,
                geometry=Polygon(
                    type="Polygon",
                    coordinates=[[[1.0, 1.0], [4.0, 1.0], [4.0, 4.0], [1.0, 4.0], [1.0, 1.0]]],
                ),
                child=child_r0,
            )
        ],
        views=[],
    )
    saved_doc = save(
        maps,
        SaveRequest(reference=parent_r0, expected_version=None, navigation=nav, settings={"k": 1}),
    )
    assert saved_doc["version"] == 1

    # Advance parent 5 more times with unique assets; old revisions beyond 1 + MAX_PRIOR_REVISIONS prune.
    parent_curr = parent_r0
    parent_assets: list[str] = []
    for step in range(5):
        nxt = revision(parent_id)
        loc = f"parent-step-{step}.geojson"
        maps.storage.put(loc, b'{"features":[]}', "application/geo+json")
        parent_assets.append(loc)
        publisher.begin(
            staged(template, nxt).model_copy(update={"parent": None, "layers": []}),
            parent_curr,
            progressive=False,
        )
        publisher.append(
            nxt,
            Batch(
                assets=[
                    Asset(
                        id=f"asset-{step}",
                        location=loc,
                        media_type="application/geo+json",
                        byte_length=15,
                        illustration=True,
                    )
                ]
            ),
        )
        assert publisher.finish(nxt)
        parent_curr = nxt

    kept_count = maps.db.execute(
        "SELECT count(*) FROM map.revisions WHERE map_id=%s", (parent_id,)
    ).fetchone()
    assert kept_count == (1 + MAX_PRIOR_REVISIONS,)
    assert isinstance(maps.storage, Files)
    assert not (maps.storage.root / parent_assets[0]).exists()
    assert (maps.storage.root / parent_assets[-1]).exists()

    # Advance child twice as well so child_r0 is no longer child's head.
    child_curr = child_r0
    for _ in range(2):
        nxt = revision(child_id)
        publisher.begin(
            staged(template, nxt).model_copy(update={"parent": parent_r0, "layers": []}),
            child_curr,
            progressive=False,
        )
        assert publisher.finish(nxt)
        child_curr = nxt

    living_heads(maps, parent_curr, child_curr, nav)


def living_heads(maps: Maps, parent_curr: MapRef, child_curr: MapRef, nav: State) -> None:
    # Living parent_map_id resolves to current heads across related, describe, inventory, and library.find.
    rel_parent = related(maps, parent_curr)
    assert rel_parent["children"] == [child_curr.model_dump(mode="json")]
    rel_child = related(maps, child_curr)
    assert rel_child["parent"] == parent_curr.model_dump(mode="json")
    assert describe(maps, child_curr)["parent"] == parent_curr.model_dump(mode="json")
    idx_child = next(
        row for row in map_index(maps) if row["reference"] == child_curr.model_dump(mode="json")
    )
    assert idx_child["parent"] == parent_curr.model_dump(mode="json")

    found_parent = find(maps, parent_curr.map_id)
    assert found_parent is not None
    assert found_parent.reference == parent_curr
    assert found_parent.settings == {"k": 1}
    assert found_parent.navigation.regions[0].child == child_curr

    # Saving parent again succeeds even when caller passes the stale child_r0 reference.
    resaved = save(
        maps,
        SaveRequest(
            reference=parent_curr,
            expected_version=found_parent.version,
            navigation=nav,
            settings={"k": 2},
        ),
    )
    assert resaved["version"] == 2


def hosted_jobs(db: Database, root: Path, m: Descriptor, current: MapRef) -> None:
    publisher = Publisher(Maps(db, Hosted("reader"), Files(root)))
    other = Publisher(Maps(db, Hosted("other"), Files(root)))
    r = revision(current.map_id)
    target = staged(m, r).model_copy(update={"layers": []})
    with pytest.raises(PermissionError):
        other.begin(target, current, progressive=False)
    guard = JobGuard(
        job_id=uuid4(), subject="reader", attempt=2, stage_through=1, target_through=1, done=True
    )
    db.execute(
        """INSERT INTO map.jobs(job_id,subject,map_id,kind,status,request,attempt)
        VALUES(%s,'reader',%s,'generate','canceled','{}',2)""",
        (guard.job_id, current.map_id),
    )
    publisher.begin(target, current, progressive=False)
    assert not publisher.finish(r, guard)
    db.execute("UPDATE map.jobs SET status='running' WHERE job_id=%s", (guard.job_id,))
    assert not publisher.finish(r, guard.model_copy(update={"attempt": 1}))
    assert head(publisher.maps, r.map_id) == current.revision
    assert publisher.finish(r, guard)
    assert db.execute(
        "SELECT status,published_revision FROM map.jobs WHERE job_id=%s", (guard.job_id,)
    ).fetchone() == ("succeeded", r.revision)
    assert head(publisher.maps, r.map_id) == r.revision


def generated_terrain(maps: Maps, template: Descriptor) -> None:

    publisher = Publisher(maps)
    r = revision(MapId(uuid4()))
    m = staged(template, r).model_copy(update={"layers": []})
    publisher.begin(m, None, progressive=False)
    axis = memoryview(array("d", range(16)))
    field = atlas_native.noise_grid(123, "surface", 4.0, 3, axis, axis)
    heights = array("f", memoryview(field).cast("d"))
    publish_terrain(publisher, m, (16, 16), memoryview(heights))
    assert publisher.finish(r)
    reopened = Descriptor.model_validate(describe(maps, r))
    raster = reopened.layers[0].source
    assert isinstance(raster, Raster)
    assert len(raster.data.bands) == 16
    asset = lookup(maps, r, raster.data.asset_id)
    samples = atlas_native.raster_samples(
        asset.byte_length,
        lambda start, n: asset.read(maps.storage, start, n),
        [(1, 0, 0), (1, 2, 3)],
    )
    assert samples == pytest.approx([heights[0], heights[50]])
