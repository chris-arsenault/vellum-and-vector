"""DAG Affinity shaping and anisotropic graph-Laplacian memetic diffusion.

Step 7 (Affinity shaping) maps upstream institutional, military, mercantile, religious
and magical states into cultural habitat and resource preferences through multi-step
noise-enabled forks (e.g. high-control/war states favoring defensible highlands OR
sheltered maritime islands; merchant councils specializing in ports and trade resources).

Step 8 (Memetic diffusion) runs multi-substep anisotropic reaction-diffusion over the
weighted contact graph so techniques, openness, military habits and habitat adaptations
diffuse rapidly across open trade corridors while halting or polarizing at closed/hostile
frontiers.
"""

from dataclasses import dataclass, replace
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.arrays import key as make_key
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.products.cultures.people import People, Tie
from atlas.generation.copperhead.products.cultures.traits import (
    Affinity,
    Cause,
    ClergyOrder,
    Domain,
    Faith,
    Government,
    Relation,
)

from .chance import Luck, LuckSpec, preload_lucks

DIFFUSION_SUBSTEPS = 3
SUBSTEP_DT = 0.30
POLARIZE_RATE = 0.14
BORROW_THRESHOLD = 0.28
RES_BORROW_THRESHOLD = 0.36
TRADE_BROKER_MIN = 0.16
COUNCIL_OPEN_MIN = 0.38
DEFEND_FORT_MIN = 0.34
DEFEND_CLOSE_MIN = 0.42
DEFEND_MARK = 0.55
AFFINITY_RATE = 0.22
INERTIA_MIN = 0.60
INERTIA_MAX = 1.65
MAX_RESOURCES = 4
MIN_GRAPH_SIZE = 2
EPS = 1e-6
DONOR_MIN_WEIGHT = 0.04
MAX_CAUSES = 16
MAX_UNIT = 1.0
SEAFARING_SHORE_MIN = 0.20
SMELT_METAL_MIN = 0.15
GRAIN_SOIL_MIN = 0.25
IRRIG_RIVER_MIN = 0.20
HERD_PASTURE_MIN = 0.15
TUBER_WARM_C = 12.0

# Per-meme diffusivity: techniques/trade/riding diffuse faster than kinship/affinity/inertia.
MEME_DIFFUSIVITY = np.array([0.55, 0.22, 0.35, 0.55, 0.40, 0.18, 0.18, 0.14], dtype=np.float64)
POLAR_MASK = np.array([1.0, 0.7, 0.0, 0.0, 0.8, 0.0, 0.0, 0.0], dtype=np.float64)


@dataclass(frozen=True)
class _Targets:
    elev: float
    water: float
    inertia: float
    resources: tuple[str, ...]
    causes: tuple[Cause, ...]


