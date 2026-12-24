"""Household kinship, domestic built form, homeland attachment and language drift."""

from collections.abc import Sequence
from uuid import UUID

from atlas.generation.copperhead.catalogues.cultures.land import Land
from atlas.generation.copperhead.products.cultures.people import People
from atlas.generation.copperhead.products.cultures.traits import (
    BuiltProfile,
    Cause,
    Descent,
    Division,
    Domain,
    HomelandProfile,
    HouseGroup,
    HouseGuard,
    HouseWalls,
    LanguageProfile,
    Livelihood,
    Relation,
)

from .chance import DRIFTS, Luck

PRIMO_CROWD = 0.62
PRIMO_INEQ = 0.26
OPEN_CROWD = 0.35
DRIFT_CHANCE = 0.16
HIGH_MOBILITY = 0.55
MED_MOBILITY = 0.35
WALL_FORT = 0.31
HILL_FORT = 0.21
RING_FORT = 0.20
HILL_BROKEN = 0.36
STONE_MIN = 0.45
STONE_FORT_MIN = 0.28
WOOD_MAX_FOR_STONE = 0.45
WOOD_TIMBER_MIN = 0.44
WOOD_MAX_FOR_BRICK = 0.52
WOOD_REED_MAX = 0.28
CLAY_BRICK_MIN = 0.22
ARID_BRICK_MIN = 0.20
CLAY_ALLUVIAL_MIN = 0.34
RIVER_BRICK_MIN = 0.35
RIVER_REED_MIN = 0.48
PASTURE_FELT_MIN = 0.35
TURF_COLD_C = 7.5
CORP_HIGH = 0.39
CORP_MED = 0.30
LONGHOUSE_WOOD_MIN = 0.44
HERD_PATRI = 0.32
ROOT_MATRI = 0.32
FISH_MATRI = 0.35
MATRI_ODDS = 0.60
PATRI_ODDS = 0.55
CLOSURE_MARK = 0.55
DENSITY_GAP = 2.5
SECOND_LANG_TRADE = 0.35
BLEND_MIN = 0.08
BASE_FLOOR_M2 = 22.0
LONGHOUSE_M2 = 95.0
COMPOUND_M2 = 55.0
MAX_FLOOR_M2 = 150.0
MAX_UNIT = 1.0


def initial_society(
    uid: UUID,
    land: Land,
    livelihood: Livelihood,
    profile: str,
    luck: Luck,
) -> tuple[BuiltProfile, HomelandProfile, LanguageProfile]:
    """Establish initial kinship, house form, homeland attachment and language family."""
    descent = _descent_for(livelihood, luck)
    corporate = min(
        MAX_UNIT, 0.30 + 0.55 * livelihood.share("herds") + 0.35 * livelihood.share("grain")
    )
    walls = _walls_for(land, livelihood.mobility)
    grouping = _grouping_for(corporate, descent, livelihood.mobility, land.wooded)
    floor = _floor_for(grouping, livelihood.mobility, inequality=0.1)
    built = BuiltProfile(
        walls=walls,
        round_plan=livelihood.mobility > MED_MOBILITY
        or walls in (HouseWalls.FELT, HouseWalls.HIDE),
        grouping=grouping,
        floor_m2=floor,
        guard=HouseGuard.RING if livelihood.mobility > HIGH_MOBILITY else HouseGuard.NONE,
        corporate_kin=corporate,
        descent=descent,
        division=Division.SHARED,
    )
    homeland = HomelandProfile(
        attachment=max(0.2, MAX_UNIT - 0.65 * livelihood.mobility),
        closure=0.12,
        ranging=livelihood.mobility,
        emigration=0.05,
    )
    return built, homeland, LanguageProfile(family=uid, profile=profile)


def step_society(
    person: People,
    neighbors: Sequence[People],
    liturgical_profile: str | None,
    era: int,
    luck: Luck,
) -> tuple[BuiltProfile, HomelandProfile, LanguageProfile, tuple[Cause, ...]]:
    """Advance kinship, built form, homeland profile and NameForge language in one era."""
    built, b_causes = _step_built(person, era, luck)
    homeland, h_causes = _step_homeland(person, built, neighbors, era, luck)
    language, l_causes = _step_language(person, neighbors, liturgical_profile, era, luck)
    return built, homeland, language, (*b_causes, *h_causes, *l_causes)


