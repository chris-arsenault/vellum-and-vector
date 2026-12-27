"""Publish Copperhead M1 cultural origins, faith holy seats, entities and social spheres."""

from collections.abc import Callable, Iterator
from math import sqrt
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.contracts import Record
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.cultures.people import Cultures, Placed
from atlas.generation.copperhead.products.cultures.traits import Faith
from atlas.generation.copperhead.products.realms import Realm, Realms
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.spatial import Geometry
from atlas.maps.features import Entity

from .marks import Mark

UNINHABITED_LABEL = "Uninhabited"
UNINHABITED_COLOUR = "#d8d4ca"
SPHERE_PALETTE = (
    "#7fa99b",
    "#c98f6b",
    "#8b88b8",
    "#c7b36b",
    "#a86e82",
    "#6b9bb5",
    "#9aad6f",
    "#c47c6e",
    "#6ea3a3",
    "#b890b2",
    "#d4a86a",
    "#7c91b8",
    "#a68f68",
    "#76ad84",
    "#ba7c96",
    "#8ca389",
)


def _ordered_cultures(cultures: Cultures) -> list[Placed]:
    ordered: list[Placed] = []
    seen: set[UUID] = set()
    for placed in cultures.roster:
        if placed.id not in seen:
            seen.add(placed.id)
            ordered.append(placed)
    for subj in cultures.origins.resolved:
        placed = subj.domain
        if placed.id not in seen:
            seen.add(placed.id)
            ordered.append(placed)
    return ordered


def _ordered_faiths(cultures: Cultures) -> list[Faith]:
    ordered: list[Faith] = []
    seen: set[UUID] = set()
    for faith in cultures.faiths:
        if faith.id not in seen:
            seen.add(faith.id)
            ordered.append(faith)
    return ordered


def _faith_seat_mark(faith: Faith, geometry: Geometry) -> Mark:
    links: list[tuple[str, UUID]] = [("Seat", faith.seat)]
    if faith.origin != faith.seat:
        links.append(("Origin culture", faith.origin))
    if faith.parent is not None:
        links.append(("Parted from", faith.parent))
    attrs: Record = {
        "entityId": str(faith.id),
        "worship": faith.worship.value,
        "admission": faith.admission.value,
        "order": faith.order.value,
        "posture": faith.posture.value,
        "burial": faith.burial.value,
        "craft": faith.craft.value if faith.craft is not None else None,
        "parent": str(faith.parent) if faith.parent is not None else None,
        "schismCause": faith.schism_cause,
        "era": faith.era,
    }
    return Mark(
        faith.id,
        "cultures",
        "faith-seat",
        "Faiths",
        geometry,
        attrs,
        links=tuple(links),
        name=faith.name,
    )


def _faith_seat_anchors(w: World, base: dict[UUID, Geometry]) -> dict[UUID, Geometry]:
    """Locate each faith's living holy seat at its highest-pull settlement when not already anchored."""
    anchors = dict(base)
    settlements = w.find(Settlements)
    if settlements is None:
        return anchors
    realms = w.find(Realms)
    best: dict[UUID, tuple[float, Geometry]] = {}
    for subj in addressable(settlements.places):
        st = subj.domain
        pt = subj.geometry.representative_point()
        anchors[subj.id] = pt
        shares = (realms.local_faiths_of(st.id) if realms is not None else ()) or st.faith_shares
        pop_pull = sqrt(float(max(1, st.population)))
        for fid, share in shares:
            score = share * pop_pull
            prev = best.get(fid)
            if prev is None or score > prev[0]:
                best[fid] = (score, pt)
    for fid, (_, pt) in best.items():
        anchors.setdefault(fid, pt)
    return anchors


def _culture_region_marks(w: World, cultures: Cultures, emitted: set[UUID]) -> Iterator[Mark]:
    """Emit realized cultural-region polygons for non-origin roster cultures dominant in realms."""
    realms = w.find(Realms)
    if realms is None:
        return
    by_culture: dict[UUID, list[Geometry]] = {}
    for subj in addressable(realms.polities):
        cid = subj.domain.primary_culture
        if cid is not None and cid not in emitted:
            by_culture.setdefault(cid, []).append(subj.geometry)
    for placed in _ordered_cultures(cultures):
        parts = by_culture.get(placed.id)
        if not parts:
            continue
        geom = geo.union_all(parts)
        if geom.is_empty:
            continue
        links: list[tuple[str, UUID]] = [("Primary faith", placed.primary_faith)]
        if placed.parent is not None:
            links.append(("Parted from", placed.parent))
        attrs: Record = {
            **placed.facts(),
            "entityId": str(placed.id),
            "areaKm2": round(float(geom.area) / 1e6, 1),
        }
        yield Mark(
            placed.id,
            "cultures",
            "cultural-region",
            "Peoples and traditions",
            geom,
            attrs,
            links=tuple(links),
            name=placed.name,
        )


