"""Bilateral dealings (trade, sworn markets, brokers) and warfare (raids, conquest, refuge).

Deliberately excludes unresearched T11 luxury-resale and captive-raiding additions.
"""

from collections.abc import Sequence
from uuid import UUID

from atlas.generation.copperhead.catalogues.cultures.domains import LIVINGS
from atlas.generation.copperhead.products.cultures.people import People
from atlas.generation.copperhead.products.cultures.traits import (
    Cause,
    Domain,
    NeighborLink,
    Refuge,
    Relation,
    TradeProfile,
    WarProfile,
    WarStance,
)

from .chance import Luck

EXPORT_SHARE = 0.24
METAL_EXPORT = 0.35
SALT_COAST = 0.45
SALT_ARID = 0.35
SWORN_TRADE = 0.42
TRADE_LINK = 0.16
TOLL_PARTNERS = 2
TOLL_TRADE = 0.24
WAR_HOSTILITY = 0.46
OVERLORD_GAP = 2
OVERLORD_HOST = 0.22
FRIEND_HOST = 0.15
STANDING_LEVELS = 2
STANDING_FREQ = 0.30
RIDING_INVENT = 0.12
RIDING_COPY = 0.65
RIDING_NEIGHBOR = 0.35
HERD_MOUNT = 0.35
PASTURE_MOUNT = 0.25
PASTURE_COPY = 0.20
RAID_MOBILITY = 0.40
RAID_HOST = 0.30
WITHSTAND_CLOSURE = 0.32
PEACE_FREQ = 0.30
REFUGE_FREQ = 0.22
FLIGHT_MOBILITY = 0.58
HILL_BROKEN = 0.45
WATER_COAST = 0.50
WATER_RIVER = 0.55
MAX_UNIT = 1.0


def empty_relations() -> tuple[TradeProfile, WarProfile]:
    trade = TradeProfile(
        openness=0.35,
        broker_share=0.0,
        tolls=False,
        exports=(),
        imports=(),
        links=(),
    )
    war = WarProfile(
        stance=WarStance.PEACE,
        frequency=0.05,
        riding=0.0,
        standing=False,
        refuge=Refuge.NONE,
        fortification=0.05,
        foes=(),
    )
    return trade, war


def step_relations(
    person: People,
    neighbors: Sequence[People],
    era: int,
    luck: Luck,
) -> tuple[TradeProfile, WarProfile, tuple[Cause, ...]]:
    """Advance bilateral trade links and military stance in one simultaneous pass."""
    exports = _exports(person)
    links: list[NeighborLink] = []
    imports_set: set[str] = set()
    foes: list[UUID] = []

    for other in neighbors:
        other_exports = _exports(other)
        link = _evaluate_pair(person, other, exports, other_exports, luck)
        links.append(link)
        if link.trade >= TRADE_LINK:
            imports_set.update(g for g in other_exports if g not in exports)
        if link.relation is Relation.WAR:
            foes.append(other.id)

    link_tuple = tuple(links)
    trade, t_causes = _build_trade(person, link_tuple, exports, tuple(sorted(imports_set)), era)
    war, w_causes = _build_war(person, neighbors, link_tuple, era, luck)
    return trade, war, (*t_causes, *w_causes)


def _exports(person: People) -> tuple[str, ...]:
    live = person.livelihood
    land = person.land
    goods = [way.good for way in LIVINGS if live.share(way.key) >= EXPORT_SHARE]
    if land.metal > METAL_EXPORT and "metal" not in goods:
        goods.append("metal")
    if land.shore > SALT_COAST and land.aridity > SALT_ARID:
        goods.append("salt")
    return tuple(goods[:3])


