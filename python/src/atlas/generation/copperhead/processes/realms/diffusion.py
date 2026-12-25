"""Pass 3b: Historical faith diffusion, confessional pluralism and imperial cultural strata."""

from collections import defaultdict
from dataclasses import dataclass
from math import log1p
from uuid import UUID

from atlas.generation.copperhead.catalogues.realms import PolityForm
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.cultures.traits import (
    Admission,
    ClergyOrder,
    Faith,
    FaithPosture,
)
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.subjects import Subject

from .trade import TradeResult
from .travel import TravelNetwork

DIFFUSION_ROUNDS = 3
MIN_DEMO_SHARE = 0.02
STEP_FLOOR_SHARE = 0.01
RURAL_CONSOLIDATION_CAP = 0.48
SANCTUARY_ANCHOR_MIN = 0.45
IMPERIAL_ADMIN_MIN_TOWNS = 3
CORRIDOR_TOP_K = 3
HEGEMON_COUNTER_SHARE = 0.38


@dataclass(frozen=True)
class RealmSpan:
    """Compact summary of a realm's seats, form and rural countryside for diffusion."""

    capital_idx: int
    member_indices: tuple[int, ...]
    form: PolityForm
    rural_population: int


@dataclass(frozen=True)
class DiffusedDemographics:
    """Post-history settlement and realm cultural & faith distributions."""

    settlement_cultures: tuple[tuple[tuple[UUID, float], ...], ...]
    settlement_faiths: tuple[tuple[tuple[UUID, float], ...], ...]
    realm_cultures: tuple[tuple[tuple[UUID, float], ...], ...]
    realm_faiths: tuple[tuple[tuple[UUID, float], ...], ...]


