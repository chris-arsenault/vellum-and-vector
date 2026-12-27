"""Unit tests proving density-driven siting, physical causes and Age-of-Discovery mixing for M2 Settlements."""

from collections import Counter
from dataclasses import dataclass, field, replace
from uuid import UUID

import numpy as np
import pytest
from pydantic import TypeAdapter, ValidationError
from shapely import LineString, Point, box
from societies import NO_CULTURES, field_over, places, roads, town

from atlas.generation import checkpoint
from atlas.generation.catalogues import catalogues, query
from atlas.generation.copperhead.arrays import Mask
from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls
from atlas.generation.copperhead.catalogues.cultures.land import (
    Access,
    Craft,
    Ground,
    Land,
    Weather,
)
from atlas.generation.copperhead.catalogues.foundings import Reason
from atlas.generation.copperhead.catalogues.realms import PolityForm, WayKind
from atlas.generation.copperhead.catalogues.settlements import (
    ROLES,
    URBAN_POPULATION_GATE,
    SettlementControls,
    SettlementPin,
    SettlementRole,
    SettlementTier,
    SiteSupports,
    tier_for_population,
)
from atlas.generation.copperhead.families import foundings
from atlas.generation.copperhead.families.foundings import Founding, Foundings
from atlas.generation.copperhead.families.resolution import View, addressable
from atlas.generation.copperhead.families.settlements import refine
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.civilization import Society
from atlas.generation.copperhead.processes.cultures import settle as settle_cultures
from atlas.generation.copperhead.processes.cultures.sampling import Atlas
from atlas.generation.copperhead.processes.settlements import (
    RegionalSettlementContext,
    place,
)
from atlas.generation.copperhead.processes.settlements import (
    refine as refine_settlements,
)
from atlas.generation.copperhead.processes.settlements.carriers import Country
from atlas.generation.copperhead.processes.settlements.develop import (
    SiteAccess,
    SiteEcology,
    SiteEnvironment,
    develop_local_site,
    normalize_traffic,
)
from atlas.generation.copperhead.processes.settlements.ground import (
    EcosystemRegion,
    Irrigation,
    LocusKind,
    PhysicalLocus,
    SettlementGround,
    Stream,
)
from atlas.generation.copperhead.processes.settlements.land import Land as Lie
from atlas.generation.copperhead.processes.settlements.land import Road, Town
from atlas.generation.copperhead.processes.settlements.loci import Candidate, discover_candidates
from atlas.generation.copperhead.processes.settlements.surroundings import Surroundings
from atlas.generation.copperhead.products.realms import Realm, Realms, Way, Ways
from atlas.generation.copperhead.products.settlements import Settlements
from atlas.generation.copperhead.scale import Quality, Scale
from atlas.generation.copperhead.subjects import Family, Radii, Subject
from atlas.generation.tables import ItemOdds


def _synthetic_ground(
    width_m: float = 3_000_000.0, height_m: float = 2_000_000.0
) -> SettlementGround:
    step = 25_000.0
    xs = np.arange(-width_m / 2, width_m / 2, step, dtype=np.float64)
    ys = np.arange(-height_m / 2, height_m / 2, step, dtype=np.float64)
    grid = Grid(xs, ys, step)
    ny, nx = len(ys), len(xs)
    xx, yy = np.meshgrid(xs, ys)

    # Central continent surrounded by marine margins, with a mountain belt in the north.
    dry = (np.abs(xx) < width_m * 0.42) & (np.abs(yy) < height_m * 0.40)
    marine = ~dry
    ridge = np.exp(-(((yy - height_m * 0.22) / (height_m * 0.12)) ** 2))
    heights = np.where(dry, 120.0 + 1100.0 * ridge, -400.0)

    warmth = np.full((ny, nx), 16.0, dtype=np.float64) - 6.0 * (yy / height_m)
    season = np.full((ny, nx), 14.0, dtype=np.float64)
    rain = np.full((ny, nx), 1.0, dtype=np.float64)
    aridity = np.clip(0.18 + 0.25 * (xx / width_m), 0.05, 0.70)
    fertility = np.where(
        dry,
        np.clip(
            0.70 - 0.45 * ridge + 0.16 * np.sin(xx / 280_000.0) * np.cos(yy / 280_000.0),
            0.1,
            0.95,
        ),
        0.0,
    )
    wooded = np.where(dry, 0.35, 0.0)
    stone = np.where(dry, np.clip(0.20 + 0.65 * ridge, 0.0, 1.0), 0.0)
    metal = np.where(dry, np.clip(0.05 + 0.80 * ridge, 0.0, 1.0), 0.0)
    clay = np.where(dry, 0.35, 0.0)
    river = np.where(dry & (np.abs(xx) < 120_000.0), 0.85, 0.15)
    beasts = np.where(dry, 0.15, 0.0)
    magic = {c: np.zeros((ny, nx), dtype=np.float64) for c in Craft}
    magic[Craft.FIRE] = np.where(dry & (ridge > 0.6), 0.75, 0.0)
    magic[Craft.HALLOWED] = np.where(
        dry & (np.hypot(xx - width_m * 0.25, yy + height_m * 0.18) < 120_000.0), 0.90, 0.0
    )

    atlas = Atlas(
        grid=grid,
        wraps=False,
        dry=dry,
        marine=marine,
        heights=heights,
        weather={"warmth_c": warmth, "season_c": season, "rain_m": rain, "aridity": aridity},
        ground={
            "fertility": fertility,
            "wooded": wooded,
            "stone": stone,
            "clay": clay,
            "metal": metal,
        },
        access={"coast": marine.astype(float), "river": river, "beasts": beasts},
        magic=magic,
    )

    loci = (
        PhysicalLocus((0.0, -height_m * 0.38), LocusKind.MOUTH, 0.95, "estuary"),
        PhysicalLocus((-width_m * 0.40, 0.0), LocusKind.MOUTH, 0.88, "estuary"),
        PhysicalLocus((width_m * 0.40, -height_m * 0.10), LocusKind.MOUTH, 0.86, "bird-foot"),
        PhysicalLocus((0.0, 0.0), LocusKind.CONFLUENCE, 0.85),
        PhysicalLocus((-width_m * 0.20, height_m * 0.22), LocusKind.RESOURCE, 0.92, "Iron"),
        PhysicalLocus((width_m * 0.25, -height_m * 0.18), LocusKind.SANCTUARY, 0.92),
        PhysicalLocus((width_m * 0.18, height_m * 0.20), LocusKind.VEIL_DOOR, 0.90),
    )
    area_km2 = float(dry.sum()) * (step / 1000.0) ** 2
    return SettlementGround(atlas=atlas, loci=loci, area_km2=area_km2)


def _view_for(ground: SettlementGround) -> View:
    g = ground.atlas.grid
    bounds = (float(g.x[0]), float(g.y[0]), float(g.x[-1]), float(g.y[-1]))
    return View(Scale(bounds=bounds), box(*bounds), None)


def test_settlements_scale_with_density_and_area_without_hard_caps() -> None:
    small = _synthetic_ground(2_400_000.0, 1_600_000.0)
    large = _synthetic_ground(5_000_000.0, 3_200_000.0)

    view_s, view_l = _view_for(small), _view_for(large)
    cult_s = settle_cultures(view_s, small.atlas.survey(7), seed=7, options=CultureControls())
    cult_l = settle_cultures(view_l, large.atlas.survey(7), seed=7, options=CultureControls())

    low_d = place(view_s, small, cult_s, seed=7, controls=SettlementControls(density=0.6))
    high_d = place(view_s, small, cult_s, seed=7, controls=SettlementControls(density=2.2))
    big_w = place(view_l, large, cult_l, seed=7, controls=SettlementControls(density=1.0))

    assert len(high_d.places.resolved) > len(low_d.places.resolved)
    assert len(big_w.places.resolved) > len(low_d.places.resolved)


