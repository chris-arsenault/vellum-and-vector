"""Pass 3: 5-era Turchin historical realm dynamics, institutional physics & geomorphic borders."""

from collections import defaultdict
from collections.abc import Mapping
from dataclasses import dataclass
from math import exp, log1p
from uuid import UUID

import atlas_native
import numpy as np
from scipy import ndimage as ndi
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues.realms import (
    POLITY_BY_KEY,
    PolityConditions,
    PolityForm,
    PolitySpec,
    RealmsControls,
    classify_polity,
)
from atlas.generation.copperhead.chance import fields, keyed
from atlas.generation.copperhead.products.cultures.people import Cultures, Placed
from atlas.generation.copperhead.products.cultures.traits import Government, Relation
from atlas.generation.copperhead.products.realms import Realm, TradeLedger
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.subjects import Subject

from .borders import RealmSeedProfile, realm_seed_profile, synthesize_territory_borders
from .diffusion import DiffusedDemographics, RealmSpan, diffuse_realm_demographics
from .ground import METRES_PER_KM, RealmGround
from .trade import TradeResult
from .travel import TravelNetwork

HISTORY_ERAS = 5
BASE_REACH_DAYS = 4.6
CONTESTED_MARGIN = 0.20
MIN_CONTEST_PAIR = 2
CULTURE_QUARTER_MIN = 0.15
MARITIME_CORRIDOR_MIN = 0.42
MULTI_PROVINCE_MIN = 5
DIPLOMACY_THRESHOLD = 0.55
MAX_NAME_RETRIES = 10
AUTONOMY_GATE = 1.92
MAGIC_SEAT_MIN = 0.56
SANCTUARY_SEAT_MIN = 0.74
MIN_ROAD_COEVOLVE_TOWNS = 2
OVERSEAS_BASE_DRAG = 1.72
SECESSION_MIN_MEMBERS = 4
SECESSION_WAVE_MAX = 0.12
RURAL_DENSITY_SCALE = 0.42
CONQUEST_OVERMATCH = 1.20
MIN_CONQUEST_ERA = 1
PRESSURE_POWER_EXP = 0.54
HAZARD_SEARCH_KM = 220.0


@dataclass(frozen=True)
class RealmDraft:
    """Immutable snapshot of a surviving polity after 5-era historical dynamics."""

    id: UUID
    name: str
    form: PolityForm
    capital_idx: int
    capital_id: UUID
    member_indices: tuple[int, ...]
    contested_indices: tuple[int, ...]
    reach_days: float
    wealth: float
    maritime_share: float
    pinned: bool
    causes: tuple[str, ...]


@dataclass(frozen=True)
class RealmAssignment:
    """Pass 3 output: surviving sovereign drafts, settlement ownership map and unclaimed towns."""

    drafts: tuple[RealmDraft, ...]
    owner_by_idx: tuple[int | None, ...]
    unclaimed_indices: tuple[int, ...]
    imperial_wave: Field


@dataclass(frozen=True)
class RealmInputs:
    """Shared domain inputs for realm formation and geomorphic border synthesis."""

    ground: RealmGround
    settlements: Settlements
    cultures: Cultures
    travel: TravelNetwork
    trade: TradeResult
    controls: RealmsControls

    @property
    def resolved_settlements(self) -> tuple[Subject[Settlement], ...]:
        return tuple(self.settlements.places.resolved)


@dataclass(frozen=True)
class FinalizedRealms:
    """Finished immutable realms, geomorphic borders and post-history city demographics."""

    realms: tuple[tuple[Realm, BaseGeometry, bool], ...]
    local_cultures: tuple[tuple[UUID, tuple[tuple[UUID, float], ...]], ...]
    local_faiths: tuple[tuple[UUID, tuple[tuple[UUID, float], ...]], ...]


@dataclass(frozen=True)
class _ActiveSeat:
    capital_idx: int
    pin_index: int | None
    pin_form: PolityForm | None
    pin_name: str
    born_era: int
    origin_tag: str


