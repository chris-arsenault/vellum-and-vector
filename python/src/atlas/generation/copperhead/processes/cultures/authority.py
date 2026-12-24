"""Authority hierarchy, administrative reach, revenue and labor regime."""

from atlas.generation.copperhead.products.cultures.people import People
from atlas.generation.copperhead.products.cultures.traits import (
    Authority,
    Cause,
    Division,
    Domain,
    Faith,
    Government,
    LaborForm,
)

from .chance import Luck

BASE_REACH_KM = 28.0
REACH_PER_LEVEL_KM = 32.0
OFFICER_LEVEL = 3
LORD_LEVEL = 2
OFFICER_THRESHOLD = 0.57
OFFICER_OPENNESS = 0.24
OFFICER_CIVIC_OPEN = 0.42
OFFICER_CORP_MAX = 0.65
LORDS_THRESHOLD = 0.42
CHIEFS_THRESHOLD = 0.25
COUNCIL_CORP_MIN = 0.50
CIVIC_CHECK_MIN = 0.40
MINE_REVENUE_MIN = 0.22
GRAIN_STORAGE_MIN = 0.50
HERD_CLIENT_MIN = 0.35
HERD_INEQ_MIN = 0.28
RENT_CROWD = 0.56
RENT_TILLED_MIN = 0.35
BOUND_FORCE = 0.50
BOUND_CROWD_MAX = 0.45
BOUND_STORAGE_MIN = 0.45
MAX_UNIT = 1.0


def initial_authority(luck: Luck) -> Authority:
    """Founding societies begin decentralized under local councils."""
    return Authority(
        form=Government.COUNCIL,
        levels=0,
        reach_km=BASE_REACH_KM,
        revenue="none",
        dues=0.0,
        council_checked=True,
        labor=LaborForm.FREE,
        labor_share=0.0,
        inequality=0.08 + 0.14 * luck.unit("auth.init"),
    )


def step_authority(
    person: People,
    primary_faith: Faith,
    era: int,
    luck: Luck,
) -> tuple[Authority, tuple[Cause, ...]]:
    """Multi-step noise-enabled governance with peaceful and military state paths."""
    prev = person.authority
    live = person.livelihood
    causes: list[Cause] = []

    taxable = (
        0.48 * live.storage
        + 0.22 * min(MAX_UNIT, live.density_km2 / 14.0)
        + 0.28 * (MAX_UNIT if person.trade.tolls else person.trade.broker_share)
        + 0.16 * live.share("mining")
        + 0.12 * person.trade.openness
    )
    escape = 0.56 * live.mobility + 0.26 * person.land.broken
    need = (
        0.18 * person.war.frequency
        + 0.28 * live.crowding
        + 0.24 * (MAX_UNIT if "irrigation" in live.techniques else 0.0)
        + 0.18 * person.trade.broker_share
    )
    noise = luck.wave("auth.power", scale=0.22)
    power_score = max(
        0.0,
        min(
            MAX_UNIT,
            0.70 * taxable + 0.45 * need - 0.50 * escape + primary_faith.authority_mod() + noise,
        ),
    )

    levels = _step_level(prev.levels, _target_levels(power_score))
    civic_score = (
        0.38 * person.trade.openness
        + 0.30 * person.built.corporate_kin
        + luck.wave("auth.civic", scale=0.24)
    )
    council_checked = (
        levels <= 1
        or person.built.corporate_kin >= COUNCIL_CORP_MIN
        or civic_score >= CIVIC_CHECK_MIN
    )
    form = _government_for(
        levels,
        power_score,
        person.trade.openness,
        person.built.corporate_kin,
        council_checked=council_checked,
    )
    if form is not prev.form:
        causes.append(
            Cause(era, Domain.AUTHORITY, f"rule_{form.value}", "taxable_surplus_and_reach")
        )

    revenue = _revenue_source(person, levels)
    dues = min(0.35, 0.08 * levels * max(0.2, taxable))
    reach_km = BASE_REACH_KM + REACH_PER_LEVEL_KM * levels * (
        MAX_UNIT + 0.35 * person.war.riding - 0.30 * person.land.broken
    )

    inequality = _step_inequality(person, levels, dues, council_checked=council_checked, luck=luck)
    labor, labor_share = _labor_regime(person, levels, inequality)
    if labor is not prev.labor:
        causes.append(
            Cause(era, Domain.AUTHORITY, f"labor_{labor.value}", "land_and_force_balance")
        )

    return (
        Authority(
            form=form,
            levels=levels,
            reach_km=max(15.0, reach_km),
            revenue=revenue,
            dues=dues,
            council_checked=council_checked,
            labor=labor,
            labor_share=labor_share,
            inequality=inequality,
        ),
        tuple(causes),
    )


