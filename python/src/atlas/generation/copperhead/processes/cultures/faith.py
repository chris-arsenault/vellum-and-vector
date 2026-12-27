"""First-class Faith domain: independent faiths, spread, minorities, schisms and sacred seats."""

from collections.abc import Sequence
from dataclasses import dataclass, replace
from math import log1p
from uuid import UUID

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.cultures.land import Craft, Land
from atlas.generation.copperhead.products.cultures.people import People, Tie
from atlas.generation.copperhead.products.cultures.traits import (
    Admission,
    BurialForm,
    Cause,
    ClergyOrder,
    Domain,
    Faith,
    FaithPosture,
    FaithProfile,
    Livelihood,
    Relation,
    WorshipKind,
)

from .chance import Luck, LuckSpec, preload_lucks

MINORITY_MIN = 0.12
MAX_FAITHS_PER_PEOPLE = 3
SPREAD_PACE = 0.60
ESTABLISHED_HOLDINGS = 0.05
FAR_TIE_DAMP = 0.28
OVEREXTEND_SHARE = 0.52
OVEREXTEND_DRAG = 0.28
NETWORK_MOMENTUM = 0.12
MIN_PULL = 0.03
REFORM_CHANCE = 0.26
REFORM_OPEN = 0.34
REFORM_COVENANT_OPEN = 0.48
REFORM_RULER_ODDS = 0.42
REFORM_HERO_WAR = 0.22
REFORM_HERO_ODDS = 0.55
REFORM_CRAFT_ODDS = 0.45
REFORM_MONASTIC_ODDS = 0.55
SCHISM_CHANCE = 0.16
SCHISM_MIN_ADHERENTS = 4
SCHISM_WAR_MIN = 0.26
SCHISM_OPEN_ODDS = 0.60
INIT_SYNCRETIC_ODDS = 0.65
INIT_FORTUNE_ODDS = 0.55
INIT_PLACE_ODDS = 0.65
INIT_ANCESTOR_ODDS = 0.60
LORD_LEVEL = 2
WATER_BIAS_MIN = 0.50
FISH_WATER_MIN = 0.45
WOOD_TREE_MIN = 0.55
TREE_MOB_MAX = 0.40
SKY_MOB_MIN = 0.55
SKY_ARID_MIN = 0.30
CAIRN_BROKEN_MIN = 0.45
CAIRN_STONE_MIN = 0.50
FORTUNE_RISK_MIN = 0.28
BROKEN_PLACE_MIN = 0.40
MAX_UNIT = 1.0


@dataclass(frozen=True)
class _FaithContext:
    faiths: dict[UUID, Faith]
    adherents: dict[UUID, list[UUID]]
    era: int


def found_faith(
    uid: UUID,
    land: Land,
    livelihood: Livelihood,
    water_bias: float,
    luck: Luck,
) -> tuple[Faith, FaithProfile]:
    """Establish a founding people's initial independent faith and adherence profile."""
    faith_id = identity(uid, "faith/found")
    worship = _initial_worship(land, livelihood, luck)
    admission = Admission.BIRTH if worship is WorshipKind.ANCESTORS else Admission.LOCAL
    order = ClergyOrder.ELDERS if worship is WorshipKind.ANCESTORS else ClergyOrder.LAY
    posture = (
        FaithPosture.SYNCRETIC
        if luck.unit("faith.post") < INIT_SYNCRETIC_ODDS
        else FaithPosture.TOLERANT
    )
    burial = _origin_burial(land, livelihood, water_bias, crafts=frozenset())

    faith = Faith(
        id=faith_id,
        name=f"Faith-{str(faith_id)[:4]}",
        origin=uid,
        seat=uid,
        era=0,
        worship=worship,
        admission=admission,
        order=order,
        posture=posture,
        burial=burial,
    )
    profile = FaithProfile(
        primary=faith_id,
        shares=((faith_id, MAX_UNIT),),
        worship=worship,
        jealous=faith.jealous,
        clergy_share=0.01,
        holdings=0.01,
        pilgrimage_draw=0.10,
        pilgrims=(),
        abroad_shrine=None,
        burial=burial,
        lavish_tombs=0.06,
    )
    return faith, profile


