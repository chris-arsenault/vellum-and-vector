"""Copperhead M5 urban composition: organic city bodies, programs, ways, walls and districts."""

from __future__ import annotations

from dataclasses import dataclass, field, replace
from uuid import UUID

import shapely as geo

from atlas.generation.copperhead.catalogues.settlements import SettlementRole
from atlas.generation.copperhead.catalogues.urban.controls import (
    CityLayoutControls,
    CityProgramControls,
)
from atlas.generation.copperhead.products.cultures.people import Cultures, People
from atlas.generation.copperhead.products.realms import Realms, TradeLedger
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.products.urban import (
    CityBody,
    CityCharter,
    CityDestination,
    CityLayout,
    CityProgram,
    CityTract,
    CityWork,
    District,
    DistrictProgram,
)
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.subjects import Subject

from .body import form_body
from .charter import CitySocietyContext
from .ground import (
    CityClimateInputs,
    CityMagicInputs,
    CityPhysicalInputs,
    CitySocialInputs,
    build_city_ground,
)
from .partition import (
    NamingSpec,
    PartitionBarriers,
    PartitionOptions,
    VoiceRow,
    compose_layout,
)
from .program import generate_city_program
from .reserves import shape_reserves
from .walls import WallContext, enclose_city
from .ways import WaysOptions, route_ways

DEFAULT_TRADE_OPENNESS = 0.35
DEFAULT_WAR_FORTIFICATION = 0.30


@dataclass(frozen=True)
class CityInputs:
    """Upstream M1-M4 products supplied by the stage orchestrator to urban composition."""

    physical: CityPhysicalInputs
    social: CitySocialInputs
    magic: CityMagicInputs
    cultures: Cultures | None = None
    realms: Realms | None = None

    def eligible_settlements(
        self, selection_bounds: Bounds, pinned_ids: frozenset[UUID] = frozenset()
    ) -> tuple[Subject[Settlement], ...]:
        """Return urban-capable (or explicitly pinned) settlements inside `selection_bounds`."""
        frame = geo.box(*selection_bounds)
        chosen: list[Subject[Settlement]] = []
        for subj in self.social.resolved_settlements():
            if not (subj.domain.urban_capable or subj.id in pinned_ids):
                continue
            if frame.covers(subj.centre) or frame.intersects(subj.geometry):
                chosen.append(subj)
        chosen.sort(key=lambda item: (-item.domain.population, str(item.id)))
        return tuple(chosen)

    def settlement_by_id(self, settlement_id: UUID) -> Subject[Settlement] | None:
        """Look up one resolved settlement by identity."""
        return self.social.settlement_by_id(settlement_id)

    def ledger_of(self, settlement_id: UUID) -> TradeLedger | None:
        """Economic trade ledger for one settlement, if recorded."""
        return self.social.ledger_of(settlement_id)

    def resolved_social(self) -> CitySocialInputs:
        """Return `social` with `realms` and `cultures` propagated when absent on `social`."""
        realms = self.social.realms if self.social.realms is not None else self.realms
        cultures = self.social.cultures if self.social.cultures is not None else self.cultures
        if realms is self.social.realms and cultures is self.social.cultures:
            return self.social
        return replace(self.social, realms=realms, cultures=cultures)


@dataclass(frozen=True)
class CityRunControls:
    """Seed and author controls driving `city-program` and `city-layout`."""

    seed: int
    program: CityProgramControls = field(default_factory=CityProgramControls)
    layout: CityLayoutControls = field(default_factory=CityLayoutControls)
    pinned_settlements: frozenset[UUID] = frozenset()


def _people_index(cultures: Cultures | None) -> dict[UUID, People]:
    if cultures is None:
        return {}
    by_id: dict[UUID, People] = {placed.id: placed.people for placed in cultures.roster}
    for subj in cultures.origins.resolved:
        by_id.setdefault(subj.domain.id, subj.domain.people)
    return by_id


def build_society_context(settlement: Settlement, inputs: CityInputs) -> CitySocietyContext:
    """Assemble cultural, religious, economic and political context for one settlement."""
    realms = inputs.realms if inputs.realms is not None else inputs.social.realms
    realm = realms.realm_of(settlement.id) if realms is not None else None
    ledger = inputs.ledger_of(settlement.id)
    cultures = inputs.cultures if inputs.cultures is not None else inputs.social.cultures

    raw_culture_shares = (
        realms.local_cultures_of(settlement.id) if realms is not None else ()
    ) or settlement.culture_shares
    raw_faith_shares = (
        realms.local_faiths_of(settlement.id) if realms is not None else ()
    ) or settlement.faith_shares

    by_people = _people_index(cultures)
    peoples_shares = tuple(
        (by_people[pid], share)
        for pid, share in raw_culture_shares
        if pid in by_people and share > 0.0
    )
    by_faith = {f.id: f for f in cultures.faiths} if cultures is not None else {}
    faith_shares = tuple(
        (by_faith[fid], share) for fid, share in raw_faith_shares if fid in by_faith and share > 0.0
    )
    return CitySocietyContext(
        settlement=settlement,
        cultures=cultures,
        realm=realm,
        ledger=ledger,
        peoples_shares=peoples_shares,
        faith_shares=faith_shares,
        has_historic_conflict=realm is not None and settlement.id in realm.contested_ids,
    )