def _step_inequality(
    person: People,
    levels: int,
    dues: float,
    *,
    council_checked: bool,
    luck: Luck,
) -> float:
    live = person.livelihood
    wealth = (
        0.26 * live.share("herds")
        + 0.24 * person.trade.broker_share
        + 0.20 * live.storage
        + 0.16 * live.share("mining")
    )
    state_pull = 0.04 * levels + 0.10 * dues
    restraint = (0.24 if council_checked else 0.0) + 0.08 * (MAX_UNIT - live.crowding)
    primo = 0.14 if person.built.division is Division.PRIMOGENITURE else 0.0
    ethos = luck.wave("auth.ineq", scale=0.38)
    target = max(0.05, min(0.95, 0.20 + wealth + state_pull + primo - restraint + ethos))
    return max(0.04, min(MAX_UNIT, 0.55 * person.authority.inequality + 0.45 * target))


def _target_levels(power_score: float) -> int:
    if power_score >= OFFICER_THRESHOLD:
        return OFFICER_LEVEL
    if power_score >= LORDS_THRESHOLD:
        return LORD_LEVEL
    if power_score >= CHIEFS_THRESHOLD:
        return 1
    return 0


def _step_level(current: int, target: int) -> int:
    if target > current:
        return current + 1
    if target < current:
        return current - 1
    return current


def _government_for(
    levels: int,
    power_score: float,
    openness: float,
    corporate_kin: float,
    *,
    council_checked: bool,
) -> Government:
    if levels <= 0:
        return Government.COUNCIL
    if levels == 1:
        return (
            Government.COUNCIL
            if council_checked and openness >= OFFICER_CIVIC_OPEN
            else Government.CHIEFS
        )
    civic_magistracy = (
        levels >= LORD_LEVEL
        and council_checked
        and openness >= OFFICER_CIVIC_OPEN
        and corporate_kin < OFFICER_CORP_MAX
    )
    imperial_officers = (
        levels >= OFFICER_LEVEL
        and power_score >= OFFICER_THRESHOLD
        and openness >= OFFICER_OPENNESS
        and corporate_kin < OFFICER_CORP_MAX
    )
    return Government.OFFICERS if (civic_magistracy or imperial_officers) else Government.LORDS


def _revenue_source(person: People, levels: int) -> str:
    if levels <= 0:
        return "none"
    if person.trade.tolls:
        return "tolls"
    if person.livelihood.share("mining") >= MINE_REVENUE_MIN:
        return "mines"
    if person.livelihood.storage >= GRAIN_STORAGE_MIN:
        return "grain_tithe"
    return "tribute"


def _labor_regime(person: People, levels: int, inequality: float) -> tuple[LaborForm, float]:
    live = person.livelihood
    force = levels / (levels + 1.5)
    if live.share("herds") >= HERD_CLIENT_MIN and inequality >= HERD_INEQ_MIN:
        return LaborForm.HERD_CLIENT, min(0.45, 0.40 * inequality)
    if live.crowding >= RENT_CROWD and live.share("grain") + live.share("roots") >= RENT_TILLED_MIN:
        share = min(0.55, 0.50 * (live.crowding - 0.35) + 0.25 * inequality)
        return LaborForm.TENANT_RENT, max(0.08, share)
    bound_ready = (
        levels >= LORD_LEVEL
        and force >= BOUND_FORCE
        and live.crowding < BOUND_CROWD_MAX
        and live.storage >= BOUND_STORAGE_MIN
    )
    if bound_ready:
        return LaborForm.BOUND_SERF, min(0.40, 0.35 * force)
    return LaborForm.FREE, 0.0