def test_settlements_respect_physical_siting_roles_names_and_urban_gate() -> None:
    ground = _synthetic_ground()
    view = _view_for(ground)
    cultures = settle_cultures(view, ground.atlas.survey(13), seed=13, options=CultureControls())
    result = place(view, ground, cultures, seed=13, controls=SettlementControls())
    settled = [s.domain for s in result.places.resolved]

    assert len(settled) >= 5
    names = [item.name for item in settled]
    assert len(names) == len(set(names)), "Duplicate settlement names generated"

    roles = {item.role for item in settled}
    assert SettlementRole.HARBOR in roles
    assert any(
        r in roles
        for r in (SettlementRole.SANCTUARY, SettlementRole.MINING, SettlementRole.ARCANE_PORT)
    )

    for item in settled:
        assert item.urban_capable is (item.population >= URBAN_POPULATION_GATE)
        assert item.causes
        assert item.culture_shares
        assert abs(sum(sh for _, sh in item.culture_shares) - 1.0) <= 0.02
        facts = item.facts()
        assert "tier" in facts
        assert "role" in facts
        assert "supports" in facts

    # Cosmopolitan Age-of-Discovery ultra-hubs host a wide cross-section of non-isolationist peoples.
    metros = [item for item in settled if item.tier is SettlementTier.METROPOLIS]
    urban = [
        item for item in settled if item.tier in (SettlementTier.METROPOLIS, SettlementTier.CITY)
    ]
    assert urban
    if metros:
        assert max(len(item.culture_shares) for item in metros) >= 6
    else:
        assert max(len(item.culture_shares) for item in urban) >= 4


def test_settlement_pins_and_regional_refinement_preserve_identities() -> None:
    ground = _synthetic_ground()
    view = _view_for(ground)
    cultures = settle_cultures(view, ground.atlas.survey(19), seed=19, options=CultureControls())
    pin_id = UUID("22222222-3333-4444-5555-666666666666")
    controls = SettlementControls(
        pins=(
            SettlementPin(
                id=pin_id,
                point=(0.0, 0.0),
                name="Highgate",
                tier=SettlementTier.METROPOLIS,
                role=SettlementRole.RIVER_HUB,
            ),
        )
    )
    world_res = place(view, ground, cultures, seed=19, controls=controls)
    found = {s.id: s.domain for s in world_res.places.resolved}
    assert pin_id in found
    assert found[pin_id].name == "Highgate"
    assert found[pin_id].tier is SettlementTier.METROPOLIS
    assert found[pin_id].role is SettlementRole.RIVER_HUB

    crop = box(-500_000.0, -500_000.0, 500_000.0, 500_000.0)
    child_view = View(Scale(bounds=(-500_000.0, -500_000.0, 500_000.0, 500_000.0)), crop, None)
    refined = refine(child_view, world_res)
    refined_ids = {s.id for s in refined.places.resolved}
    assert pin_id in refined_ids


def test_settlement_roles_catalogue_lists_and_weighs_for_ui() -> None:
    by_id = {cat.id: cat for cat in catalogues()}
    assert "settlementRoles" in by_id
    table = by_id["settlementRoles"]
    assert table.group == "towns"
    assert [item.id for item in table.items] == [r.key.value for r in ROLES]

    oasis_odds = TypeAdapter(list[ItemOdds]).validate_python(
        query(
            {
                "method": "odds",
                "request": {
                    "catalogue": "settlementRoles",
                    "inputs": "SiteSupports",
                    "values": {"oasis": 0.92, "access": 0.4},
                },
            }
        )
    )
    top = max(oasis_odds, key=lambda row: row.weight)
    assert top.id == SettlementRole.OASIS.value


def test_desert_oasis_and_mushroom_forest_settlements_emerge() -> None:
    base = _synthetic_ground()
    atlas = base.atlas
    # Make eastern side arid stone desert with a permanent oasis lake, and western side an ember mushroom forest.
    xx, _ = np.meshgrid(atlas.grid.x, atlas.grid.y)
    aridity = np.where(xx > 250_000.0, 0.78, 0.14)
    mod_atlas = Atlas(
        grid=atlas.grid,
        wraps=atlas.wraps,
        dry=atlas.dry,
        marine=atlas.marine,
        heights=atlas.heights,
        weather={**atlas.weather, "aridity": aridity},
        ground=atlas.ground,
        access=atlas.access,
        magic=atlas.magic,
    )
    ecosystems = (
        EcosystemRegion(box(250_000.0, -900_000.0, 1_400_000.0, 900_000.0), "stone desert"),
        EcosystemRegion(
            box(-1_400_000.0, -900_000.0, -250_000.0, 900_000.0), "ember mushroom forest"
        ),
    )
    loci = (
        *base.loci,
        PhysicalLocus((750_000.0, 0.0), LocusKind.LAKE_OUTLET, 0.94),
        PhysicalLocus((-750_000.0, 0.0), LocusKind.BASIN, 0.72),
    )
    ground = SettlementGround(
        atlas=mod_atlas, loci=loci, area_km2=base.area_km2, ecosystems=ecosystems
    )
    view = _view_for(ground)
    cultures = settle_cultures(view, mod_atlas.survey(29), seed=29, options=CultureControls())
    settled = [
        s.domain
        for s in place(
            view, ground, cultures, seed=29, controls=SettlementControls()
        ).places.resolved
    ]

    roles = {item.role for item in settled}
    assert SettlementRole.OASIS in roles
    assert SettlementRole.SPORE_HAVEN in roles
    spore = next(item for item in settled if item.role is SettlementRole.SPORE_HAVEN)
    assert spore.ecosystem == "ember mushroom forest"
    assert "stipe" in spore.built_character or "chitin" in spore.built_character


def test_a_great_river_draws_people_in_a_desert_and_changes_little_in_wet_country() -> None:
    base = _synthetic_ground()
    here = PhysicalLocus((500_000.0, 0.0), LocusKind.CONFLUENCE, 0.7)
    valley = LineString([(500_000.0, -300_000.0), (500_000.0, 300_000.0)])

    def supports(rain_m: float, flow: float) -> SiteSupports:
        weather = {**base.atlas.weather, "rain_m": np.full(base.shape, rain_m)}
        access = {**base.atlas.access, "river": np.zeros(base.shape)}
        ground = replace(
            base,
            atlas=replace(base.atlas, weather=weather, access=access),
            loci=(here,),
            irrigation=Irrigation((Stream(valley, flow),)),
        )
        found = discover_candidates(ground, 29, SettlementControls())
        site = next(c for c in found if c.primary_locus is LocusKind.CONFLUENCE)
        return site.supports

    bare, brook, great = (supports(0.05, flow) for flow in (0.0, 5.0, 300.0))
    wet_bare, wet_great = supports(1.2, 0.0), supports(1.2, 300.0)
    assert great.farmland > 2 * bare.farmland
    assert great.farmland > brook.farmland > bare.farmland
    assert great.access > brook.access > bare.access
    assert wet_great.farmland - wet_bare.farmland < 0.1 * (great.farmland - bare.farmland)
    assert wet_great.access - wet_bare.access < 0.1 * (great.access - bare.access)