@dataclass(frozen=True)
class _AffStep:
    person: People
    primary_faith: Faith
    era: int
    luck: Luck

    def targets(self) -> _Targets:
        aff = self.person.affinity
        land = self.person.land
        elev = 0.42 * land.broken + 0.58 * aff.elevation_bias
        water = 0.42 * max(land.shore, 0.7 * land.river) + 0.58 * aff.water_bias
        inertia = 0.90 + 0.40 * self.person.built.corporate_kin - 0.35 * self.person.trade.openness
        resources = list(aff.resources)
        causes: list[Cause] = []

        elev, water, inertia = self._regime_pull(elev, water, inertia, resources, causes)
        elev, water = self._defensibility(elev, water, resources, causes)
        water, inertia = self._mercantile(water, inertia, resources, causes)
        if self.primary_faith.order in (ClergyOrder.MONASTIC, ClergyOrder.ELDERS):
            inertia += 0.16
            elev = _clamp_unit(elev + 0.12)
        if self.person.active_crafts:
            inertia += 0.08
        return _Targets(
            elev, water, inertia, tuple(dict.fromkeys(resources))[:MAX_RESOURCES], tuple(causes)
        )

    def _regime_pull(
        self,
        elev: float,
        water: float,
        inertia: float,
        resources: list[str],
        causes: list[Cause],
    ) -> tuple[float, float, float]:
        p = self.person
        form = p.authority.form
        if form is Government.OFFICERS:
            _add_trade_resource(p, resources, self.luck)
            return _clamp_unit(elev - 0.14), _clamp_unit(water + 0.24), inertia - 0.22
        if form is Government.LORDS:
            resources.append("stone")
            return _clamp_unit(elev + 0.24), _clamp_unit(water - 0.12), inertia - 0.05
        if form is Government.CHIEFS:
            return _clamp_unit(elev + 0.06), _clamp_unit(water - 0.06), inertia + 0.10
        if p.trade.openness < COUNCIL_OPEN_MIN:
            return _clamp_unit(elev - 0.06), _clamp_unit(water - 0.14), inertia + 0.22
        causes.append(Cause(self.era, Domain.TRADE, "open_council_ports", "council_trade_corridor"))
        return _clamp_unit(elev - 0.16), _clamp_unit(water + 0.26), inertia - 0.16

    def _defensibility(
        self,
        elev: float,
        water: float,
        resources: list[str],
        causes: list[Cause],
    ) -> tuple[float, float]:
        p = self.person
        defensive = (
            p.war.fortification >= DEFEND_FORT_MIN
            or p.homeland.closure >= DEFEND_CLOSE_MIN
            or (p.authority.form is Government.LORDS and not p.authority.council_checked)
        )
        if not defensive:
            return elev, water
        lord_bias = 0.18 if p.authority.form is Government.LORDS else 0.0
        fork = (p.land.broken - p.land.shore) + lord_bias + self.luck.wave("aff.defend", scale=0.45)
        if fork >= 0.0:
            elev = _clamp_unit(elev + 0.34)
            water = _clamp_unit(water - 0.12)
            resources.append("stone")
            if p.affinity.elevation_bias < DEFEND_MARK <= elev:
                causes.append(
                    Cause(
                        self.era, Domain.HOMELAND, "highland_citadel_bias", "control_defensibility"
                    )
                )
            return elev, water
        water = _clamp_unit(water + 0.34)
        elev = _clamp_unit(elev - 0.10)
        resources.append("sea")
        if p.affinity.water_bias < DEFEND_MARK <= water:
            causes.append(
                Cause(self.era, Domain.HOMELAND, "maritime_redoubt_bias", "control_defensibility")
            )
        return elev, water

    def _mercantile(
        self,
        water: float,
        inertia: float,
        resources: list[str],
        causes: list[Cause],
    ) -> tuple[float, float]:
        p = self.person
        mercantile = (
            p.trade.broker_share >= TRADE_BROKER_MIN
            or p.trade.tolls
            or (p.authority.form is Government.COUNCIL and p.trade.openness >= COUNCIL_OPEN_MIN)
        )
        if not mercantile:
            return water, inertia
        had_trade_res = any(r in p.affinity.resources for r in ("metal", "salt", "timber"))
        _add_trade_resource(p, resources, self.luck)
        if not had_trade_res and any(r in resources for r in ("metal", "salt", "timber")):
            causes.append(
                Cause(
                    self.era, Domain.TRADE, "mercantile_resource_focus", "broker_or_council_trade"
                )
            )
        return _clamp_unit(water + 0.20), inertia - 0.18


@dataclass(frozen=True)
class _DiffGraph:
    ids: list[UUID]
    peoples: dict[UUID, People]
    cond: Field
    era: int
    seed: int

    def era_noise(self, substeps: int, cols: int) -> Field:
        """Batch all 3-octave diffusion noise draws for an era in ONE keyed(...) FFI call."""
        era_bucket = self.era // 3
        keys: list[int] = []
        for substep in range(substeps):
            for uid in self.ids:
                scope = f"diff.{uid}.{substep}"
                root = str(self.peoples[uid].root)
                for k in range(cols):
                    label = f"m{k}"
                    keys.append(make_key(self.seed, f"cultures.anc/{root}/{label}"))
                    keys.append(make_key(self.seed, f"cultures.br/{scope}/{label}"))
                    keys.append(make_key(self.seed, f"cultures.era/{era_bucket}/{scope}/{label}"))
        drawn = keyed(0, "cultures.wave", keys, 1).reshape(substeps, len(self.ids), cols, 3)
        signed = 2.0 * drawn - 1.0
        return 0.02 * (0.45 * signed[..., 0] + 0.35 * signed[..., 1] + 0.20 * signed[..., 2])

    def apply(self, memes: Field) -> dict[UUID, People]:
        all_techs = sorted({t for p in self.peoples.values() for t in p.livelihood.techniques})
        all_res = sorted({r for p in self.peoples.values() for r in p.affinity.resources})
        borrow_waves = (*(f"bt.{t}" for t in all_techs), *(f"br.{r}" for r in all_res))
        lucks = preload_lucks(
            self.seed,
            self.era,
            [
                LuckSpec(
                    scope=f"borrow.{uid}",
                    root=str(self.peoples[uid].root),
                    wave_keys=borrow_waves,
                )
                for uid in self.ids
            ],
        )
        updated: dict[UUID, People] = {}
        for i, uid in enumerate(self.ids):
            person = self.peoples[uid]
            row = memes[i]
            luck = lucks[f"borrow.{uid}"]
            borrowed_tech, borrowed_res, b_causes = self._borrow(person, self.cond[i], luck)
            next_live = replace(
                person.livelihood, techniques=person.livelihood.techniques | borrowed_tech
            )
            next_aff = replace(
                person.affinity,
                water_bias=float(row[5]),
                elevation_bias=float(row[6]),
                inertia=max(INERTIA_MIN, min(INERTIA_MAX, INERTIA_MIN + float(row[7]))),
                resources=tuple(dict.fromkeys((*person.affinity.resources, *borrowed_res)))[
                    :MAX_RESOURCES
                ],
            )
            updated[uid] = replace(
                person,
                livelihood=next_live,
                affinity=next_aff,
                trade=replace(person.trade, openness=float(row[0])),
                built=replace(person.built, corporate_kin=float(row[1])),
                authority=replace(person.authority, inequality=float(row[2])),
                war=replace(person.war, riding=float(row[3]), fortification=float(row[4])),
                causes=(*person.causes, *b_causes)[-MAX_CAUSES:],
            )
        return updated

    def _borrow(
        self,
        person: People,
        weights: Field,
        luck: Luck,
    ) -> tuple[frozenset[str], tuple[str, ...], tuple[Cause, ...]]:
        total = float(weights.sum())
        if total <= EPS:
            return frozenset(), (), ()
        tech_scores: dict[str, float] = {}
        res_scores: dict[str, float] = {}
        scale = MAX_UNIT + total
        for j, uid in enumerate(self.ids):
            w = float(weights[j]) / scale
            if w <= DONOR_MIN_WEIGHT:
                continue
            donor = self.peoples[uid]
            for tech in donor.livelihood.techniques - person.livelihood.techniques:
                if _can_adopt_tech(person, tech):
                    tech_scores[tech] = tech_scores.get(tech, 0.0) + w
            for res in donor.affinity.resources:
                if res not in person.affinity.resources:
                    res_scores[res] = res_scores.get(res, 0.0) + w
        gained_tech, causes = _pick_borrowed_tech(tech_scores, self.era, luck)
        return gained_tech, _pick_borrowed_res(res_scores, luck), causes


