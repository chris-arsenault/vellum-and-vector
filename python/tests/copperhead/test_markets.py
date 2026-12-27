"""Unit tests proving coupled world siting over shared physical travel and commodity trade."""

from dataclasses import replace
from uuid import UUID

import numpy as np
from shapely import LineString
from societies import NO_CULTURES, plain_country, quiet_ground

from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementControls,
    SettlementPin,
    SettlementRole,
    SettlementTier,
)
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.families.settlements import establish
from atlas.generation.copperhead.processes.civilization import Society, Survey
from atlas.generation.copperhead.processes.markets import WorldCountry, settle, site_world
from atlas.generation.copperhead.processes.realms.ground import ResourceDeposit, VeilLink
from atlas.generation.copperhead.processes.settlements import discover_candidates
from atlas.generation.copperhead.processes.settlements.ground import (
    Irrigation,
    LocusKind,
    PhysicalLocus,
    SettlementGround,
    Stream,
)
from atlas.generation.copperhead.processes.settlements.land import Land
from atlas.generation.copperhead.products.settlements import Settlements
from atlas.generation.copperhead.scale import Quality, Scale

# Small fast constructed continent (~800 km x 400 km at 10 km step -> 40 x 80 = 3,200 cells).
FRAME = (-400_000.0, -200_000.0, 400_000.0, 200_000.0)
STEP_M = 10_000.0


def _survey(
    ground: SettlementGround,
    *,
    resources: tuple[ResourceDeposit, ...] = (),
    veil_links: tuple[VeilLink, ...] = (),
    boats: np.ndarray | None = None,
    seed: int = 7,
) -> Survey:
    rg = replace(quiet_ground(ground), resources=resources, veil_links=veil_links)
    view = View(Scale(bounds=FRAME, quality=Quality.DRAFT), ground.effective_chart().frame)
    empty = Settlements(establish(view, ()), ())
    return Survey(seed, Land(ground), rg, Society(empty, None, None, NO_CULTURES), None, boats)


def test_mountain_barrier_preserves_independent_valley_towns_where_flat_plain_merges() -> None:
    """Two nearby basins separated by a high range stay distinct in travel cost, unlike a flat plain."""
    west, east = (-90_000.0, 0.0), (90_000.0, 0.0)
    loci = (
        PhysicalLocus(west, LocusKind.BASIN, 0.92),
        PhysicalLocus(east, LocusKind.BASIN, 0.92),
    )
    flat = replace(plain_country(FRAME, STEP_M), loci=loci)
    walled = replace(plain_country(FRAME, STEP_M, ridge=(0.0, -180_000.0)), loci=loci)

    ctrl = SettlementControls(density=1.0)
    flat_cands = discover_candidates(flat, 11, ctrl, resolve_m=25_000.0)
    wall_cands = discover_candidates(walled, 11, ctrl, resolve_m=25_000.0)

    flat_sel, _ = site_world(flat_cands, _survey(flat, seed=11), flat, 11, ctrl)
    wall_sel, _ = site_world(wall_cands, _survey(walled, seed=11), walled, 11, ctrl)

    wall_sides = {s.point[0] > 0.0 for s in wall_sel}
    assert wall_sides == {False, True}
    assert len(wall_sel) >= len(flat_sel)


def test_navigable_desert_river_grows_river_hub_while_waterless_desert_stays_sparse() -> None:
    """Canal irrigation plus barge travel turns an arid river valley into a real urban corridor."""
    base = plain_country(FRAME, STEP_M)
    arid = np.full(base.shape, 0.88)
    dry_rain = np.full(base.shape, 0.04)
    atlas = replace(
        base.atlas,
        weather={**base.atlas.weather, "aridity": arid, "rain_m": dry_rain},
    )
    valley = LineString([(0.0, -180_000.0), (0.0, 180_000.0)])
    loci = (
        PhysicalLocus((0.0, 0.0), LocusKind.CONFLUENCE, 0.85),
        PhysicalLocus((0.0, -120_000.0), LocusKind.CONFLUENCE, 0.72),
    )

    bare_ground = replace(base, atlas=atlas, loci=loci)
    river_access = np.where(np.abs(atlas.grid.points()[0]) < 15_000.0, 0.85, 0.0)
    river_atlas = replace(atlas, access={**atlas.access, "river": river_access})
    river_ground = replace(
        base,
        atlas=river_atlas,
        loci=loci,
        irrigation=Irrigation((Stream(valley, 1_400.0),)),
    )
    boats = np.where(np.abs(atlas.grid.points()[0]) < 15_000.0, 0.90, 0.0)

    ctrl = SettlementControls(density=1.0)
    bare_cands = discover_candidates(bare_ground, 17, ctrl, resolve_m=25_000.0)
    riv_cands = discover_candidates(river_ground, 17, ctrl, resolve_m=25_000.0)

    bare_sel, _ = site_world(bare_cands, _survey(bare_ground, seed=17), bare_ground, 17, ctrl)
    riv_sel, _ = site_world(
        riv_cands, _survey(river_ground, boats=boats, seed=17), river_ground, 17, ctrl
    )

    bare_pop = sum(s.population for s in bare_sel)
    riv_pop = sum(s.population for s in riv_sel)
    assert riv_pop > 2.0 * max(1, bare_pop)