def test_physical_and_cultural_integrity_invariants() -> None:
    """Lock the adversarial invariants: no inland harbors, no cold oases, no ocean overland links."""
    base = _synthetic_ground()
    atlas = base.atlas
    xx, yy = np.meshgrid(atlas.grid.x, atlas.grid.y)
    # Cold sub-arctic dry north (should NOT become warm desert oases or Metropolises).
    warmth = np.where(yy > 450_000.0, 1.5, 18.0)
    aridity = np.where(xx > 300_000.0, 0.72, 0.15)
    mod_atlas = Atlas(
        grid=atlas.grid,
        wraps=atlas.wraps,
        dry=atlas.dry,
        marine=atlas.marine,
        heights=atlas.heights,
        weather={**atlas.weather, "warmth_c": warmth, "aridity": aridity},
        ground=atlas.ground,
        access=atlas.access,
        magic=atlas.magic,
    )
    loci = (
        *base.loci,
        PhysicalLocus((650_000.0, 600_000.0), LocusKind.LAKE_OUTLET, 0.95),
    )
    ground = SettlementGround(atlas=mod_atlas, loci=loci, area_km2=base.area_km2)
    view = _view_for(ground)
    cultures = settle_cultures(view, mod_atlas.survey(31), seed=31, options=CultureControls())
    result = place(view, ground, cultures, seed=31, controls=SettlementControls())
    by_id = {s.id: s for s in result.places.resolved}

    for subj in result.places.resolved:
        d = subj.domain
        c = subj.geometry.centroid
        pt = (float(c.x), float(c.y))
        row, col = ground.cell_of(pt)
        land = ground.land_at(pt)
        if d.role is SettlementRole.HARBOR:
            r0, r1 = max(0, row - 2), min(ground.shape[0], row + 3)
            c0, c1 = max(0, col - 2), min(ground.shape[1], col + 3)
            assert bool(mod_atlas.marine[r0:r1, c0:c1].any()), f"Inland harbor {d.name}"
        assert d.tier is tier_for_population(d.population)
        if d.role is SettlementRole.OASIS:
            assert land.weather.warmth_c > 8.0, f"Sub-arctic oasis {d.name}"
        if d.tier is SettlementTier.METROPOLIS:
            assert land.weather.warmth_c > 5.0, f"Freezing metropolis {d.name}"

    for link in result.corridors:
        if link.mode != "overland":
            continue
        p1, p2 = by_id[link.first].geometry.centroid, by_id[link.second].geometry.centroid
        hits = sum(
            1
            for k in range(1, 17)
            if bool(
                mod_atlas.marine[
                    ground.cell_of(
                        (
                            float(p1.x + (k / 17.0) * (p2.x - p1.x)),
                            float(p1.y + (k / 17.0) * (p2.y - p1.y)),
                        )
                    )
                ]
            )
        )
        assert hits < 2, f"Overland corridor crossed open ocean ({hits} marine cells)"


def test_regional_settlement_refinement_preserves_parents_and_adds_finer_towns() -> None:
    world_ground = _synthetic_ground(3_000_000.0, 2_000_000.0)
    world_view = _view_for(world_ground)
    cultures = settle_cultures(
        world_view, world_ground.atlas.survey(19), seed=19, options=CultureControls()
    )
    world_res = place(
        world_view, world_ground, cultures, seed=19, controls=SettlementControls(density=1.1)
    )

    # Finer zoomed child ground (~1/3 span) with additional local creeks, coves and passes.
    child_bounds = (-750_000.0, -550_000.0, 450_000.0, 450_000.0)
    step = 12_000.0
    xs = np.arange(child_bounds[0], child_bounds[2], step, dtype=np.float64)
    ys = np.arange(child_bounds[1], child_bounds[3], step, dtype=np.float64)
    xx, yy = np.meshgrid(xs, ys)
    dry = np.ones_like(xx, dtype=bool)
    marine = np.zeros_like(xx, dtype=bool)
    heights = 120.0 + 350.0 * np.exp(-(((yy - 250_000.0) / 140_000.0) ** 2))
    child_atlas = Atlas(
        grid=Grid(xs, ys, step),
        wraps=False,
        dry=dry,
        marine=marine,
        heights=heights,
        weather={
            "warmth_c": np.full_like(heights, 16.5),
            "season_c": np.full_like(heights, 13.0),
            "rain_m": np.full_like(heights, 1.1),
            "aridity": np.full_like(heights, 0.18),
        },
        ground={
            "fertility": np.full_like(heights, 0.78),
            "wooded": np.full_like(heights, 0.35),
            "stone": np.full_like(heights, 0.40),
            "clay": np.full_like(heights, 0.40),
            "metal": np.where(yy > 150_000.0, 0.85, 0.20),
        },
        access={
            "coast": np.zeros_like(heights),
            "river": np.where(np.abs(xx) < 80_000.0, 0.88, 0.25),
            "beasts": np.full_like(heights, 0.10),
        },
        magic={c: np.zeros_like(heights) for c in Craft},
    )
    local_loci = (
        PhysicalLocus((-420_000.0, -180_000.0), LocusKind.CONFLUENCE, 0.90),
        PhysicalLocus((240_000.0, 120_000.0), LocusKind.CONFLUENCE, 0.88),
        PhysicalLocus((-180_000.0, 260_000.0), LocusKind.RESOURCE, 0.92, "Iron"),
        PhysicalLocus((180_000.0, -320_000.0), LocusKind.BASIN, 0.86),
        PhysicalLocus((-520_000.0, 190_000.0), LocusKind.SADDLE, 0.88),
    )
    child_ground = SettlementGround(
        atlas=child_atlas,
        loci=local_loci,
        area_km2=float(dry.sum()) * (step / 1000.0) ** 2,
    )
    child_view = View(Scale(bounds=child_bounds), box(*child_bounds), None)
    ctx = RegionalSettlementContext(
        seed=19,
        controls=SettlementControls(density=1.1),
        civil=field_over(child_ground, Society(world_res, None, None, cultures)),
        parent_span_m=world_view.scale.span,
    )
    refined = refine_settlements(child_view, world_res, child_ground, cultures, ctx)

    parent_in_crop = {
        s.id: s.domain for s in world_res.places.resolved if child_view.frame.covers(s.centre)
    }
    refined_by_id = {s.id: s.domain for s in refined.places.resolved}
    for pid, orig in parent_in_crop.items():
        assert pid in refined_by_id
        assert refined_by_id[pid].name == orig.name
        assert refined_by_id[pid].population == orig.population

    new_sites = [s.domain for s in refined.places.resolved if s.id not in parent_in_crop]
    assert new_sites, "Expected finer regional towns/villages to emerge on zoomed child ground"
    all_names = [s.domain.name for s in refined.places.resolved]
    assert len(all_names) == len(set(all_names)), "Regional settlement name collision"
    for item in new_sites:
        assert item.tier is tier_for_population(item.population)
        assert item.culture_shares
        assert item.causes


def test_settlement_spatial_fields_are_seam_continuous_and_negative_seed_safe() -> None:
    base = _synthetic_ground(3_000_000.0, 2_000_000.0)
    west = float(base.atlas.grid.x[0])
    width = len(base.atlas.grid.x) * base.atlas.grid.step
    south = float(base.atlas.grid.y[0])
    north = south + len(base.atlas.grid.y) * base.atlas.grid.step
    chart = Scale(bounds=(west, south, west + width, north), cylindrical=True)
    wrapping_atlas = Atlas(
        grid=base.atlas.grid,
        wraps=True,
        dry=base.atlas.dry,
        marine=base.atlas.marine,
        heights=base.atlas.heights,
        weather=base.atlas.weather,
        ground=base.atlas.ground,
        access=base.atlas.access,
        magic=base.atlas.magic,
    )
    ground = SettlementGround(
        atlas=wrapping_atlas,
        loci=base.loci,
        area_km2=base.area_km2,
        chart=chart,
    )

    seam_ground = SettlementGround(
        atlas=Atlas(
            grid=base.atlas.grid,
            wraps=True,
            dry=np.ones_like(base.atlas.dry, dtype=bool),
            marine=np.zeros_like(base.atlas.marine, dtype=bool),
            heights=np.full_like(base.atlas.heights, 120.0),
            weather={
                "warmth_c": np.full_like(base.atlas.heights, 16.0),
                "season_c": np.full_like(base.atlas.heights, 12.0),
                "rain_m": np.full_like(base.atlas.heights, 1.0),
                "aridity": np.full_like(base.atlas.heights, 0.2),
            },
            ground=base.atlas.ground,
            access=base.atlas.access,
            magic=base.atlas.magic,
        ),
        loci=(
            PhysicalLocus((west + 1.0, 0.0), LocusKind.CONFLUENCE, 0.9),
            PhysicalLocus((west + width - 1.0, 0.0), LocusKind.CONFLUENCE, 0.9),
        ),
        area_km2=base.area_km2,
        chart=chart,
    )
    cands = discover_candidates(seam_ground, seed=-42, controls=SettlementControls())
    west_cand = min(cands, key=lambda c: abs(c.point[0] - (west + 1.0)) + abs(c.point[1]))
    east_cand = min(cands, key=lambda c: abs(c.point[0] - (west + width - 1.0)) + abs(c.point[1]))
    assert abs(west_cand.regional_bias - east_cand.regional_bias) < 1e-4

    view = View(chart, box(*chart.bounds), None)
    cultures = settle_cultures(
        view, wrapping_atlas.survey(-42), seed=-42, options=CultureControls()
    )
    placed = place(view, ground, cultures, seed=-42, controls=SettlementControls())
    assert placed.places.resolved