def build_naming_spec(society: CitySocietyContext) -> NamingSpec:
    """Extract cultural naming voices and substrate names for one city's toponymy."""
    rows: list[VoiceRow] = []
    for people, _ in society.resolved_peoples():
        lang = people.language
        rows.append((lang.profile, lang.drift, lang.substrate, tuple(lang.blend)))
    substrates = tuple(ending.name for ending in society.resolved_substrates())
    return NamingSpec(voice_rows=tuple(rows), substrate_names=substrates)


def wall_pressures(society: CitySocietyContext) -> tuple[float, float, float]:
    """Return `(conflict_intensity, trade_openness, war_fortification)` for wall synthesis."""
    peoples = society.resolved_peoples()
    if peoples:
        trade_open = sum(p.trade.openness * share for p, share in peoples)
        war_fort = sum(p.war.fortification * share for p, share in peoples)
    else:
        trade_open = DEFAULT_TRADE_OPENNESS
        war_fort = DEFAULT_WAR_FORTIFICATION
    supports = society.site_supports()
    trade_open = min(1.0, max(0.0, 0.7 * trade_open + 0.3 * max(supports.harbor, supports.access)))
    war_fort = min(1.0, max(0.0, 0.75 * war_fort + 0.25 * supports.defense))
    return society.conflict_intensity(), trade_open, war_fort


def run_city_program(
    selection_bounds: Bounds, inputs: CityInputs, controls: CityRunControls
) -> CityProgram:
    """Run `city-program`: organic city bodies, civic charters, wards and 3-way destinations."""
    bodies: list[CityBody] = []
    charters: list[CityCharter] = []
    districts: list[DistrictProgram] = []
    destinations: list[CityDestination] = []

    social = inputs.resolved_social()
    for subj in inputs.eligible_settlements(selection_bounds, controls.pinned_settlements):
        ground = build_city_ground(subj, selection_bounds, inputs.physical, social, inputs.magic)
        body = form_body(ground, subj, controls.layout, controls.seed)
        if body.area_m2 <= 0.0:
            continue
        society = build_society_context(subj.domain, inputs)
        single = generate_city_program(ground, body, society, controls.program, controls.seed)
        bodies.extend(single.bodies)
        charters.extend(single.charters)
        districts.extend(single.districts)
        destinations.extend(single.destinations)

    return CityProgram(
        bodies=tuple(bodies),
        charters=tuple(charters),
        districts=tuple(districts),
        destinations=tuple(destinations),
    )


def run_city_layout(
    selection_bounds: Bounds,
    program: CityProgram,
    inputs: CityInputs,
    controls: CityRunControls,
) -> CityLayout:
    """Run `city-layout`: reserves, cost-grid ways, multi-era walls and global tract partition."""
    all_bodies: list[CityBody] = []
    all_districts: list[District] = []
    all_tracts: list[CityTract] = []
    all_works: list[CityWork] = []

    social = inputs.resolved_social()
    for body in program.bodies:
        subj = inputs.settlement_by_id(body.settlement_id)
        if subj is None or body.area_m2 <= 0.0:
            continue
        ground = build_city_ground(subj, selection_bounds, inputs.physical, social, inputs.magic)
        society = build_society_context(subj.domain, inputs)
        reserves = shape_reserves(ground, body, program, controls.layout, controls.seed)
        ways = route_ways(
            ground,
            body,
            program,
            reserves,
            WaysOptions(seed=controls.seed, controls=controls.layout),
        )
        conflict, trade_open, war_fort = wall_pressures(society)
        walls = enclose_city(
            ground,
            body,
            program,
            WallContext(
                reserves=reserves,
                ways=ways,
                controls=controls.layout,
                conflict_intensity=conflict,
                trade_openness=trade_open,
                war_fortification=war_fort,
                is_fortress=subj.domain.role is SettlementRole.FORTRESS,
                population=subj.domain.population,
            ),
            controls.seed,
        )
        naming = build_naming_spec(society)
        layout = compose_layout(
            ground,
            body,
            program,
            PartitionBarriers(reserves=reserves, ways=ways, walls=walls),
            PartitionOptions(
                seed=controls.seed,
                population=subj.domain.population,
                controls=controls.layout,
                naming=naming,
            ),
        )
        all_bodies.extend(layout.bodies)
        all_districts.extend(layout.districts)
        all_tracts.extend(layout.tracts)
        all_works.extend(layout.works)

    return CityLayout(
        bodies=tuple(all_bodies),
        districts=tuple(all_districts),
        tracts=tuple(all_tracts),
        works=tuple(all_works),
    )


__all__ = [
    "CityClimateInputs",
    "CityInputs",
    "CityMagicInputs",
    "CityPhysicalInputs",
    "CityRunControls",
    "CitySocialInputs",
    "build_city_ground",
    "run_city_layout",
    "run_city_program",
]
