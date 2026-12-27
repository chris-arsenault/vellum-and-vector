"""Lineage dynamics: diverse founding, family-damped splitting, merging and extinction."""

from collections import Counter
from dataclasses import dataclass, replace
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls, OriginRequest
from atlas.generation.copperhead.catalogues.cultures.land import Land
from atlas.generation.copperhead.products.cultures.people import Ending, People, Tie
from atlas.generation.copperhead.products.cultures.survey import Survey
from atlas.generation.copperhead.products.cultures.traits import (
    Birth,
    Cause,
    Domain,
    Faith,
    LanguageProfile,
    Livelihood,
    Relation,
)

from .authority import initial_authority
from .chance import Luck, naming_profiles
from .faith import found_faith
from .livelihood import initial_affinity, initial_livelihood
from .magic import empty_magic
from .relations import empty_relations
from .society import initial_society

MIN_FOUNDERS = 6
MAX_FOUNDERS = 10
ROOM_CAPACITY_MULT = 1.15
MIN_WORLD_CAPACITY = 12
SPLIT_MIN_MULT = 1.05
SPLIT_MAX_MULT = 3.80
FAMILY_DAMP = 0.35
SPLIT_BASE = 0.28
FRONTIER_MOBILITY = 0.42
MERGE_MIN_ERA = 2
CONQUER_MERGE = 0.30
CONQUER_FREQ = 0.30
ABSORB_GAP = 2
ABSORB_MERGE = 0.16
MARRIAGE_MIN = 0.24
MARRIAGE_TRADE = 0.32
MARRIAGE_MERGE = 0.05
COLLAPSE_RISK = 0.55
COLLAPSE_CROWD = 0.25
COLLAPSE_CHANCE = 0.14
DISCORD_WAR = 0.45
MAX_TIES_PER_PEOPLE = 5
BORDER_RANK = 2
MAX_UNIT = 1.0


@dataclass(frozen=True)
class _FounderSpec:
    uid: UUID
    name: str
    sample: int
    major: bool = False
    origin: OriginRequest | None = None


@dataclass(frozen=True)
class LineageStep:
    """Inputs for one era of splitting, merging and contact updates."""

    survey: Survey
    era: int
    seed: int
    protected: frozenset[UUID] = frozenset()


@dataclass(frozen=True)
class _SplitSpec:
    child_id: UUID
    dest_land: Land
    dest: int
    era: int
    reason: str


def found_world(
    survey: Survey,
    seed: int,
    options: CultureControls,
) -> tuple[dict[UUID, People], dict[UUID, Faith], tuple[Tie, ...]]:
    """Create initial diverse founders across contrasting countries."""
    luck = Luck(seed, 0, "found")
    count = max(MIN_FOUNDERS, min(MAX_FOUNDERS, round(survey.room * 0.24)))
    profiles = naming_profiles()

    chosen_samples: list[int] = []
    used_profiles: Counter[str] = Counter()
    peoples: dict[UUID, People] = {}
    faiths: dict[UUID, Faith] = {}

    for origin in options.origins:
        sample = _nearest_sample(survey, origin)
        chosen_samples.append(sample)
        profile = _pick_profile(profiles, used_profiles, luck, f"orig.{origin.id}")
        used_profiles[profile] += 1
        spec = _FounderSpec(origin.id, origin.name, sample, major=bool(origin.major), origin=origin)
        founder, faith = _make_founder(spec, survey, profile, luck)
        peoples[origin.id] = founder
        faiths[faith.id] = faith

    needed = max(0, count - len(peoples))
    for idx in range(needed):
        sample = _pick_contrasting_sample(survey, chosen_samples, luck, idx)
        chosen_samples.append(sample)
        uid = identity(seed, f"culture/founder/{idx}")
        profile = _pick_profile(profiles, used_profiles, luck, f"prof.{idx}")
        used_profiles[profile] += 1
        spec = _FounderSpec(uid, f"Founder-{idx}", sample, major=False)
        founder, faith = _make_founder(spec, survey, profile, luck)
        peoples[uid] = founder
        faiths[faith.id] = faith

    return peoples, faiths, rebuild_ties(peoples, survey, era=0, prior=())


