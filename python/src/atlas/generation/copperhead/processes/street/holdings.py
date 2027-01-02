"""Copperhead M6 `local-holdings` stage: batched face extraction, parcelization & farmsteads.

Reserves inherited parks, monument precincts, water, open squares and buffered street
carriageways in a single batched pass per `Neighborhood`, delegates face subdivision to
`parcels.py`, sites one `Farmstead` per working-land tract (anchoring yards to avoid
bisecting shallow fields and recomputing remainder entries cleanly), and links reachable
arable/pasture/orchard fields via `worked_by_farmstead_id`.
"""

from __future__ import annotations

from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, replace
from math import hypot
from types import MappingProxyType
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import Point, Polygon, STRtree
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, identity, key
from atlas.generation.copperhead.catalogues.monuments import MonumentShape
from atlas.generation.copperhead.catalogues.street.controls import LocalHoldingsControls
from atlas.generation.copperhead.catalogues.street.holdings import (
    MIN_FACE_AREA_M2,
    HoldingUse,
    holding_use_spec,
)
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Holding,
    Holdings,
    Neighborhood,
)
from atlas.generation.copperhead.spatial import Geometry, polygons

from .compounds import claim_set_piece_holdings
from .parcels import (
    AreaParcelContext,
    StreetIndex,
    largest_polygon,
    orient_inward,
    oriented_rectangle,
    partition_inhabited_face,
    partition_working_land_face,
)

# Farmstead siting and working-land labour reach constants.
SINGLE_FIELD_SPLIT_MIN_M2 = 2_500.0
MULTI_FIELD_SPLIT_MIN_M2 = 4_500.0
FARMSTEAD_HALF_W_M = 16.0
FARMSTEAD_BACK_PAD_M = 16.0
FARMSTEAD_DEPTH_M = 28.0
MIN_FARMSTEAD_YARD_M2 = 220.0
MIN_REMAINDER_FIELD_M2 = 600.0
MAX_FARMSTEAD_WORK_RADIUS_M = 650.0
WONDER_WATER_QUAY_REACH_M = 20.0
WONDER_HOLDING_DRAWS = 2
WONDER_QUAY_TRADING_SHARE = 0.58
WONDER_CIVIC_VS_COURT_SHARE = 0.65


@dataclass(frozen=True)
class _WonderHoldingPolicy:
    """Declarative holding-use modulation for supporting quarters inside a Wonder district."""

    garden_share: float = 0.0
    common_share: float = 0.0
    civic_court_boost: float = 0.0
    quay_trade_work: bool = False


_WONDER_HOLDING_POLICIES: MappingProxyType[MonumentShape, _WonderHoldingPolicy] = MappingProxyType(
    {
        MonumentShape.GARDEN_TERRACES: _WonderHoldingPolicy(
            garden_share=0.52, civic_court_boost=0.22
        ),
        MonumentShape.RUINED_MEGALITH: _WonderHoldingPolicy(garden_share=0.25, common_share=0.42),
        MonumentShape.BASIN_COMPLEX: _WonderHoldingPolicy(quay_trade_work=True),
        MonumentShape.ACROPOLIS_COURT: _WonderHoldingPolicy(
            garden_share=0.12, civic_court_boost=0.28
        ),
        MonumentShape.STEPPED_PYRAMID: _WonderHoldingPolicy(
            garden_share=0.10, civic_court_boost=0.26
        ),
        MonumentShape.SPIRE_STAR: _WonderHoldingPolicy(garden_share=0.12, civic_court_boost=0.26),
        MonumentShape.RING_ARENA: _WonderHoldingPolicy(civic_court_boost=0.18),
        MonumentShape.BRIDGE_FORTRESS: _WonderHoldingPolicy(civic_court_boost=0.16),
    }
)