def step_faiths(
    peoples: dict[UUID, People],
    faiths: dict[UUID, Faith],
    ties: tuple[Tie, ...],
    era: int,
    seed: int,
) -> tuple[dict[UUID, FaithProfile], dict[UUID, Faith], dict[UUID, tuple[Cause, ...]]]:
    """Advance faith spread, institutional reforms, schisms, seats and pilgrimages."""
    next_faiths = dict(faiths)
    adherents = _adherent_map(peoples)
    _repair_seats(next_faiths, peoples, adherents)
    ctx = _FaithContext(next_faiths, adherents, era)
    adj, tie_lookup = _tie_neighborhoods(peoples, ties)

    faith_units = ("reform", "schism", "ref.w", "ref.ord", "ref.mon", "sch.adm")
    lucks = preload_lucks(
        seed,
        era,
        [
            LuckSpec(
                scope=f"faith.{uid}",
                root=str(person.root),
                unit_keys=faith_units,
                wave_keys=tuple(f"fsp.{nb.faith.primary}" for nb in adj.get(uid, ())),
            )
            for uid, person in peoples.items()
        ],
    )
    raw_shares: dict[UUID, dict[UUID, float]] = {}
    causes: dict[UUID, list[Cause]] = {uid: [] for uid in peoples}

    for uid, person in peoples.items():
        luck = lucks[f"faith.{uid}"]
        shares = _spread_shares(person, adj.get(uid, ()), ctx, tie_lookup, luck)
        shares = _maybe_reform_or_schism(person, shares, ctx, luck, causes[uid])
        raw_shares[uid] = shares

    profiles = _build_profiles(peoples, raw_shares, next_faiths, causes, era)
    living_faith_ids = {fid for sh in raw_shares.values() for fid in sh}
    pruned_faiths = {fid: f for fid, f in next_faiths.items() if fid in living_faith_ids}
    return profiles, pruned_faiths, {uid: tuple(items) for uid, items in causes.items()}


def _tie_neighborhoods(
    peoples: dict[UUID, People],
    ties: tuple[Tie, ...],
) -> tuple[dict[UUID, tuple[People, ...]], dict[tuple[UUID, UUID], tuple[bool, float]]]:
    lists: dict[UUID, list[People]] = {uid: [] for uid in peoples}
    lookup: dict[tuple[UUID, UUID], tuple[bool, float]] = {}
    for tie in ties:
        if tie.first in peoples and tie.second in peoples:
            lists[tie.first].append(peoples[tie.second])
            lists[tie.second].append(peoples[tie.first])
            lookup[(tie.first, tie.second)] = (tie.border, tie.strength)
            lookup[(tie.second, tie.first)] = (tie.border, tie.strength)
    return {uid: tuple(items) for uid, items in lists.items()}, lookup


def _adherent_map(peoples: dict[UUID, People]) -> dict[UUID, list[UUID]]:
    holders: dict[UUID, list[UUID]] = {}
    for uid, person in peoples.items():
        holders.setdefault(person.faith.primary, []).append(uid)
    return holders


def _repair_seats(
    faiths: dict[UUID, Faith],
    peoples: dict[UUID, People],
    adherents: dict[UUID, list[UUID]],
) -> None:
    for fid, faith in list(faiths.items()):
        if faith.seat in peoples:
            continue
        members = adherents.get(fid, [])
        if members:
            best = max(
                members,
                key=lambda u: (peoples[u].faith.holdings, peoples[u].authority.levels, str(u)),
            )
            faiths[fid] = replace(faith, seat=best)


