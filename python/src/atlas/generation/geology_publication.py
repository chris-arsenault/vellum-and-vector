"""Commit a complete geology revision through the shared GIS writer."""

import json
from collections import defaultdict
from dataclasses import dataclass, field
from uuid import UUID, uuid4

import atlas_native
import shapely as geo

from atlas.contracts import Contract, Identity, MapId, MapRef, Record, RevisionId
from atlas.generation import checkpoint
from atlas.generation.candidates import CopperDraft, Place, Saved
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.realms import Realms
from atlas.generation.copperhead.products.settlements import Settlements
from atlas.generation.copperhead.spatial import Geometry, area
from atlas.generation.geology_features import clipped, projections
from atlas.generation.packs import Bucket, Disk, manifest_key
from atlas.generation.ports import PublishedMaps, Revision
from atlas.generation.publication import SupersededError
from atlas.maps.features import Entity, PackedBatch, PackedFeature, Relation
from atlas.maps.geometry import Outline, Polygon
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
    HexSize,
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
from .street_layers import street_entities
from .urban_layers import urban_entities

CATALOG_ATTRS = frozenset(
    {"settlementRole", "tier", "form", "system", "rule", "biome", "eventKind", "landmarkKind"}
)
DEFAULT_STREET_HEX_M = 30.0
DEFAULT_GROUND_HEX_M = 3.0


class _HexCell(Contract):
    id: Identity
    q: int
    r: int
    geometry: Polygon
    marks: Record
    fill: str | None


class _HexCoverage(Contract):
    footprints: list[Outline | None]
    cells: list[_HexCell]


@dataclass(frozen=True)
class _ClippedMark:
    mark: Mark
    shape: Geometry
    footprint: Geometry | None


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
    for item in street_entities(w):
        collected.setdefault(item.id, item)
    return list(collected.values())


def _configure_layers(vocab: Vocabulary, *, real_scale: bool = False) -> dict[str, VectorKind]:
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
    visible_keys: list[str] = ["settlements", "roads"]
    if "structures" in layers:
        visible_keys.extend(("plots", "structures"))
    if real_scale:
        visible_keys.extend(("buildings", "landmarks", "objects", "hexes"))
    for key in visible_keys:
        if key in layers:
            layers[key] = layers[key].model_copy(
                update={"style": layers[key].style.model_copy(update={"visible": True})}
            )
    return layers


def _resolve_hex_size(vocab: Vocabulary, place: Place, local_kind: str) -> HexSize:
    target = (
        place.hex_size
        if place.hex_size is not None
        else (DEFAULT_GROUND_HEX_M if local_kind == "ground" else DEFAULT_STREET_HEX_M)
    )
    return min(vocab.hex_sizes, key=lambda item: abs(item.across_flats - target))


def _clean_multipolygon(geom: Geometry) -> Geometry:
    if geom.is_empty:
        return geom
    if isinstance(geom, geo.MultiPolygon):
        valid = area(geo.union_all(list(geom.geoms), grid_size=1e-6))
        return area(valid.intersection(valid, grid_size=1e-6)) if not valid.is_empty else valid
    if isinstance(geom, geo.Polygon):
        valid = area(geom)
        return area(valid.intersection(valid, grid_size=1e-6)) if not valid.is_empty else valid
    return geom.intersection(geom, grid_size=1e-6)


def _clip_marks(w: World) -> list[_ClippedMark]:
    items: list[_ClippedMark] = []
    for m in projections(w):
        shape = _clean_multipolygon(clipped(w, m.geometry))
        if shape.is_empty:
            continue
        fp = _clean_multipolygon(area(clipped(w, m.footprint))) if m.footprint is not None else None
        if fp is not None and fp.is_empty:
            fp = None
        items.append(_ClippedMark(m, shape, fp))
    return items


def _pack_mark(
    item: _ClippedMark,
    described: FeatureType,
    space_id: UUID,
    names: dict[UUID, str],
) -> tuple[PackedFeature, Record, Record]:
    m, shape, footprint = item.mark, item.shape, item.footprint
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
        footprint=footprint.wkb if footprint is not None else None,
        attributes=attrs,
        relations=[
            Relation(kind=k, target_id=uid, target_name=names[uid])
            for k, uid in m.links
            if uid in names
        ],
        causes=[str(c) for c in m.causes],
        catalog=values(m.title, described, attrs),
    )
    data = feature.model_dump(mode="json", exclude={"geometry", "footprint"})
    data["geometry"] = json.loads(geo.to_geojson(shape))
    data["footprint"] = json.loads(geo.to_geojson(footprint)) if footprint is not None else None
    return feature, data, geojson(data)


