"""Substantive pre-history -> non-geolocated roster of high-contrast cultures and faiths.

Pre-history runs over the world survey so cultures and faiths emerge coherently from
this planet's climates, landforms, resources and magic. Once pre-history ends, territorial
placement is wiped: M1 emits an abstract roster (with Major Pillars, Age-of-Discovery
presence roles and standout hooks) ready for M2/M3 to populate cities, roads and realms.
"""

from collections import Counter
from dataclasses import dataclass, replace
from math import dist, log1p
from uuid import UUID

import numpy as np
from shapely import Point

from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls
from atlas.generation.copperhead.families import peoples as people_family
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.products.cultures.people import Cultures, People, Placed
from atlas.generation.copperhead.products.cultures.survey import Survey
from atlas.generation.copperhead.products.cultures.traits import (
    Government,
    HearthHint,
    PresenceRole,
)
from atlas.generation.copperhead.subjects import Subject

from .chain import Society, develop
from .chance import unique_ending_names, unique_faith_names, unique_names
from .refine import refine_cultures as refine

__all__ = ["Prominence", "refine", "settle"]

TARGET_PILLARS = 8
MIN_PILLARS = 5
ROOT_PENALTY = 2.8
LIVELIHOOD_PENALTY = 0.85
ISO_CLOSURE_HARD = 0.43
ISO_CLOSURE_SOFT = 0.34
ISO_BROKEN_MIN = 0.45
COSMO_OPEN_MIN = 0.43
COSMO_CLOSE_MAX = 0.22
COSMO_BROKER_MIN = 0.25
DIASPORA_EMIG_MIN = 0.33
DIASPORA_MOBILITY_MIN = 0.42
DIASPORA_EMIG_BROKER_MIN = 0.34
DIASPORA_BROKER_MIN = 0.40
DIASPORA_CARRY_CLOSE_MAX = 0.30
WARM_C = 22.0
COLD_C = 7.0
DRY_ARID = 0.45
COAST_SHORE = 0.45
HIGH_BROKEN = 0.45
HOOK_COUNT = 3
HOOK_Z_MIN = 0.45
EPS = 1e-6


@dataclass(frozen=True)
class Prominence:
    """Select 5-7 maximally contrasting Major Pillars across reach, domain poles and roots."""

    society: Society

    def reach(self, person: People) -> float:
        children = Counter(p.parent for p in self.society.people.values())[person.id]
        trade_sum = sum(link.trade for link in person.trade.links)
        return (
            1.0
            + person.authority.levels
            + trade_sum
            + log1p(len(person.faith.pilgrims))
            + log1p(len(person.war.foes))
            + log1p(len(person.active_crafts))
            + log1p(children)
            + 0.5 * sum(1 for item in self.society.gone if item.heir == person.id)
        )

    def apart(self, person: People, chosen: list[People]) -> float:
        vec = person.domain_vector()
        return min((dist(vec, other.domain_vector()) for other in chosen), default=1.0)

    def major(self) -> set[UUID]:
        all_people = self.society.people
        chosen = [p for p in all_people.values() if p.major]
        target = max(MIN_PILLARS, min(TARGET_PILLARS, round(len(all_people) * 0.35)))
        free = [p for p in all_people.values() if not p.major]
        while free and len(chosen) < target:
            roots = Counter(p.root for p in chosen)
            livings = Counter(p.livelihood.dominant for p in chosen)
            best = max(
                free,
                key=lambda p: (
                    (self.reach(p) ** 0.75)
                    * (self.apart(p, chosen) ** 1.45)
                    / (
                        (1.0 + ROOT_PENALTY * roots[p.root])
                        * (1.0 + LIVELIHOOD_PENALTY * livings[p.livelihood.dominant])
                    ),
                    p.id,
                ),
            )
            chosen.append(best)
            free.remove(best)
        return {p.id for p in chosen}


def settle(view: View, survey: Survey, seed: int, options: CultureControls) -> Cultures:
    """Run substantive pre-history, then wipe spatial placement into a non-geolocated roster."""
    society = develop(survey, seed, options)
    authored = {origin.id: origin for origin in options.origins if origin.id in society.people}
    pinned_names = {uid: origin.name for uid, origin in authored.items()}

    names = unique_names(tuple(society.people.values()), seed, pinned_names)
    named_people = {uid: replace(p, name=names[uid]) for uid, p in society.people.items()}
    end_names = unique_ending_names(society.gone, set(names.values()), seed)
    named_gone = tuple(replace(item, name=end_names[item.people_id]) for item in society.gone)
    faith_names = unique_faith_names(tuple(society.faiths.values()), named_people, seed)
    named_faiths = tuple(replace(f, name=faith_names[f.id]) for f in society.faiths.values())
    named_society = replace(society, people=named_people, gone=named_gone)

    major_ids = Prominence(named_society).major()
    ordered_people = [
        replace(named_people[uid], major=uid in major_ids)
        for uid in sorted(named_people, key=lambda u: (u not in major_ids, named_people[u].name))
    ]
    hooks_by_id = _standout_hooks(ordered_people)

    roster: list[Placed] = []
    origin_handles: list[Subject[Placed]] = []
    for person in ordered_people:
        role = _presence_role(person)
        is_authored = person.id in authored
        anchor_xy: tuple[float, float] | None = None
        if is_authored:
            anchor_xy = authored[person.id].point
        elif role is PresenceRole.ISOLATIONIST:
            pt = survey.points[person.sample]
            anchor_xy = (float(pt[0]), float(pt[1]))
        hearth = HearthHint(
            biome=_ancestral_biome(person),
            point=anchor_xy,
            warmth_c=round(person.affinity.warmth_c, 1),
        )
        entry = Placed(person, role=role, hooks=hooks_by_id[person.id], hearth=hearth)
        roster.append(entry)
        if anchor_xy is not None:
            origin_handles.append(people_family.known(entry, Point(anchor_xy), pinned=is_authored))

    return Cultures(
        people_family.establish(view, tuple(origin_handles)),
        society.ties,
        named_faiths,
        named_gone,
        tuple(roster),
    )


