"""Publish Copperhead M3 multimodal ways and sovereign realms."""

from collections.abc import Iterator
from uuid import UUID

from atlas.contracts import Record
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.realms import Realms, Ways
from atlas.generation.copperhead.products.settlements import Settlements
from atlas.generation.copperhead.products.street import AccessNetwork
from atlas.maps.features import Entity

from .marks import Mark

WAY_KIND_MAP: dict[WayKind, tuple[str, str]] = {
    WayKind.IMPERIAL_HIGHWAY: ("highway", "highway"),
    WayKind.TRADE_ROAD: ("road", "road"),
    WayKind.COUNTRY_ROAD: ("road", "secondary"),
    WayKind.CARAVAN_TRACK: ("trail", "track"),
    WayKind.RIVERWAY: ("river-route", "river"),
    WayKind.COASTAL_LANE: ("sea-lane", "coastal"),
    WayKind.OCEAN_LANE: ("sea-lane", "ocean"),
    WayKind.VEIL_CROSSING: ("veil-crossing", "veil"),
}


def way_marks(w: World) -> Iterator[Mark]:
    """Emit canonical road, river-route, sea-lane and veil-crossing marks."""
    ways = w.find(Ways)
    if ways is None:
        return
    refined_ids: set[UUID] = set()
    if w.is_real_scale and (network := w.find(AccessNetwork)) is not None:
        refined_ids.update(link.id for link in network.links)
        refined_ids.update(way_id for way_id, _ in network.approaches)
    settlements = w.find(Settlements)
    place_names = (
        {subj.id: subj.domain.name for subj in settlements.places.resolved}
        if settlements is not None
        else {}
    )
    for subj in addressable(ways.routes):
        if subj.id in refined_ids:
            continue
        way = subj.domain
        canonical_kind, road_class = WAY_KIND_MAP[way.kind]
        traffic = round(way.traffic, 2)
        attrs: Record = {
            "roadClass": road_class,
            "wayKind": way.kind.value,
            "fromPlace": str(way.first),
            "toPlace": str(way.second),
            "first": str(way.first),
            "second": str(way.second),
            "travellers": traffic,
            "traffic": traffic,
            "lengthKm": round(way.length_km, 1),
            "travelDays": round(way.travel_days, 2),
            "returnDays": round(way.return_days, 2),
            "goods": list(way.goods),
            "hazard": round(way.hazard, 2),
            "hazardNote": way.hazard_note or None,
            "engineeredBy": str(way.engineered_by) if way.engineered_by is not None else None,
            "quality": round(way.quality, 2),
            "crossings": list(way.crossings),
        }
        links: list[tuple[str, UUID]] = [("Connects", way.first), ("Connects", way.second)]
        if way.engineered_by is not None:
            links.append(("Maintained by", way.engineered_by))
        first_name = place_names.get(way.first)
        second_name = place_names.get(way.second)
        title = f"{first_name} - {second_name}" if first_name and second_name else ""
        yield Mark(
            subj.id,
            "roads",
            canonical_kind,
            "Routes",
            subj.geometry,
            attrs,
            links=tuple(links),
            name=title,
        )


def realm_marks(w: World) -> Iterator[Mark]:
    """Emit sovereign realm polygon marks with area, institutional form and diplomatic links."""
    realms = w.find(Realms)
    if realms is None:
        return
    for subj in addressable(realms.polities):
        realm = subj.domain
        shape = subj.geometry
        attrs: Record = realm.facts()
        attrs.update(
            {
                "entityId": str(realm.id),
                "areaKm2": round(shape.area / 1e6, 1),
                "primaryCulture": (
                    str(realm.primary_culture) if realm.primary_culture is not None else None
                ),
                "primaryFaith": (
                    str(realm.primary_faith) if realm.primary_faith is not None else None
                ),
                "cultureShares": [
                    {"culture": str(cid), "share": round(share, 4)}
                    for cid, share in realm.culture_shares
                ],
                "faithShares": [
                    {"faith": str(fid), "share": round(share, 4)}
                    for fid, share in realm.faith_shares
                ],
            }
        )
        links: list[tuple[str, UUID]] = [("Capital", realm.capital_id)]
        if realm.primary_culture is not None:
            links.append(("Primary culture", realm.primary_culture))
        if realm.primary_faith is not None:
            links.append(("Primary faith", realm.primary_faith))
        links.extend(("Ally", uid) for uid in realm.allies)
        links.extend(("Rival", uid) for uid in realm.rivals)
        yield Mark(
            subj.id,
            "realms",
            "realm",
            "Realms",
            shape,
            attrs,
            causes=tuple(realm.causes[:6]),
            links=tuple(links),
            name=realm.name,
        )


def realm_entities(realms: Realms) -> list[Entity]:
    """Emit an Entity record for every resolved sovereign realm."""
    return [
        Entity(
            id=subj.domain.id,
            name=subj.domain.name,
            kind="realm",
            people=float(subj.domain.population),
            places=float(len(subj.domain.settlement_ids)),
        )
        for subj in realms.polities.resolved
    ]