def step_lineage(
    peoples: dict[UUID, People],
    ties: tuple[Tie, ...],
    gone: list[Ending],
    step: LineageStep,
) -> tuple[dict[UUID, People], tuple[Tie, ...]]:
    """Run one era of family-damped splitting, conquest/absorption merges and tie refresh."""
    updated = dict(peoples)
    _apply_merges_and_endings(updated, gone, step.era, step.seed, step.protected)
    _apply_splits(updated, step)
    next_ties = rebuild_ties(updated, step.survey, era=step.era, prior=ties)
    return updated, next_ties


def rebuild_ties(
    peoples: dict[UUID, People],
    survey: Survey,
    *,
    era: int,
    prior: tuple[Tie, ...],
) -> tuple[Tie, ...]:
    """Maintain sparse contact ties from travel proximity, parent links and existing ties."""
    since_map = {tuple(sorted((t.first, t.second))): t.since for t in prior}
    ids = sorted(peoples.keys())
    pair_scores: dict[tuple[UUID, UUID], tuple[bool, float]] = {}

    for uid in ids:
        person = peoples[uid]
        ranked = sorted(
            (
                (survey.journey_km(person.sample, peoples[oid].sample), oid)
                for oid in ids
                if oid != uid
            ),
            key=lambda item: (item[0], str(item[1])),
        )
        for rank, (km, oid) in enumerate(ranked[:MAX_TIES_PER_PEOPLE]):
            key = (uid, oid) if uid < oid else (oid, uid)
            border = rank < BORDER_RANK or km <= survey.country_km * 1.4
            strength = max(0.1, min(MAX_UNIT, survey.country_km * 2.0 / max(MAX_UNIT, km)))
            prev_border, prev_strength = pair_scores.get(key, (False, 0.0))
            pair_scores[key] = (prev_border or border, max(prev_strength, strength))

        if person.parent and person.parent in peoples:
            key = (uid, person.parent) if uid < person.parent else (person.parent, uid)
            pair_scores[key] = (True, max(0.75, pair_scores.get(key, (False, 0.0))[1]))

    return tuple(
        Tie(a, b, border, strength, since_map.get((a, b), era))
        for (a, b), (border, strength) in sorted(pair_scores.items())
    )


def _apply_merges_and_endings(
    peoples: dict[UUID, People],
    gone: list[Ending],
    era: int,
    seed: int,
    protected: frozenset[UUID] = frozenset(),
) -> None:
    if era < MERGE_MIN_ERA or len(peoples) <= MIN_FOUNDERS:
        return
    removed: set[UUID] = set()
    for uid in sorted(peoples.keys()):
        if uid in protected or uid in removed or len(peoples) - len(removed) <= MIN_FOUNDERS:
            continue
        person = peoples[uid]
        outcome = _check_ending(person, peoples, removed, Luck(seed, era, f"end.{uid}"))
        if outcome is None:
            continue
        how, heir_id = outcome
        removed.add(uid)
        gone.append(
            Ending(
                uid,
                person.name,
                person.root,
                era,
                how,
                heir_id,
                person.sample,
                person.language.profile,
            )
        )
        if heir_id is not None and heir_id in peoples:
            heir = peoples[heir_id]
            sub = heir.language.substrate or person.language.profile
            merged_shares = _absorb_minority_faith(heir, person)
            peoples[heir_id] = replace(
                heir,
                birth=replace(heir.birth, merged_from=(*heir.birth.merged_from, uid)),
                language=replace(heir.language, substrate=sub),
                faith=replace(heir.faith, shares=merged_shares),
                causes=(
                    *heir.causes,
                    Cause(era, Domain.LINEAGE, f"absorbed_{how}", "conquest_or_union", uid),
                ),
            )

    for uid in removed:
        del peoples[uid]


def _check_ending(
    person: People,
    peoples: dict[UUID, People],
    removed: set[UUID],
    luck: Luck,
) -> tuple[str, UUID | None] | None:
    for link in person.trade.links:
        other = peoples.get(link.other)
        if other is None or other.id in removed:
            continue
        gap = other.authority.levels - person.authority.levels
        conquered = (
            link.relation is Relation.WAR and gap >= 1 and other.war.frequency > CONQUER_FREQ
        )
        if conquered and luck.unit(f"conq.{other.id}") < CONQUER_MERGE * (0.5 + 0.25 * gap):
            return "conquered", other.id
        if (
            link.relation is Relation.TRIBUTARY
            and gap >= ABSORB_GAP
            and luck.unit(f"trib.{other.id}") < ABSORB_MERGE
        ):
            return "tributary_absorbed", other.id
        married = (
            link.marriage >= MARRIAGE_MIN and link.trade >= MARRIAGE_TRADE and person.birth.era > 0
        )
        if married and luck.unit(f"marry.{other.id}") < MARRIAGE_MERGE:
            return "marriage_union", other.id

    collapsed = (
        person.livelihood.bad_year_loss >= COLLAPSE_RISK
        and person.livelihood.crowding < COLLAPSE_CROWD
    )
    if collapsed and luck.unit("collapse") < COLLAPSE_CHANCE:
        return "extinct", None
    return None