def _child_settlement_ground(
    bounds: tuple[float, float, float, float],
    step: float,
    loci: tuple[PhysicalLocus, ...],
) -> SettlementGround:
    xs = np.arange(bounds[0], bounds[2], step, dtype=np.float64)
    ys = np.arange(bounds[1], bounds[3], step, dtype=np.float64)
    xx, yy = np.meshgrid(xs, ys)
    dry = np.ones_like(xx, dtype=bool)
    marine = np.zeros_like(xx, dtype=bool)
    cx = 0.5 * (bounds[0] + bounds[2])
    cy = 0.5 * (bounds[1] + bounds[3])
    span = max(1.0, bounds[2] - bounds[0])
    heights = 120.0 + 320.0 * np.exp(-(((yy - (cy + 0.25 * span)) / (0.14 * span)) ** 2))
    child_atlas = Atlas(
        grid=Grid(xs, ys, step),
        wraps=False,
        dry=dry,
        marine=marine,
        heights=heights,
        weather={
            "warmth_c": np.full_like(heights, 16.5),
            "season_c": np.full_like(heights, 13.0),
            "rain_m": np.full_like(heights, 1.1),
            "aridity": np.full_like(heights, 0.18),
        },
        ground={
            "fertility": np.full_like(heights, 0.80),
            "wooded": np.full_like(heights, 0.35),
            "stone": np.full_like(heights, 0.40),
            "clay": np.full_like(heights, 0.40),
            "metal": np.where(yy > cy + 0.15 * span, 0.85, 0.20),
        },
        access={
            "coast": np.zeros_like(heights),
            "river": np.where(np.abs(xx - cx) < 0.08 * span, 0.88, 0.25),
            "beasts": np.full_like(heights, 0.10),
        },
        magic={c: np.zeros_like(heights) for c in Craft},
    )
    return SettlementGround(
        atlas=child_atlas,
        loci=loci,
        area_km2=float(dry.sum()) * (step / 1000.0) ** 2,
    )


def test_settlement_offscreen_catchment_quality_refine_pins_and_checkpoint() -> None:
    world_ground = _synthetic_ground(3_000_000.0, 2_000_000.0)
    bounds = (
        float(world_ground.atlas.grid.x[0]),
        float(world_ground.atlas.grid.y[0]),
        float(world_ground.atlas.grid.x[-1]),
        float(world_ground.atlas.grid.y[-1]),
    )
    draft_view = View(Scale(bounds=bounds, quality=Quality.DRAFT), box(*bounds), None)
    cultures = settle_cultures(
        draft_view, world_ground.atlas.survey(19), seed=19, options=CultureControls()
    )
    metro_id = UUID("22222222-aaaa-4bbb-8ccc-000000000001")
    world_res = place(
        draft_view,
        world_ground,
        cultures,
        seed=19,
        controls=SettlementControls(
            density=1.1,
            pins=(
                SettlementPin(
                    id=metro_id,
                    point=(-650_000.0, 0.0),
                    name="Grandseat",
                    tier=SettlementTier.METROPOLIS,
                    role=SettlementRole.RIVER_HUB,
                ),
            ),
        ),
    )

    # Off-screen metropolis just outside child frame survives via Effect(kind="catchment").
    crop_bounds = (-400_000.0, -400_000.0, 500_000.0, 400_000.0)
    crop_view = View(Scale(bounds=crop_bounds, quality=Quality.DRAFT), box(*crop_bounds), None)
    carried = refine(crop_view, world_res)
    assert metro_id in {s.id for s in carried.places.resolved}
    assert addressable(carried.places)

    # Raising quality DRAFT -> FINE at identical bounds refines without a zoom-ratio cutoff.
    fine_view = View(Scale(bounds=bounds, quality=Quality.FINE), box(*bounds), None)
    reg_pin_id = UUID("22222222-aaaa-4bbb-8ccc-000000000002")
    fine_res = refine_settlements(
        fine_view,
        world_res,
        world_ground,
        cultures,
        RegionalSettlementContext(
            seed=19,
            civil=field_over(world_ground, Society(world_res, None, None, cultures)),
            controls=SettlementControls(
                density=1.1,
                pins=(
                    SettlementPin(
                        id=reg_pin_id,
                        point=(250_000.0, 120_000.0),
                        name="Pinbridge",
                        tier=SettlementTier.TOWN,
                    ),
                ),
            ),
        ),
    )
    fine_ids = {s.id for s in fine_res.places.resolved}
    assert metro_id in fine_ids
    assert reg_pin_id in fine_ids
    assert len(fine_res.places.resolved) > len(world_res.places.resolved) + 1

    # Checkpoint round-trip preserves Settlements family, radii, effects and controls.
    decoded = checkpoint.decode(checkpoint.encode(fine_res))
    assert isinstance(decoded, Settlements)
    assert {s.id for s in decoded.places.resolved} == fine_ids
    assert decoded.places.resolve_m == fine_res.places.resolve_m


