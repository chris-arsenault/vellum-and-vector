"""World-level heritage and scale-persistent refinement for wonder-scale monuments."""

from __future__ import annotations

from dataclasses import dataclass
from math import cos, hypot, pi, sin, sqrt

import numpy as np
from shapely import Point

from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.monuments import (
    CRAFT_MONUMENTS,
    MONUMENT_MAX_RADIUS_M,
    MONUMENT_MIN_RADIUS_M,
    MONUMENT_SPECS,
    MonumentKind,
    MonumentSpec,
    MonumentState,
    monument_spec,
)
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.settlements import SettlementRole
from atlas.generation.copperhead.catalogues.urban.encounters import valley_profile
from atlas.generation.copperhead.chance import keyed, ranked
from atlas.generation.copperhead.families import monuments as monument_family
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.families.settlements import urban_diameter_m
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.ice import Ice
from atlas.generation.copperhead.products.magic import (
    Aurora,
    FireLayer,
    GreenwoodLayer,
    Layer,
    Occurrence,
    Pressure,
    SaltLayer,
    Sanctuaries,
    VeilLayer,
)
from atlas.generation.copperhead.products.monuments import Monument, Monuments
from atlas.generation.copperhead.products.realms import Realm, Realms, Ways
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.products.water import Water
from atlas.generation.copperhead.subjects import Subject

CITY_WONDER_SHARE = 0.22
MIN_WORLD_CITY_WONDERS = 3
MIN_CITIES_FOR_MULTI_WONDERS = 8
MAX_WORLD_CITY_WONDERS = 7
MIN_WONDER_CITY_POP = 12_000
WILDERNESS_WONDER_MAX = 2
WONDER_MIN_SEP_SHARE = 0.12
WONDER_OFFSET_MIN_SHARE = 0.10
WONDER_OFFSET_MAX_SHARE = 0.34
WONDER_RADIUS_BODY_SHARE = 0.26
WONDER_WILDERNESS_RADIUS_M = 240.0
RUIN_CHANCE = 0.14
CONSTRUCTION_CHANCE = 0.10
GLACIER_THICKNESS_THRESHOLD_M = 6.0
OCCURRENCE_SEARCH_RADIUS_M = 120_000.0
CASCADE_SEARCH_RADIUS_M = 45_000.0
CANYON_SEARCH_RADIUS_M = 35_000.0
CRAFT_TRACE_FLOOR = 0.05
MAGIC_STRONG_FLOOR = 0.28
SITE_SIGNAL_FLOOR = 0.35
DEFENSE_CANYON_FLOOR = 0.65


@dataclass(frozen=True)
class MonumentMagicInputs:
    """Optional world-level magic layers sampled when siting magic-nexus wonders."""

    fire: FireLayer | None = None
    veil: VeilLayer | None = None
    greenwood: GreenwoodLayer | None = None
    salt: SaltLayer | None = None
    hallowed: Sanctuaries | None = None
    aurora: Aurora | None = None
    pressure: Pressure | None = None

    def sample_craft_strengths(
        self, settlement: Settlement | None, xy: XY
    ) -> tuple[tuple[Craft, float], ...]:
        """Sample all seven physical magic layers (plus settlement craft/sanctuary) at `xy`."""
        aurora_val = 0.0
        if self.aurora is not None:
            ag = self.aurora.grid
            aurora_val = unit(
                max(
                    _sample_field_at(self.aurora.incident, ag.x, ag.y, xy),
                    _sample_field_at(self.aurora.retained, ag.x, ag.y, xy),
                )
            )
        pressure_val = 0.0
        if self.pressure is not None:
            pg = self.pressure.grid
            pressure_val = unit(_sample_field_at(self.pressure.intensity, pg.x, pg.y, xy))
        scores: dict[Craft, float] = {
            Craft.FIRE: _sample_layer_occurrences(self.fire, "energy", xy),
            Craft.VEIL: _sample_layer_occurrences(self.veil, "thinness", xy),
            Craft.GREENWOOD: _sample_layer_occurrences(self.greenwood, "vitality", xy),
            Craft.SALT: _sample_layer_occurrences(self.salt, "deposit", xy),
            Craft.HALLOWED: _sample_layer_occurrences(self.hallowed, "sanctity", xy),
            Craft.AURORA: aurora_val,
            Craft.PRESSURE: pressure_val,
        }
        if settlement is not None:
            if settlement.pervasive_craft is not None:
                scores[settlement.pervasive_craft] = max(
                    scores[settlement.pervasive_craft],
                    0.55 + 0.35 * unit(settlement.supports.magic),
                )
            scores[Craft.HALLOWED] = max(
                scores[Craft.HALLOWED], unit(settlement.supports.sanctuary)
            )
        return tuple((craft, val) for craft, val in scores.items() if val > CRAFT_TRACE_FLOOR)