def _refine_wonder_holdings(
    area: Neighborhood,
    area_lots: list[Holding],
    water_tree: STRtree | None,
    water_geoms: tuple[Geometry, ...],
    seed: int,
) -> list[Holding]:
    """Tune holding uses inside Wonder precincts so gardens, glades, quays & courts feel authentic."""
    if not area.is_wonder_precinct or area.monument_shape is None or not area_lots:
        return area_lots
    policy = _WONDER_HOLDING_POLICIES[area.monument_shape]
    draws = keyed(
        seed,
        "street.wonder.holding",
        [key(lot.id, "wonder.use") for lot in area_lots],
        count=WONDER_HOLDING_DRAWS,
    )
    refined: list[Holding] = []
    for idx, lot in enumerate(area_lots):
        u0 = float(draws.item(idx, 0))
        u1 = float(draws.item(idx, 1))
        new_use = lot.use_kind

        if policy.quay_trade_work and water_tree is not None and water_geoms:
            near_idx = int(water_tree.nearest(lot.geometry))
            if float(lot.geometry.distance(water_geoms[near_idx])) <= WONDER_WATER_QUAY_REACH_M:
                new_use = (
                    HoldingUse.TRADING if u0 < WONDER_QUAY_TRADING_SHARE else HoldingUse.WORK_YARD
                )
        elif policy.common_share > 0.0 and not lot.square_facing:
            if u0 < policy.common_share:
                new_use = HoldingUse.COMMON
            elif u0 < policy.common_share + policy.garden_share:
                new_use = HoldingUse.GARDEN
        elif policy.garden_share > 0.0 and not lot.square_facing and u0 < policy.garden_share:
            new_use = HoldingUse.GARDEN
        elif (
            policy.civic_court_boost > 0.0
            and lot.use_kind is HoldingUse.DWELLING
            and (lot.square_facing or lot.corner)
            and u1 < policy.civic_court_boost
        ):
            new_use = HoldingUse.CIVIC if u0 < WONDER_CIVIC_VS_COURT_SHARE else HoldingUse.COURT

        refined.append(replace(lot, use_kind=new_use) if new_use is not lot.use_kind else lot)
    return refined


class _ExclusionMask:
    """Batched static + per-area dynamic exclusion mask preventing cross-area overlap."""

    def __init__(self, static_geoms: Sequence[Geometry]) -> None:
        cleaned = tuple(geom for geom in static_geoms if not geom.is_empty)
        self._static = cleaned
        self._static_tree = STRtree(cleaned) if cleaned else None
        self._area_masks: list[Geometry] = []
        self._area_bounds: list[tuple[float, float, float, float]] = []

    def add_area_lots(self, shapes: Sequence[Geometry]) -> None:
        """Store one unioned mask per completed neighborhood instead of per-lot polygons."""
        non_empty = [geom for geom in shapes if not geom.is_empty]
        if not non_empty:
            return
        merged = geo.union_all(non_empty)
        if not merged.is_empty:
            self._area_masks.append(merged)
            self._area_bounds.append(merged.bounds)

    def subtract_batched(self, shape: Geometry) -> list[Polygon]:
        """Subtract all overlapping exclusions from `shape` in a single batched GEOS union."""
        hits: list[Geometry] = []
        if self._static_tree is not None:
            indices = self._static_tree.query(shape, predicate="intersects")
            hits.extend(self._static[int(indices.item(pos))] for pos in range(len(indices)))
        x0, y0, x1, y1 = shape.bounds
        for geom, (bx0, by0, bx1, by1) in zip(self._area_masks, self._area_bounds, strict=True):
            if bx1 >= x0 and bx0 <= x1 and by1 >= y0 and by0 <= y1:
                hits.append(geom)
        if not hits:
            return polygons(shape)
        mask = geo.union_all(hits)
        return [
            poly
            for poly in polygons(shape.difference(mask))
            if float(poly.area) >= MIN_FACE_AREA_M2
        ]