class _HistoricalDiffusion:
    """Propagates faiths, diaspora minorities and imperial elites across the way graph."""

    def __init__(
        self,
        resolved: tuple[Subject[Settlement], ...],
        cultures: Cultures,
        travel: TravelNetwork,
        trade: TradeResult,
        spans: tuple[RealmSpan, ...],
    ) -> None:
        self._resolved = resolved
        self._faiths: dict[UUID, Faith] = {f.id: f for f in cultures.faiths}
        self._spans = spans
        self._owner_of: dict[int, int] = {
            m: r_idx for r_idx, span in enumerate(spans) for m in span.member_indices
        }
        self._adj = _corridor_graph(resolved, travel, trade)

    def run(self) -> DiffusedDemographics:
        """Simulate 3 historical rounds of cross-border faith spread & cultural osmosis."""
        if not self._resolved:
            return DiffusedDemographics((), (), (), ())
        f_dist = [dict(s.domain.faith_shares) for s in self._resolved]
        c_dist = [dict(s.domain.culture_shares) for s in self._resolved]

        state_faith = [
            self._resolved[span.capital_idx].domain.primary_faith for span in self._spans
        ]
        state_cult = [
            self._resolved[span.capital_idx].domain.primary_culture for span in self._spans
        ]

        for _ in range(DIFFUSION_ROUNDS):
            f_dist = self._step_faiths(f_dist, state_faith)
            c_dist = self._step_cultures(c_dist, state_cult)

        set_c = tuple(_normalize(d, limit=7) for d in c_dist)
        set_f = tuple(_normalize(d, limit=5) for d in f_dist)

        realm_c: list[tuple[tuple[UUID, float], ...]] = []
        realm_f: list[tuple[tuple[UUID, float], ...]] = []
        for r_idx, span in enumerate(self._spans):
            rc, rf = self._aggregate_realm(span, set_c, set_f, state_faith[r_idx])
            realm_c.append(rc)
            realm_f.append(rf)

        return DiffusedDemographics(
            settlement_cultures=set_c,
            settlement_faiths=set_f,
            realm_cultures=tuple(realm_c),
            realm_faiths=tuple(realm_f),
        )

    def _step_faiths(
        self,
        current: list[dict[UUID, float]],
        state_faith: list[UUID | None],
    ) -> list[dict[UUID, float]]:
        adherent_pop = self._world_adherent_pop(current)
        world_pop = max(1.0, sum(adherent_pop.values()))
        return [
            self._update_site_faith(idx, shares, current, state_faith, (adherent_pop, world_pop))
            for idx, shares in enumerate(current)
        ]

    def _world_adherent_pop(self, current: list[dict[UUID, float]]) -> dict[UUID, float]:
        totals: dict[UUID, float] = defaultdict(float)
        for idx, shares in enumerate(current):
            pop = float(self._resolved[idx].domain.population)
            for fid, sh in shares.items():
                totals[fid] += pop * sh
        return totals

    def _update_site_faith(
        self,
        idx: int,
        shares: dict[UUID, float],
        current: list[dict[UUID, float]],
        state_faith: list[UUID | None],
        world_scale: tuple[dict[UUID, float], float],
    ) -> dict[UUID, float]:
        adherent_pop, world_pop = world_scale
        st = self._resolved[idx].domain
        updated = dict(shares)
        own_realm = self._owner_of.get(idx)

        if own_realm is not None:
            patron = state_faith[own_realm]
            if patron is not None:
                span = self._spans[own_realm]
                updated[patron] = updated.get(patron, 0.0) + _state_faith_pull(
                    self._faiths.get(patron),
                    span.form,
                    len(span.member_indices),
                    isolationist=st.isolationist,
                )

        if not st.isolationist:
            sanct_resist = 1.0 - 0.55 * st.supports.sanctuary
            self._apply_corridor_faiths(
                idx, own_realm, updated, current, (adherent_pop, world_pop, sanct_resist)
            )

        self._balance_local_faiths(updated, st.supports.sanctuary, adherent_pop, world_pop)
        tot = sum(updated.values()) or 1.0
        return {k: v / tot for k, v in updated.items() if v / tot >= STEP_FLOOR_SHARE}

    def _apply_corridor_faiths(
        self,
        idx: int,
        own_realm: int | None,
        updated: dict[UUID, float],
        current: list[dict[UUID, float]],
        scale_ctx: tuple[dict[UUID, float], float, float],
    ) -> None:
        """Diffuse top-K faiths along trade/sea corridors so minority confessions travel too."""
        adherent_pop, world_pop, sanct_resist = scale_ctx
        for nb_idx, conductance in self._adj.get(idx, ()):
            nb_shares = current[nb_idx]
            if not nb_shares:
                continue
            same_realm = own_realm is not None and self._owner_of.get(nb_idx) == own_realm
            border_mult = 1.20 if same_realm else 0.96
            top_nb = sorted(nb_shares.items(), key=lambda kv: (-kv[1], str(kv[0])))[:CORRIDOR_TOP_K]
            for fid, f_sh in top_nb:
                drive = _faith_corridor_drive(self._faiths.get(fid))
                if drive <= 0.0:
                    continue
                # Gently damp over-dominant global hegemon faiths to prevent 2-continent monoliths.
                world_sh = adherent_pop[fid] / world_pop
                hegemon_damp = (
                    1.0
                    if world_sh <= HEGEMON_COUNTER_SHARE
                    else max(0.38, 1.0 - 1.45 * (world_sh - HEGEMON_COUNTER_SHARE))
                )
                inflow = (
                    0.13 * drive * conductance * border_mult * hegemon_damp * sanct_resist * f_sh
                )
                updated[fid] = updated.get(fid, 0.0) + inflow

    def _balance_local_faiths(
        self,
        updated: dict[UUID, float],
        sanctuary: float,
        adherent_pop: dict[UUID, float],
        world_pop: float,
    ) -> None:
        if not updated:
            return
        lead_id, lead_val = max(updated.items(), key=lambda kv: kv[1])
        lead_faith = self._faiths.get(lead_id)
        if lead_faith is None:
            return
        world_sh = adherent_pop.get(lead_id, 0.0) / world_pop
        if (
            lead_faith.posture in (FaithPosture.ORTHODOX, FaithPosture.MILITANT)
            and world_sh < HEGEMON_COUNTER_SHARE
        ):
            updated[lead_id] = lead_val * 1.05
        elif (
            lead_faith.admission in (Admission.LOCAL, Admission.BIRTH)
            and sanctuary >= SANCTUARY_ANCHOR_MIN
        ):
            updated[lead_id] = lead_val * 1.24

    def _step_cultures(
        self,
        current: list[dict[UUID, float]],
        state_cult: list[UUID | None],
    ) -> list[dict[UUID, float]]:
        """Imperial administration & busy ports diffuse top-K merchant quarters across trade links."""
        next_dist: list[dict[UUID, float]] = []
        for idx, shares in enumerate(current):
            st = self._resolved[idx].domain
            updated = dict(shares)
            if st.isolationist:
                next_dist.append(updated)
                continue
            own_realm = self._owner_of.get(idx)
            if own_realm is not None:
                imp_cult = state_cult[own_realm]
                span = self._spans[own_realm]
                if (
                    imp_cult is not None
                    and idx != span.capital_idx
                    and len(span.member_indices) >= IMPERIAL_ADMIN_MIN_TOWNS
                ):
                    admin_pull = (
                        0.050 if span.form is PolityForm.IMPERIAL_BUREAUCRACY else 0.022
                    ) * min(1.8, log1p(len(span.member_indices)) / log1p(4.0))
                    updated[imp_cult] = updated.get(imp_cult, 0.0) + admin_pull
            if st.is_port(0.42) and st.urban_capable:
                for nb_idx, conductance in self._adj.get(idx, ()):
                    nb_shares = current[nb_idx]
                    if not nb_shares:
                        continue
                    top_nb = sorted(nb_shares.items(), key=lambda kv: (-kv[1], str(kv[0])))[
                        :CORRIDOR_TOP_K
                    ]
                    for cid, c_sh in top_nb:
                        updated[cid] = updated.get(cid, 0.0) + 0.032 * conductance * c_sh
            tot = sum(updated.values()) or 1.0
            next_dist.append(
                {k: v / tot for k, v in updated.items() if v / tot >= STEP_FLOOR_SHARE}
            )
        return next_dist

    def _aggregate_realm(
        self,
        span: RealmSpan,
        set_c: tuple[tuple[tuple[UUID, float], ...], ...],
        set_f: tuple[tuple[tuple[UUID, float], ...], ...],
        patron_faith: UUID | None,
    ) -> tuple[tuple[tuple[UUID, float], ...], tuple[tuple[UUID, float], ...]]:
        c_totals: dict[UUID, float] = defaultdict(float)
        f_totals: dict[UUID, float] = defaultdict(float)
        urban_sum = max(
            1.0, float(sum(self._resolved[i].domain.population for i in span.member_indices))
        )
        rural_pop = span.rural_population
        raw_rural = float(rural_pop) / (urban_sum + float(rural_pop)) if rural_pop > 0 else 0.0
        rural_share = min(RURAL_CONSOLIDATION_CAP, raw_rural)

        for i in span.member_indices:
            u_wt = max(100.0, float(self._resolved[i].domain.population))
            r_wt = (rural_share * u_wt) / max(0.15, 1.0 - rural_share)
            for cid, sh in set_c[i]:
                c_totals[cid] += u_wt * sh
            if set_c[i] and r_wt > 0.0:
                top_c = set_c[i][:3]
                cn = sum(sh**1.25 for _, sh in top_c) or 1.0
                for cid, sh in top_c:
                    c_totals[cid] += r_wt * ((sh**1.25) / cn)
            for fid, sh in set_f[i]:
                f_totals[fid] += u_wt * sh
            if set_f[i] and r_wt > 0.0:
                top_f = set_f[i][:3]
                fn = sum(sh**1.15 for _, sh in top_f) or 1.0
                for fid, sh in top_f:
                    f_totals[fid] += r_wt * 0.92 * ((sh**1.15) / fn)
                if patron_faith is not None:
                    f_totals[patron_faith] += r_wt * 0.08

        return _normalize(c_totals, limit=8), _normalize(f_totals, limit=6)