class _DynastySimulator:
    """5-era Turchin logistical expansion wiring PolitySpec physics directly into history."""

    def __init__(
        self,
        inputs: RealmInputs,
        pair_days: Field,
        road_boosts: Mapping[UUID, float],
        seed: int,
    ) -> None:
        self._ground = inputs.ground
        self._controls = inputs.controls
        self._travel = inputs.travel
        self._resolved = inputs.resolved_settlements
        self._roster = {item.id: item for item in inputs.cultures.roster}
        self._prosperity = dict(inputs.trade.prosperity_by_id)
        self._ledgers = {lg.settlement_id: lg for lg in inputs.trade.ledgers}
        self._pair_days = pair_days
        self._road_boosts = road_boosts
        self._land_ids = _landmass_ids(inputs, self._resolved)
        self._era_waves = _sample_era_waves(self._ground, self._resolved, seed)
        self._rolls = (
            keyed(0, "realms.seats", [key(s.id, "seat") for s in self._resolved], 1).ravel()
            if self._resolved
            else np.zeros(0, dtype=np.float64)
        )
        self._seed = seed

    def run(self) -> RealmAssignment:
        """Execute 5 historical eras with active PolitySpec physics, conquest and secession."""
        n = len(self._resolved)
        seats = self._found_initial_seats()
        owner: list[int | None] = [None] * n
        contested: list[bool] = [False] * n
        unclaimed: list[int] = []
        road_bonus = np.ones(n, dtype=np.float64)
        realm_mass = np.zeros(n, dtype=np.float64)
        seat_specs = [self._seat_spec(s, (s.capital_idx,)) for s in seats]

        for era in range(HISTORY_ERAS):
            spec_by_cap = {seat.capital_idx: seat_specs[i] for i, seat in enumerate(seats)}
            scores, reaches = self._era_strengths(era, road_bonus, realm_mass, spec_by_cap)
            owner, contested, unclaimed = self._project(seats, seat_specs, scores, reaches)
            next_mass = np.zeros(n, dtype=np.float64)
            next_specs: list[PolitySpec] = []
            for r_idx, seat in enumerate(seats):
                members = tuple(i for i, o in enumerate(owner) if o == r_idx)
                next_specs.append(self._seat_spec(seat, members or (seat.capital_idx,)))
                if not members:
                    continue
                wealth = sum(self._prosperity.get(self._resolved[i].id, 0.5) for i in members)
                pop_tot = sum(self._resolved[i].domain.population for i in members)
                next_mass[seat.capital_idx] = (pop_tot / 42_000.0) ** 0.52 + 0.35 * log1p(wealth)
                if len(members) >= MIN_ROAD_COEVOLVE_TOWNS:
                    gain = 1.0 + 0.062 * log1p(wealth) * next_specs[-1].road_investment
                    road_bonus[seat.capital_idx] = min(
                        1.38, road_bonus[seat.capital_idx] * min(1.18, gain)
                    )
            realm_mass = next_mass
            seat_specs = next_specs
            if MIN_CONQUEST_ERA <= era < HISTORY_ERAS - 1:
                seats = self._conquests_and_secessions(
                    seats, seat_specs, owner, (scores, reaches), era
                )
                seat_specs = [self._seat_spec(s, (s.capital_idx,)) for s in seats]

        spec_by_cap = {seat.capital_idx: seat_specs[i] for i, seat in enumerate(seats)}
        final_scores, final_reaches = self._era_strengths(
            HISTORY_ERAS - 1, road_bonus, realm_mass, spec_by_cap
        )
        owner, contested, unclaimed = self._project(seats, seat_specs, final_scores, final_reaches)
        drafts, remapped_owner = self._assemble_drafts(seats, owner, contested, final_reaches)
        named = _name_realms(drafts, self._resolved, self._roster, self._seed)
        return RealmAssignment(
            drafts=named,
            owner_by_idx=tuple(remapped_owner),
            unclaimed_indices=tuple(unclaimed),
            imperial_wave=self._era_waves[-1],
        )

    def _seat_spec(self, seat: _ActiveSeat, members: tuple[int, ...]) -> PolitySpec:
        if seat.pin_form is not None:
            return POLITY_BY_KEY[seat.pin_form]
        m_share = _maritime_share(members, self._resolved, self._travel)
        form = _infer_polity_form(
            self._ground,
            self._resolved,
            self._roster,
            (members, seat.capital_idx, m_share, 0.25, 0.0),
            demographics=None,
        )
        return POLITY_BY_KEY[form]

    def _can_found_seat(
        self,
        idx: int,
        seats: list[_ActiveSeat],
        reaches: list[float],
    ) -> str | None:
        """Continuous sovereignty check allowing remote low-pop outposts to stay wild & unclaimed."""
        st = self._resolved[idx].domain
        if not seats:
            return "founded"
        rgrid = self._travel.grid
        r, c = divmod(self._travel.settlement_nodes[idx], rgrid.cols)
        magic_peak = max(
            float(rgrid.magic_fire[r, c]),
            float(rgrid.magic_greenwood[r, c]),
            float(rgrid.magic_aurora[r, c]),
            float(rgrid.magic_hallowed[r, c]),
        )
        min_ratio = self._min_distance_ratio(idx, seats, reaches)
        prosp = self._prosperity.get(st.id, 0.4)
        pop_drive = 0.46 * log1p(st.population / 5200.0)
        econ_drive = 0.24 * log1p(prosp)
        niche_drive = 0.42 * magic_peak + 0.46 * st.supports.sanctuary
        # Small non-urban remote outposts stay unclaimed wild settlements unless truly prominent.
        autonomy = (pop_drive + econ_drive + niche_drive) * min(1.55, 0.52 + 0.48 * min_ratio)
        eff_gate = AUTONOMY_GATE / (max(0.45, self._controls.fragmentation) ** 0.35)
        if autonomy < eff_gate:
            return None
        if magic_peak >= MAGIC_SEAT_MIN and not st.urban_capable:
            return "magic-seat"
        return "sanctuary-seat" if st.supports.sanctuary >= SANCTUARY_SEAT_MIN else "founded"

    def _min_distance_ratio(
        self,
        idx: int,
        seats: list[_ActiveSeat],
        reaches: list[float],
    ) -> float:
        ratios: list[float] = []
        for seat in seats:
            s_idx = seat.capital_idx
            d_from = float(self._pair_days[s_idx, idx])
            if np.isfinite(d_from):
                sea_drag = _overseas_drag(s_idx, idx, self._land_ids, self._resolved, 1.0)
                ratios.append((d_from * sea_drag) / max(2.0, reaches[s_idx]))
        return min(ratios) if ratios else 1.6

    def _found_initial_seats(self) -> list[_ActiveSeat]:
        n = len(self._resolved)
        scores, reaches = self._era_strengths(
            0, np.ones(n, dtype=np.float64), np.zeros(n, dtype=np.float64), {}
        )
        seats: list[_ActiveSeat] = []
        used: set[int] = set()

        pts = [(float(s.centre.x), float(s.centre.y)) for s in self._resolved]
        for p_i, pin in enumerate(self._controls.pins):
            nearest = min(
                range(len(pts)),
                key=lambda i: self._ground.wrapped_distance_km(pts[i], pin.point),
            )
            if nearest not in used:
                seats.append(_ActiveSeat(nearest, p_i, pin.form, pin.name, 0, "pinned"))
                used.add(nearest)

        order = sorted(range(n), key=lambda i: (-scores[i], str(self._resolved[i].id)))
        core_ratio = 0.62 / max(0.55, self._controls.fragmentation**0.35)
        for idx in order:
            if idx in used or self._is_within_reach(idx, seats, reaches, core_ratio):
                continue
            origin_tag = self._can_found_seat(idx, seats, reaches)
            if origin_tag is not None:
                seats.append(_ActiveSeat(idx, None, None, "", 0, origin_tag))
                used.add(idx)

        if not seats and order:
            seats.append(_ActiveSeat(order[0], None, None, "", 0, "founded"))
        return seats

    def _is_within_reach(
        self,
        idx: int,
        seats: list[_ActiveSeat],
        reaches: list[float],
        core_ratio: float,
    ) -> bool:
        iso = self._resolved[idx].domain.isolationist
        for seat in seats:
            s_idx = seat.capital_idx
            d_from = float(self._pair_days[s_idx, idx])
            if not np.isfinite(d_from):
                continue
            sea_drag = _overseas_drag(s_idx, idx, self._land_ids, self._resolved, 1.0)
            threshold = reaches[s_idx] * core_ratio * (0.55 if iso else 1.0)
            if d_from * sea_drag <= threshold:
                return True
        return False

    def _era_strengths(
        self,
        era: int,
        road_bonus: Field,
        realm_mass: Field,
        spec_by_cap: dict[int, PolitySpec],
    ) -> tuple[list[float], list[float]]:
        scores: list[float] = []
        reaches: list[float] = []
        reach_mult = max(0.35, self._controls.imperial_reach)
        frag_div = max(0.45, self._controls.fragmentation) ** 0.60
        wave = self._era_waves[era]

        for idx, subj in enumerate(self._resolved):
            st = subj.domain
            prosp = self._prosperity.get(st.id, 0.8)
            pop_term = log1p(st.population / 3500.0)
            dom = self._roster.get(st.primary_culture) if st.primary_culture is not None else None
            if dom is not None:
                auth = dom.people.authority
                war = dom.people.war
                emp_drive = (
                    1.22
                    if auth.form is Government.OFFICERS
                    else (1.06 if auth.form is Government.LORDS else 0.88)
                )
                inst_score = (
                    0.52 + 0.36 * auth.levels + 0.32 * war.frequency + 0.24 * war.riding
                ) * emp_drive
                auth_reach = (0.42 + 0.38 * auth.levels + 0.008 * auth.reach_km) * emp_drive
            else:
                inst_score, auth_reach = 0.88, 0.88

            # Smooth sublinear Zipf compounding + live PolitySpec.reach_bonus (zero dead fields).
            mass_val = float(realm_mass[idx])
            mass_power = 1.0 + 0.46 * (mass_val**0.50)
            mass_reach = 1.0 + 0.19 * (mass_val**0.42)
            spec = spec_by_cap.get(idx)
            form_reach = 0.40 + 0.60 * (spec.reach_bonus if spec is not None else 1.0)
            wave_boost = exp(0.60 * float(wave[idx]))
            jitter = 0.86 + 0.28 * float(self._rolls[idx])
            iso_pen = 0.52 if st.isolationist else 1.0
            ledger = self._ledgers.get(st.id)
            strat_n = len(ledger.strategic_resources) if ledger is not None else 0
            score = (
                (0.78 * pop_term + 1.05 * prosp + 0.42 * strat_n)
                * inst_score
                * mass_power
                * wave_boost
                * jitter
                * iso_pen
            )
            extra_road = self._road_boosts.get(st.id, 1.0) * float(road_bonus[idx])
            base_days = (
                BASE_REACH_DAYS
                * (0.44 + 0.42 * auth_reach)
                * (0.58 + 0.24 * log1p(prosp + pop_term))
                * mass_reach
                * form_reach
                * (wave_boost**0.36)
                * reach_mult
                * extra_road
                / frag_div
            )
            if st.isolationist:
                base_days *= 0.48
            scores.append(score)
            reaches.append(max(2.0, base_days))
        return scores, reaches

    def _project(
        self,
        seats: list[_ActiveSeat],
        seat_specs: list[PolitySpec],
        scores: list[float],
        reaches: list[float],
    ) -> tuple[list[int | None], list[bool], list[int]]:
        n = len(self._resolved)
        owner: list[int | None] = [None] * n
        contested: list[bool] = [False] * n
        unclaimed: list[int] = []
        seat_set = {seat.capital_idx: r_idx for r_idx, seat in enumerate(seats)}
        min_claim = 0.54 * max(0.6, self._controls.fragmentation**0.30)

        for idx, subj in enumerate(self._resolved):
            if idx in seat_set:
                owner[idx] = seat_set[idx]
                continue
            st = subj.domain
            prosp = self._prosperity.get(st.id, 0.5)
            ledger = self._ledgers.get(st.id)
            strat_n = len(ledger.strategic_resources) if ledger is not None else 0
            prize = 1.0 + 0.12 * log1p(prosp) + 0.10 * strat_n

            pressures: list[tuple[float, int]] = []
            for r_idx, seat in enumerate(seats):
                cap_idx = seat.capital_idx
                days = float(self._pair_days[cap_idx, idx])
                if not np.isfinite(days):
                    continue
                spec = seat_specs[r_idx]
                eff_reach = reaches[cap_idx] * prize
                cult_drag = _cultural_governance_drag(
                    self._resolved[cap_idx],
                    subj,
                    self._roster,
                    spec.multi_cultural_tolerance,
                )
                sea_drag = _overseas_drag(
                    cap_idx, idx, self._land_ids, self._resolved, spec.maritime_projection
                )
                eff_days = days * cult_drag * sea_drag
                if eff_days > eff_reach * 1.48:
                    continue
                pressure = (scores[cap_idx] ** PRESSURE_POWER_EXP) * np.exp(
                    -((eff_days / eff_reach) ** 1.48)
                )
                if st.isolationist:
                    pressure *= 0.42
                pressures.append((float(pressure), r_idx))

            pressures.sort(reverse=True)
            site_min_claim = min_claim * (1.0 if st.urban_capable else 1.28)
            if not pressures or pressures[0][0] < site_min_claim:
                unclaimed.append(idx)
                continue
            best_p, best_r = pressures[0]
            owner[idx] = best_r
            if len(pressures) >= MIN_CONTEST_PAIR and pressures[1][0] >= best_p * (
                1.0 - CONTESTED_MARGIN
            ):
                contested[idx] = True
        return owner, contested, unclaimed

    def _conquests_and_secessions(
        self,
        seats: list[_ActiveSeat],
        seat_specs: list[PolitySpec],
        owner: list[int | None],
        strengths: tuple[list[float], list[float]],
        era: int,
    ) -> list[_ActiveSeat]:
        """Allow ascendant empires to annex weaker adjacent capitals and overstretched realms to split."""
        scores, reaches = strengths
        counts = [sum(1 for o in owner if o == i) for i in range(len(seats))]
        surviving = [
            seat
            for s_idx, seat in enumerate(seats)
            if seat.pin_index is not None
            or not self._is_annexed(s_idx, seat, seats, seat_specs, (counts, scores, reaches))
        ]
        if not surviving:
            surviving = [seats[0]]
        return self._secessions(surviving, seat_specs, owner, reaches, era)

    def _is_annexed(
        self,
        seat_idx: int,
        seat: _ActiveSeat,
        seats: list[_ActiveSeat],
        seat_specs: list[PolitySpec],
        state: tuple[list[int], list[float], list[float]],
    ) -> bool:
        counts, scores, reaches = state
        c_idx = seat.capital_idx
        st = self._resolved[c_idx].domain
        realm_grit = 1.0 + 0.22 * log1p(max(0, counts[seat_idx] - 1))
        defense_grit = (
            1.0
            + 0.42 * st.supports.defense
            + 0.30 * st.supports.sanctuary
            + (0.34 if st.isolationist else 0.0)
        ) * realm_grit
        own_power = (scores[c_idx] ** PRESSURE_POWER_EXP) * defense_grit
        for r_idx, rival in enumerate(seats):
            r_cap = rival.capital_idx
            if r_cap == c_idx or scores[r_cap] <= scores[c_idx] * 1.20:
                continue
            days = float(self._pair_days[r_cap, c_idx])
            if not np.isfinite(days):
                continue
            r_spec = seat_specs[r_idx]
            sea_drag = _overseas_drag(
                r_cap, c_idx, self._land_ids, self._resolved, r_spec.maritime_projection
            )
            cult_drag = _cultural_governance_drag(
                self._resolved[r_cap],
                self._resolved[c_idx],
                self._roster,
                r_spec.multi_cultural_tolerance,
            )
            # Continuous smooth overstretch friction (zero hard count knee).
            overstretch = 1.0 + 0.056 * (log1p(counts[r_idx]) ** 1.70)
            eff_days = days * sea_drag * cult_drag * overstretch
            if eff_days > reaches[r_cap] * 1.08:
                continue
            rival_p = (scores[r_cap] ** PRESSURE_POWER_EXP) * exp(
                -((eff_days / reaches[r_cap]) ** 1.48)
            )
            if rival_p > own_power * CONQUEST_OVERMATCH:
                return True
        return False

    def _secessions(
        self,
        seats: list[_ActiveSeat],
        seat_specs: list[PolitySpec],
        owner: list[int | None],
        reaches: list[float],
        era: int,
    ) -> list[_ActiveSeat]:
        """Continuous overstretch secession when distant provinces outrun imperial reach in downturns."""
        next_seats = list(seats)
        existing_caps = {s.capital_idx for s in next_seats}
        wave = self._era_waves[era]
        for r_idx, seat in enumerate(seats):
            members = [i for i, own in enumerate(owner) if own == r_idx]
            cap = seat.capital_idx
            if len(members) < SECESSION_MIN_MEMBERS or float(wave[cap]) > SECESSION_WAVE_MAX:
                continue
            spec = (
                seat_specs[r_idx]
                if r_idx < len(seat_specs)
                else POLITY_BY_KEY[PolityForm.FEUDAL_KINGDOM]
            )
            dists = [
                (
                    float(self._pair_days[cap, i])
                    * _overseas_drag(
                        cap, i, self._land_ids, self._resolved, spec.maritime_projection
                    )
                    * _cultural_governance_drag(
                        self._resolved[cap],
                        self._resolved[i],
                        self._roster,
                        spec.multi_cultural_tolerance,
                    ),
                    i,
                )
                for i in members
                if i != cap and np.isfinite(self._pair_days[cap, i])
            ]
            dists.sort(reverse=True)
            for eff_d, cand in dists:
                if cand in existing_caps or eff_d < 0.94 * reaches[cap]:
                    continue
                if self._resolved[cand].domain.urban_capable:
                    next_seats.append(_ActiveSeat(cand, None, None, "", era + 1, "secession"))
                    existing_caps.add(cand)
                    break
        return next_seats

    def _assemble_drafts(
        self,
        seats: list[_ActiveSeat],
        owner: list[int | None],
        contested: list[bool],
        reaches: list[float],
    ) -> tuple[tuple[RealmDraft, ...], list[int | None]]:
        drafts: list[RealmDraft] = []
        remap: dict[int, int] = {}

        for r_idx, seat in enumerate(seats):
            members = tuple(i for i, own in enumerate(owner) if own == r_idx)
            if not members:
                continue
            remap[r_idx] = len(drafts)
            cont = tuple(i for i in members if contested[i])
            cap_idx = seat.capital_idx
            cap_subj = self._resolved[cap_idx]
            realm_id = (
                self._controls.pins[seat.pin_index].id
                if seat.pin_index is not None
                else identity(self._seed, f"realm/{cap_subj.id}")
            )
            m_share = _maritime_share(members, self._resolved, self._travel)
            form = (
                seat.pin_form
                if seat.pin_form is not None
                else _infer_polity_form(
                    self._ground,
                    self._resolved,
                    self._roster,
                    (members, cap_idx, m_share, 0.25, 0.0),
                    demographics=None,
                )
            )
            spec = POLITY_BY_KEY[form]
            wealth = sum(self._prosperity.get(self._resolved[i].id, 0.5) for i in members)
            causes = _realm_causes(cap_subj, self._ledgers, spec, seat, (len(members), m_share))
            drafts.append(
                RealmDraft(
                    id=realm_id,
                    name=seat.pin_name,
                    form=form,
                    capital_idx=cap_idx,
                    capital_id=cap_subj.id,
                    member_indices=members,
                    contested_indices=cont,
                    reach_days=reaches[cap_idx],
                    wealth=wealth,
                    maritime_share=m_share,
                    pinned=seat.pin_index is not None,
                    causes=causes,
                )
            )
        remapped_owner = [remap.get(o) if o is not None else None for o in owner]
        return tuple(drafts), remapped_owner