def _step_built(person: People, era: int, luck: Luck) -> tuple[BuiltProfile, list[Cause]]:
    prev = person.built
    live = person.livelihood
    auth = person.authority
    causes: list[Cause] = []

    target_corp = min(
        MAX_UNIT,
        0.22
        + 0.55 * live.share("herds")
        + 0.30 * live.share("grain")
        + 0.20 * person.war.frequency
        - 0.25 * min(MAX_UNIT, auth.levels / 2.0)
        + luck.wave("soc.corp", scale=0.14),
    )
    corporate = max(0.05, min(MAX_UNIT, 0.70 * prev.corporate_kin + 0.30 * target_corp))

    division = prev.division
    if (
        division is Division.SHARED
        and live.crowding >= PRIMO_CROWD
        and auth.inequality >= PRIMO_INEQ
    ):
        division = Division.PRIMOGENITURE
        causes.append(Cause(era, Domain.BUILT, "primogeniture_adopted", "crowded_unequal_holdings"))
    elif (
        division is Division.PRIMOGENITURE
        and live.crowding < OPEN_CROWD
        and live.mobility > HIGH_MOBILITY
    ):
        division = Division.SHARED
        causes.append(Cause(era, Domain.BUILT, "shared_inheritance", "open_ranging_country"))

    walls = _walls_for(person.land, live.mobility)
    grouping = _grouping_for(corporate, prev.descent, live.mobility, person.land.wooded)
    guard = _guard_for(person.land, live.mobility, person.war.fortification, walls)
    floor = _floor_for(grouping, live.mobility, auth.inequality)
    round_plan = live.mobility > MED_MOBILITY or walls in (HouseWalls.FELT, HouseWalls.HIDE)

    return (
        BuiltProfile(
            walls=walls,
            round_plan=round_plan,
            grouping=grouping,
            floor_m2=floor,
            guard=guard,
            corporate_kin=corporate,
            descent=prev.descent,
            division=division,
        ),
        causes,
    )


def _step_homeland(
    person: People,
    built: BuiltProfile,
    neighbors: Sequence[People],
    era: int,
    luck: Luck,
) -> tuple[HomelandProfile, list[Cause]]:
    live = person.livelihood
    war = person.war
    causes: list[Cause] = []

    attachment = min(
        MAX_UNIT,
        0.20
        + 0.45 * (MAX_UNIT - live.mobility)
        + 0.20 * person.faith.holdings * 4.0
        + 0.15 * built.corporate_kin,
    )
    emigration = max(
        0.0,
        min(
            MAX_UNIT,
            0.35 * max(0.0, live.crowding - 0.50)
            + (0.22 if built.division is Division.PRIMOGENITURE else 0.0),
        ),
    )
    denser_foe = any(
        nb.livelihood.density_km2 > DENSITY_GAP * live.density_km2
        for nb in neighbors
        if nb.id in war.foes
    )
    closure_target = min(
        MAX_UNIT,
        0.05
        + 0.45 * war.frequency
        + 0.28 * person.land.broken
        + (0.16 if person.faith.jealous else 0.0)
        + (0.24 if denser_foe else 0.0)
        - 0.36 * person.trade.openness
        + luck.wave("soc.close", scale=0.28),
    )
    closure = max(0.0, min(MAX_UNIT, 0.58 * person.homeland.closure + 0.42 * closure_target))
    if closure >= CLOSURE_MARK and person.homeland.closure < CLOSURE_MARK:
        causes.append(
            Cause(era, Domain.HOMELAND, "borders_closed", "hostile_pressure_or_broken_ground")
        )
    return (
        HomelandProfile(
            attachment=attachment,
            closure=closure,
            ranging=live.mobility,
            emigration=emigration,
        ),
        causes,
    )


def _step_language(
    person: People,
    neighbors: Sequence[People],
    liturgical_profile: str | None,
    era: int,
    luck: Luck,
) -> tuple[LanguageProfile, list[Cause]]:
    prev = person.language
    causes: list[Cause] = []
    drift = prev.drift
    can_drift = drift is None and person.parent is not None and era > person.birth.era + 1
    if can_drift and luck.unit("lang.drift") < DRIFT_CHANCE / max(0.6, person.affinity.inertia):
        drift = DRIFTS[luck.pick_index("lang.drift.pick", [MAX_UNIT] * len(DRIFTS))]
        causes.append(Cause(era, Domain.BUILT, f"speech_drift_{drift}", "branch_separation"))

    nb_map = {nb.id: nb for nb in neighbors}
    partner_weights: dict[str, float] = {}
    trade_tongue = prev.trade_tongue
    for link in person.trade.links:
        partner = nb_map.get(link.other)
        if partner is None or partner.language.profile == prev.profile:
            continue
        weight = 0.40 * link.trade + 0.35 * link.marriage
        if weight > BLEND_MIN:
            p_prof = partner.language.profile
            partner_weights[p_prof] = max(partner_weights.get(p_prof, 0.0), min(0.45, weight))
        if (
            link.relation in (Relation.OVERLORD, Relation.SWORN_MARKET)
            and link.trade > SECOND_LANG_TRADE
        ):
            trade_tongue = partner.language.profile

    blend = tuple(sorted(partner_weights.items(), key=lambda kv: (-kv[1], kv[0]))[:2])
    loan_share = min(MAX_UNIT, 0.65 * prev.loan_share + 0.35 * sum(w for _, w in blend))
    liturgical = liturgical_profile if liturgical_profile != prev.profile else None

    return (
        LanguageProfile(
            family=prev.family,
            profile=prev.profile,
            drift=drift,
            substrate=prev.substrate,
            blend=blend,
            loan_share=loan_share,
            trade_tongue=trade_tongue,
            liturgical_tongue=liturgical,
        ),
        causes,
    )