def test_settlement_scale_specific_parent_preservation_and_local_diversity() -> None:
    world_ground = _synthetic_ground(3_000_000.0, 2_000_000.0)
    world_view = _view_for(world_ground)
    cultures = settle_cultures(
        world_view, world_ground.atlas.survey(21), seed=21, options=CultureControls()
    )
    world_res = place(
        world_view, world_ground, cultures, seed=21, controls=SettlementControls(density=1.1)
    )

    mid_bounds = (-600_000.0, -300_000.0, 600_000.0, 300_000.0)
    deep_bounds = (-120_000.0, -60_000.0, 120_000.0, 60_000.0)
    shared_deep_loci = (
        PhysicalLocus((-95_000.0, -35_000.0), LocusKind.CONFLUENCE, 0.90),
        PhysicalLocus((-45_000.0, 25_000.0), LocusKind.CONFLUENCE, 0.88),
        PhysicalLocus((15_000.0, -25_000.0), LocusKind.RESOURCE, 0.92, "Iron"),
        PhysicalLocus((65_000.0, 35_000.0), LocusKind.CONFLUENCE, 0.90),
        PhysicalLocus((95_000.0, -15_000.0), LocusKind.BASIN, 0.88),
        PhysicalLocus((-20_000.0, 45_000.0), LocusKind.RESOURCE, 0.90, "Copper"),
        PhysicalLocus((35_000.0, 10_000.0), LocusKind.CONFLUENCE, 0.88),
        PhysicalLocus((-70_000.0, 5_000.0), LocusKind.BASIN, 0.86),
    )
    mid_loci = (
        *shared_deep_loci,
        PhysicalLocus((-350_000.0, -150_000.0), LocusKind.CONFLUENCE, 0.90),
        PhysicalLocus((280_000.0, 140_000.0), LocusKind.CONFLUENCE, 0.90),
        PhysicalLocus((-180_000.0, 220_000.0), LocusKind.RESOURCE, 0.92, "Iron"),
        PhysicalLocus((220_000.0, -220_000.0), LocusKind.BASIN, 0.88),
    )
    mid_ground = _child_settlement_ground(mid_bounds, 10_000.0, mid_loci)
    world_field = field_over(world_ground, Society(world_res, None, None, cultures))
    mid_view = View(Scale(bounds=mid_bounds, quality=Quality.DRAFT), box(*mid_bounds), None)
    mid_res = refine_settlements(
        mid_view,
        world_res,
        mid_ground,
        cultures,
        RegionalSettlementContext(
            seed=21,
            controls=SettlementControls(density=1.1),
            civil=field_over(mid_ground, Society(world_res, None, None, cultures), world_field),
        ),
    )

    deep_ground = _child_settlement_ground(deep_bounds, 2_000.0, shared_deep_loci)
    mid_field = field_over(mid_ground, Society(mid_res, None, None, cultures), world_field)
    deep_view = View(Scale(bounds=deep_bounds, quality=Quality.DRAFT), box(*deep_bounds), None)

    nested_25x = refine_settlements(
        deep_view,
        mid_res,
        deep_ground,
        cultures,
        RegionalSettlementContext(
            seed=21,
            controls=SettlementControls(density=1.1),
            civil=field_over(deep_ground, Society(mid_res, None, None, cultures), mid_field),
        ),
    )
    direct_25x = refine_settlements(
        deep_view,
        world_res,
        deep_ground,
        cultures,
        RegionalSettlementContext(
            seed=21,
            controls=SettlementControls(density=1.1),
            civil=field_over(deep_ground, Society(world_res, None, None, cultures), world_field),
        ),
    )

    world_in_deep = {s.id for s in world_res.places.resolved if deep_view.frame.covers(s.centre)}
    mid_in_deep = {s.id for s in mid_res.places.resolved if deep_view.frame.covers(s.centre)}
    nested_in_deep = {s.id for s in nested_25x.places.resolved if deep_view.frame.covers(s.centre)}
    direct_in_deep = {s.id for s in direct_25x.places.resolved if deep_view.frame.covers(s.centre)}

    # Inherited parent settlements stay fixed at both 5x and 25x zooms.
    assert world_in_deep.issubset(mid_in_deep)
    assert mid_in_deep.issubset(nested_in_deep)
    assert world_in_deep.issubset(direct_in_deep)

    # Finer 25x zoom unlocks richer local niches without carpeting the map.
    assert nested_in_deep - mid_in_deep
    assert direct_in_deep - world_in_deep
    assert len(nested_in_deep) <= 85
    assert len(direct_in_deep) <= 85
    local_roles = {
        s.domain.role for s in nested_25x.places.resolved if deep_view.frame.covers(s.centre)
    }
    mid_roles_in_crop = {
        s.domain.role for s in mid_res.places.resolved if deep_view.frame.covers(s.centre)
    }
    assert len(local_roles) > len(mid_roles_in_crop)
    assert any(
        role
        in (
            SettlementRole.FARMING_VILLAGE,
            SettlementRole.WOODLAND_CAMP,
            SettlementRole.MONASTERY,
            SettlementRole.MINING,
        )
        for role in local_roles
    )


@dataclass(frozen=True)
class _MockSiteSpec:
    warmth_c: float
    aridity: float = 0.20
    fertility: float = 0.50
    relief_m: float = 80.0
    wooded: float = 0.20
    supports: SiteSupports = field(default_factory=SiteSupports)
    ecosystem: str | None = None
    resource_tag: str | None = None


def _mock_candidate(point: tuple[float, float], spec: _MockSiteSpec) -> Candidate:
    sup = spec.supports
    land = Land(
        weather=Weather(
            warmth_c=spec.warmth_c,
            season_c=12.0,
            rain_m=1.0 - 0.8 * spec.aridity,
            aridity=spec.aridity,
        ),
        ground=Ground(
            fertility=spec.fertility,
            height_m=180.0 + spec.relief_m,
            relief_m=spec.relief_m,
            wooded=spec.wooded,
            stone=0.35,
            metal=sup.resource,
            clay=0.30,
        ),
        access=Access(coast=sup.harbor, river=sup.river, beasts=0.30),
    )
    return Candidate(
        point=point,
        row=0,
        col=0,
        land=land,
        supports=sup,
        hinterland=0.60,
        regional_bias=1.0,
        primary_locus=LocusKind.BASIN,
        resource_tag=spec.resource_tag,
        ecosystem=spec.ecosystem,
    )


def test_monastery_population_responds_to_barren_mountain_vs_verdant_forest() -> None:
    barren_cand = _mock_candidate(
        (0.0, 0.0),
        _MockSiteSpec(
            warmth_c=-1.0,
            aridity=0.55,
            fertility=0.02,
            relief_m=720.0,
            wooded=0.0,
            supports=SiteSupports(farmland=0.02, defense=0.80, sanctuary=0.18),
        ),
    )
    barren_env = SiteEnvironment(
        cand=barren_cand,
        span_m=3_000.0,
        ecology=SiteEcology(wildlife=0.02, woodland=0.0, river_strength=0.0),
        access=SiteAccess(nearest_road_m=80_000.0, road_traffic=0.0, nearest_hub_m=90_000.0),
    )
    hermitage = develop_local_site(
        UUID("11111111-1111-4111-8111-000000000001"),
        SettlementRole.MONASTERY,
        barren_env,
        roll=0.5,
    )

    verdant_cand = _mock_candidate(
        (10_000.0, 10_000.0),
        _MockSiteSpec(
            warmth_c=16.5,
            aridity=0.14,
            fertility=0.68,
            relief_m=95.0,
            wooded=0.85,
            supports=SiteSupports(farmland=0.62, river=0.65, sanctuary=0.55, access=0.45),
            ecosystem="old-growth forest",
        ),
    )
    verdant_env = SiteEnvironment(
        cand=verdant_cand,
        span_m=3_000.0,
        ecology=SiteEcology(wildlife=0.65, woodland=0.85, river_strength=0.65),
        access=SiteAccess(nearest_road_m=4_000.0, road_traffic=0.55, nearest_hub_m=28_000.0),
    )
    abbey = develop_local_site(
        UUID("11111111-1111-4111-8111-000000000002"),
        SettlementRole.MONASTERY,
        verdant_env,
        roll=0.5,
    )

    assert hermitage.population < 60
    assert abbey.population > 120
    assert abbey.population >= 4 * hermitage.population