def form_realms(
    inputs: RealmInputs,
    seed: int,
    *,
    effective_days: Field | None = None,
    road_boosts: Mapping[UUID, float] | None = None,
) -> RealmAssignment:
    """Run 5-era Turchin logistical expansion, overextension fracture and road co-evolution."""
    if not inputs.resolved_settlements:
        return RealmAssignment((), (), (), np.zeros(0, dtype=np.float64))
    pair_days = inputs.travel.travel_days if effective_days is None else effective_days
    return _DynastySimulator(inputs, pair_days, road_boosts or {}, seed).run()


def finalize_realms(
    inputs: RealmInputs,
    assignment: RealmAssignment,
    road_qualities: Mapping[UUID, float],
    *,
    seed: int = 0,
    way_qualities: tuple[float, ...] = (),
) -> FinalizedRealms:
    """Assemble final immutable Realm records with geomorphic borders and diffused demographics."""
    resolved = inputs.resolved_settlements
    if not assignment.drafts or not resolved:
        return FinalizedRealms((), (), ())

    ledger_map = {lg.settlement_id: lg for lg in inputs.trade.ledgers}
    roster_map = {item.id: item for item in inputs.cultures.roster}
    rgrid = inputs.travel.grid

    seed_profiles = tuple(
        realm_seed_profile(
            d.id,
            d.capital_idx,
            d.member_indices,
            d.reach_days,
            (resolved, roster_map, rgrid, inputs.travel),
        )
        for d in assignment.drafts
    )
    borders = synthesize_territory_borders(
        inputs.travel,
        resolved,
        seed_profiles,
        inputs.controls,
        (seed, way_qualities),
    )

    draft_by_member: dict[int, int] = {
        m_idx: r_idx
        for r_idx, draft in enumerate(assignment.drafts)
        for m_idx in draft.member_indices
    }
    neighbors = _realm_neighbors(resolved, inputs.travel, draft_by_member)

    rural_pops = [
        _estimate_rural_population(
            borders.rural_carrying_km2[r_idx],
            resolved[draft.capital_idx].domain,
            roster_map,
        )
        for r_idx, draft in enumerate(assignment.drafts)
    ]

    # Run Pass 3b historical diffusion first, then classify polity forms & diplomacy on realized post-history demographics.
    initial_spans = tuple(
        RealmSpan(draft.capital_idx, draft.member_indices, draft.form, rural_pops[r_idx])
        for r_idx, draft in enumerate(assignment.drafts)
    )
    diffused = diffuse_realm_demographics(
        resolved,
        inputs.cultures,
        inputs.travel,
        inputs.trade,
        initial_spans,
    )

    final_forms = [
        draft.form
        if draft.pinned
        else _infer_polity_form(
            inputs.ground,
            resolved,
            roster_map,
            (
                draft.member_indices,
                draft.capital_idx,
                draft.maritime_share,
                borders.open_plains_share[r_idx],
                borders.frontier_exposure[r_idx],
            ),
            demographics=diffused.realm_cultures[r_idx],
        )
        for r_idx, draft in enumerate(assignment.drafts)
    ]

    finished: list[tuple[Realm, BaseGeometry, bool]] = []
    for r_idx, draft in enumerate(assignment.drafts):
        members = draft.member_indices
        member_ids = tuple(resolved[i].id for i in members)
        contested_ids = tuple(resolved[i].id for i in draft.contested_indices)
        urban_pop = sum(resolved[i].domain.population for i in members)
        rural_pop = rural_pops[r_idx]
        total_pop = urban_pop + rural_pop
        cult_shares = diffused.realm_cultures[r_idx]
        faith_shares = diffused.realm_faiths[r_idx]
        prim_c = cult_shares[0][0] if cult_shares else None
        prim_f = faith_shares[0][0] if faith_shares else None
        final_form = final_forms[r_idx]
        final_name = _refresh_polity_prefix(draft.name, draft.form, final_form, pinned=draft.pinned)
        causes = _refresh_form_cause(draft.causes, final_form)
        strat = _collect_strategic_goods(members, resolved, ledger_map)
        rivals, allies = _diplomacy(
            r_idx,
            assignment.drafts,
            neighbors[r_idx],
            diffused,
            roster_map,
        )
        prof = seed_profiles[r_idx]
        realm = Realm(
            id=draft.id,
            name=final_name,
            form=final_form,
            capital_id=draft.capital_id,
            settlement_ids=member_ids,
            contested_ids=contested_ids,
            primary_culture=prim_c,
            culture_shares=cult_shares,
            primary_faith=prim_f,
            faith_shares=faith_shares,
            population=total_pop,
            urban_population=urban_pop,
            rural_population=rural_pop,
            wealth=draft.wealth,
            reach_days=draft.reach_days,
            road_quality=road_qualities.get(draft.id, 0.25),
            maritime_share=draft.maritime_share,
            strategic_goods=strat,
            rivals=rivals,
            allies=allies,
            glacier_adapted=prof.cold_adapted,
            magic_focus=_magic_focus_label(prof),
            causes=causes,
        )
        finished.append((realm, borders.geometries[r_idx], draft.pinned))
    local_c = tuple((resolved[i].id, diffused.settlement_cultures[i]) for i in range(len(resolved)))
    local_f = tuple((resolved[i].id, diffused.settlement_faiths[i]) for i in range(len(resolved)))
    return FinalizedRealms(tuple(finished), local_c, local_f)