def _apply_splits(peoples: dict[UUID, People], step: LineageStep) -> None:
    capacity = min(
        len(step.survey.lands),
        max(MIN_WORLD_CAPACITY, round(step.survey.room * ROOM_CAPACITY_MULT)),
    )
    if len(peoples) >= capacity:
        return
    root_counts = Counter(person.root for person in peoples.values())
    occupied = {person.sample for person in peoples.values()}
    newcomers: list[People] = []

    for uid in sorted(peoples.keys()):
        if len(peoples) + len(newcomers) >= capacity:
            break
        person = peoples[uid]
        luck = Luck(step.seed, step.era, f"split.{uid}")
        damp = MAX_UNIT / (MAX_UNIT + FAMILY_DAMP * max(0, root_counts[person.root] - 1))
        pressure = person.homeland.emigration + 0.35 * max(0.0, person.livelihood.crowding - 0.55)
        discord = 0.20 if person.war.frequency > DISCORD_WAR or person.faith.jealous else 0.0
        chance = min(0.55, SPLIT_BASE * (0.45 + 1.8 * (pressure + discord)) * damp)
        if luck.unit("go") >= chance:
            continue

        dest = _pick_split_destination(person, step.survey, occupied, luck)
        if dest is None:
            continue
        occupied.add(dest)
        root_counts[person.root] += 1
        reason = _split_reason(person, pressure, discord)
        child_id = identity(step.seed, f"culture/split/{step.era}/{uid}/{dest}")
        spec = _SplitSpec(child_id, step.survey.lands[dest], dest, step.era, reason)
        newcomers.append(_spawn_daughter(person, spec, luck))

    for child in newcomers:
        peoples[child.id] = child


def _split_reason(person: People, pressure: float, discord: float) -> str:
    if discord > pressure:
        return "doctrinal_schism" if person.faith.jealous else "civic_breakaway"
    if person.livelihood.mobility >= FRONTIER_MOBILITY:
        return "frontier_migration"
    return "emigration_crowding"


def _spawn_daughter(parent: People, spec: _SplitSpec, luck: Luck) -> People:
    child_live = replace(initial_livelihood(spec.dest_land, parent.affinity, luck), crowding=0.32)
    blended = _blend_parent_shares(parent, child_live)
    return People(
        id=spec.child_id,
        name=f"Branch-{spec.era}-{str(spec.child_id)[:4]}",
        affinity=parent.affinity,
        land=spec.dest_land,
        sample=spec.dest,
        birth=Birth(era=spec.era, root=parent.root, parent=parent.id, split_cause=spec.reason),
        major=False,
        homeland=replace(parent.homeland, closure=max(0.05, parent.homeland.closure - 0.10)),
        livelihood=blended,
        trade=replace(parent.trade, links=(), tolls=False),
        authority=replace(parent.authority, levels=max(0, parent.authority.levels - 1)),
        war=replace(parent.war, foes=(), frequency=0.5 * parent.war.frequency),
        faith=replace(parent.faith, pilgrims=(), abroad_shrine=parent.id),
        magic=parent.magic,
        language=LanguageProfile(
            family=parent.language.family,
            profile=parent.language.profile,
            drift=parent.language.drift,
            substrate=parent.language.substrate,
        ),
        built=parent.built,
        causes=(Cause(spec.era, Domain.LINEAGE, "split_off", spec.reason, parent.id),),
    )


def _blend_parent_shares(parent: People, child_live: Livelihood) -> Livelihood:
    merged: dict[str, float] = {}
    for k, v in parent.livelihood.shares:
        merged[k] = merged.get(k, 0.0) + 0.5 * v
    for k, v in child_live.shares:
        merged[k] = merged.get(k, 0.0) + 0.5 * v
    ordered = tuple(sorted(merged.items(), key=lambda kv: (-kv[1], kv[0])))
    return replace(child_live, shares=ordered, dominant=ordered[0][0])