def test_bandit_mining_and_ferry_boom_near_high_traffic_vs_isolated_wasteland() -> None:
    high_traffic = normalize_traffic(180.0)
    quiet_traffic = normalize_traffic(0.6)

    for role, res_s, riv_s in (
        (SettlementRole.BANDIT_TOWN, 0.10, 0.15),
        (SettlementRole.MINING, 0.88, 0.15),
        (SettlementRole.FERRY_CROSSING, 0.05, 0.88),
    ):
        busy_cand = _mock_candidate(
            (0.0, 0.0),
            _MockSiteSpec(
                warmth_c=14.0,
                fertility=0.45,
                relief_m=180.0,
                wooded=0.55,
                supports=SiteSupports(
                    farmland=0.40,
                    river=riv_s,
                    resource=res_s,
                    defense=0.60,
                    access=0.72,
                ),
                resource_tag="Silver" if res_s > 0.5 else None,
            ),
        )
        busy_env = SiteEnvironment(
            cand=busy_cand,
            span_m=3_000.0,
            ecology=SiteEcology(wildlife=0.40, woodland=0.55, river_strength=riv_s),
            access=SiteAccess(
                nearest_road_m=2_500.0,
                road_traffic=high_traffic,
                nearest_hub_m=32_000.0,
                state_control=0.18,
            ),
        )
        quiet_cand = _mock_candidate(
            (50_000.0, 50_000.0),
            _MockSiteSpec(
                warmth_c=10.0,
                fertility=0.22,
                relief_m=360.0,
                wooded=0.35,
                supports=SiteSupports(
                    farmland=0.20,
                    river=0.30 * riv_s,
                    resource=res_s,
                    defense=0.65,
                    access=0.10,
                ),
                resource_tag="Silver" if res_s > 0.5 else None,
            ),
        )
        quiet_env = SiteEnvironment(
            cand=quiet_cand,
            span_m=3_000.0,
            ecology=SiteEcology(wildlife=0.25, woodland=0.35, river_strength=0.30 * riv_s),
            access=SiteAccess(
                nearest_road_m=70_000.0,
                road_traffic=0.0 if role is not SettlementRole.FERRY_CROSSING else quiet_traffic,
                nearest_hub_m=80_000.0,
                state_control=0.10,
            ),
        )
        boom = develop_local_site(
            UUID("11111111-2222-4111-8111-000000000001"),
            role,
            busy_env,
            roll=0.5,
        )
        camp = develop_local_site(
            UUID("11111111-2222-4111-8111-000000000002"),
            role,
            quiet_env,
            roll=0.5,
        )
        assert boom.population >= 500, (
            f"Expected high-traffic {role.value} boom, got {boom.population}"
        )
        assert camp.population <= 200, f"Expected isolated {role.value} camp, got {camp.population}"
        assert boom.population > 3.0 * camp.population


def test_desert_woodland_camp_hybridizes_with_oasis_and_waystation() -> None:
    desert_cand = _mock_candidate(
        (0.0, 0.0),
        _MockSiteSpec(
            warmth_c=23.0,
            aridity=0.82,
            fertility=0.30,
            relief_m=70.0,
            wooded=0.12,
            supports=SiteSupports(oasis=0.86, river=0.45, access=0.68),
            ecosystem="stone desert",
        ),
    )
    desert_env = SiteEnvironment(
        cand=desert_cand,
        span_m=3_000.0,
        ecology=SiteEcology(wildlife=0.72, woodland=0.15, river_strength=0.45),
        access=SiteAccess(
            nearest_road_m=1_500.0,
            road_traffic=normalize_traffic(60.0),
            nearest_hub_m=40_000.0,
        ),
    )
    caravan_camp = develop_local_site(
        UUID("11111111-3333-4111-8111-000000000001"),
        SettlementRole.WOODLAND_CAMP,
        desert_env,
        roll=0.5,
    )

    isolated_cand = _mock_candidate(
        (40_000.0, 0.0),
        _MockSiteSpec(
            warmth_c=11.0,
            aridity=0.20,
            fertility=0.30,
            relief_m=140.0,
            wooded=0.80,
            supports=SiteSupports(farmland=0.25, access=0.10),
            ecosystem="pine forest",
        ),
    )
    isolated_env = SiteEnvironment(
        cand=isolated_cand,
        span_m=3_000.0,
        ecology=SiteEcology(wildlife=0.65, woodland=0.80, river_strength=0.10),
        access=SiteAccess(nearest_road_m=60_000.0, road_traffic=0.0, nearest_hub_m=60_000.0),
    )
    wild_camp = develop_local_site(
        UUID("11111111-3333-4111-8111-000000000002"),
        SettlementRole.WOODLAND_CAMP,
        isolated_env,
        roll=0.5,
    )

    assert SettlementRole.OASIS in caravan_camp.secondary_roles
    assert SettlementRole.WAYSTATION in caravan_camp.secondary_roles
    assert caravan_camp.built_character is not None
    assert "adobe" in caravan_camp.built_character
    assert "windcatchers" in caravan_camp.built_character
    assert caravan_camp.population > 2.5 * wild_camp.population


def _county_fixture(
    bounds: tuple[float, float, float, float],
) -> tuple[SettlementGround, Ways, Realms]:
    step = 1_500.0
    xs = np.arange(bounds[0], bounds[2], step, dtype=np.float64)
    ys = np.arange(bounds[1], bounds[3], step, dtype=np.float64)
    xx, yy = np.meshgrid(xs, ys)
    lake = (xx < -72_000.0) & (yy < -22_000.0)
    dry = ~lake
    marine = np.zeros_like(dry, dtype=bool)

    peak = np.exp(-((((xx - 85_000.0) / 24_000.0) ** 2) + (((yy - 36_000.0) / 18_000.0) ** 2)))
    hills = np.exp(-((((xx - 15_000.0) / 26_000.0) ** 2) + (((yy - 26_000.0) / 18_000.0) ** 2)))
    heights = np.where(dry, 90.0 + 980.0 * peak + 420.0 * hills, -20.0)
    fertility = np.where(dry, np.clip(0.84 - 0.65 * peak - 0.45 * hills, 0.08, 0.90), 0.0)
    wooded = np.where(dry & ((xx < -10_000.0) & (yy > 10_000.0)), 0.90, 0.12)
    wooded = np.where(dry & (hills > 0.35), 0.82, wooded)
    metal = np.where(dry & (np.hypot(xx - 45_000.0, yy + 35_000.0) < 18_000.0), 0.92, 0.10)
    river_field = np.where(dry & (np.abs(xx + 18_000.0) < 6_000.0), 0.90, 0.12)
    wildlife = np.where(dry & (xx < -5_000.0) & (yy > 5_000.0), 0.88, 0.18)
    magic = {c: np.zeros_like(heights) for c in Craft}
    magic[Craft.HALLOWED] = np.where(peak > 0.55, 0.92, 0.0)

    local_atlas = Atlas(
        grid=Grid(xs, ys, step),
        wraps=False,
        dry=dry,
        marine=marine,
        heights=heights,
        weather={
            "warmth_c": np.where(peak > 0.5, 2.0, 15.5),
            "season_c": np.full_like(heights, 13.0),
            "rain_m": np.full_like(heights, 1.05),
            "aridity": np.full_like(heights, 0.18),
        },
        ground={
            "fertility": fertility,
            "wooded": wooded,
            "stone": np.where(dry, 0.35 + 0.50 * peak, 0.0),
            "clay": np.full_like(heights, 0.35),
            "metal": metal,
        },
        access={"coast": np.zeros_like(heights), "river": river_field, "beasts": wildlife},
        magic=magic,
    )
    river_line = LineString([(-18_000.0, -58_000.0), (-18_000.0, 58_000.0)])
    highway_line = LineString([(-115_000.0, -4_000.0), (115_000.0, -4_000.0)])
    realm_poly = box(-120_000.0, -60_000.0, 5_000.0, 8_000.0)
    local_ground = SettlementGround(
        atlas=local_atlas,
        loci=(
            PhysicalLocus((45_000.0, -35_000.0), LocusKind.RESOURCE, 0.94, "Iron"),
            PhysicalLocus((85_000.0, 36_000.0), LocusKind.SANCTUARY, 0.92),
        ),
        area_km2=float(dry.sum()) * (step / 1000.0) ** 2,
        ecosystems=(
            EcosystemRegion(box(-120_000.0, 8_000.0, -5_000.0, 60_000.0), "old-growth forest"),
        ),
        river_geoms=(river_line,),
        wildlife_richness=wildlife,
    )
    way_id = UUID("33333333-1111-4111-8111-000000000001")
    realm_id = UUID("33333333-2222-4111-8111-000000000001")
    cap_id = UUID("33333333-3333-4111-8111-000000000001")
    parent_ways = Ways(
        routes=Family(
            subjects=(
                Subject(
                    way_id,
                    highway_line.centroid,
                    Radii(extent_m=10_000.0, localize_m=50_000.0),
                    Way(
                        id=way_id,
                        first=cap_id,
                        second=UUID("33333333-3333-4111-8111-000000000002"),
                        kind=WayKind.IMPERIAL_HIGHWAY,
                        length_km=230.0,
                        travel_days=5.0,
                        return_days=5.0,
                        traffic=140.0,
                    ),
                    body=highway_line,
                ),
            ),
            resolve_m=5_000.0,
        )
    )
    parent_realms = Realms(
        polities=Family(
            subjects=(
                Subject(
                    realm_id,
                    realm_poly.centroid,
                    Radii(extent_m=60_000.0, localize_m=120_000.0),
                    Realm(
                        id=realm_id,
                        name="Westmark",
                        form=PolityForm.FEUDAL_KINGDOM,
                        capital_id=cap_id,
                        settlement_ids=(cap_id,),
                    ),
                    body=realm_poly,
                ),
            ),
            resolve_m=5_000.0,
        )
    )
    return local_ground, parent_ways, parent_realms