def culture_marks(w: World) -> Iterator[Mark]:
    """Emit anchored cultural origins, realized cultural regions and living faith seats."""
    cultures = w.find(Cultures)
    if cultures is None:
        return
    anchors: dict[UUID, Geometry] = {}
    emitted: set[UUID] = set()
    for subj in addressable(cultures.origins):
        placed = subj.domain
        emitted.add(subj.id)
        anchors[subj.id] = subj.geometry.representative_point()
        links: list[tuple[str, UUID]] = [("Primary faith", placed.primary_faith)]
        if placed.parent is not None:
            links.append(("Parted from", placed.parent))
        links.extend((partner.relation.value, partner.other) for partner in placed.partners)
        attrs: Record = {**placed.facts(), "entityId": str(placed.id)}
        yield Mark(
            subj.id,
            "cultures",
            "cultural-origin",
            "Peoples and traditions",
            subj.geometry,
            attrs,
            links=tuple(links),
            name=placed.name,
        )
    yield from _culture_region_marks(w, cultures, emitted)
    seat_anchors = _faith_seat_anchors(w, anchors)
    for faith in _ordered_faiths(cultures):
        seat_geom = seat_anchors.get(faith.seat) or seat_anchors.get(faith.id)
        if seat_geom is not None:
            yield _faith_seat_mark(faith, seat_geom)


def culture_entities(cultures: Cultures) -> list[Entity]:
    """Emit Entity records for every culture in the roster and every faith."""
    entities: list[Entity] = [
        Entity(id=placed.id, name=placed.name, kind="culture", people=None, places=None)
        for placed in _ordered_cultures(cultures)
    ]
    entities.extend(
        Entity(id=faith.id, name=faith.name, kind="faith", people=None, places=None)
        for faith in _ordered_faiths(cultures)
    )
    return entities


def _dominant_sphere(
    w: World,
    ordered_items: list[tuple[UUID, str]],
    pick_settlement: Callable[[Settlement, Realms | None], UUID | None],
    pick_realm: Callable[[Realm], UUID | None],
) -> tuple[Field, tuple[str, ...], dict[str, str]] | None:
    if not ordered_items:
        return None
    realms = w.find(Realms)
    settlements = w.find(Settlements)
    if realms is None and settlements is None:
        return None
    index_by_id = {uid: i + 1 for i, (uid, _) in enumerate(ordered_items)}
    grid = w.terrain.grid
    x, y = grid.points()
    dry = ~w.marine
    realm_code = np.zeros(x.shape, dtype=np.float64)
    if realms is not None:
        for subj in realms.polities.resolved:
            chosen = pick_realm(subj.domain)
            code = index_by_id.get(chosen) if chosen is not None else None
            if code is not None:
                inside = dry & geo.intersects_xy(subj.geometry, x, y)
                realm_code[inside] = float(code)
    settled_code = np.zeros(x.shape, dtype=np.float64)
    if settlements is not None:
        best_dist = np.full(x.shape, np.inf, dtype=np.float64)
        min_radius = grid.step * 1.5
        for subj in settlements.places.resolved:
            st = subj.domain
            chosen = pick_settlement(st, realms)
            code = index_by_id.get(chosen) if chosen is not None else None
            if code is None:
                continue
            radius_m = max(st.catchment_km * 1000.0, min_radius)
            dx = np.abs(x - subj.centre.x)
            if w.period is not None:
                dx = np.minimum(dx, w.period - dx)
            dist = np.hypot(dx, y - subj.centre.y)
            hit = dry & (dist <= radius_m) & (dist < best_dist)
            best_dist[hit] = dist[hit]
            settled_code[hit] = float(code)
    field = np.where(settled_code > 0, settled_code, realm_code)
    categories = (UNINHABITED_LABEL, *(label for _, label in ordered_items))
    colours = {
        UNINHABITED_LABEL: UNINHABITED_COLOUR,
        **{
            label: SPHERE_PALETTE[i % len(SPHERE_PALETTE)]
            for i, (_, label) in enumerate(ordered_items)
        },
    }
    return field, categories, colours


def _settlement_culture(st: Settlement, realms: Realms | None) -> UUID | None:
    shares = (realms.local_cultures_of(st.id) if realms is not None else ()) or st.culture_shares
    return shares[0][0] if shares else None


def _settlement_faith(st: Settlement, realms: Realms | None) -> UUID | None:
    shares = (realms.local_faiths_of(st.id) if realms is not None else ()) or st.faith_shares
    return shares[0][0] if shares else None


def dominant_culture_raster(w: World) -> tuple[Field, tuple[str, ...], dict[str, str]] | None:
    """Dominant cultural sphere across dry inhabited land, leaving wilds uninhabited (0)."""
    cultures = w.find(Cultures)
    if cultures is None:
        return None
    items = [(placed.id, placed.name) for placed in _ordered_cultures(cultures)]
    return _dominant_sphere(w, items, _settlement_culture, lambda realm: realm.primary_culture)


def dominant_faith_raster(w: World) -> tuple[Field, tuple[str, ...], dict[str, str]] | None:
    """Dominant faith sphere across dry inhabited land, leaving wilds uninhabited (0)."""
    cultures = w.find(Cultures)
    if cultures is None:
        return None
    items = [(faith.id, faith.name) for faith in _ordered_faiths(cultures)]
    return _dominant_sphere(w, items, _settlement_faith, lambda realm: realm.primary_faith)