def _spread_shares(
    person: People,
    neighbors: Sequence[People],
    ctx: _FaithContext,
    tie_lookup: dict[tuple[UUID, UUID], tuple[bool, float]],
    luck: Luck,
) -> dict[UUID, float]:
    shares = dict(person.faith.shares)
    own_faith = ctx.faiths.get(person.faith.primary)
    established = 0.14 if person.faith.holdings >= ESTABLISHED_HOLDINGS else 0.0
    resist = min(0.68, (0.38 if own_faith and own_faith.jealous else 0.12) + established)
    open_factor = (0.45 + 0.55 * person.trade.openness) * (
        MAX_UNIT - 0.60 * person.homeland.closure
    )

    for nb in neighbors:
        nb_faith = ctx.faiths.get(nb.faith.primary)
        if nb_faith is None or nb_faith.id == person.faith.primary:
            continue
        drive = nb_faith.spread_drive()
        if drive <= 0.0:
            continue
        link = person.trade.link(nb.id)
        if link is None or link.relation is Relation.WAR:
            continue
        border, strength = tie_lookup.get((person.id, nb.id), (False, 0.35))
        geo_damp = (0.55 + 0.45 * strength) if border else (FAR_TIE_DAMP * strength)
        size = len(ctx.adherents.get(nb_faith.id, ()))
        total_peoples = max(1, sum(len(v) for v in ctx.adherents.values()))
        # Network momentum: established missionary/open faiths snowball across linked peoples,
        # gently damped past OVEREXTEND_SHARE so a single creed never swallows the entire map.
        momentum = MAX_UNIT + NETWORK_MOMENTUM * log1p(max(0, size - 1))
        cap_size = max(4, int(OVEREXTEND_SHARE * total_peoples))
        size_damp = MAX_UNIT / (MAX_UNIT + OVEREXTEND_DRAG * max(0, size - cap_size))
        channel = _spread_channel(link.relation, link.trade, link.marriage)
        prestige = (
            MAX_UNIT
            + 0.30 * max(0, nb.authority.levels - person.authority.levels)
            + 1.2 * nb.faith.holdings
        )
        foothold = MAX_UNIT + 1.2 * shares.get(nb_faith.id, 0.0)
        wave = max(0.40, MAX_UNIT + luck.wave(f"fsp.{nb_faith.id}", scale=0.35))
        pull = (
            SPREAD_PACE
            * drive
            * geo_damp
            * momentum
            * size_damp
            * channel
            * prestige
            * foothold
            * open_factor
            * (MAX_UNIT - resist)
            * wave
        )
        if pull > MIN_PULL:
            shares[nb_faith.id] = shares.get(nb_faith.id, 0.0) + pull

    if own_faith and own_faith.jealous:
        shares[own_faith.id] = shares.get(own_faith.id, 0.0) + 0.13
    return _normalize_shares(shares)


def _spread_channel(relation: Relation, trade: float, marriage: float) -> float:
    if relation is Relation.TRIBUTARY:
        return 1.15
    if relation is Relation.SWORN_MARKET:
        return 0.85 + 0.35 * trade
    return max(0.25, 0.80 * trade + 0.55 * marriage)


def _maybe_reform_or_schism(
    person: People,
    shares: dict[UUID, float],
    ctx: _FaithContext,
    luck: Luck,
    person_causes: list[Cause],
) -> dict[UUID, float]:
    primary_id = max(shares.items(), key=lambda kv: kv[1])[0]
    faith = ctx.faiths.get(primary_id)
    if faith is None:
        return shares

    can_reform = (
        faith.seat == person.id
        and faith.spread_drive() <= 0.0
        and (
            person.authority.levels >= 1
            or person.trade.openness >= REFORM_OPEN
            or bool(person.active_crafts)
        )
    )
    if can_reform and luck.unit("reform") < REFORM_CHANCE:
        reformed = _reformed_faith(person, faith, luck)
        ctx.faiths[faith.id] = reformed
        person_causes.append(
            Cause(
                ctx.era,
                Domain.FAITH,
                f"reformed_{reformed.admission.value}_{reformed.order.value}",
                "state_or_trade_reach",
            )
        )
        return shares

    members = ctx.adherents.get(faith.id, [])
    seat_link = person.trade.link(faith.seat)
    hostile_seat = seat_link is not None and seat_link.relation is Relation.WAR
    far_branch = faith.seat != person.id and len(members) >= SCHISM_MIN_ADHERENTS
    strain = (0.60 if hostile_seat else 0.22) + (0.20 if faith.jealous else 0.0)
    if far_branch and luck.unit("schism") < SCHISM_CHANCE * strain:
        daughter = _schism_faith(person, faith, ctx.era, luck)
        ctx.faiths[daughter.id] = daughter
        old_share = shares.get(faith.id, 0.5)
        shares[daughter.id] = max(0.55, old_share * 0.78)
        shares[faith.id] = old_share * 0.22
        person_causes.append(
            Cause(
                ctx.era,
                Domain.FAITH,
                f"schism_{daughter.posture.value}_{daughter.order.value}",
                daughter.schism_cause,
                faith.seat,
            )
        )
        return _normalize_shares(shares)

    return shares


