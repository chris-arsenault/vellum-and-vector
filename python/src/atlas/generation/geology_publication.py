"""Commit a complete geology revision through the shared GIS writer."""

import json
from collections import defaultdict
from uuid import UUID, uuid4

import atlas_native
import shapely as geo

from atlas.contracts import MapId, MapRef, Record, RevisionId
from atlas.generation import checkpoint
from atlas.generation.candidates import CopperDraft, Saved
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.realms import Realms
from atlas.generation.copperhead.products.settlements import Settlements
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.geology_features import clipped, projections
from atlas.generation.packs import Bucket, Disk, manifest_key
from atlas.generation.ports import PublishedMaps, Revision
from atlas.generation.publication import SupersededError
from atlas.maps.features import Entity, PackedBatch, PackedFeature, Relation
from atlas.maps.layout import (
    SUBDIVISION,
    AssetRef,
    FeatureType,
    Frame,
    Layer,
    MapSpace,
    PackedDescriptor,
    Scale,
    Vector,
)
from atlas.maps.revisions import JobGuard
from atlas.maps.vectors import (
    VectorKind,
    Vocabulary,
    catalog,
    columns,
    feature_collection,
    geojson,
    values,
)

from .culture_layers import culture_entities
from .geology_rasters import rasters
from .marks import Mark
from .realm_layers import realm_entities
from .resource_layers import ResourceMark
from .settlement_layers import settlement_entities
from .urban_layers import urban_entities

CATALOG_ATTRS = frozenset(
    {"settlementRole", "tier", "form", "system", "rule", "biome", "eventKind", "landmarkKind"}
)


def _catalog_attrs(m: Mark) -> Record:
    return {k: v for k, v in m.attrs.items() if k in CATALOG_ATTRS}


def _entity_id(attrs: Record) -> UUID | None:
    raw = attrs.get("entityId")
    return UUID(raw) if isinstance(raw, str) else None


def _world_entities(w: World) -> list[Entity]:
    collected: dict[UUID, Entity] = {}
    if cultures := w.find(Cultures):
        for item in culture_entities(cultures):
            collected.setdefault(item.id, item)
    if settlements := w.find(Settlements):
        for item in settlement_entities(settlements):
            collected.setdefault(item.id, item)
    if realms := w.find(Realms):
        for item in realm_entities(realms):
            collected.setdefault(item.id, item)
    for item in urban_entities(w):
        collected.setdefault(item.id, item)
    return list(collected.values())


def _configure_layers(vocab: Vocabulary) -> dict[str, VectorKind]:
    layers = {layer.id: layer for layer in vocab.layers}
    for key, label in (("faults", "Tectonic systems"), ("provinces", "Geological provinces")):
        layers[key] = layers["geology"].model_copy(
            update={
                "id": key,
                "name": label,
                "style": layers["geology"].style.model_copy(update={"visible": False}),
            }
        )
    layers["soils"] = layers["biomes"].model_copy(update={"id": "soils", "name": "Soils"})
    hidden = layers["wildlife"].style.model_copy(update={"visible": False})
    for key, label in (
        ("wildlife", "Animals"),
        ("animal-places", "Places animals use"),
        ("silence", "Silent country"),
    ):
        layers[key] = layers["wildlife"].model_copy(
            update={"id": key, "name": label, "style": hidden}
        )
    for key in ("settlements", "roads"):
        if key in layers:
            layers[key] = layers[key].model_copy(
                update={"style": layers[key].style.model_copy(update={"visible": True})}
            )
    if "structures" in layers:
        for key in ("plots", "structures"):
            if key in layers:
                layers[key] = layers[key].model_copy(
                    update={"style": layers[key].style.model_copy(update={"visible": True})}
                )
    return layers


def _pack_mark(
    m: Mark,
    shape: Geometry,
    described: FeatureType,
    space_id: UUID,
    names: dict[UUID, str],
) -> tuple[PackedFeature, Record]:
    attrs = m.attrs.copy()
    if m.layer == "magic":
        attrs.update(system=m.group.lower(), rule=m.kind)
    if shape.area > 0 and "areaKm2" not in attrs:
        attrs["areaKm2"] = round(shape.area / 1e6, 1)
    feature = PackedFeature(
        id=m.id,
        space_id=space_id,
        entity_id=_entity_id(attrs),
        layer_id="vector:" + m.layer,
        name=m.title,
        kind=m.kind,
        type_id=described.id,
        geometry=shape.wkb,
        footprint=None,
        attributes=attrs,
        relations=[
            Relation(kind=k, target_id=uid, target_name=names[uid])
            for k, uid in m.links
            if uid in names
        ],
        causes=[str(c) for c in m.causes],
        catalog=values(m.title, described, attrs),
    )
    data = feature.model_dump(mode="json", exclude={"geometry"})
    data["geometry"] = json.loads(geo.to_geojson(shape))
    return feature, geojson(data)