def _descent_for(livelihood: Livelihood, luck: Luck) -> Descent:
    if livelihood.share("herds") > HERD_PATRI:
        return Descent.PATRILINEAL
    if livelihood.share("roots") > ROOT_MATRI or livelihood.share("fishing") > FISH_MATRI:
        return Descent.MATRILINEAL if luck.unit("kin.desc") < MATRI_ODDS else Descent.BILATERAL
    return Descent.PATRILINEAL if luck.unit("kin.desc") < PATRI_ODDS else Descent.BILATERAL


def _walls_for(land: Land, mobility: float) -> HouseWalls:
    if mobility > HIGH_MOBILITY:
        return HouseWalls.FELT if land.pasture > PASTURE_FELT_MIN else HouseWalls.HIDE
    brick_dry = (
        land.clay > CLAY_BRICK_MIN
        and land.aridity > ARID_BRICK_MIN
        and land.wooded < WOOD_MAX_FOR_BRICK
    )
    brick_river = (
        land.clay > CLAY_ALLUVIAL_MIN
        and land.river > RIVER_BRICK_MIN
        and land.wooded < WOOD_MAX_FOR_BRICK
    )
    candidates: tuple[tuple[bool, HouseWalls], ...] = (
        (land.stone > STONE_MIN and land.wooded < WOOD_MAX_FOR_STONE, HouseWalls.STONE),
        (brick_dry or brick_river, HouseWalls.BRICK),
        (land.wooded > WOOD_TIMBER_MIN, HouseWalls.TIMBER),
        (land.river > RIVER_REED_MIN and land.wooded < WOOD_REED_MAX, HouseWalls.REED),
        (land.weather.warmth_c < TURF_COLD_C, HouseWalls.TURF),
    )
    for matches, wall in candidates:
        if matches:
            return wall
    return HouseWalls.WATTLE


def _grouping_for(
    corporate: float,
    descent: Descent,
    mobility: float,
    wooded: float,
) -> HouseGroup:
    if mobility > HIGH_MOBILITY:
        return HouseGroup.NUCLEAR
    if corporate > CORP_HIGH and (
        descent is Descent.MATRILINEAL
        or (descent is Descent.BILATERAL and wooded >= LONGHOUSE_WOOD_MIN)
    ):
        return HouseGroup.LONGHOUSE
    if corporate > CORP_HIGH and descent is Descent.PATRILINEAL:
        return HouseGroup.PATRILINEAL
    if corporate > CORP_MED:
        return HouseGroup.COMPOUND
    return HouseGroup.NUCLEAR


def _guard_for(
    land: Land,
    mobility: float,
    fortification: float,
    walls: HouseWalls,
) -> HouseGuard:
    if mobility > HIGH_MOBILITY:
        return HouseGuard.RING if fortification > RING_FORT else HouseGuard.NONE
    if fortification >= WALL_FORT:
        masonry = land.stone > STONE_FORT_MIN or walls in (HouseWalls.STONE, HouseWalls.BRICK)
        return HouseGuard.WALL if masonry else HouseGuard.PALISADE
    if fortification >= HILL_FORT and land.broken >= HILL_BROKEN:
        return HouseGuard.HILL
    return HouseGuard.NONE


def _floor_for(grouping: HouseGroup, mobility: float, inequality: float) -> float:
    base = BASE_FLOOR_M2
    if grouping is HouseGroup.LONGHOUSE:
        base = LONGHOUSE_M2
    elif grouping in (HouseGroup.COMPOUND, HouseGroup.PATRILINEAL):
        base = COMPOUND_M2
    scaled = base * (MAX_UNIT - 0.45 * mobility) * (MAX_UNIT + 0.55 * inequality)
    return max(14.0, min(MAX_FLOOR_M2, scaled))