def _estimate_rural_population(
    carrying_km2: float,
    capital: Settlement,
    roster_map: dict[UUID, Placed],
) -> int:
    """Compute governed countryside population from habitable area and cultural livelihood density."""
    dom = roster_map.get(capital.primary_culture) if capital.primary_culture is not None else None
    density = dom.livelihood_density_km2 if dom is not None else 6.0
    raw = carrying_km2 * max(1.8, density) * RURAL_DENSITY_SCALE
    return max(0, round(raw / 100.0) * 100)


def _refresh_polity_prefix(
    name: str,
    old_form: PolityForm,
    new_form: PolityForm,
    *,
    pinned: bool,
) -> str:
    if pinned or old_form is new_form:
        return name
    old_pref = f"{POLITY_BY_KEY[old_form].title_prefix} "
    new_pref = f"{POLITY_BY_KEY[new_form].title_prefix} "
    return f"{new_pref}{name[len(old_pref) :]}" if name.startswith(old_pref) else name


def _refresh_form_cause(causes: tuple[str, ...], final_form: PolityForm) -> tuple[str, ...]:
    return tuple(f"form:{final_form.value}" if tag.startswith("form:") else tag for tag in causes)


def _magic_focus_label(prof: RealmSeedProfile) -> str | None:
    if prof.fire_adapted and prof.greenwood_adapted:
        return "fire-greenwood"
    if prof.aurora_adapted:
        return "aurora"
    if prof.fire_adapted:
        return "fire"
    if prof.greenwood_adapted:
        return "greenwood"
    return None


