"""Publish Copperhead M6 real-scale streets, crossings, squares, holdings, buildings & works."""

from __future__ import annotations

from collections.abc import Iterator
from uuid import UUID

from shapely import Point

from atlas.contracts import Record
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.street.holdings import HoldingUse, holding_use_spec
from atlas.generation.copperhead.catalogues.street.services import ServiceKind
from atlas.generation.copperhead.catalogues.street.tiers import street_tier_spec
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Building,
    CanalBasin,
    CompoundPlot,
    Facility,
    Holding,
    Holdings,
    LocalWorks,
    Millrace,
    Neighborhood,
    OpenSquare,
    ParkFeature,
    ParkReserve,
    Premises,
    StreetCrossing,
    StreetLink,
    WeirWork,
)
from atlas.generation.copperhead.spatial import area
from atlas.maps.features import Entity

from .marks import Mark


def _link_mark(link: StreetLink) -> Mark:
    tier = street_tier_spec(link.kind)
    axis = link.axis()
    carriageway = area(axis.buffer(0.5 * link.width_m, cap_style="round", join_style="round"))
    footprint = carriageway if not carriageway.is_empty else None
    way_id = link.source_way_id if link.source_way_id is not None else link.id
    is_trail = tier.catalogue_kind == "trail"
    attrs: Record = {
        "widthM": round(link.width_m, 2),
        "roadClass": tier.road_class,
        "stairs": link.stairs,
        "refinedApproach": True,
        "publishedWay": str(way_id),
        "nameStatus": link.name_status,
    }
    if link.name:
        attrs["streetName"] = link.name
    if is_trail:
        attrs["from"] = str(link.from_node)
    if tier.catalogue_kind == "thoroughfare":
        attrs["arterialStrength"] = round(min(1.0, max(0.35, link.flow)), 3)
    group = "Roads and trails" if is_trail else "Streets"
    return Mark(
        link.id,
        "roads",
        tier.catalogue_kind,
        group,
        axis,
        attrs,
        name=link.name,
        footprint=footprint,
    )


def _crossing_mark(crossing: StreetCrossing, link_ids: frozenset[UUID]) -> Mark:
    attrs: Record = {
        "spanM": round(crossing.span_m, 2),
        "bridge": crossing.bridge,
        "refinedApproach": True,
        "nameStatus": "named" if crossing.name else "label",
    }
    links: list[tuple[str, UUID]] = []
    if crossing.link_id != crossing.id and crossing.link_id in link_ids:
        links.append(("Carries", crossing.link_id))
    links.append(("Crosses", crossing.water_id))
    return Mark(
        crossing.id,
        "roads",
        "bridge" if crossing.bridge else "ford",
        "Crossings",
        crossing.geometry,
        attrs,
        links=tuple(links),
        name=crossing.name,
    )


def _square_mark(sq: OpenSquare, areas_by_id: dict[UUID, Neighborhood]) -> Mark:
    owner = areas_by_id.get(sq.area_id)
    settlement_name = owner.settlement_name if owner is not None else str(sq.settlement_id)
    public_surface = "grass" if sq.public_surface == "turf" else "paving"
    attrs: Record = {
        "publicSurface": public_surface,
        "surfaceMaterial": sq.public_surface,
        "name": sq.name,
        "nameStatus": sq.name_status,
        "settlement": settlement_name,
    }
    links: list[tuple[str, UUID]] = [("Settlement", sq.settlement_id)]
    if sq.district_id is not None:
        attrs["district"] = str(sq.district_id)
        links.append(("District", sq.district_id))
    if sq.name:
        attrs["entityId"] = str(sq.id)
    return Mark(
        sq.id,
        "plots",
        "square",
        "Open spaces",
        sq.geometry,
        attrs,
        links=tuple(links),
        name=sq.name,
    )


def _holding_mark(lot: Holding) -> Mark:
    spec = holding_use_spec(lot.use_kind)
    if spec.is_working_land:
        group = "Farmland"
    elif lot.use_kind is HoldingUse.COMMON:
        group = "Open spaces"
    else:
        group = "Lots"
    attrs: Record = {
        "frontageM": round(lot.frontage_m, 2),
        "depthM": round(lot.depth_m, 2),
        "areaM2": round(lot.area_m2(), 1),
        "corner": lot.corner,
        "squareFacing": lot.square_facing,
        "courtAccess": lot.court_access,
        "standing": round(lot.standing, 3),
        "street": str(lot.street_id),
        "nameStatus": "label",
    }
    links: list[tuple[str, UUID]] = [("Fronts", lot.street_id)]
    if lot.worked_by_farmstead_id is not None:
        attrs["workedBy"] = str(lot.worked_by_farmstead_id)
        links.append(("Worked by", lot.worked_by_farmstead_id))
    if lot.set_piece is not None:
        attrs["setPiece"] = lot.set_piece.value
    return Mark(
        lot.id,
        "plots",
        lot.use_kind.value,
        group,
        lot.geometry,
        attrs,
        links=tuple(links),
    )