COUNTY = (-120_000.0, -60_000.0, 120_000.0, 60_000.0)


def _peopled(
    ground: SettlementGround, towns: tuple[Town, ...] = (), highways: tuple[Road, ...] = ()
) -> Surroundings:
    """The country with its towns and roads, and the real field over them."""
    standing = places(*(town(t.id.int, (t.at.x, t.at.y), t.population) for t in towns))
    society = Society(standing, roads(r.line for r in highways), None, NO_CULTURES)
    return Surroundings(ground, towns, highways, (), (), field_over(ground, society), {})


def _founded(
    ground: SettlementGround, towns: tuple[Town, ...], roads: tuple[Road, ...], seeds: int = 12
) -> list[Subject[Founding]]:
    """Found the country's lesser places many times over, with no realm holding it."""
    view = View(Scale(bounds=COUNTY, quality=Quality.DRAFT), box(*COUNTY), None)
    found: list[Subject[Founding]] = []
    for seed in range(seeds):
        others = tuple(replace(t, id=UUID(int=seed + 1)) for t in towns)
        land = _peopled(ground, others, roads)
        carriers = Country(seed, view.frame, land).carriers()
        found += foundings.found(view, Foundings(ground.grid, carriers, 1.0, None), ())
    return found


def _town(*, devout: bool = False, at: tuple[float, float] = (-60_000.0, -10_000.0)) -> Town:
    return Town(UUID("44444444-1111-4111-8111-000000000001"), Point(at), 9_000, devout)


def _highway() -> Road:
    return Road(LineString([(-115_000.0, -4_000.0), (115_000.0, -4_000.0)]), 140.0)


def _reasons(found: list[Subject[Founding]]) -> Counter[Reason]:
    return Counter(s.domain.livelihood.reason for s in found)


def test_country_no_one_can_reach_stays_empty_and_a_town_or_road_fills_it() -> None:
    ground, _, _ = _county_fixture(COUNTY)
    remote = _founded(ground, (), ())
    settled = _founded(ground, (_town(),), (_highway(),))
    assert len(remote) < len(settled) / 3


def test_a_range_puts_country_out_of_reach_and_leaves_no_room_for_villages() -> None:
    ground, _, _ = _county_fixture(COUNTY)
    x, _ = ground.grid.points()
    # Steep parallel ridges fill the east. The town and plain in the west are unchanged.
    ridges = np.where(x > 0, 700.0 * (1 + np.sin(x / 1_500.0)), 0.0)
    folded = replace(ground, atlas=replace(ground.atlas, heights=ground.atlas.heights + ridges))

    def eastern(country: SettlementGround) -> int:
        found = _founded(country, (_town(),), ())
        lowland = (Reason.FIELDS, Reason.WOODS, Reason.SHORE)
        return sum(s.centre.x > 5_000.0 and s.domain.reason in lowland for s in found)

    assert eastern(ground) > 10
    assert eastern(folded) < eastern(ground) / 4


def test_a_great_port_leaves_little_trade_for_landings_beside_it() -> None:
    ground, _, _ = _county_fixture(COUNTY)

    def landings(people: int) -> float:
        port = replace(_town(), population=people)
        land = _peopled(ground, (port,))
        x, y = land.lines
        beside = np.hypot(x - port.at.x, y - port.at.y) < 12_000.0
        return float(land.untaken[beside].mean())

    assert landings(90_000) < landings(500) / 2


def test_a_small_lake_keeps_fewer_boats_on_each_shore_than_an_open_coast() -> None:
    ground, _, _ = _county_fixture(COUNTY)
    x, y = ground.grid.points()

    def kept(dry: Mask) -> float:
        land = Lie(replace(ground, atlas=replace(ground.atlas, dry=dry)))
        return float(land.waters(9_000.0)[dry & (land.shore_m < 1_600.0)].mean())

    assert kept(np.hypot(x, y) > 5_000.0) < kept(x > 0) / 2


def test_road_livings_need_a_road() -> None:
    ground, _, _ = _county_fixture(COUNTY)
    without = _reasons(_founded(ground, (_town(),), ()))
    along = _reasons(_founded(ground, (_town(),), (_highway(),), seeds=30))
    assert without[Reason.ROAD] == without[Reason.PLUNDER] == 0
    assert along[Reason.ROAD] > along[Reason.PLUNDER] > 0


def test_houses_of_retreat_need_a_mother_town_and_keep_away_from_it() -> None:
    ground, _, _ = _county_fixture(COUNTY)
    secular = _founded(ground, (_town(),), (_highway(),))
    devout = _founded(ground, (_town(devout=True),), (_highway(),), seeds=30)
    assert _reasons(secular)[Reason.RETREAT] == 0
    away: dict[Reason, list[float]] = {}
    for s in devout:
        away.setdefault(s.domain.livelihood.reason, []).append(s.centre.distance(_town().at))
    assert min(away[Reason.RETREAT]) > 1.5 * np.quantile(away[Reason.FIELDS], 0.1)


def test_mines_stand_beside_ore_and_nowhere_else() -> None:
    ground, _, _ = _county_fixture(COUNTY)
    towns = (_town(at=(30_000.0, -30_000.0)),)

    def lodes(tag: str) -> list[Subject[Founding]]:
        lode = PhysicalLocus((45_000.0, -35_000.0), LocusKind.RESOURCE, 0.94, tag, 3_000.0)
        found = _founded(replace(ground, loci=(lode,)), towns, ())
        return [s for s in found if s.domain.livelihood.reason is Reason.LODE]

    iron = lodes("Iron")
    assert iron
    assert all(s.centre.distance(Point(45_000.0, -35_000.0)) < 6_000.0 for s in iron)
    assert not lodes("Timber")


def test_a_finer_map_never_founds_a_standing_house_again() -> None:
    ground, _, _ = _county_fixture(COUNTY)
    view = View(Scale(bounds=COUNTY, quality=Quality.DRAFT), box(*COUNTY), None)
    land = _peopled(ground, (_town(),), (_highway(),))
    model = Foundings(ground.grid, Country(3, view.frame, land).carriers(), 1.0, None)
    first = {s.id for s in foundings.found(view, model, ())}
    again = foundings.found(view, replace(model, standing=frozenset(first)), ())
    assert first
    assert first.isdisjoint(s.id for s in again)