@dataclass(frozen=True)
class MonumentInputs:
    """Upstream M1-M4 world products used to site rare wonder-scale monuments."""

    terrain: Surface
    water: Water
    settlements: Settlements
    realms: Realms | None = None
    ways: Ways | None = None
    cultures: Cultures | None = None
    ice: Ice | None = None
    magic: MonumentMagicInputs = MonumentMagicInputs()

    def survey_world(
        self,
    ) -> tuple[
        tuple[Subject[Settlement], ...],
        list[tuple[MonumentKind, XY, str]],
    ]:
        """Collect resolved settlements and dramatic wilderness sites across world products."""
        places = self.settlements.places
        resolved = tuple(places.resolved)
        wild: list[tuple[MonumentKind, XY, str]] = []
        if self.cultures is not None:
            gone_names = [ending.name for ending in self.cultures.gone]
            for idx, origin in enumerate(self.cultures.origins.resolved):
                if origin.geometry.is_empty:
                    continue
                pt = origin.geometry.representative_point()
                elder_name = gone_names[idx % len(gone_names)] if gone_names else origin.domain.name
                wild.append(
                    (MonumentKind.ELDER_MEGASTRUCTURE, (float(pt.x), float(pt.y)), elder_name)
                )
        if self.ice is not None:
            glaciers = self.ice.glaciers
            wild.extend(
                (MonumentKind.ICE_CATHEDRAL, (float(pt.x), float(pt.y)), "")
                for item in glaciers.resolved
                if not item.geometry.is_empty
                for pt in (item.geometry.representative_point(),)
            )
        magic_layers: tuple[tuple[Craft, Layer | None], ...] = (
            (Craft.HALLOWED, self.magic.hallowed),
            (Craft.VEIL, self.magic.veil),
            (Craft.FIRE, self.magic.fire),
            (Craft.GREENWOOD, self.magic.greenwood),
            (Craft.SALT, self.magic.salt),
        )
        for craft, layer in magic_layers:
            if layer is None or not layer.occurrences:
                continue
            kind = CRAFT_MONUMENTS[craft]
            wild.extend((kind, occ.centre_xy, "") for occ in layer.occurrences.values())
        return resolved, wild


@dataclass(frozen=True)
class _SiteSignals:
    """Continuous geographic, cultural, realm and magic signals evaluated at one candidate site."""

    point: XY
    settlement: Settlement | None
    realm: Realm | None
    is_capital: bool
    wealth: float
    glacier_m: float
    has_water: bool
    has_cascade: bool
    has_canyon: bool
    aridity_signal: float
    fungal_signal: float
    substrate_name: str
    craft_strengths: tuple[tuple[Craft, float], ...]

    def strength_of(self, craft: Craft) -> float:
        for item_craft, val in self.craft_strengths:
            if item_craft is craft:
                return val
        return 0.0

    def dominant_craft(self) -> tuple[Craft | None, float]:
        if not self.craft_strengths:
            return (None, 0.0)
        best = max(self.craft_strengths, key=lambda item: item[1])
        return best if best[1] >= MAGIC_STRONG_FLOOR else (None, 0.0)


def _sample_field_at(field: Field, grid_x: Field, grid_y: Field, xy: XY) -> float:
    if field.size == 0 or grid_x.size == 0 or grid_y.size == 0:
        return 0.0
    col = int(np.clip(np.argmin(np.abs(grid_x - xy[0])), 0, len(grid_x) - 1))
    row = int(np.clip(np.argmin(np.abs(grid_y - xy[1])), 0, len(grid_y) - 1))
    val = float(field.item(row, col))
    return val if np.isfinite(val) else 0.0


def _occurrence_values(occ: Occurrence, quantity: str) -> Field:
    pattern = occ.pattern
    values = pattern.fields.get(quantity)
    return values if values is not None else pattern.focus