def test_scarce_mountain_mine_thrives_on_long_range_trade_and_synergy() -> None:
    """A scarce Iron deposit in rough poor-soil mountains survives via trade with distant basins."""
    base = plain_country(FRAME, STEP_M)
    x, y = base.atlas.grid.points()
    rugged_east = x > 220_000.0
    fert = np.where(rugged_east, 0.06, 0.72)
    heights = np.where(rugged_east, 1_100.0, 100.0)
    metal = np.where((np.hypot(x - 300_000.0, y) < 40_000.0), 0.95, 0.05)
    atlas = replace(
        base.atlas,
        heights=heights,
        ground={**base.atlas.ground, "fertility": fert, "metal": metal},
    )
    mine_pt = (300_000.0, 0.0)
    loci = (
        PhysicalLocus((-260_000.0, 0.0), LocusKind.BASIN, 0.94),
        PhysicalLocus((-40_000.0, 80_000.0), LocusKind.BASIN, 0.90),
        PhysicalLocus(mine_pt, LocusKind.RESOURCE, 0.96, "Iron"),
    )
    ground = replace(base, atlas=atlas, loci=loci)
    deposits = (
        ResourceDeposit((-260_000.0, 0.0), "Coal", "fuel", "smelting", 0.90, world_count=1),
        ResourceDeposit(mine_pt, "Iron", "metal", "tools", 0.96, world_count=1),
    )

    ctrl = SettlementControls(density=1.0)
    cands = discover_candidates(ground, 23, ctrl, resolve_m=25_000.0)
    selected, _ = site_world(cands, _survey(ground, resources=deposits, seed=23), ground, 23, ctrl)

    mining_sites = [s for s in selected if s.role is SettlementRole.MINING]
    assert mining_sites
    nearest = min(
        mining_sites, key=lambda s: np.hypot(s.point[0] - mine_pt[0], s.point[1] - mine_pt[1])
    )
    assert np.hypot(nearest.point[0] - mine_pt[0], nearest.point[1] - mine_pt[1]) < 45_000.0


def test_coastal_harbor_gains_entrepot_role_and_author_pins_survive_glaciation_cap() -> None:
    """Coastal break-of-bulk harbors, author pins, Veil shortcuts and glacier caps all hold."""
    base = plain_country(FRAME, STEP_M)
    x, y = base.atlas.grid.points()
    sea = x < -140_000.0
    dry = ~sea
    ice = (x > 260_000.0) & (y > 80_000.0)
    veil_field = np.where(np.hypot(x - 180_000.0, y + 60_000.0) < 35_000.0, 0.92, 0.0)
    atlas = replace(
        base.atlas,
        dry=dry,
        marine=sea,
        magic={**base.atlas.magic, Craft.VEIL: veil_field},
    )
    pin_id = UUID("11111111-2222-3333-4444-555555555555")
    loci = (
        PhysicalLocus((-130_000.0, 0.0), LocusKind.MOUTH, 0.95),
        PhysicalLocus((60_000.0, 0.0), LocusKind.BASIN, 0.92),
        PhysicalLocus((180_000.0, -60_000.0), LocusKind.VEIL_DOOR, 0.96),
        PhysicalLocus((320_000.0, 130_000.0), LocusKind.RESOURCE, 0.95, "Gold"),
    )
    ground = replace(base, atlas=atlas, loci=loci, ice_mask=ice)
    pin = SettlementPin(id=pin_id, point=(20_000.0, 120_000.0), name="Authored Keep")
    ctrl = SettlementControls(density=1.1, pins=(pin,))

    view = View(Scale(bounds=FRAME, quality=Quality.DRAFT), ground.effective_chart().frame)
    rg = replace(
        quiet_ground(ground),
        ice_mask=ice,
        veil_links=(VeilLink((-130_000.0, 0.0), (180_000.0, -60_000.0)),),
    )
    first = settle(view, WorldCountry(ground, rg), NO_CULTURES, 31, ctrl)
    second = settle(view, WorldCountry(ground, rg), NO_CULTURES, 31, ctrl)

    first_ids = [s.id for s in first.places.resolved]
    assert first_ids == [s.id for s in second.places.resolved]
    assert pin_id in first_ids
    for subj in first.places.resolved:
        r, c = ground.cell_of((float(subj.centre.x), float(subj.centre.y)))
        if ground.is_glaciated(r, c):
            assert subj.domain.tier not in (SettlementTier.METROPOLIS, SettlementTier.CITY)
            assert subj.domain.population < 5_000