def _sample_era_waves(
    ground: RealmGround,
    resolved: tuple[Subject[Settlement], ...],
    seed: int,
) -> Field:
    pts = np.array([(float(s.centre.x), float(s.centre.y)) for s in resolved], dtype=np.float64)
    world_span_m = float(ground.shape[1]) * ground.step_m
    wavelength_m = max(ground.step_m * 35.0, 0.36 * world_span_m)
    era_shift_m = 0.07 * world_span_m
    wave_key = key(seed, "realms.history.wave")
    shifted = np.vstack(
        [
            pts + np.array([era * era_shift_m, -0.55 * era * era_shift_m])
            for era in range(HISTORY_ERAS)
        ]
    )
    sampled = ground.sample_field(
        shifted,
        lambda q: fields("realms.history.wave", [wave_key], q, wavelength_m, 3)[0],
    )
    return sampled.reshape(HISTORY_ERAS, len(resolved))


def _landmass_ids(
    inputs: RealmInputs,
    resolved: tuple[Subject[Settlement], ...],
) -> tuple[int, ...]:
    rgrid = inputs.travel.grid
    labeled, _ = ndi.label(rgrid.land)
    ids: list[int] = []
    for idx in range(len(resolved)):
        r, c = divmod(inputs.travel.settlement_nodes[idx], rgrid.cols)
        ids.append(int(labeled[r, c]))
    return tuple(ids)