def _sample_layer_occurrences(layer: Layer | None, quantity: str, xy: XY) -> float:
    if layer is None or not layer.occurrences:
        return 0.0
    best = 0.0
    pt = Point(xy[0], xy[1])
    for occ in layer.occurrences.values():
        subj_geom = occ.subject.geometry
        if not subj_geom.is_empty and float(subj_geom.distance(pt)) > OCCURRENCE_SEARCH_RADIUS_M:
            continue
        values = _occurrence_values(occ, quantity)
        val = _sample_field_at(values, occ.grid.x, occ.grid.y, xy)
        best = max(best, val)
    return unit(best)


def _glacier_thickness_at(ice: Ice | None, xy: XY) -> float:
    if ice is None:
        return 0.0
    return max(0.0, _sample_field_at(ice.thickness, ice.grid.x, ice.grid.y, xy))


def _has_nearby_cascade(water: Water, xy: XY) -> bool:
    pt = Point(xy[0], xy[1])
    return any(
        not casc.geometry.is_empty and float(casc.geometry.distance(pt)) <= CASCADE_SEARCH_RADIUS_M
        for casc in water.cascades.resolved
    )


def _has_nearby_canyon(water: Water, xy: XY) -> bool:
    pt = Point(xy[0], xy[1])
    for river in water.rivers.resolved:
        work = river.domain.work
        if work is None or not valley_profile(work.valley).anchors_walls:
            continue
        if (
            not river.geometry.is_empty
            and float(river.geometry.distance(pt)) <= CANYON_SEARCH_RADIUS_M
        ):
            return True
    return False


def _substrate_name_at(
    cultures: Cultures | None,
    settlement: Settlement | None,
    xy: XY,
) -> str:
    if cultures is None:
        return ""
    primary = settlement.primary_culture if settlement is not None else None
    if primary is not None:
        for ending in cultures.gone:
            if ending.heir == primary:
                return ending.name
    pt = Point(xy[0], xy[1])
    for origin in cultures.origins.resolved:
        if (
            not origin.geometry.is_empty
            and float(origin.geometry.distance(pt)) <= OCCURRENCE_SEARCH_RADIUS_M
        ):
            return origin.domain.name
    return ""


def _city_signals(subj: Subject[Settlement], inputs: MonumentInputs) -> _SiteSignals:
    st = subj.domain
    xy: XY = (float(subj.centre.x), float(subj.centre.y))
    realm = inputs.realms.realm_of(st.id) if inputs.realms is not None else None
    is_capital = realm is not None and realm.capital_id == st.id
    ledger = inputs.ways.ledger_of(st.id) if inputs.ways is not None else None
    wealth = unit(
        (0.55 * realm.wealth if realm is not None else 0.25)
        + (0.45 * ledger.prosperity if ledger is not None else 0.20)
    )
    glacier_m = _glacier_thickness_at(inputs.ice, xy)
    if realm is not None and realm.glacier_adapted and glacier_m <= 0.0:
        glacier_m = GLACIER_THICKNESS_THRESHOLD_M
    has_water = st.is_port(SITE_SIGNAL_FLOOR) or st.supports.river >= SITE_SIGNAL_FLOOR
    has_canyon = (
        st.role is SettlementRole.FORTRESS
        or st.supports.defense >= DEFENSE_CANYON_FLOOR
        or _has_nearby_canyon(inputs.water, xy)
    )
    return _SiteSignals(
        point=xy,
        settlement=st,
        realm=realm,
        is_capital=is_capital,
        wealth=wealth,
        glacier_m=glacier_m,
        has_water=has_water,
        has_cascade=_has_nearby_cascade(inputs.water, xy),
        has_canyon=has_canyon,
        aridity_signal=unit(st.supports.oasis),
        fungal_signal=unit(st.supports.fungal),
        substrate_name=_substrate_name_at(inputs.cultures, st, xy),
        craft_strengths=inputs.magic.sample_craft_strengths(st, xy),
    )


def _site_worthiness(sig: _SiteSignals) -> float:
    """Continuous worthiness score for whether a settlement earns a rare world wonder."""
    st = sig.settlement
    if st is None:
        return 0.0
    pop_score = st.population / (st.population + 35_000.0)
    _, magic_peak = sig.dominant_craft()
    special_site = (
        (0.35 if sig.glacier_m >= GLACIER_THICKNESS_THRESHOLD_M else 0.0)
        + (0.28 if sig.has_cascade else 0.0)
        + (0.25 if sig.substrate_name else 0.0)
        + 0.40 * magic_peak
        + 0.22 * sig.aridity_signal
        + 0.22 * sig.fungal_signal
    )
    return 0.50 * pop_score + (0.45 if sig.is_capital else 0.0) + 0.35 * sig.wealth + special_site


