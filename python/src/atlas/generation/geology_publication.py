"""Commit a complete geology revision through the shared GIS writer."""

import json
from collections import defaultdict
from uuid import uuid4

import atlas_native
import shapely as geo

from atlas.contracts import MapId, MapRef, RevisionId
from atlas.generation import checkpoint
from atlas.generation.candidates import CopperDraft, Saved
from atlas.generation.geology_features import airflow, clipped, currents, magical, physical
from atlas.generation.packs import Bucket, Disk, manifest_key
from atlas.generation.publication import Superseded
from atlas.gis.assets import geojson
from atlas.gis.authored import SUBDIVISION
from atlas.gis.batches import PackedBatch, PackedFeature, Relation
from atlas.gis.database import Maps, Record
from atlas.gis.layout import (
    AssetRef,
    FeatureType,
    Frame,
    Layer,
    MapSpace,
    PackedDescriptor,
    Scale,
    Vector,
)
from atlas.gis.publication import JobGuard, Publisher
from atlas.gis.storage import Storage, staged_assets
from atlas.gis.vectors import Vocabulary, catalog, columns, values, vector_asset

from .geology_rasters import rasters

GROUPED_LAYERS = frozenset(("magic", "provinces", "faults"))


# Arconis: docs/architecture/subsystems.arconis#item=extraction
def vectors(
    saved: Saved, ref: MapRef, name: str, storage: Storage
) -> tuple[PackedDescriptor, PackedBatch]:
    s, g = saved.settings, saved.geology
    bounds = list(g.scale.bounds)
    profile = "region" if s.level else "world"
    space = MapSpace(
        id=s.space,
        parent_space_id=None,
        bounds=list(s.chart.bounds),
        precision=1e-6,
        periodic_width=s.chart.width if s.chart.cylindrical else None,
        metres_per_unit=1,
        frame=Frame(origin=[0, 0, 0], rotation=0, floor=None),
    )
    sky = saved.sky()
    marks = [
        (m, clipped(g, m.geometry))
        for m in (*physical(g), *magical(g), *airflow(g, sky.wind), *currents(g, saved.sea()))
    ]
    marks = [(m, shape) for m, shape in marks if not shape.is_empty]
    vocab = Vocabulary.model_validate_json(
        atlas_native.vector_catalog(
            profile, "[]", json.dumps([[m.layer, m.kind, {}] for m, _ in marks])
        )
    )
    layers = {layer.id: layer for layer in vocab.layers}
    for key, label in (("faults", "Tectonic systems"), ("provinces", "Geological provinces")):
        layers[key] = layers["geology"].model_copy(
            update={
                "id": key,
                "name": label,
                "style": layers["geology"].style.model_copy(update={"visible": False}),
            }
        )
    names = {m.id: m.kind.replace("-", " ").capitalize() for m, _ in marks}
    types: dict[str, dict[str, FeatureType]] = defaultdict(dict)
    rows: dict[str, list[PackedFeature]] = defaultdict(list)
    shapes: dict[str, list[Record]] = defaultdict(list)
    for (m, shape), original in zip(marks, vocab.described, strict=True):
        t = original
        attrs = m.attrs.copy()
        updates: dict[str, object] = {}
        label = names[m.id]
        if "Other" in t.path or m.layer in GROUPED_LAYERS:
            updates.update(label=label, path=[layers[m.layer].name, m.group, label])
        if m.layer == "magic":
            attrs.update(system=m.group.lower(), rule=m.kind)
            updates["magic_depiction"] = (
                "area" if shape.area else "course" if shape.length else "site"
            )
        by_id = types[m.layer]
        prior = by_id.get(t.id, t)
        updates["geometries"] = sorted({*prior.geometries, shape.geom_type})
        by_id[t.id] = t = t.model_copy(update=updates)
        feature = PackedFeature(
            id=m.id,
            space_id=s.space,
            layer_id="vector:" + m.layer,
            name=label,
            kind=m.kind,
            type_id=t.id,
            geometry=shape.wkb,
            footprint=None,
            attributes=attrs,
            relations=[
                Relation(kind=k, target_id=uid, target_name=names[uid])
                for k, uid in m.links
                if uid in names
            ],
            causes=[str(c) for c in m.causes],
            catalog=values(label, t, attrs),
        )
        rows[m.layer].append(feature)
        data = feature.model_dump(mode="json", exclude={"geometry"})
        data["geometry"] = json.loads(geo.to_geojson(shape))
        shapes[m.layer].append(geojson(data))
    batch = PackedBatch(features=[f for group in rows.values() for f in group], samples=[])
    batch = batch.model_copy(update={"columns": columns(batch.features)})
    vectors: list[Layer] = []
    for key, group in rows.items():
        layer = layers[key]
        asset = vector_asset(storage, f"{ref.map_id}:vector:{key}", shapes[key])
        batch.assets.append(asset)
        cat = catalog(layer, types[key], group)
        cat = cat.model_copy(
            update={
                "geometries": sorted(
                    {shape_type for t in cat.feature_types for shape_type in t.geometries}
                )
            }
        )
        vectors.append(
            Layer(
                id="vector:" + key,
                name=layer.name,
                space_id=s.space,
                bounds=bounds,
                attribution=[],
                catalog=cat,
                source=Vector(
                    kind="vector", data=AssetRef(asset_id=asset.id, media_type=asset.media_type)
                ),
            )
        )
    if "oceans" in shapes:
        batch.assets.append(
            vector_asset(
                storage, f"{ref.map_id}:illustration:water", shapes["oceans"], illustration=True
            )
        )
    header = PackedDescriptor(
        generator_version=3,
        reference=ref,
        world_id=s.world,
        name=name,
        primary_space_id=s.space,
        profile=profile,
        bounds=bounds,
        footprint=g.domain.wkb,
        spaces=[space],
        region_scale=Scale(
            level=s.level,
            next_area=g.domain.area / SUBDIVISION,
            subdivision=SUBDIVISION,
            minimum_width=space.precision,
            enabled=True,
        ),
        parent=s.parent,
        state="incomplete",
        layers=vectors,
    )
    return header, batch


def save(
    maps: Maps, packs: Disk | Bucket, draft: CopperDraft, name: str, guard: JobGuard | None
) -> MapRef:
    if not name.strip() or draft.result is None:
        raise ValueError("Choose a name and generate geology first")
    base = draft.base
    ref = MapRef(map_id=base.map_id if base else MapId(uuid4()), revision=RevisionId(uuid4()))
    draft.compute(0)
    saved = Saved(draft.settings, draft.result, draft.atmosphere, draft.ocean)
    committed = False
    with staged_assets(maps.storage) as assets:
        header, batch = vectors(saved, ref, name, assets)
        writer = Publisher(Maps(maps.db, maps.access, assets))
        writer.begin(header, base, progressive=False)
        try:
            writer.append(ref, batch)
            rasters(writer, header, saved.geology, saved.sky().wind, saved.sea())
            packs.put(manifest_key(ref), checkpoint.encode(saved))
            if not writer.finish(ref, guard):
                raise Superseded
            committed = True
        finally:
            if not committed:
                writer.discard(ref)
                packs.delete(manifest_key(ref))
    draft.base = ref
    return ref
