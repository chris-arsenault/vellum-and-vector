"""Publish Copperhead M2 settlements enriched with M3 trade ledgers and realm ownership."""

from collections.abc import Iterator
from uuid import UUID

from pydantic import JsonValue

from atlas.contracts import Record
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.realms import Realms, Ways
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.subjects import Subject
from atlas.maps.features import Entity

from .marks import Mark


def _culture_faiths(cultures: Cultures | None) -> dict[UUID, UUID]:
    if cultures is None:
        return {}
    mapping = {placed.id: placed.primary_faith for placed in cultures.roster}
    for subj in cultures.origins.resolved:
        mapping.setdefault(subj.domain.id, subj.domain.primary_faith)
    return mapping


def _peoples_entries(
    culture_shares: tuple[tuple[UUID, float], ...],
    faith_shares: tuple[tuple[UUID, float], ...],
    culture_faith: dict[UUID, UUID],
) -> tuple[list[JsonValue], list[JsonValue]]:
    fallback_faith = faith_shares[0][0] if faith_shares else None
    peoples: list[JsonValue] = []
    for cid, share in culture_shares:
        entry: dict[str, JsonValue] = {"culture": str(cid), "share": round(share, 4)}
        fid = culture_faith.get(cid) or fallback_faith
        if fid is not None:
            entry["faith"] = str(fid)
        peoples.append(entry)
    faiths: list[JsonValue] = [
        {"faith": str(fid), "share": round(share, 4)} for fid, share in faith_shares
    ]
    return peoples, faiths


def _settlement_mark(
    subj: Subject[Settlement],
    ways: Ways | None,
    realms: Realms | None,
    culture_faith: dict[UUID, UUID],
) -> Mark:
    st = subj.domain
    realm = realms.realm_of(st.id) if realms is not None else None
    settlement_role = (
        "capital" if realm is not None and realm.capital_id == st.id else st.tier.value
    )
    culture_shares = (
        realms.local_cultures_of(st.id) if realms is not None else ()
    ) or st.culture_shares
    faith_shares = (realms.local_faiths_of(st.id) if realms is not None else ()) or st.faith_shares
    peoples, faiths = _peoples_entries(culture_shares, faith_shares, culture_faith)
    attrs: Record = st.facts()
    attrs.update(
        {
            "entityId": str(st.id),
            "settlementRole": settlement_role,
            "status": "inhabited",
            "order": st.tier.value,
            "cityMapEligible": st.urban_capable,
            "peoples": peoples,
            "faiths": faiths,
            "primaryCulture": str(culture_shares[0][0]) if culture_shares else None,
            "primaryFaith": str(faith_shares[0][0]) if faith_shares else None,
            "cultureCount": len(culture_shares),
            "faithCount": len(faith_shares),
        }
    )
    links: list[tuple[str, UUID]] = []
    if realm is not None:
        attrs["polityId"] = str(realm.id)
        links.append(("Realm", realm.id))
    if st.parent_id is not None:
        links.append(("Subordinate to", st.parent_id))
    for i, (cid, _) in enumerate(culture_shares):
        links.append(("Primary culture" if i == 0 else "Culture", cid))
    for i, (fid, _) in enumerate(faith_shares):
        links.append(("Primary faith" if i == 0 else "Faith", fid))
    if ways is not None and (ledger := ways.ledger_of(st.id)) is not None:
        attrs.update(ledger.facts())
    causes = tuple(f"{c.code}<-{c.trigger}" for c in st.causes[:4])
    return Mark(
        subj.id,
        "settlements",
        "settlement",
        "Settlements",
        subj.geometry,
        attrs,
        causes=causes,
        links=tuple(links),
        name=st.name,
    )


def settlement_marks(w: World) -> Iterator[Mark]:
    """Emit published settlement marks enriched with trade ledgers and realm demographics."""
    settlements = w.find(Settlements)
    if settlements is None:
        return
    ways = w.find(Ways)
    realms = w.find(Realms)
    culture_faith = _culture_faiths(w.find(Cultures))
    for subj in addressable(settlements.places):
        yield _settlement_mark(subj, ways, realms, culture_faith)


def settlement_entities(settlements: Settlements) -> list[Entity]:
    """Emit an Entity record for every resolved settlement."""
    return [
        Entity(
            id=subj.domain.id,
            name=subj.domain.name,
            kind="settlement",
            people=float(subj.domain.population),
            places=1.0,
        )
        for subj in settlements.places.resolved
    ]