def _evaluate_pair(
    own: People,
    other: People,
    own_exp: tuple[str, ...],
    other_exp: tuple[str, ...],
    luck: Luck,
) -> NeighborLink:
    prev = own.trade.link(other.id)
    kin = own.root == other.root
    complement = _complementarity(own_exp, other_exp)
    own_land, other_land = own.land, other.land
    waterway = max(own_land.shore * other_land.shore, 0.7 * own_land.river * other_land.river)
    transport = 0.45 + 0.55 * max(waterway, own.livelihood.mobility)

    openness = (MAX_UNIT - own.homeland.closure) * (MAX_UNIT - other.homeland.closure)
    prev_host = prev.hostility if prev else 0.0
    trade_wave = max(0.45, MAX_UNIT + luck.wave(f"tr.{other.id}", scale=0.25))
    trade_target = min(
        MAX_UNIT,
        complement
        * transport
        * trade_wave
        * (0.35 + 0.65 * openness)
        * (MAX_UNIT - 0.8 * prev_host),
    )
    trade = 0.60 * (prev.trade if prev else 0.0) + 0.40 * trade_target

    loot = 0.55 * other.livelihood.share("herds") + 0.45 * other.livelihood.storage
    need = 0.22 + own.livelihood.bad_year_loss + 0.32 * own.livelihood.crowding
    posture = luck.wave("war.posture", scale=0.45)
    hawkish = max(
        0.0,
        0.34
        + posture
        - 0.48 * own.trade.openness
        - (0.14 if own.authority.council_checked else 0.0),
    )
    ambition = (
        0.22 * own.authority.levels * hawkish * (MAX_UNIT - 0.35 * (other.authority.levels / 3.0))
    )
    raid_drive = (
        0.36 * own.livelihood.mobility
        + 0.24 * own.livelihood.share("herds")
        + 0.20 * own.built.corporate_kin
        + 0.10 * own_land.broken
    ) * max(0.25, 0.65 + posture)
    same_faith = own.faith.primary == other.faith.primary
    faith_clash = 0.24 if own.faith.jealous and not same_faith else 0.0
    kin_factor = 0.65 if kin else MAX_UNIT
    faith_calm = 0.72 if same_faith else MAX_UNIT
    trade_damp = MAX_UNIT - 0.62 * trade
    host_drive = (
        (0.42 * loot * need + ambition + raid_drive + faith_clash)
        * kin_factor
        * faith_calm
        * trade_damp
    )
    host_wave = max(0.35, MAX_UNIT + luck.wave(f"host.{other.id}", scale=0.45))
    host_target = min(MAX_UNIT, host_drive * host_wave)
    hostility = max(0.0, min(MAX_UNIT, 0.55 * prev_host + 0.45 * host_target))

    marriage = max(0.0, min(MAX_UNIT, (0.35 if kin else 0.15) * openness * (MAX_UNIT - hostility)))
    relation = _classify_relation(own, other, trade, hostility, kin=kin)
    return NeighborLink(other.id, relation, trade, hostility, marriage, kin)


def _complementarity(a: tuple[str, ...], b: tuple[str, ...]) -> float:
    sa, sb = set(a), set(b)
    if not sa or not sb:
        return 0.2
    return 0.15 + 0.85 * (len(sa ^ sb) / max(1, len(sa | sb)))


def _classify_relation(
    own: People,
    other: People,
    trade: float,
    hostility: float,
    *,
    kin: bool,
) -> Relation:
    rules: tuple[tuple[bool, Relation], ...] = (
        (hostility >= WAR_HOSTILITY, Relation.WAR),
        (
            own.authority.levels >= other.authority.levels + OVERLORD_GAP
            and hostility > OVERLORD_HOST,
            Relation.OVERLORD,
        ),
        (
            other.authority.levels >= own.authority.levels + OVERLORD_GAP
            and hostility > OVERLORD_HOST,
            Relation.TRIBUTARY,
        ),
        (
            trade >= SWORN_TRADE and (own.authority.levels > 0 or other.authority.levels > 0),
            Relation.SWORN_MARKET,
        ),
        (trade >= TRADE_LINK, Relation.TRADE),
        (own.faith.abroad_shrine == other.id or other.id in own.faith.pilgrims, Relation.SHRINE),
        (kin and hostility < FRIEND_HOST, Relation.FRIENDS),
    )
    for matches, rel in rules:
        if matches:
            return rel
    return Relation.WARY


def _build_trade(
    person: People,
    links: tuple[NeighborLink, ...],
    exports: tuple[str, ...],
    imports: tuple[str, ...],
    era: int,
) -> tuple[TradeProfile, list[Cause]]:
    causes: list[Cause] = []
    avg_trade = sum(link.trade for link in links) / max(1, len(links))
    openness = max(
        0.0,
        min(
            MAX_UNIT,
            0.50 * person.trade.openness
            + 0.50 * (0.20 + 0.90 * avg_trade - 0.40 * person.homeland.closure),
        ),
    )
    broker_partners = sum(1 for link in links if link.trade >= TRADE_LINK)
    broker_share = min(
        MAX_UNIT,
        0.5 * person.livelihood.share("carrying") + 0.15 * max(0, broker_partners - 1) * openness,
    )
    tolls = (
        person.authority.levels >= 1
        and broker_partners >= TOLL_PARTNERS
        and avg_trade >= TOLL_TRADE
    )
    if tolls and not person.trade.tolls:
        causes.append(Cause(era, Domain.TRADE, "trade_tolls_levied", "multi_partner_corridor"))
    return TradeProfile(openness, broker_share, tolls, exports, imports, links), causes