def diffuse_realm_demographics(
    resolved: tuple[Subject[Settlement], ...],
    cultures: Cultures,
    travel: TravelNetwork,
    trade: TradeResult,
    spans: tuple[RealmSpan, ...],
) -> DiffusedDemographics:
    """Run Pass 3b historical faith diffusion and imperial cultural strata over realized realms."""
    if not resolved or not spans:
        return DiffusedDemographics((), (), (), ())
    return _HistoricalDiffusion(resolved, cultures, travel, trade, spans).run()


def _corridor_graph(
    resolved: tuple[Subject[Settlement], ...],
    travel: TravelNetwork,
    trade: TradeResult,
) -> dict[int, tuple[tuple[int, float], ...]]:
    id_to_idx = {s.id: idx for idx, s in enumerate(resolved)}
    adj: dict[int, list[tuple[int, float]]] = defaultdict(list)
    for corr, flow in zip(travel.corridors, trade.corridor_flows, strict=True):
        a = id_to_idx.get(corr.first)
        b = id_to_idx.get(corr.second)
        if a is None or b is None:
            continue
        days = max(1.0, min(corr.forward_days, corr.return_days))
        conductance = (0.35 + 0.65 * flow.traffic) / (1.0 + 0.14 * days)
        adj[a].append((b, conductance))
        adj[b].append((a, conductance))
    return {k: tuple(v) for k, v in adj.items()}