def _reformed_faith(person: People, faith: Faith, luck: Luck) -> Faith:
    sworn = sum(1 for link in person.trade.links if link.relation is Relation.SWORN_MARKET)
    crafts = person.active_crafts
    worship = faith.worship
    craft = faith.craft
    if person.war.frequency >= REFORM_HERO_WAR and luck.unit("ref.w") < REFORM_HERO_ODDS:
        worship = WorshipKind.HERO
    elif crafts and luck.unit("ref.w") < REFORM_CRAFT_ODDS:
        worship = WorshipKind.CRAFT
        craft = crafts[0]
    elif sworn >= LORD_LEVEL and person.trade.openness >= REFORM_COVENANT_OPEN:
        worship = WorshipKind.COVENANT
    elif person.authority.levels >= LORD_LEVEL and luck.unit("ref.w") < REFORM_RULER_ODDS:
        worship = WorshipKind.RULER

    admission = (
        Admission.MISSIONARY
        if (
            worship in (WorshipKind.COVENANT, WorshipKind.HERO, WorshipKind.RULER)
            and (person.authority.levels >= LORD_LEVEL or person.trade.openness >= REFORM_OPEN)
        )
        else Admission.OPEN
    )
    order = (
        ClergyOrder.HIERARCHY
        if person.authority.levels >= LORD_LEVEL and luck.unit("ref.ord") < REFORM_MONASTIC_ODDS
        else (
            ClergyOrder.MONASTIC
            if luck.unit("ref.mon") < REFORM_MONASTIC_ODDS
            else ClergyOrder.ELDERS
        )
    )
    posture = (
        FaithPosture.MILITANT
        if person.war.frequency >= REFORM_HERO_WAR and admission is Admission.MISSIONARY
        else (FaithPosture.ORTHODOX if order is ClergyOrder.HIERARCHY else FaithPosture.TOLERANT)
    )
    burial = faith.burial
    if craft in (Craft.SALT, Craft.AURORA):
        burial = BurialForm.SALT_CRYPT
    elif craft is Craft.FIRE:
        burial = BurialForm.CREMATION
    return replace(
        faith,
        worship=worship,
        admission=admission,
        order=order,
        posture=posture,
        burial=burial,
        craft=craft,
    )


def _schism_faith(person: People, parent: Faith, era: int, luck: Luck) -> Faith:
    new_id = identity(parent.id, f"faith/schism/{person.id}/{era}")
    order = (
        ClergyOrder.MONASTIC
        if parent.order is ClergyOrder.HIERARCHY
        else (ClergyOrder.LAY if parent.order is ClergyOrder.MONASTIC else ClergyOrder.HIERARCHY)
    )
    posture = (
        FaithPosture.MILITANT
        if person.war.frequency >= SCHISM_WAR_MIN
        else (FaithPosture.SYNCRETIC if parent.jealous else FaithPosture.ORTHODOX)
    )
    admission = (
        Admission.MISSIONARY
        if posture is FaithPosture.MILITANT
        else (Admission.OPEN if luck.unit("sch.adm") < SCHISM_OPEN_ODDS else Admission.LOCAL)
    )
    reason = "war_with_seat" if person.trade.link(parent.seat) is not None else "doctrinal_reform"
    return Faith(
        id=new_id,
        name=f"Sect-{str(new_id)[:4]}",
        origin=person.id,
        seat=person.id,
        era=era,
        worship=parent.worship,
        admission=admission,
        order=order,
        posture=posture,
        burial=parent.burial,
        craft=parent.craft,
        parent=parent.id,
        schism_cause=reason,
    )