def _building_mark(bld: Building, areas_by_id: dict[UUID, Neighborhood]) -> Mark:
    owner = areas_by_id.get(bld.area_id)
    settlement_name = owner.settlement_name if owner is not None else ""
    attrs: Record = {
        "buildingFunction": bld.building_function.value,
        "storeys": bld.floors,
        "floors": bld.floors,
        "use": bld.use_tag,
        "address": bld.address,
        "route": str(bld.published_way_id),
        "entrance": [float(bld.entrance[0]), float(bld.entrance[1])],
        "settlement": settlement_name,
        "occupants": bld.occupants,
        "households": list(bld.households),
        "premisesKind": bld.premises_kind.value,
        "tradeSpecialty": bld.trade.value if bld.trade is not None else None,
        "roofComposition": bld.roof_composition.value,
        "condition": round(bld.condition, 3),
        "holding": str(bld.lot_id),
        "street": str(bld.street_id),
        "nameStatus": bld.name_status,
        "name": bld.name,
    }
    links: list[tuple[str, UUID]] = [("On holding", bld.lot_id), ("Fronts", bld.street_id)]
    if bld.monument_id is not None:
        attrs["monumentId"] = str(bld.monument_id)
        links.append(("Part of", bld.monument_id))
    if bld.name_status == "proper" and bld.name:
        attrs["entityId"] = str(bld.id)
    return Mark(
        bld.id,
        "buildings",
        bld.occupation.value,
        "Buildings",
        bld.geometry,
        attrs,
        links=tuple(links),
        name=bld.name,
        footprint=bld.geometry,
    )


def _facility_mark(fac: Facility) -> Mark:
    kind = fac.landmark_kind or fac.service.value
    group = fac.landmark_group or ("Sites" if fac.service is ServiceKind.MILL else "Local services")
    attrs: Record = {
        "craft": fac.craft.value if fac.craft is not None else None,
        "serviceUsers": len(fac.service_users),
        "walkM": round(fac.walk_m, 1),
        "condition": round(fac.condition, 3),
        "nameStatus": fac.name_status,
    }
    links: list[tuple[str, UUID]] = []
    if fac.premises_id is not None:
        attrs["premises"] = str(fac.premises_id)
        links.append(("Housed in", fac.premises_id))
    links.extend((("On holding", fac.lot_id), ("Fronts", fac.route_id)))
    if fac.name_status == "named" and fac.name:
        attrs["entityId"] = str(fac.id)
    return Mark(
        fac.id,
        "landmarks",
        kind,
        group,
        fac.published_geometry(),
        attrs,
        links=tuple(links),
        name=fac.name,
    )


def _compound_plot_mark(cp: CompoundPlot) -> Mark:
    attrs: Record = {
        "name": cp.name,
        "nameStatus": "label",
    }
    if cp.kind == "square":
        attrs["publicSurface"] = "paving"
    links: list[tuple[str, UUID]] = [("Settlement", cp.settlement_id)]
    if cp.district_id is not None:
        attrs["district"] = str(cp.district_id)
        links.append(("District", cp.district_id))
    return Mark(
        cp.id,
        "plots",
        cp.kind,
        cp.group,
        cp.geometry,
        attrs,
        links=tuple(links),
        name=cp.name,
    )


def _weir_mark(weir: WeirWork) -> Mark:
    fp = area(weir.geometry.buffer(max(1.25, 0.5 * weir.width_m), cap_style="flat"))
    poly = fp if not fp.is_empty else area(weir.geometry.buffer(1.25))
    attrs: Record = {
        "widthM": round(weir.width_m, 2),
        "facility": str(weir.facility_id),
        "nameStatus": "label",
    }
    return Mark(
        weir.id,
        "landmarks",
        "dam",
        "Sites",
        poly,
        attrs,
        links=(("Serves", weir.facility_id),),
        name=weir.name,
        footprint=poly,
    )