def _state_faith_pull(
    faith: Faith | None,
    form: PolityForm,
    member_count: int,
    *,
    isolationist: bool,
) -> float:
    if isolationist or faith is None:
        return 0.0
    # Tolerant multi-ethnic empires & merchant leagues govern confessional millets rather than forcing uniformity.
    form_mult = {
        PolityForm.THEOCRATIC_DOMAIN: 0.22,
        PolityForm.IMPERIAL_BUREAUCRACY: 0.04,
        PolityForm.FEUDAL_KINGDOM: 0.05,
        PolityForm.FRONTIER_MARCH: 0.06,
        PolityForm.STEPPE_CONFEDERACY: 0.02,
        PolityForm.MERCHANT_LEAGUE: 0.02,
        PolityForm.CITY_STATE: 0.04,
    }.get(form, 0.04)
    posture_mult = {
        FaithPosture.MILITANT: 1.35,
        FaithPosture.ORTHODOX: 1.15,
        FaithPosture.TOLERANT: 0.68,
        FaithPosture.SYNCRETIC: 0.45,
    }.get(faith.posture, 0.80)
    order_mult = 1.15 if faith.order is ClergyOrder.HIERARCHY else 0.90
    scale_boost = 0.78 + 0.25 * min(2.0, log1p(member_count) / log1p(4.0))
    return form_mult * posture_mult * order_mult * scale_boost


def _faith_corridor_drive(faith: Faith | None) -> float:
    if faith is None:
        return 0.0
    if faith.admission is Admission.MISSIONARY:
        return 1.25 if faith.posture is FaithPosture.MILITANT else 1.08
    if faith.admission is Admission.OPEN:
        return 0.78 if faith.order is ClergyOrder.HIERARCHY else 0.60
    return 0.16


def _normalize(totals: dict[UUID, float], *, limit: int) -> tuple[tuple[UUID, float], ...]:
    s = sum(max(0.0, v) for v in totals.values())
    if s <= 0.0:
        return ()
    ranked = sorted(totals.items(), key=lambda kv: (-kv[1], str(kv[0])))[:limit]
    kept = [(k, v / s) for i, (k, v) in enumerate(ranked) if i == 0 or (v / s) >= MIN_DEMO_SHARE]
    kt = sum(v for _, v in kept) or 1.0
    return tuple((k, round(v / kt, 4)) for k, v in kept)