def _special_site_weight(spec: MonumentSpec, sig: _SiteSignals) -> float | None:
    """Return site-gated weight for magic, glacier, landform or substrate wonders, else None."""
    result: float | None = None
    if spec.craft is not None:
        strength = sig.strength_of(spec.craft)
        result = (
            spec.base_weight * (1.2 + 3.2 * strength) if strength >= MAGIC_STRONG_FLOOR else 0.0
        )
    elif spec.glacier_affinity:
        result = (
            spec.base_weight * (2.4 + min(1.8, sig.glacier_m / 60.0))
            if sig.glacier_m >= GLACIER_THICKNESS_THRESHOLD_M
            else 0.0
        )
    elif spec.requires_cascade:
        result = spec.base_weight * 2.8 if sig.has_cascade else 0.0
    elif spec.requires_canyon_or_pass:
        result = spec.base_weight * 2.2 if sig.has_canyon else 0.0
    elif spec.requires_aridity:
        result = (
            spec.base_weight * (1.4 + 2.5 * sig.aridity_signal)
            if sig.aridity_signal >= SITE_SIGNAL_FLOOR
            else 0.0
        )
    elif spec.requires_fungal:
        result = (
            spec.base_weight * (1.4 + 2.5 * sig.fungal_signal)
            if sig.fungal_signal >= SITE_SIGNAL_FLOOR
            else 0.0
        )
    elif spec.requires_substrate:
        result = spec.base_weight * 2.6 if sig.substrate_name else 0.0
    return result


def _monument_weight(spec: MonumentSpec, sig: _SiteSignals) -> float:
    """Continuous eligibility and affinity weight for siting `spec` at `sig`."""
    gated = _special_site_weight(spec, sig)
    if gated is not None:
        return gated
    if spec.requires_water and not sig.has_water:
        return 0.0
    weight = spec.base_weight * (0.65 + 0.90 * sig.wealth + (0.75 if sig.is_capital else 0.0))
    if spec.kind is MonumentKind.GRAND_CANAL_BASIN and sig.has_water:
        weight *= 1.45
    if spec.kind is MonumentKind.IMPERIAL_ACROPOLIS and sig.is_capital:
        weight *= 1.55
    return weight


def _choose_state(spec: MonumentSpec, draw_u: float) -> MonumentState:
    if spec.default_state is not MonumentState.STANDING:
        return spec.default_state
    if draw_u < RUIN_CHANCE:
        return MonumentState.RUINED
    if draw_u < RUIN_CHANCE + CONSTRUCTION_CHANCE:
        return MonumentState.UNDER_CONSTRUCTION
    return MonumentState.STANDING


def _wonder_name(spec: MonumentSpec, sig: _SiteSignals, state: MonumentState) -> str:
    anchor = (
        sig.substrate_name
        if spec.requires_substrate and sig.substrate_name
        else (sig.settlement.name if sig.settlement is not None else sig.substrate_name)
    )
    prefix = (
        "Ruined "
        if state is MonumentState.RUINED and "Ruined" not in spec.name and "Sunken" not in spec.name
        else ""
    )
    if not anchor:
        return f"The {prefix}{spec.name}"
    return f"{prefix}{spec.name} of {anchor}"


def _wonder_radius_m(settlement: Settlement | None, draw_u: float) -> float:
    if settlement is None:
        return WONDER_WILDERNESS_RADIUS_M
    urban_r = 0.5 * urban_diameter_m(settlement)
    raw = urban_r * (WONDER_RADIUS_BODY_SHARE + 0.08 * draw_u)
    return min(MONUMENT_MAX_RADIUS_M, max(MONUMENT_MIN_RADIUS_M, raw))


def _offset_city_anchor(
    sig: _SiteSignals,
    terrain: Surface,
    draw_angle: float,
    draw_dist: float,
) -> Point:
    cx, cy = sig.point
    if sig.settlement is None:
        return Point(cx, cy)
    urban_r = 0.5 * urban_diameter_m(sig.settlement)
    share = (
        WONDER_OFFSET_MIN_SHARE + (WONDER_OFFSET_MAX_SHARE - WONDER_OFFSET_MIN_SHARE) * draw_dist
    )
    base_angle = draw_angle * 2.0 * pi
    grid = terrain.grid
    for step_idx in range(8):
        angle = base_angle + step_idx * (0.25 * pi)
        px = cx + urban_r * share * cos(angle)
        py = cy + urban_r * share * sin(angle)
        if _sample_field_at(terrain.heights, grid.x, grid.y, (px, py)) > 0.0:
            return Point(px, py)
    return Point(cx, cy)