def _overseas_drag(
    cap_idx: int,
    tgt_idx: int,
    land_ids: tuple[int, ...],
    resolved: tuple[Subject[Settlement], ...],
    maritime_projection: float,
) -> float:
    """Scale overseas projection drag from port capability AND PolitySpec.maritime_projection."""
    if land_ids[cap_idx] == land_ids[tgt_idx] and land_ids[cap_idx] > 0:
        return 1.0
    port_factor = 0.76 if resolved[cap_idx].domain.is_port(MARITIME_CORRIDOR_MIN) else 1.0
    raw = (OVERSEAS_BASE_DRAG * port_factor) / max(0.45, maritime_projection**0.65)
    return float(np.clip(raw, 1.02, 2.35))


def _cultural_governance_drag(
    capital: Subject[Settlement],
    target: Subject[Settlement],
    roster_map: dict[UUID, Placed],
    tolerance_spec: float,
) -> float:
    """Scale cross-cultural drag from culture openness AND PolitySpec.multi_cultural_tolerance."""
    c_cap = capital.domain.primary_culture
    c_tgt = target.domain.primary_culture
    if c_cap is None or c_tgt is None or c_cap == c_tgt:
        return 0.96
    tgt_shares = dict(target.domain.culture_shares)
    if tgt_shares.get(c_cap, 0.0) >= CULTURE_QUARTER_MIN:
        return 0.99
    cap_placed = roster_map.get(c_cap)
    tgt_placed = roster_map.get(c_tgt)
    if cap_placed is None or tgt_placed is None:
        return 1.06
    tolerance = 0.50 * (0.55 + 0.45 * cap_placed.trade_openness) + 0.50 * tolerance_spec
    closure = tgt_placed.homeland_closure
    link = cap_placed.link_to(c_tgt)
    hostility = link.hostility if link is not None else 0.12
    return float(np.clip(1.0 + 0.18 * closure + 0.20 * hostility - 0.18 * tolerance, 0.93, 1.32))