@dataclass
class _LayerAccumulator:
    """Collects packed features, GeoJSON shapes and real-scale hexes per vector layer."""

    layers: dict[str, VectorKind]
    space: MapSpace
    bounds: list[float]
    names: dict[UUID, str]
    types: dict[str, dict[str, FeatureType]] = field(
        default_factory=lambda: defaultdict[str, dict[str, FeatureType]](dict)
    )
    rows: dict[str, list[PackedFeature]] = field(
        default_factory=lambda: defaultdict[str, list[PackedFeature]](list)
    )
    shapes: dict[str, list[Record]] = field(
        default_factory=lambda: defaultdict[str, list[Record]](list)
    )
    wire_records: list[tuple[str, int, Record]] = field(
        default_factory=list[tuple[str, int, Record]]
    )

    def add_mark(self, item: _ClippedMark, t: FeatureType) -> None:
        m, shape = item.mark, item.shape
        updates: dict[str, object] = {}
        path = m.type_path(t.path, self.layers[m.layer].name)
        if path != t.path:
            updates.update(label=m.label, path=path)
        if isinstance(m, ResourceMark):
            self.layers[m.layer].style.types[t.id] = m.style
        if m.layer == "magic":
            updates["magic_depiction"] = (
                "area" if shape.area else "course" if shape.length else "site"
            )
        by_id = self.types[m.layer]
        prior = by_id.get(t.id, t)
        updates["geometries"] = sorted({*prior.geometries, shape.geom_type})
        by_id[t.id] = described = t.model_copy(update=updates)
        feature, wire_record, shape_record = _pack_mark(item, described, self.space.id, self.names)
        layer_index = len(self.rows[m.layer])
        self.rows[m.layer].append(feature)
        self.shapes[m.layer].append(shape_record)
        self.wire_records.append((m.layer, layer_index, wire_record))

    def emit_hexes(self, ref: MapRef, chosen_hex: HexSize) -> None:
        origin = [
            (self.bounds[0] + self.bounds[2]) / 2.0,
            (self.bounds[1] + self.bounds[3]) / 2.0,
        ]
        grid_spec = {
            "owner": str(ref.map_id),
            "bounds": self.bounds,
            "precision": self.space.precision,
            "origin": origin,
            "acrossFlats": chosen_hex.across_flats,
        }
        coverage = _HexCoverage.model_validate_json(
            atlas_native.hex_coverage(
                json.dumps(grid_spec),
                json.dumps([record for _, _, record in self.wire_records]),
            )
        )
        for (layer_key, index, wire_record), widened in zip(
            self.wire_records, coverage.footprints, strict=True
        ):
            existing = self.rows[layer_key][index]
            if widened is not None and existing.footprint is None:
                fp_json = widened.model_dump_json()
                fp_geom = geo.from_geojson(fp_json)
                self.rows[layer_key][index] = existing.model_copy(update={"footprint": fp_geom.wkb})
                wire_record["footprint"] = json.loads(fp_json)
                self.shapes[layer_key][index] = geojson(wire_record)
        hex_layer = self.layers.get("hexes")
        if hex_layer is None:
            return
        hex_type = next((item for item in hex_layer.types if item.kind == "hex"), None)
        if hex_type is None:
            return
        hex_type = hex_type.model_copy(update={"geometries": ["Polygon"]})
        self.types["hexes"][hex_type.id] = hex_type
        for cell in coverage.cells:
            cell_attrs: Record = {"q": cell.q, "r": cell.r, "marks": cell.marks}
            if cell.fill:
                cell_attrs["fill"] = cell.fill
            cell_name = f"Hex {cell.q}, {cell.r}"
            cell_geom_json = cell.geometry.model_dump_json()
            cell_geom = geo.from_geojson(cell_geom_json)
            feature = PackedFeature(
                id=cell.id,
                space_id=self.space.id,
                entity_id=None,
                layer_id="vector:hexes",
                name=cell_name,
                kind="hex",
                type_id=hex_type.id,
                geometry=cell_geom.wkb,
                footprint=None,
                attributes=cell_attrs,
                relations=[],
                causes=[],
                catalog=values(cell_name, hex_type, {}),
            )
            data = feature.model_dump(mode="json", exclude={"geometry", "footprint"})
            data["geometry"] = json.loads(cell_geom_json)
            data["footprint"] = None
            self.rows["hexes"].append(feature)
            self.shapes["hexes"].append(geojson(data))

    def finalize(
        self, ref: MapRef, entities: list[Entity], writer: Revision
    ) -> tuple[list[Layer], PackedBatch]:
        batch = PackedBatch(
            features=[f for group in self.rows.values() for f in group],
            samples=[],
            entities=entities,
        )
        batch = batch.model_copy(update={"columns": columns(batch.features)})
        vector_layers: list[Layer] = []
        for key, group in self.rows.items():
            layer = self.layers[key]
            asset, body = feature_collection(f"{ref.map_id}:vector:{key}", self.shapes[key])
            writer.put(asset, body)
            batch.assets.append(asset)
            cat = catalog(layer, self.types[key], group)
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
                    space_id=self.space.id,
                    bounds=self.bounds,
                    attribution=[],
                    catalog=cat,
                    source=Vector(
                        kind="vector", data=AssetRef(asset_id=asset.id, media_type=asset.media_type)
                    ),
                )
            )
        if "oceans" in self.shapes:
            asset, body = feature_collection(
                f"{ref.map_id}:illustration:water", self.shapes["oceans"], illustration=True
            )
            writer.put(asset, body)
            batch.assets.append(asset)
        return vector_layers, batch