def _wonder_causes(spec: MonumentSpec, sig: _SiteSignals, state: MonumentState) -> tuple[str, ...]:
    causes: list[str] = [f"{spec.family.value} wonder"]
    if sig.is_capital and sig.realm is not None:
        causes.append(f"Seat of {sig.realm.name}")
    if spec.craft_label:
        causes.append(f"{spec.craft_label} magic nexus")
    if spec.glacier_affinity:
        causes.append("Glacial monumental engineering")
    if sig.substrate_name and spec.requires_substrate:
        causes.append(f"Relic of {sig.substrate_name}")
    if state is MonumentState.RUINED:
        causes.append("Ancient ruined monument")
    elif state is MonumentState.UNDER_CONSTRUCTION:
        causes.append("Monument under construction")
    return tuple(causes)


def _select_city_wonders(
    inputs: MonumentInputs,
    resolved_settlements: tuple[Subject[Settlement], ...],
    seed: int,
    world_span_m: float,
) -> tuple[list[Subject[Monument]], set[MonumentKind]]:
    urban_setts = [
        subj
        for subj in resolved_settlements
        if subj.domain.urban_capable or subj.domain.population >= MIN_WONDER_CITY_POP
    ]
    if not urban_setts:
        return ([], set())

    target = max(
        MIN_WORLD_CITY_WONDERS if len(urban_setts) >= MIN_CITIES_FOR_MULTI_WONDERS else 1,
        min(MAX_WORLD_CITY_WONDERS, round(len(urban_setts) * CITY_WONDER_SHARE)),
    )
    scored_cities = [
        (_site_worthiness(sig), subj, sig)
        for subj in urban_setts
        for sig in (_city_signals(subj, inputs),)
    ]
    city_options = {
        key(subj.id, "wonder.city"): ((subj, sig), max(0.05, score * score))
        for score, subj, sig in scored_cities
    }
    ordered_cities = ranked(seed, "monuments.cities", [(key(seed, "world-wonders"), city_options)])[
        0
    ]
    min_sep = world_span_m * WONDER_MIN_SEP_SHARE

    chosen_subjects: list[Subject[Monument]] = []
    used_kinds: set[MonumentKind] = set()
    placed_xy: list[XY] = []

    for subj, sig in ordered_cities:
        if len(chosen_subjects) >= target:
            break
        if any(hypot(sig.point[0] - px, sig.point[1] - py) < min_sep for px, py in placed_xy):
            continue
        kind_options = {
            key(subj.id, spec.kind.value): (spec, weight)
            for spec in MONUMENT_SPECS.values()
            if spec.kind not in used_kinds and (weight := _monument_weight(spec, sig)) > 0.0
        }
        if not kind_options:
            continue
        chosen_spec = ranked(seed, "monuments.kind", [(key(subj.id, "kind"), kind_options)])[0][0]
        draws = keyed(seed, "monuments.attrs", [key(subj.id, chosen_spec.kind.value)], 4)
        state = _choose_state(chosen_spec, float(draws.item(0, 0)))
        radius_m = _wonder_radius_m(sig.settlement, float(draws.item(0, 1)))
        anchor = _offset_city_anchor(
            sig, inputs.terrain, float(draws.item(0, 2)), float(draws.item(0, 3))
        )
        mid = identity(subj.id, f"monument/{chosen_spec.kind.value}")
        monument = Monument(
            id=mid,
            kind=chosen_spec.kind,
            name=_wonder_name(chosen_spec, sig, state),
            state=state,
            radius_m=radius_m,
            settlement_id=subj.id,
            realm_id=sig.realm.id if sig.realm is not None else None,
            craft=chosen_spec.craft,
            origin_culture=sig.substrate_name or (sig.realm.name if sig.realm is not None else ""),
            causes=_wonder_causes(chosen_spec, sig, state),
        )
        chosen_subjects.append(monument_family.known_monument(monument, anchor))
        used_kinds.add(chosen_spec.kind)
        placed_xy.append(sig.point)
    return (chosen_subjects, used_kinds)