def _maritime_share(
    members: tuple[int, ...],
    resolved: tuple[Subject[Settlement], ...],
    travel: TravelNetwork,
) -> float:
    member_ids = {resolved[i].id for i in members}
    sea_count = 0
    total = 0
    for corr in travel.corridors:
        if corr.first in member_ids and corr.second in member_ids:
            total += 1
            if (corr.coastal_share + corr.ocean_share) >= MARITIME_CORRIDOR_MIN:
                sea_count += 1
    if total == 0:
        harbors = sum(1 for i in members if resolved[i].domain.is_port(MARITIME_CORRIDOR_MIN))
        return harbors / max(1, len(members))
    return sea_count / total


def _infer_polity_form(
    ground: RealmGround,
    resolved: tuple[Subject[Settlement], ...],
    roster_map: dict[UUID, Placed],
    realm_ctx: tuple[tuple[int, ...], int, float, float, float],
    *,
    demographics: tuple[tuple[UUID, float], ...] | None,
) -> PolityForm:
    """Evaluate authored PolityConditions from realized history, faith seats, plains & frontier exposure."""
    members, cap_idx, maritime_share, plains_share, border_frontier = realm_ctx
    cap = resolved[cap_idx].domain
    dom = roster_map.get(cap.primary_culture) if cap.primary_culture is not None else None
    if dom is not None:
        auth = dom.people.authority
        war = dom.people.war
        trade = dom.people.trade
        faith = dom.people.faith
        officers = 1.0 if auth.form is Government.OFFICERS else 0.28
        lords = 1.0 if auth.form is Government.LORDS else 0.30
        council = 1.0 if auth.form is Government.COUNCIL else 0.24
        bureaucracy = min(1.0, 0.48 * officers + 0.22 * auth.levels)
        lordship = min(1.0, 0.50 * lords + 0.32 * war.fortification + 0.18 * auth.levels)
        commerce = min(1.0, 0.45 * council + 0.45 * trade.openness + 0.40 * trade.broker_share)
        sanct_peak = max(
            cap.supports.sanctuary,
            0.50 * max(resolved[i].domain.supports.sanctuary for i in members),
        )
        sanctity = min(1.0, 1.55 * faith.holdings + 0.60 * sanct_peak)
        mobility = min(
            1.0,
            0.52 * war.riding + 0.36 * dom.livelihood_mobility + 0.55 * plains_share,
        )
        martial = min(1.0, 0.52 * war.frequency + 0.42 * war.fortification)
    else:
        bureaucracy, lordship, commerce, sanctity, mobility, martial = 0.4, 0.4, 0.4, 0.2, 0.2, 0.3

    rad_cells = max(2, round((HAZARD_SEARCH_KM * METRES_PER_KM) / max(1000.0, ground.step_m)))
    haz_peak = 0.0
    def_peak = 0.0
    for i in members:
        r, c = ground.cell_of((float(resolved[i].centre.x), float(resolved[i].centre.y)))
        r0, r1 = max(0, r - rad_cells), min(ground.shape[0], r + rad_cells + 1)
        c0, c1 = max(0, c - rad_cells), min(ground.shape[1], c + rad_cells + 1)
        haz_peak = max(haz_peak, float(ground.hazard_field[r0:r1, c0:c1].max()))
        def_peak = max(def_peak, resolved[i].domain.supports.defense)
    frontier_threat = min(
        1.0,
        0.34 * haz_peak + 0.42 * border_frontier + 0.24 * def_peak + 0.22 * martial,
    )

    scale_ref = max(6.0, 0.24 * len(resolved))
    scale_index = min(1.0, log1p(max(0, len(members) - 1)) / log1p(scale_ref))
    cult_n = (
        len(demographics)
        if demographics is not None
        else len({cid for i in members for cid, _ in resolved[i].domain.culture_shares[:3]})
    )
    pluralism = min(1.0, max(0.0, cult_n - 1) / 4.0)
    cond = PolityConditions(
        bureaucracy=bureaucracy,
        lordship=lordship,
        commerce=commerce,
        sanctity=sanctity,
        mobility=mobility,
        frontier_threat=frontier_threat,
        maritime_share=maritime_share,
        scale_index=scale_index,
        compactness=1.0 - scale_index,
        cultural_pluralism=pluralism,
    )
    return classify_polity(cond).key


def _realm_causes(
    capital: Subject[Settlement],
    ledger_map: Mapping[UUID, TradeLedger],
    spec: PolitySpec,
    seat: _ActiveSeat,
    scale_info: tuple[int, float],
) -> tuple[str, ...]:
    member_count, maritime_share = scale_info
    out = [
        f"seat:{capital.domain.name}",
        f"origin:{seat.origin_tag}:e{seat.born_era}",
        f"form:{spec.key.value}",
    ]
    if member_count >= MULTI_PROVINCE_MIN:
        out.append("scale:multi-province")
    if maritime_share >= MARITIME_CORRIDOR_MIN:
        out.append("reach:maritime-lanes")
    ledger = ledger_map.get(capital.id)
    if ledger is not None and ledger.strategic_resources:
        out.append(f"monopoly:{ledger.strategic_resources[0]}")
    return tuple(out)