def _presence_role(person: People) -> PresenceRole:
    """Classify how this culture populates an Age-of-Discovery world map in M2/M3."""
    close = person.homeland.closure
    if close >= ISO_CLOSURE_HARD or (
        close >= ISO_CLOSURE_SOFT and (person.faith.jealous or person.land.broken >= ISO_BROKEN_MIN)
    ):
        return PresenceRole.ISOLATIONIST
    mobile_trade = (
        person.trade.broker_share >= COSMO_BROKER_MIN
        or "seafaring" in person.livelihood.techniques
        or "caravans" in person.livelihood.techniques
        or person.authority.form is Government.OFFICERS
    )
    if person.trade.openness >= COSMO_OPEN_MIN and close < COSMO_CLOSE_MAX and mobile_trade:
        return PresenceRole.COSMOPOLITAN
    outward_emigration = person.homeland.emigration >= DIASPORA_EMIG_MIN and (
        person.livelihood.mobility >= DIASPORA_MOBILITY_MIN
        or person.trade.broker_share >= DIASPORA_EMIG_BROKER_MIN
    )
    caravan_diaspora = person.livelihood.dominant == "carrying" and close < DIASPORA_CARRY_CLOSE_MAX
    if outward_emigration or person.trade.broker_share >= DIASPORA_BROKER_MIN or caravan_diaspora:
        return PresenceRole.DIASPORA
    return PresenceRole.REGIONAL


def _ancestral_biome(person: People) -> str:
    land = person.land
    temp = (
        "warm"
        if land.weather.warmth_c >= WARM_C
        else ("cold" if land.weather.warmth_c <= COLD_C else "temperate")
    )
    if land.shore >= COAST_SHORE:
        return f"{temp} coast"
    if land.broken >= HIGH_BROKEN:
        return f"{temp} highlands"
    if land.aridity >= DRY_ARID:
        return f"{temp} steppe"
    return f"{temp} basin"


def _standout_hooks(peoples: list[People]) -> dict[UUID, tuple[str, ...]]:
    """Identify the 2-3 traits where each culture stands out most sharply from the cast."""
    if not peoples:
        return {}
    metrics: list[tuple[str, list[float]]] = [
        ("maritime_traders", [p.affinity.water_bias + p.trade.openness for p in peoples]),
        ("trade_brokers", [p.trade.broker_share + p.trade.openness for p in peoples]),
        ("highland_citadels", [p.affinity.elevation_bias + p.war.fortification for p in peoples]),
        ("raiding_warriors", [p.war.frequency + p.war.riding for p in peoples]),
        (
            "civic_officers",
            [
                float(p.authority.levels) * (1.0 if p.authority.council_checked else 0.3)
                for p in peoples
            ],
        ),
        ("stratified_lords", [p.authority.inequality + 0.35 * p.authority.levels for p in peoples]),
        ("insular_enclave", [p.homeland.closure + 0.4 * p.affinity.inertia for p in peoples]),
        ("corporate_clans", [p.built.corporate_kin + p.livelihood.share("herds") for p in peoples]),
        (
            "devout_clergy",
            [p.faith.holdings * 10.0 + (0.6 if p.faith.jealous else 0.0) for p in peoples],
        ),
        (
            "arcane_tradition",
            [float(len(p.active_crafts)) + (0.5 if p.magic.pervasive else 0.0) for p in peoples],
        ),
        ("grain_granaries", [p.livelihood.share("grain") + p.livelihood.storage for p in peoples]),
        ("ore_forges", [p.livelihood.share("mining") + p.land.metal for p in peoples]),
    ]
    z_table: dict[str, np.ndarray] = {}
    for label, vals in metrics:
        arr = np.asarray(vals, dtype=np.float64)
        std = float(np.std(arr))
        z_table[label] = (arr - float(np.mean(arr))) / std if std > EPS else np.zeros_like(arr)

    hooks: dict[UUID, tuple[str, ...]] = {}
    for idx, person in enumerate(peoples):
        scored = sorted(
            ((float(z_table[label][idx]), label) for label, _ in metrics),
            key=lambda item: (-item[0], item[1]),
        )
        picked = [label for z, label in scored if z >= HOOK_Z_MIN][:HOOK_COUNT]
        if not picked:
            picked = [scored[0][1]]
        craft_key = person.pervasive_craft_key
        if craft_key is not None and len(picked) < HOOK_COUNT:
            picked.append(f"{craft_key}_craft")
        hooks[person.id] = tuple(dict.fromkeys(picked))[:HOOK_COUNT]
    return hooks