def shape_affinity(
    person: People,
    primary_faith: Faith,
    era: int,
    luck: Luck,
) -> tuple[Affinity, tuple[Cause, ...]]:
    """Multi-step noise-enabled DAG step mapping authority, war, trade and faith -> Affinity."""
    aff = person.affinity
    land = person.land
    targets = _AffStep(person, primary_faith, era, luck).targets()

    step = AFFINITY_RATE / max(0.65, aff.inertia)
    keep = MAX_UNIT - step
    next_elev = _clamp_unit(
        keep * aff.elevation_bias + step * targets.elev + luck.wave("aff.el", scale=0.06)
    )
    next_water = _clamp_unit(
        keep * aff.water_bias + step * targets.water + luck.wave("aff.wa", scale=0.06)
    )
    next_warmth = keep * aff.warmth_c + step * land.weather.warmth_c + luck.wave("aff.t", scale=1.2)
    next_aridity = _clamp_unit(
        keep * aff.aridity + step * land.aridity + luck.wave("aff.ar", scale=0.05)
    )
    next_inertia = max(INERTIA_MIN, min(INERTIA_MAX, keep * aff.inertia + step * targets.inertia))

    return (
        Affinity(
            warmth_c=next_warmth,
            tolerance_c=aff.tolerance_c,
            aridity=next_aridity,
            water_bias=next_water,
            elevation_bias=next_elev,
            resources=targets.resources,
            inertia=next_inertia,
        ),
        targets.causes,
    )


def diffuse_memes(
    peoples: dict[UUID, People],
    ties: tuple[Tie, ...],
    era: int,
    seed: int,
) -> dict[UUID, People]:
    """Multi-substep anisotropic reaction-diffusion of memes and techniques over the contact graph."""
    ids = sorted(peoples.keys())
    if len(ids) < MIN_GRAPH_SIZE or not ties:
        return peoples

    idx_of = {uid: i for i, uid in enumerate(ids)}
    cond, repel = _conductance_matrices(ids, idx_of, peoples, ties)
    graph = _DiffGraph(ids, peoples, cond, era, seed)
    memes = np.array([_pack_memes(peoples[uid]) for uid in ids], dtype=np.float64)
    inertia = np.array([peoples[uid].affinity.inertia for uid in ids], dtype=np.float64)[:, None]

    noise_cube = graph.era_noise(DIFFUSION_SUBSTEPS, memes.shape[1])
    for substep in range(DIFFUSION_SUBSTEPS):
        row_sum = cond.sum(axis=1, keepdims=True)
        laplacian_flux = (cond @ memes - row_sum * memes) / (MAX_UNIT + row_sum)
        repel_sum = repel.sum(axis=1, keepdims=True)
        polarize_flux = (repel_sum * memes - repel @ memes) / (MAX_UNIT + repel_sum)
        noise = noise_cube[substep]
        delta = (SUBSTEP_DT / inertia) * (
            laplacian_flux * MEME_DIFFUSIVITY + POLARIZE_RATE * polarize_flux * POLAR_MASK
        )
        memes = np.clip(memes + delta + noise, 0.0, MAX_UNIT)

    return graph.apply(memes)