def _pick_split_destination(
    parent: People,
    survey: Survey,
    occupied: set[int],
    luck: Luck,
) -> int | None:
    min_km = survey.country_km * SPLIT_MIN_MULT
    max_km = survey.country_km * SPLIT_MAX_MULT
    free = [i for i in range(len(survey.lands)) if i not in occupied]
    if not free:
        return None
    spaced = [
        i
        for i in free
        if min_km <= survey.journey_km(parent.sample, i) <= max_km
        and all(survey.journey_km(i, occ) >= min_km for occ in occupied)
    ]
    if not spaced:
        spaced = [
            i for i in free if all(survey.journey_km(i, occ) >= min_km * 0.75 for occ in occupied)
        ]
        spaced.sort(key=lambda i: survey.journey_km(parent.sample, i))
        spaced = spaced[:10]
    if not spaced:
        free.sort(key=lambda i: survey.journey_km(parent.sample, i))
        spaced = free[:6]
    weights: list[float] = [
        max(
            0.05,
            parent.affinity.habitat_fit(survey.lands[idx])
            * (0.45 + survey.lands[idx].unlike(parent.land)),
        )
        for idx in spaced
    ]
    return spaced[luck.pick_index("dest", weights)]


def _absorb_minority_faith(heir: People, absorbed: People) -> tuple[tuple[UUID, float], ...]:
    shares = dict(heir.faith.shares)
    shares[absorbed.faith.primary] = shares.get(absorbed.faith.primary, 0.0) + 0.25
    total = sum(shares.values())
    return tuple(
        sorted(((k, v / total) for k, v in shares.items()), key=lambda kv: (-kv[1], str(kv[0])))
    )


def _make_founder(
    spec: _FounderSpec,
    survey: Survey,
    profile: str,
    luck: Luck,
) -> tuple[People, Faith]:
    land = survey.lands[spec.sample]
    affinity = initial_affinity(land, Luck(luck.seed, 0, f"aff.{spec.uid}"), spec.origin)
    live = initial_livelihood(land, affinity, Luck(luck.seed, 0, f"live.{spec.uid}"))
    built, homeland, language = initial_society(
        spec.uid, land, live, profile, Luck(luck.seed, 0, f"soc.{spec.uid}")
    )
    trade, war = empty_relations()
    authority = initial_authority(Luck(luck.seed, 0, f"auth.{spec.uid}"))
    faith, faith_profile = found_faith(
        spec.uid, land, live, affinity.water_bias, Luck(luck.seed, 0, f"faith.{spec.uid}")
    )
    person = People(
        id=spec.uid,
        name=spec.name,
        affinity=affinity,
        land=land,
        sample=spec.sample,
        birth=Birth(era=0, root=spec.uid),
        major=spec.major,
        homeland=homeland,
        livelihood=live,
        trade=trade,
        authority=authority,
        war=war,
        faith=faith_profile,
        magic=empty_magic(),
        language=language,
        built=built,
        causes=(Cause(0, Domain.LINEAGE, "founded", "origin_country"),),
    )
    return person, faith


def _nearest_sample(survey: Survey, origin: OriginRequest) -> int:
    diff = survey.points - np.array(origin.point, dtype=float)
    return int(np.argmin(np.hypot(diff[:, 0], diff[:, 1])))


def _pick_contrasting_sample(survey: Survey, chosen: list[int], luck: Luck, idx: int) -> int:
    if not chosen:
        weights: list[float] = [
            max(0.1, float(land.ground.fertility + land.pasture + land.shore))
            for land in survey.lands
        ]
        return luck.pick_index(f"sample.{idx}", weights)
    scale = max(MAX_UNIT, survey.country_km)
    weights = []
    for i in range(len(survey.lands)):
        if i in chosen:
            weights.append(0.0)
            continue
        min_dist = min(survey.journey_km(i, c) for c in chosen)
        min_diff = min(survey.lands[i].unlike(survey.lands[c]) for c in chosen)
        weights.append(max(0.01, ((min_dist / scale) ** 2.2) * (0.60 + 0.40 * min_diff)))
    return luck.pick_index(f"sample.{idx}", weights)


def _pick_profile(
    profiles: tuple[str, ...],
    used: Counter[str],
    luck: Luck,
    key: str,
) -> str:
    weights: list[float] = [MAX_UNIT / (MAX_UNIT + 4.0 * used[p]) for p in profiles]
    return profiles[luck.pick_index(key, weights)]