def _name_realms(
    drafts: tuple[RealmDraft, ...],
    resolved: tuple[Subject[Settlement], ...],
    roster_map: dict[UUID, Placed],
    seed: int,
) -> tuple[RealmDraft, ...]:
    used: set[str] = {d.name for d in drafts if d.name}
    fallback = (atlas_native.naming_profiles() or ["nordic"])[0]
    rows: list[tuple[str, str, str | None, str | None, list[tuple[str, float]]]] = []
    need_idx: list[int] = []
    for idx, draft in enumerate(drafts):
        if draft.name:
            continue
        cap = resolved[draft.capital_idx].domain
        dom = roster_map.get(cap.primary_culture) if cap.primary_culture is not None else None
        if dom is not None:
            voice, drift, sub, blends = dom.voice_spec()
        else:
            voice, drift, sub, blends = fallback, None, None, []
        rows.append((f"{seed}:realm:{draft.id}:0", voice, drift, sub, blends))
        need_idx.append(idx)

    generated = atlas_native.culture_names(rows) if rows else []
    by_idx: dict[int, str] = {}
    collisions: list[tuple[int, int, RealmDraft, PolitySpec, str]] = []
    for pos, d_idx in enumerate(need_idx):
        draft = drafts[d_idx]
        spec = POLITY_BY_KEY[draft.form]
        candidate = f"{spec.title_prefix} {generated[pos]}"
        if candidate not in used:
            used.add(candidate)
            by_idx[d_idx] = candidate
        else:
            collisions.append((pos, d_idx, draft, spec, candidate))

    if collisions:
        retry_rows: list[tuple[str, str, str | None, str | None, list[tuple[str, float]]]] = [
            (
                f"{seed}:realm:{draft.id}:{retry}",
                rows[pos][1],
                rows[pos][2],
                rows[pos][3],
                rows[pos][4],
            )
            for pos, _, draft, _, _ in collisions
            for retry in range(1, MAX_NAME_RETRIES + 1)
        ]
        retry_names = atlas_native.culture_names(retry_rows)
        for c_idx, (_, d_idx, draft, spec, initial_cand) in enumerate(collisions):
            start = c_idx * MAX_NAME_RETRIES
            attempts = retry_names[start : start + MAX_NAME_RETRIES]
            chosen = next(
                (
                    f"{spec.title_prefix} {alt}"
                    for alt in attempts
                    if f"{spec.title_prefix} {alt}" not in used
                ),
                f"{initial_cand}-{str(draft.id)[:4]}",
            )
            used.add(chosen)
            by_idx[d_idx] = chosen

    return tuple(
        RealmDraft(
            id=d.id,
            name=d.name or by_idx[idx],
            form=d.form,
            capital_idx=d.capital_idx,
            capital_id=d.capital_id,
            member_indices=d.member_indices,
            contested_indices=d.contested_indices,
            reach_days=d.reach_days,
            wealth=d.wealth,
            maritime_share=d.maritime_share,
            pinned=d.pinned,
            causes=d.causes,
        )
        for idx, d in enumerate(drafts)
    )


def _collect_strategic_goods(
    members: tuple[int, ...],
    resolved: tuple[Subject[Settlement], ...],
    ledger_map: Mapping[UUID, TradeLedger],
) -> tuple[str, ...]:
    strat: list[str] = []
    for i in members:
        lg = ledger_map.get(resolved[i].id)
        if lg is None:
            continue
        for mat in lg.strategic_resources:
            if mat not in strat:
                strat.append(mat)
    return tuple(strat[:5])


def _realm_neighbors(
    resolved: tuple[Subject[Settlement], ...],
    travel: TravelNetwork,
    draft_by_member: dict[int, int],
) -> dict[int, set[int]]:
    id_to_idx = {subj.id: idx for idx, subj in enumerate(resolved)}
    adj: dict[int, set[int]] = defaultdict(set)
    for corr in travel.corridors:
        r1 = draft_by_member.get(id_to_idx[corr.first])
        r2 = draft_by_member.get(id_to_idx[corr.second])
        if r1 is not None and r2 is not None and r1 != r2:
            adj[r1].add(r2)
            adj[r2].add(r1)
    return adj


def _diplomacy(
    r_idx: int,
    drafts: tuple[RealmDraft, ...],
    neighbor_indices: set[int],
    diffused: DiffusedDemographics,
    roster_map: dict[UUID, Placed],
) -> tuple[tuple[UUID, ...], tuple[UUID, ...]]:
    """Derive rivals and allies from post-diffusion cultural ties, faith kinship and proximity."""
    rivals: list[UUID] = []
    allies: list[UUID] = []
    c_a = diffused.realm_cultures[r_idx][0][0] if diffused.realm_cultures[r_idx] else None
    f_a = diffused.realm_faiths[r_idx][0][0] if diffused.realm_faiths[r_idx] else None
    placed_a = roster_map.get(c_a) if c_a is not None else None

    for other_idx in sorted(neighbor_indices):
        other = drafts[other_idx]
        c_b = (
            diffused.realm_cultures[other_idx][0][0] if diffused.realm_cultures[other_idx] else None
        )
        f_b = diffused.realm_faiths[other_idx][0][0] if diffused.realm_faiths[other_idx] else None
        link = placed_a.link_to(c_b) if (placed_a is not None and c_b is not None) else None
        is_hostile = link is not None and (
            link.relation is Relation.WAR or link.hostility >= DIPLOMACY_THRESHOLD
        )
        is_friendly = (
            link is not None
            and (
                link.relation in (Relation.SWORN_MARKET, Relation.TRADE, Relation.FRIENDS)
                or link.trade >= DIPLOMACY_THRESHOLD
            )
        ) or (f_a is not None and f_a == f_b)
        if is_hostile:
            rivals.append(other.id)
        elif is_friendly:
            allies.append(other.id)
        elif f_a is not None and f_b is not None and f_a != f_b:
            rivals.append(other.id)
    return tuple(rivals), tuple(allies)