def _conductance_matrices(
    ids: list[UUID],
    idx_of: dict[UUID, int],
    peoples: dict[UUID, People],
    ties: tuple[Tie, ...],
) -> tuple[Field, Field]:
    n = len(ids)
    cond = np.zeros((n, n), dtype=np.float64)
    repel = np.zeros((n, n), dtype=np.float64)
    for tie in ties:
        if tie.first not in idx_of or tie.second not in idx_of:
            continue
        i, j = idx_of[tie.first], idx_of[tie.second]
        pi, pj = peoples[tie.first], peoples[tie.second]
        cond[i, j], repel[i, j] = _edge_conductance(pi, pj, tie.strength)
        cond[j, i], repel[j, i] = _edge_conductance(pj, pi, tie.strength)
    return cond, repel


def _edge_conductance(receiver: People, donor: People, tie_strength: float) -> tuple[float, float]:
    link = receiver.trade.link(donor.id)
    trade = link.trade if link else 0.0
    marriage = link.marriage if link else 0.0
    hostility = link.hostility if link else 0.0
    same_faith = 0.25 if receiver.faith.primary == donor.faith.primary else 0.0
    prestige = 0.70 + 0.25 * donor.authority.levels + 0.35 * donor.trade.openness
    barrier = (MAX_UNIT - 0.85 * receiver.homeland.closure) * (MAX_UNIT - 0.85 * hostility)
    flow = tie_strength * (0.15 + trade + marriage + same_faith) * prestige * max(0.0, barrier)
    rep = tie_strength * hostility if link is not None and link.relation is Relation.WAR else 0.0
    return max(0.0, flow), rep


def _pack_memes(person: People) -> tuple[float, ...]:
    return (
        person.trade.openness,
        person.built.corporate_kin,
        person.authority.inequality,
        person.war.riding,
        person.war.fortification,
        person.affinity.water_bias,
        person.affinity.elevation_bias,
        max(0.0, min(MAX_UNIT, person.affinity.inertia - INERTIA_MIN)),
    )


def _pick_borrowed_tech(
    tech_scores: dict[str, float],
    era: int,
    luck: Luck,
) -> tuple[frozenset[str], tuple[Cause, ...]]:
    for tech, score in sorted(tech_scores.items()):
        if score + luck.wave(f"bt.{tech}", scale=0.12) >= BORROW_THRESHOLD:
            return frozenset({tech}), (
                Cause(era, Domain.LIVELIHOOD, f"borrowed_{tech}", "memetic_diffusion"),
            )
    return frozenset(), ()


def _pick_borrowed_res(res_scores: dict[str, float], luck: Luck) -> tuple[str, ...]:
    for res, score in sorted(res_scores.items()):
        if score + luck.wave(f"br.{res}", scale=0.12) >= RES_BORROW_THRESHOLD:
            return (res,)
    return ()


def _add_trade_resource(person: People, resources: list[str], luck: Luck) -> None:
    land = person.land
    candidates: list[tuple[str, float]] = [
        ("metal", land.metal + 0.25 * person.livelihood.share("mining")),
        ("salt", land.shore * land.aridity + 0.15),
        ("timber", land.wooded),
        ("stone", land.stone),
        ("sea", land.shore + 0.20 * person.livelihood.share("fishing")),
    ]
    best = max(candidates, key=lambda item: item[1] + luck.wave(f"tr.{item[0]}", scale=0.12))[0]
    if best not in resources:
        resources.append(best)


def _can_adopt_tech(person: People, tech: str) -> bool:
    """Prevent terrain-impossible technique borrowing (e.g. landlocked seafaring)."""
    land = person.land
    rules: dict[str, bool] = {
        "seafaring": land.shore >= SEAFARING_SHORE_MIN,
        "smelting": land.metal >= SMELT_METAL_MIN,
        "plow_grain": land.ground.fertility >= GRAIN_SOIL_MIN and land.growing >= GRAIN_SOIL_MIN,
        "irrigation": land.river >= IRRIG_RIVER_MIN or land.watered >= GRAIN_SOIL_MIN,
        "husbandry": land.pasture >= HERD_PASTURE_MIN,
        "tuber_plots": land.weather.warmth_c >= TUBER_WARM_C and land.watered >= GRAIN_SOIL_MIN,
    }
    return rules.get(tech, True)


def _clamp_unit(value: float) -> float:
    return max(0.0, min(MAX_UNIT, value))