def generate_holdings(
    network: AccessNetwork,
    controls: LocalHoldingsControls,
    seed: int,
    *,
    working_land_access: Mapping[UUID, XY] | None = None,
    height_fn: Callable[[XY], float] | None = None,
) -> Holdings:
    """Subdivide all inhabited and working-land neighborhoods of `network` into `Holdings`."""
    precomputed = network.precomputed_holdings
    precomputed_ids = network.precomputed_area_ids
    if not network.areas or (not network.links and not precomputed):
        return Holdings()
    remaining_areas = tuple(area for area in network.areas if area.id not in precomputed_ids)
    if not remaining_areas or not network.links:
        return Holdings(lots=precomputed)

    streets = StreetIndex.build(network)
    exclusions = _ExclusionMask(streets.all_exclusions())
    if precomputed:
        exclusions.add_area_lots([lot.geometry for lot in precomputed])
    water_geoms = tuple(w for w in network.water if not w.is_empty)
    water_tree = STRtree(water_geoms) if water_geoms else None
    resolved_height_fn = (
        height_fn
        if height_fn is not None
        else (network.ground.sample_height if network.ground is not None else None)
    )
    new_lots: list[Holding] = []
    for area in remaining_areas:
        faces = exclusions.subtract_batched(area.geometry)
        if not faces:
            continue
        compound_lots, faces = claim_set_piece_holdings(network, area, faces, streets, seed)
        ctx = AreaParcelContext.build(area, controls, seed, ground=network.ground)
        area_lots: list[Holding] = list(compound_lots)
        for face_idx, face in enumerate(faces):
            face_lots = (
                partition_working_land_face(
                    ctx, streets, face, face_idx, height_fn=resolved_height_fn
                )
                if area.is_working_land
                else partition_inhabited_face(ctx, streets, face, face_idx)
            )
            area_lots.extend(face_lots)
        if area_lots:
            if area.is_wonder_precinct:
                area_lots = _refine_wonder_holdings(area, area_lots, water_tree, water_geoms, seed)
            exclusions.add_area_lots([lot.geometry for lot in area_lots])
            new_lots.extend(area_lots)
    sited = _site_working_farmsteads(new_lots, remaining_areas, streets, working_land_access)
    linked = _link_fields_to_farmsteads(sited)
    return Holdings(lots=(*precomputed, *linked))


def _is_workable_field(lot: Holding) -> bool:
    spec = holding_use_spec(lot.use_kind)
    return spec.is_working_land and not spec.buildable


def _site_working_farmsteads(
    lots: list[Holding],
    areas: tuple[Neighborhood, ...],
    streets: StreetIndex,
    working_land_access: Mapping[UUID, XY] | None,
) -> list[Holding]:
    updated = list(lots)
    fields_by_area: dict[UUID, list[int]] = {}
    for idx, lot in enumerate(updated):
        if _is_workable_field(lot):
            fields_by_area.setdefault(lot.area_id, []).append(idx)

    added: list[Holding] = []
    for area in areas:
        if not area.is_working_land:
            continue
        field_indices = fields_by_area.get(area.id)
        if not field_indices:
            continue
        access = _tract_access_point(area, streets, working_land_access)
        field_indices.sort(
            key=lambda idx: hypot(
                updated[idx].entry[0] - access[0], updated[idx].entry[1] - access[1]
            )
        )
        first = field_indices[0]
        host = updated[first]
        should_split = (len(field_indices) == 1 and host.area_m2() > SINGLE_FIELD_SPLIT_MIN_M2) or (
            len(field_indices) > 1 and host.area_m2() > MULTI_FIELD_SPLIT_MIN_M2
        )
        if should_split:
            split = _split_farmstead_yard(host, streets)
            if split is not None:
                remainders, farmstead = split
                updated[first] = remainders[0]
                added.extend(remainders[1:])
                added.append(farmstead)
                continue
        if len(field_indices) > 1:
            updated[first] = replace(host, use_kind=HoldingUse.FARMSTEAD)
    updated.extend(added)
    return updated


def _tract_access_point(
    area: Neighborhood,
    streets: StreetIndex,
    working_land_access: Mapping[UUID, XY] | None,
) -> XY:
    if working_land_access is not None and area.id in working_land_access:
        return working_land_access[area.id]
    rep = area.geometry.representative_point()
    center: XY = (float(rep.x), float(rep.y))
    nearest = streets.nearest_link(center)
    if nearest is None:
        return center
    axis = streets.link_axis(nearest[0])
    proj = nearest_points(axis, rep)[0]
    return (float(proj.x), float(proj.y))


