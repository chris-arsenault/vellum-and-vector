"""Regional and local M2 refinement: inherit parent settlements and found the lesser places between."""

from dataclasses import dataclass, replace
from math import hypot
from uuid import UUID

import numpy as np
from shapely import Point

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.catalogues.settlements import SettlementControls
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.families import settlements as settlement_family
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.products.civilization import Civilization
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.realms import Realms, Ways
from atlas.generation.copperhead.products.settlements import (
    CorridorLink,
    Settlement,
    Settlements,
)
from atlas.generation.copperhead.subjects import Subject

from .found import Standing, found_places
from .ground import SettlementGround
from .loci import Candidate, discover_candidates
from .populate import RegionalPopulationContext, populate_regional_settlements
from .select import SelectedSite, place_pin

METRES_PER_KM = 1000.0
MARINE_CHECK_SAMPLES = 10
CORRIDOR_RESOLVE_KM_MULT = 14.0
MIN_CORRIDOR_KM = 12.0


@dataclass(frozen=True)
class RegionalSettlementContext:
    """Immediate-parent context needed to populate finer settlements on a child region."""

    seed: int
    controls: SettlementControls
    civil: Civilization
    parent_span_m: float | None = None
    parent_ways: Ways | None = None
    parent_realms: Realms | None = None


def refine_settlements(
    view: View,
    prior: Settlements,
    ground: SettlementGround,
    cultures: Cultures,
    ctx: RegionalSettlementContext,
) -> Settlements:
    """Retain parent settlements intact and found the lesser places this map can show."""
    carried = settlement_family.refine(view, prior)
    if not np.any(ground.atlas.dry):
        return carried

    parent_subjects = tuple(carried.places.resolved)
    pinned_sites = _regional_pin_sites(view, parent_subjects, ground, ctx)

    new_sites: list[SelectedSite] = list(pinned_sites)
    if settlement_family.should_refine(view, prior.places):
        standing = Standing(
            parent_subjects,
            tuple(pinned_sites),
            ctx.parent_ways,
            ctx.parent_realms,
            prior.places.resolve_m,
            cultures,
            ctx.civil,
        )
        new_sites.extend(found_places(view, ground, standing, ctx.seed, ctx.controls))

    if not new_sites:
        return carried

    pop_ctx = _population_context(prior, parent_subjects, ctx, ground)
    site_by_id = {site.id: site for site in new_sites}
    populated = tuple(
        replace(item, built_character=bc) if (bc := site_by_id[item.id].built_character) else item
        for item in populate_regional_settlements(tuple(new_sites), cultures, ctx.seed, pop_ctx)
    )
    known_subjects = tuple(
        settlement_family.known(
            item, Point(site_by_id[item.id].point), pinned=site_by_id[item.id].pinned
        )
        for item in populated
    )
    merged = settlement_family.refine(view, prior, known=known_subjects)
    corridors = _regional_corridors(
        carried.corridors,
        tuple(merged.places.resolved),
        view.scale.resolve_m,
    )
    return Settlements(merged.places, corridors)


def _regional_pin_sites(
    view: View,
    parents: tuple[Subject[Settlement], ...],
    ground: SettlementGround,
    ctx: RegionalSettlementContext,
) -> list[SelectedSite]:
    """Build SelectedSite entries for author controls.pins not already established in parent."""
    if not ctx.controls.pins:
        return []
    existing_ids = {s.id for s in parents}
    pending = [
        pin
        for pin in ctx.controls.pins
        if pin.id not in existing_ids and view.frame.covers(Point(pin.point))
    ]
    if not pending:
        return []
    candidates: tuple[Candidate, ...] = discover_candidates(
        ground, ctx.seed, ctx.controls, resolve_m=view.scale.resolve_m
    )
    rolls = keyed(0, "settlements.pin", [key(pin.id, "pop") for pin in pending], 1).ravel()
    return [
        place_pin(pin, candidates, ground, float(rolls[idx]), ctx.controls)
        for idx, pin in enumerate(pending)
    ]


def _population_context(
    prior: Settlements,
    parent_subjects: tuple[Subject[Settlement], ...],
    ctx: RegionalSettlementContext,
    ground: SettlementGround,
) -> RegionalPopulationContext:
    reserved = frozenset(s.domain.name for s in prior.places.resolved)
    anchor_cultures: dict[UUID, tuple[tuple[UUID, float], ...]] = {}
    anchor_faiths: dict[UUID, tuple[tuple[UUID, float], ...]] = {}
    if ctx.parent_realms is not None:
        for subj in parent_subjects:
            if pc := ctx.parent_realms.local_cultures_of(subj.id):
                anchor_cultures[subj.id] = pc
            if pf := ctx.parent_realms.local_faiths_of(subj.id):
                anchor_faiths[subj.id] = pf
    return RegionalPopulationContext(
        anchors=parent_subjects,
        reserved_names=reserved,
        chart=ground.effective_chart(),
        anchor_cultures=anchor_cultures,
        anchor_faiths=anchor_faiths,
        crosses_sea=lambda a, b: _chord_crosses_sea(a, b, ground),
    )


def _chord_crosses_sea(
    a: tuple[float, float],
    b: tuple[float, float],
    ground: SettlementGround,
) -> bool:
    marine = ground.atlas.marine
    for step in range(1, MARINE_CHECK_SAMPLES):
        frac = step / MARINE_CHECK_SAMPLES
        pt = (a[0] + frac * (b[0] - a[0]), a[1] + frac * (b[1] - a[1]))
        row, col = ground.cell_of(pt)
        if bool(marine[row, col]):
            return True
    return False


def _regional_corridors(
    prior_links: tuple[CorridorLink, ...],
    all_subjects: tuple[Subject[Settlement], ...],
    resolve_m: float,
) -> tuple[CorridorLink, ...]:
    """Keep relevant parent pre-road links and add short local feeder links scaled by resolve_m."""
    valid_ids = {s.id for s in all_subjects}
    links: list[CorridorLink] = [
        lk for lk in prior_links if lk.first in valid_ids and lk.second in valid_ids
    ]
    seen = {(min(lk.first, lk.second), max(lk.first, lk.second)) for lk in links}
    max_km = max(MIN_CORRIDOR_KM, CORRIDOR_RESOLVE_KM_MULT * (resolve_m / METRES_PER_KM))
    pts = [(float(s.centre.x), float(s.centre.y)) for s in all_subjects]
    for i, subj in enumerate(all_subjects):
        dists = sorted(
            (hypot(pts[i][0] - pts[j][0], pts[i][1] - pts[j][1]) / METRES_PER_KM, j)
            for j in range(len(all_subjects))
            if j != i
        )
        for d_km, j in dists[:2]:
            if d_km > max_km:
                break
            a, b = subj.id, all_subjects[j].id
            pair_key = (min(a, b), max(a, b))
            if pair_key in seen:
                continue
            seen.add(pair_key)
            links.append(CorridorLink(a, b, round(d_km, 1), "overland"))
    return tuple(links)