def _build_profiles(
    peoples: dict[UUID, People],
    raw_shares: dict[UUID, dict[UUID, float]],
    faiths: dict[UUID, Faith],
    causes: dict[UUID, list[Cause]],
    era: int,
) -> dict[UUID, FaithProfile]:
    primary_of = {uid: max(sh.items(), key=lambda kv: kv[1])[0] for uid, sh in raw_shares.items()}
    pilgrims_to: dict[UUID, list[UUID]] = {uid: [] for uid in peoples}
    for uid, fid in primary_of.items():
        seat = faiths[fid].seat
        if seat != uid and seat in pilgrims_to:
            pilgrims_to[seat].append(uid)

    profiles: dict[UUID, FaithProfile] = {}
    for uid, person in peoples.items():
        fid = primary_of[uid]
        faith = faiths[fid]
        if fid != person.faith.primary:
            causes[uid].append(
                Cause(
                    era,
                    Domain.FAITH,
                    f"converted_{faith.worship.value}",
                    "cross_border_spread",
                    faith.seat,
                )
            )

        order_clergy = _clergy_base(faith.order)
        clergy = min(
            0.12,
            0.60 * person.faith.clergy_share
            + 0.40
            * (order_clergy + 0.008 * person.authority.levels + 0.018 * person.homeland.attachment),
        )
        holdings = min(
            0.25,
            0.60 * person.faith.holdings + 0.40 * (_holdings_base(faith.order) + 1.4 * clergy),
        )
        pilgrims = tuple(sorted(pilgrims_to[uid]))
        abroad = faith.seat if faith.seat != uid and faith.seat in peoples else None
        draw = min(MAX_UNIT, 0.15 + 2.4 * holdings + 0.15 * len(pilgrims))
        ordered_shares = tuple(sorted(raw_shares[uid].items(), key=lambda kv: (-kv[1], str(kv[0]))))
        lavish = min(
            MAX_UNIT, 0.50 * person.authority.inequality + 0.30 * person.built.corporate_kin
        )

        profiles[uid] = FaithProfile(
            primary=fid,
            shares=ordered_shares,
            worship=faith.worship,
            jealous=faith.jealous,
            clergy_share=clergy,
            holdings=holdings,
            pilgrimage_draw=draw,
            pilgrims=pilgrims,
            abroad_shrine=abroad,
            burial=faith.burial,
            lavish_tombs=lavish,
        )
    return profiles


def _clergy_base(order: ClergyOrder) -> float:
    if order is ClergyOrder.HIERARCHY:
        return 0.055
    if order is ClergyOrder.MONASTIC:
        return 0.040
    if order is ClergyOrder.ELDERS:
        return 0.018
    return 0.005


def _holdings_base(order: ClergyOrder) -> float:
    if order is ClergyOrder.MONASTIC:
        return 0.09
    if order is ClergyOrder.HIERARCHY:
        return 0.07
    if order is ClergyOrder.ELDERS:
        return 0.02
    return 0.005


def _normalize_shares(shares: dict[UUID, float]) -> dict[UUID, float]:
    total = sum(max(0.0, v) for v in shares.values())
    if total <= 0.0:
        return shares
    normed = {k: v / total for k, v in shares.items() if v > 0.0}
    ranked = sorted(normed.items(), key=lambda kv: (-kv[1], str(kv[0])))[:MAX_FAITHS_PER_PEOPLE]
    kept = {k: v for idx, (k, v) in enumerate(ranked) if idx == 0 or v >= MINORITY_MIN}
    ktot = sum(kept.values())
    return {k: v / ktot for k, v in kept.items()}


def _initial_worship(land: Land, livelihood: Livelihood, luck: Luck) -> WorshipKind:
    if livelihood.bad_year_loss >= FORTUNE_RISK_MIN and luck.unit("init.w") < INIT_FORTUNE_ODDS:
        return WorshipKind.FORTUNE
    if land.broken >= BROKEN_PLACE_MIN or land.drought >= BROKEN_PLACE_MIN:
        return WorshipKind.PLACE if luck.unit("init.p") < INIT_PLACE_ODDS else WorshipKind.FORTUNE
    return WorshipKind.ANCESTORS if luck.unit("init.a") < INIT_ANCESTOR_ODDS else WorshipKind.PLACE


def _origin_burial(
    land: Land,
    livelihood: Livelihood,
    water_bias: float,
    *,
    crafts: frozenset[Craft],
) -> BurialForm:
    rules: tuple[tuple[bool, BurialForm], ...] = (
        (Craft.SALT in crafts or Craft.AURORA in crafts, BurialForm.SALT_CRYPT),
        (Craft.FIRE in crafts, BurialForm.CREMATION),
        (
            water_bias > WATER_BIAS_MIN or livelihood.share("fishing") >= FISH_WATER_MIN,
            BurialForm.WATER,
        ),
        (land.wooded >= WOOD_TREE_MIN and livelihood.mobility < TREE_MOB_MAX, BurialForm.TREE),
        (livelihood.mobility >= SKY_MOB_MIN and land.aridity >= SKY_ARID_MIN, BurialForm.SKY),
        (land.broken >= CAIRN_BROKEN_MIN or land.stone >= CAIRN_STONE_MIN, BurialForm.CAIRN),
    )
    for matches, form in rules:
        if matches:
            return form
    return BurialForm.EARTH