def test_refined_county_puts_ferries_on_its_river_and_develops_every_place() -> None:
    world_ground = _synthetic_ground(3_000_000.0, 2_000_000.0)
    world_view = _view_for(world_ground)
    cultures = settle_cultures(
        world_view, world_ground.atlas.survey(47), seed=47, options=CultureControls()
    )
    world_res = place(
        world_view, world_ground, cultures, seed=47, controls=SettlementControls(density=1.0)
    )
    local_ground, parent_ways, parent_realms = _county_fixture(COUNTY)
    local_view = View(Scale(bounds=COUNTY, quality=Quality.DRAFT), box(*COUNTY), None)
    ferries: list[Point] = []
    civil = field_over(local_ground, Society(world_res, parent_ways, parent_realms, cultures))
    for seed in range(6):
        refined = refine_settlements(
            local_view,
            world_res,
            local_ground,
            cultures,
            RegionalSettlementContext(
                seed=seed,
                controls=SettlementControls(density=1.0),
                civil=civil,
                parent_ways=parent_ways,
                parent_realms=parent_realms,
            ),
        )
        for subj in refined.places.resolved:
            if not local_view.frame.covers(subj.centre):
                continue
            assert subj.domain.tier is tier_for_population(subj.domain.population)
            assert subj.domain.built_character
            assert subj.domain.causes
            assert subj.domain.culture_shares
            if subj.domain.role is SettlementRole.FERRY_CROSSING:
                ferries.append(subj.centre)
    crossing = Point(-18_000.0, -4_000.0)
    assert ferries
    assert all(ferry.distance(crossing) < 6_000.0 for ferry in ferries)


def test_glacier_ice_suppresses_metropolises_while_allowing_frontier_outposts() -> None:
    base = _synthetic_ground()
    atlas = base.atlas
    _, yy = np.meshgrid(atlas.grid.x, atlas.grid.y)
    # Cover the entire southern half with thick glacier ice despite high warmth (geothermal pocket).
    ice_mask = (yy < -50_000.0) & atlas.dry
    warm_atlas = Atlas(
        grid=atlas.grid,
        wraps=atlas.wraps,
        dry=atlas.dry,
        marine=atlas.marine,
        heights=atlas.heights,
        weather={**atlas.weather, "warmth_c": np.full_like(atlas.heights, 18.0)},
        ground=atlas.ground,
        access=atlas.access,
        magic=atlas.magic,
    )
    loci = (
        *base.loci,
        PhysicalLocus((0.0, -420_000.0), LocusKind.BASIN, 0.96),
        PhysicalLocus((200_000.0, -450_000.0), LocusKind.SANCTUARY, 0.96),
        PhysicalLocus((-250_000.0, -450_000.0), LocusKind.VEIL_DOOR, 0.96),
    )
    ground = SettlementGround(
        atlas=warm_atlas,
        loci=loci,
        area_km2=base.area_km2,
        ice_mask=ice_mask,
    )
    ice_row, ice_col = ground.cell_of((0.0, -420_000.0))
    assert ground.is_glaciated(ice_row, ice_col)
    assert not ground.is_habitable(ice_row, ice_col)
    assert ground.is_habitable(ice_row, ice_col, allow_ice=True)

    view = _view_for(ground)
    cultures = settle_cultures(view, warm_atlas.survey(37), seed=37, options=CultureControls())
    result = place(view, ground, cultures, seed=37, controls=SettlementControls())

    assert result.places.resolved
    for subj in result.places.resolved:
        pt = (float(subj.centre.x), float(subj.centre.y))
        r, c = ground.cell_of(pt)
        if ground.is_glaciated(r, c):
            assert subj.domain.tier not in (SettlementTier.METROPOLIS, SettlementTier.CITY)
            assert subj.domain.population < 5_000


def test_balanced_world_roles_mining_emergence_and_smooth_zipf() -> None:
    base = _synthetic_ground(4_200_000.0, 2_800_000.0)
    atlas = base.atlas
    xx, _ = np.meshgrid(atlas.grid.x, atlas.grid.y)
    # Vary relief and fertility across the continent so basins, rivers, passes and ore veins all compete.
    fert = np.where(
        atlas.dry,
        np.clip(atlas.ground["fertility"] * (0.62 + 0.38 * np.cos(xx / 650_000.0)), 0.15, 0.92),
        0.0,
    )
    river = np.where(
        atlas.dry & ((np.abs(xx) < 120_000.0) | (np.abs(xx + 900_000.0) < 100_000.0)),
        0.85,
        0.15,
    )
    varied_atlas = Atlas(
        grid=atlas.grid,
        wraps=atlas.wraps,
        dry=atlas.dry,
        marine=atlas.marine,
        heights=atlas.heights,
        weather=atlas.weather,
        ground={**atlas.ground, "fertility": fert},
        access={**atlas.access, "river": river},
        magic=atlas.magic,
    )
    extra_loci = (
        PhysicalLocus((-1_100_000.0, 520_000.0), LocusKind.RESOURCE, 0.96, "Iron"),
        PhysicalLocus((950_000.0, 560_000.0), LocusKind.RESOURCE, 0.94, "Copper"),
        PhysicalLocus((-500_000.0, 620_000.0), LocusKind.RESOURCE, 0.93, "Tin"),
        PhysicalLocus((650_000.0, -350_000.0), LocusKind.BASIN, 0.92),
        PhysicalLocus((-900_000.0, -250_000.0), LocusKind.CONFLUENCE, 0.92),
        PhysicalLocus((850_000.0, 50_000.0), LocusKind.CONFLUENCE, 0.92),
        PhysicalLocus((1_200_000.0, -150_000.0), LocusKind.SANCTUARY, 0.96),
        PhysicalLocus((150_000.0, 600_000.0), LocusKind.SADDLE, 0.94),
        PhysicalLocus((-1_200_000.0, -500_000.0), LocusKind.VEIL_DOOR, 0.96),
    )
    ground = SettlementGround(
        atlas=varied_atlas,
        loci=(*base.loci, *extra_loci),
        area_km2=base.area_km2,
    )
    view = _view_for(ground)
    cultures = settle_cultures(view, varied_atlas.survey(41), seed=41, options=CultureControls())
    result = place(view, ground, cultures, seed=41, controls=SettlementControls(density=1.2))
    settled = [s.domain for s in result.places.resolved]

    assert len(settled) >= 10
    roles = [item.role for item in settled]
    assert SettlementRole.MINING in roles
    assert len(set(roles)) >= 4
    most_common_share = max(roles.count(r) for r in set(roles)) / len(roles)
    assert most_common_share < 0.50

    # Smooth continuous rank-size curve without a disjoint stair-step cliff around 10,000.
    pops = sorted((item.population for item in settled), reverse=True)
    assert pops[0] > URBAN_POPULATION_GATE
    assert pops[-1] < URBAN_POPULATION_GATE
    ratios = [pops[i] / max(1, pops[i + 1]) for i in range(len(pops) - 1)]
    assert max(ratios) < 4.5


def test_settlement_controls_pydantic_validation() -> None:
    parsed = SettlementControls.model_validate(
        {
            "density": 1.5,
            "urbanization": 1.2,
            "maritimeWeight": 1.4,
            "frontierSalience": 0.9,
        }
    )
    assert parsed.maritime_weight == 1.4
    assert parsed.frontier_salience == 0.9

    with pytest.raises(ValidationError):
        SettlementControls(density=-0.5)
    with pytest.raises(ValidationError):
        SettlementControls(density=0.0)
    with pytest.raises(ValidationError):
        SettlementControls(urbanization=float("nan"))
    with pytest.raises(ValidationError):
        SettlementControls(urbanization=3.5)
    dup_id = UUID("22222222-3333-4444-5555-666666666666")
    with pytest.raises(ValidationError):
        SettlementControls(
            pins=(
                SettlementPin(id=dup_id, point=(0.0, 0.0)),
                SettlementPin(id=dup_id, point=(1.0, 1.0)),
            )
        )