def _build_war(
    person: People,
    neighbors: Sequence[People],
    links: tuple[NeighborLink, ...],
    era: int,
    luck: Luck,
) -> tuple[WarProfile, list[Cause]]:
    prev = person.war
    causes: list[Cause] = []
    foes = tuple(link.other for link in links if link.relation is Relation.WAR)
    max_host = max((link.hostility for link in links), default=0.0)
    frequency = max(0.0, min(MAX_UNIT, 0.55 * prev.frequency + 0.45 * max_host))

    riding = _step_riding(person, neighbors, era, luck, causes)
    standing = person.authority.levels >= STANDING_LEVELS and frequency >= STANDING_FREQ
    stance = _war_stance(person, foes, frequency, max_host)
    if stance is not prev.stance and stance is not WarStance.PEACE:
        causes.append(Cause(era, Domain.WAR, f"stance_{stance.value}", "neighbor_hostility"))

    refuge = _refuge_for(person, frequency)
    neighbor_threat = max(
        (
            0.65 * nb.war.frequency + 0.16 * max(0, nb.authority.levels - person.authority.levels)
            for nb in neighbors
        ),
        default=0.0,
    )
    doctrine = max(0.25, min(1.35, 0.85 + luck.wave("war.fort.doc", scale=0.55)))
    ground_fit = 0.78 + 0.42 * max(person.land.stone, person.land.broken)
    fort_target = min(
        MAX_UNIT,
        (0.55 * frequency + 0.55 * neighbor_threat + 0.22 * person.homeland.closure)
        * doctrine
        * ground_fit
        * (MAX_UNIT - 0.65 * person.livelihood.mobility),
    )
    fortification = max(0.0, min(MAX_UNIT, 0.55 * prev.fortification + 0.45 * fort_target))
    return WarProfile(stance, frequency, riding, standing, refuge, fortification, foes), causes


def _step_riding(
    person: People,
    neighbors: Sequence[People],
    era: int,
    luck: Luck,
    causes: list[Cause],
) -> float:
    riding = person.war.riding
    herds = person.livelihood.share("herds")
    can_invent = riding <= 0.0 and herds >= HERD_MOUNT and person.land.pasture > PASTURE_MOUNT
    if can_invent and luck.unit("war.riding") < RIDING_INVENT:
        causes.append(Cause(era, Domain.WAR, "mounted_warfare", "steppe_herds"))
        return min(MAX_UNIT, 0.45 + 0.55 * herds)
    mounted_neighbor = riding <= 0.0 and any(nb.war.riding > RIDING_NEIGHBOR for nb in neighbors)
    if (
        mounted_neighbor
        and person.land.pasture > PASTURE_COPY
        and luck.unit("war.riding.copy") < RIDING_COPY * person.war.frequency
    ):
        causes.append(Cause(era, Domain.WAR, "riding_adopted", "mounted_neighbors"))
        return 0.40
    return riding


def _war_stance(
    person: People,
    foes: tuple[UUID, ...],
    frequency: float,
    max_host: float,
) -> WarStance:
    rules: tuple[tuple[bool, WarStance], ...] = (
        (not foes and frequency < PEACE_FREQ, WarStance.PEACE),
        (
            person.homeland.closure >= WITHSTAND_CLOSURE
            and person.authority.levels < STANDING_LEVELS,
            WarStance.WITHSTAND,
        ),
        (
            person.authority.levels >= STANDING_LEVELS and max_host >= WAR_HOSTILITY,
            WarStance.CONQUER,
        ),
        (person.livelihood.mobility >= RAID_MOBILITY and max_host >= RAID_HOST, WarStance.RAID),
        (person.homeland.closure >= WITHSTAND_CLOSURE, WarStance.WITHSTAND),
        (bool(foes), WarStance.FEUD),
    )
    for matches, stance in rules:
        if matches:
            return stance
    return WarStance.PEACE


def _refuge_for(person: People, frequency: float) -> Refuge:
    land = person.land
    rules: tuple[tuple[bool, Refuge], ...] = (
        (frequency < REFUGE_FREQ, Refuge.NONE),
        (person.livelihood.mobility > FLIGHT_MOBILITY, Refuge.FLIGHT),
        (land.broken >= HILL_BROKEN, Refuge.HILLS),
        (land.shore >= WATER_COAST or land.river >= WATER_RIVER, Refuge.WATER),
    )
    for matches, refuge in rules:
        if matches:
            return refuge
    return Refuge.WALLS