def _split_farmstead_yard(
    host: Holding,
    streets: StreetIndex,
) -> tuple[list[Holding], Holding] | None:
    rep = host.geometry.representative_point()
    inward = orient_inward(host.inward, host.entry, (float(rep.x), float(rep.y)))
    centered = _cut_yard_at(host, host.entry, inward)
    chosen = centered
    if chosen is None or len(chosen[1]) > 1:
        end_origin = _corner_yard_origin(host, inward)
        end_cut = _cut_yard_at(host, end_origin, inward)
        if _prefer_end_cut(centered, end_cut):
            chosen = end_cut
    if chosen is None:
        return None
    yard, rest_parts = chosen
    frame = (host.bearing, inward)
    yard_entry, yard_front, yard_depth = streets.measure_split_parcel(
        yard, host.street_id, frame, avoid=None
    )
    farmstead = replace(
        host,
        id=identity(host.area_id, "working-farmstead"),
        geometry=yard,
        use_kind=HoldingUse.FARMSTEAD,
        inward=inward,
        entry=yard_entry,
        frontage_m=yard_front,
        depth_m=yard_depth,
    )
    remainders: list[Holding] = []
    for part_idx, part in enumerate(rest_parts):
        entry, front, depth = streets.measure_split_parcel(part, host.street_id, frame, avoid=yard)
        part_rep = part.representative_point()
        part_inward = orient_inward(inward, entry, (float(part_rep.x), float(part_rep.y)))
        part_id = (
            host.id if part_idx == 0 else identity(host.area_id, f"working-remainder/{part_idx}")
        )
        remainders.append(
            replace(
                host,
                id=part_id,
                geometry=part,
                inward=part_inward,
                entry=entry,
                frontage_m=front,
                depth_m=depth,
            )
        )
    return (remainders, farmstead)


def _cut_yard_at(
    host: Holding,
    origin: XY,
    inward: XY,
) -> tuple[Polygon, list[Polygon]] | None:
    yard_box = oriented_rectangle(
        origin,
        host.bearing,
        inward,
        (-FARMSTEAD_HALF_W_M, FARMSTEAD_HALF_W_M),
        (-FARMSTEAD_BACK_PAD_M, FARMSTEAD_DEPTH_M),
    )
    yard = largest_polygon(host.geometry.intersection(yard_box))
    if yard is None or float(yard.area) < MIN_FARMSTEAD_YARD_M2:
        return None
    rest_parts = sorted(
        (
            part
            for part in polygons(host.geometry.difference(yard))
            if float(part.area) >= MIN_REMAINDER_FIELD_M2
        ),
        key=lambda poly: float(poly.area),
        reverse=True,
    )
    if not rest_parts:
        return None
    return (yard, rest_parts)


def _corner_yard_origin(host: Holding, inward: XY) -> XY:
    """Shift farmstead anchor toward one end of `host` so shallow fields are not bisected."""
    coords = np.asarray(geo.get_coordinates(host.geometry), dtype=np.float64)
    if len(coords) == 0:
        return host.entry
    bx, by = host.bearing
    ix, iy = inward
    u_vals = coords[:, 0] * bx + coords[:, 1] * by
    v_vals = coords[:, 0] * ix + coords[:, 1] * iy
    u_target = float(np.min(u_vals)) + FARMSTEAD_HALF_W_M
    v_target = float(np.min(v_vals))
    return (u_target * bx + v_target * ix, u_target * by + v_target * iy)


def _prefer_end_cut(
    centered: tuple[Polygon, list[Polygon]] | None,
    end_cut: tuple[Polygon, list[Polygon]] | None,
) -> bool:
    if end_cut is None:
        return False
    if centered is None:
        return True
    return len(end_cut[1]) < len(centered[1])


def _link_fields_to_farmsteads(lots: list[Holding]) -> tuple[Holding, ...]:
    farmsteads = [lot for lot in lots if lot.use_kind is HoldingUse.FARMSTEAD]
    if not farmsteads:
        return tuple(lots)
    farm_tree = STRtree([Point(lot.entry[0], lot.entry[1]) for lot in farmsteads])
    linked: list[Holding] = []
    for lot in lots:
        if not _is_workable_field(lot):
            linked.append(lot)
            continue
        indices, distances = farm_tree.query_nearest(
            Point(lot.entry[0], lot.entry[1]),
            max_distance=MAX_FARMSTEAD_WORK_RADIUS_M,
            return_distance=True,
            all_matches=False,
        )
        if len(indices) > 0 and float(distances.item(0)) <= MAX_FARMSTEAD_WORK_RADIUS_M:
            farm = farmsteads[int(indices.item(0))]
            linked.append(replace(lot, worked_by_farmstead_id=farm.id))
        else:
            linked.append(replace(lot, worked_by_farmstead_id=None))
    return tuple(linked)