def _build_real_scale(
    bounds: list[float],
    chosen_hex: HexSize,
    vocab: Vocabulary,
) -> Record:
    return {
        "kind": "ground",
        "hexSize": chosen_hex.id,
        "acrossFlats": chosen_hex.across_flats,
        "feet": chosen_hex.feet,
        "origin": [(bounds[0] + bounds[2]) / 2.0, (bounds[1] + bounds[3]) / 2.0],
        "trianglesPerEdge": 2,
        "creatorLayers": [vocab.base],
        "edits": 0,
        "authoring": vocab.authoring,
    }


# Arconis: docs/architecture/subsystems.arconis#item=extraction
def vectors(
    saved: Saved, ref: MapRef, name: str, writer: Revision
) -> tuple[PackedDescriptor, PackedBatch]:
    s, w = saved.place, saved.world
    bounds = list(w.scale.bounds)
    local_kind = s.local or w.run.local
    is_real_scale = local_kind in ("street", "ground")
    profile = "local" if local_kind else ("region" if s.level else "world")
    space = MapSpace(
        id=s.space,
        parent_space_id=None,
        bounds=list(w.chart.bounds),
        precision=1e-6,
        periodic_width=w.chart.width if w.chart.cylindrical else None,
        metres_per_unit=1,
        frame=Frame(origin=[0, 0, 0], rotation=0, floor=None),
    )
    clipped_marks = _clip_marks(w)
    vocab = Vocabulary.model_validate_json(
        atlas_native.vector_catalog(
            profile,
            "[]",
            json.dumps(
                [
                    [item.mark.layer, item.mark.kind, _catalog_attrs(item.mark)]
                    for item in clipped_marks
                ]
            ),
        )
    )
    layers = _configure_layers(vocab, real_scale=is_real_scale)
    entities = _world_entities(w)
    names = {entity.id: entity.name for entity in entities}
    names.update({item.mark.id: item.mark.title for item in clipped_marks})
    acc = _LayerAccumulator(layers=layers, space=space, bounds=bounds, names=names)
    for item, t in zip(clipped_marks, vocab.described, strict=True):
        acc.add_mark(item, t)
    real_scale: Record | None = None
    if local_kind in ("street", "ground"):
        chosen_hex = _resolve_hex_size(vocab, s, local_kind)
        real_scale = _build_real_scale(bounds, chosen_hex, vocab)
        acc.emit_hexes(ref, chosen_hex)
    vector_layers, batch = acc.finalize(ref, entities, writer)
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
            enabled=real_scale is None,
        ),
        parent=s.parent,
        state="incomplete",
        layers=vector_layers,
        real_scale=real_scale,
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