def _millrace_mark(race: Millrace) -> Mark:
    attrs: Record = {
        "flowM3s": round(race.flow_m3_s, 3),
        "widthM": round(race.width_m, 2),
        "mill": str(race.mill_id),
        "reach": str(race.reach_id),
        "nameStatus": "label",
    }
    links = (("Serves", race.mill_id), ("Diverted from", race.reach_id))
    return Mark(
        identity(race.mill_id, "millrace"),
        "rivers",
        "mill-intake",
        "Watercourses",
        race.channel,
        attrs,
        links=links,
        name="Millrace",
        footprint=race.bed,
    )


def _canal_mark(canal: CanalBasin) -> Mark:
    attrs: Record = {
        "widthM": round(canal.width_m, 2),
        "engineered": True,
        "district": str(canal.area_id),
        "nameStatus": "named" if canal.name else "label",
    }
    return Mark(
        canal.id,
        "rivers",
        "channel-surface",
        "Watercourses",
        canal.geometry,
        attrs,
        links=(("District", canal.area_id),),
        name=canal.name or "Grand Canal Basin",
        footprint=canal.geometry,
    )


def _park_mark(park: ParkReserve) -> Mark:
    attrs: Record = {
        "publicSurface": "grass",
        "parkForm": park.park_form.value,
        "name": park.name,
        "nameStatus": "named" if park.name else "label",
    }
    return Mark(
        park.id,
        "plots",
        "park",
        "Open spaces",
        park.geometry,
        attrs,
        links=(("Settlement", park.settlement_id),),
        name=park.name,
    )


def _park_object_mark(obj: ParkFeature) -> Mark:
    attrs: Record = {
        "park": str(obj.park_id),
        "nameStatus": "named" if obj.name else "label",
    }
    return Mark(
        obj.id,
        "objects",
        obj.kind,
        obj.group,
        Point(obj.point[0], obj.point[1]),
        attrs,
        links=(("Part of", obj.park_id),),
        name=obj.name,
    )


def _network_marks(network: AccessNetwork, areas_by_id: dict[UUID, Neighborhood]) -> Iterator[Mark]:
    link_ids = frozenset(link.id for link in network.links)
    for park in network.parks:
        yield _park_mark(park)
    for canal in network.carved_waters:
        yield _canal_mark(canal)
    for link in network.links:
        yield _link_mark(link)
    for crossing in network.crossings:
        yield _crossing_mark(crossing, link_ids)
    for sq in network.squares:
        yield _square_mark(sq, areas_by_id)
    for obj in network.park_objects:
        yield _park_object_mark(obj)


def _works_marks(works: LocalWorks) -> Iterator[Mark]:
    for fac in works.sites:
        yield _facility_mark(fac)
    for race in works.millraces:
        yield _millrace_mark(race)
    for weir in works.weirs:
        yield _weir_mark(weir)


def street_marks(w: World) -> Iterator[Mark]:
    """Emit M6 real-scale roads, crossings, squares, holdings, buildings, works and millraces."""
    network = w.find(AccessNetwork)
    areas_by_id: dict[UUID, Neighborhood] = (
        {area_ctx.id: area_ctx for area_ctx in network.areas} if network is not None else {}
    )
    if network is not None:
        yield from _network_marks(network, areas_by_id)
    if holdings := w.find(Holdings):
        yield from (_holding_mark(lot) for lot in holdings.lots)
    if premises := w.find(Premises):
        yield from (_compound_plot_mark(cp) for cp in premises.compound_plots)
        yield from (_canal_mark(basin) for basin in premises.compound_waters)
        yield from (_building_mark(bld, areas_by_id) for bld in premises.buildings)
        yield from (_park_object_mark(obj) for obj in premises.compound_objects)
    if works := w.find(LocalWorks):
        yield from _works_marks(works)


def street_entities(w: World) -> Iterator[Entity]:
    """Emit Entity records for named squares, notable buildings and civic facilities."""
    seen: set[UUID] = set()
    if network := w.find(AccessNetwork):
        for sq in network.squares:
            if sq.name and sq.id not in seen:
                seen.add(sq.id)
                yield Entity(id=sq.id, name=sq.name, kind="square", people=0.0, places=1.0)
    if premises := w.find(Premises):
        for bld in premises.buildings:
            if bld.name_status == "proper" and bld.name and bld.id not in seen:
                seen.add(bld.id)
                yield Entity(
                    id=bld.id,
                    name=bld.name,
                    kind=bld.occupation.value,
                    people=float(bld.occupants),
                    places=1.0,
                )
    if works := w.find(LocalWorks):
        for fac in works.sites:
            if fac.name_status == "named" and fac.name and fac.id not in seen:
                seen.add(fac.id)
                yield Entity(
                    id=fac.id,
                    name=fac.name,
                    kind=fac.service.value,
                    people=float(len(fac.service_users)),
                    places=1.0,
                )