def _filter_wilderness_sites(
    terrain: Surface,
    settlements: tuple[Subject[Settlement], ...],
    raw_candidates: list[tuple[MonumentKind, XY, str]],
    used: tuple[set[MonumentKind], list[XY], float],
) -> list[tuple[MonumentKind, XY, str]]:
    used_kinds, placed_xy, min_sep = used
    settlement_pts = [(float(s.centre.x), float(s.centre.y)) for s in settlements]
    filtered: list[tuple[MonumentKind, XY, str]] = []
    for kind, xy, origin in raw_candidates:
        spec = monument_spec(kind)
        if not spec.allows_wilderness or kind in used_kinds:
            continue
        if _sample_field_at(terrain.heights, terrain.grid.x, terrain.grid.y, xy) <= 1.0:
            continue
        far_setts = all(
            hypot(xy[0] - sx, xy[1] - sy) >= min_sep * 0.55 for sx, sy in settlement_pts
        )
        far_placed = all(hypot(xy[0] - px, xy[1] - py) >= min_sep for px, py in placed_xy)
        if far_setts and far_placed:
            filtered.append((kind, xy, origin))
    return filtered


def _select_wilderness_wonders(
    terrain: Surface,
    survey: tuple[tuple[Subject[Settlement], ...], list[tuple[MonumentKind, XY, str]]],
    seed: int,
    world_span_m: float,
    existing: tuple[list[Subject[Monument]], set[MonumentKind]],
) -> list[Subject[Monument]]:
    settlements, raw_candidates = survey
    chosen_city, used_kinds = existing
    min_sep = world_span_m * WONDER_MIN_SEP_SHARE
    placed_xy = [(float(s.centre.x), float(s.centre.y)) for s in chosen_city]
    filtered = _filter_wilderness_sites(
        terrain, settlements, raw_candidates, (used_kinds, placed_xy, min_sep)
    )
    if not filtered:
        return []
    options = {
        key(seed, f"wild.{idx}.{kind.value}"): ((kind, xy, origin), 1.0)
        for idx, (kind, xy, origin) in enumerate(filtered)
    }
    ordered = ranked(seed, "monuments.wilderness", [(key(seed, "wild-wonders"), options)])[0]
    added: list[Subject[Monument]] = []
    for kind, xy, origin in ordered:
        if len(added) >= WILDERNESS_WONDER_MAX:
            break
        if kind in used_kinds or any(
            hypot(xy[0] - px, xy[1] - py) < min_sep for px, py in placed_xy
        ):
            continue
        spec = monument_spec(kind)
        mid = identity(seed, f"wild-monument/{kind.value}/{round(xy[0])}/{round(xy[1])}")
        state = (
            MonumentState.RUINED
            if spec.default_state is MonumentState.RUINED
            else MonumentState.STANDING
        )
        prefix = "Ruined " if state is MonumentState.RUINED and "Sunken" not in spec.name else ""
        monument = Monument(
            id=mid,
            kind=kind,
            name=f"{prefix}{spec.name} of {origin}" if origin else f"The {prefix}{spec.name}",
            state=state,
            radius_m=WONDER_WILDERNESS_RADIUS_M,
            settlement_id=None,
            realm_id=None,
            craft=spec.craft,
            origin_culture=origin,
            causes=(f"{spec.family.value} wilderness wonder",),
        )
        added.append(monument_family.known_monument(monument, Point(xy[0], xy[1])))
        used_kinds.add(kind)
        placed_xy.append(xy)
    return added


def world(view: View, inputs: MonumentInputs, seed: int) -> Monuments:
    """Establish rare, unique world-heritage wonder-scale monuments across the continent."""
    west, south, east, north = view.scale.bounds
    world_span_m = sqrt(max((east - west) * (north - south), 1.0))
    resolved_setts, raw_wild = inputs.survey_world()
    city_wonders, used_kinds = _select_city_wonders(inputs, resolved_setts, seed, world_span_m)
    wild_wonders = _select_wilderness_wonders(
        inputs.terrain, (resolved_setts, raw_wild), seed, world_span_m, (city_wonders, used_kinds)
    )
    all_items = (*city_wonders, *wild_wonders)
    return Monuments(places=monument_family.establish(view, all_items))


def refine(view: View, parent: Monuments) -> Monuments:
    """Inherit established world/regional wonder monuments faithfully into a finer view."""
    return Monuments(places=monument_family.inherit(view, parent.places))


__all__ = ["MonumentInputs", "MonumentMagicInputs", "refine", "world"]