# Arconis: docs/architecture/subsystems.arconis#item=extraction
def vectors(
    saved: Saved, ref: MapRef, name: str, writer: Revision
) -> tuple[PackedDescriptor, PackedBatch]:
    s, w = saved.place, saved.world
    bounds = list(w.scale.bounds)
    profile = "local" if (s.local or w.run.local) else ("region" if s.level else "world")
    space = MapSpace(
        id=s.space,
        parent_space_id=None,
        bounds=list(w.chart.bounds),
        precision=1e-6,
        periodic_width=w.chart.width if w.chart.cylindrical else None,
        metres_per_unit=1,
        frame=Frame(origin=[0, 0, 0], rotation=0, floor=None),
    )
    marks = [(m, clipped(w, m.geometry)) for m in projections(w)]
    marks = [(m, shape) for m, shape in marks if not shape.is_empty]
    vocab = Vocabulary.model_validate_json(
        atlas_native.vector_catalog(
            profile,
            "[]",
            json.dumps([[m.layer, m.kind, _catalog_attrs(m)] for m, _ in marks]),
        )
    )
    layers = _configure_layers(vocab)
    entities = _world_entities(w)
    names = {entity.id: entity.name for entity in entities}
    names.update({m.id: m.title for m, _ in marks})
    types: dict[str, dict[str, FeatureType]] = defaultdict(dict)
    rows: dict[str, list[PackedFeature]] = defaultdict(list)
    shapes: dict[str, list[Record]] = defaultdict(list)
    for (m, shape), t in zip(marks, vocab.described, strict=True):
        updates: dict[str, object] = {}
        path = m.type_path(t.path, layers[m.layer].name)
        if path != t.path:
            updates.update(label=m.label, path=path)
        if isinstance(m, ResourceMark):
            layers[m.layer].style.types[t.id] = m.style
        if m.layer == "magic":
            updates["magic_depiction"] = (
                "area" if shape.area else "course" if shape.length else "site"
            )
        by_id = types[m.layer]
        prior = by_id.get(t.id, t)
        updates["geometries"] = sorted({*prior.geometries, shape.geom_type})
        by_id[t.id] = described = t.model_copy(update=updates)
        feature, shape_record = _pack_mark(m, shape, described, s.space, names)
        rows[m.layer].append(feature)
        shapes[m.layer].append(shape_record)
    batch = PackedBatch(
        features=[f for group in rows.values() for f in group],
        samples=[],
        entities=entities,
    )
    batch = batch.model_copy(update={"columns": columns(batch.features)})
    vector_layers: list[Layer] = []
    for key, group in rows.items():
        layer = layers[key]
        asset, body = feature_collection(f"{ref.map_id}:vector:{key}", shapes[key])
        writer.put(asset, body)
        batch.assets.append(asset)
        cat = catalog(layer, types[key], group)
        cat = cat.model_copy(
            update={
                "geometries": sorted(
                    {shape_type for t in cat.feature_types for shape_type in t.geometries}
                )
            }
        )
        vector_layers.append(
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
        asset, body = feature_collection(
            f"{ref.map_id}:illustration:water", shapes["oceans"], illustration=True
        )
        writer.put(asset, body)
        batch.assets.append(asset)
    header = PackedDescriptor(
        generator_version=3,
        reference=ref,
        world_id=s.world,
        name=name,
        primary_space_id=s.space,
        profile=profile,
        bounds=bounds,
        footprint=w.domain.wkb,
        spaces=[space],
        region_scale=Scale(
            level=s.level,
            next_area=w.domain.area / SUBDIVISION,
            subdivision=SUBDIVISION,
            minimum_width=space.precision,
            enabled=True,
        ),
        parent=s.parent,
        state="incomplete",
        layers=vector_layers,
    )
    return header, batch


def save(
    maps: PublishedMaps, packs: Disk | Bucket, draft: CopperDraft, name: str, guard: JobGuard | None
) -> MapRef:
    if not name.strip() or draft.progress.empty:
        raise ValueError("Choose a name and generate geology first")
    base = draft.base
    ref = MapRef(map_id=base.map_id if base else MapId(uuid4()), revision=RevisionId(uuid4()))
    saved = Saved(draft.place, draft.world)
    committed = False
    with maps.publishing() as writer:
        header, batch = vectors(saved, ref, name, writer)
        writer.begin(header, base, progressive=False)
        try:
            writer.append(ref, batch)
            rasters(writer, header, saved.world)
            packs.put(manifest_key(ref), checkpoint.encode(saved))
            if not writer.finish(ref, guard):
                raise SupersededError
            committed = True
        finally:
            if not committed:
                writer.discard(ref)
                packs.delete(manifest_key(ref))
    draft.base = ref
    return ref
