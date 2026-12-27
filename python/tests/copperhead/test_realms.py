"""Unit & causal tests for M3 Ways, Trade & Realms: currents, hazards, resources, empires & UI catalogues."""

from dataclasses import replace
from uuid import UUID

import numpy as np
import pytest
from pydantic import TypeAdapter, ValidationError
from shapely import LineString, Point, box
from societies import field_over, roadwork

from atlas.generation import checkpoint
from atlas.generation.catalogues import catalogues, query
from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.realms import (
    POLITIES,
    WAY_BY_KEY,
    WAYS,
    PolityForm,
    RealmPin,
    RealmsControls,
    WayKind,
    WayMedium,
)
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementControls,
    SettlementPin,
    SettlementTier,
)
from atlas.generation.copperhead.families.realms import known_way, refine_realms, refine_ways
from atlas.generation.copperhead.families.resolution import View, addressable
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.civilization import Society
from atlas.generation.copperhead.processes.cultures import settle as settle_cultures
from atlas.generation.copperhead.processes.cultures.sampling import Atlas
from atlas.generation.copperhead.processes.realms import (
    RealmsRun,
    RegionalRealmsContext,
    build,
)
from atlas.generation.copperhead.processes.realms import (
    refine as refine_realms_and_ways,
)
from atlas.generation.copperhead.processes.realms.ground import (
    HazardZone,
    RealmGround,
    ResourceDeposit,
)
from atlas.generation.copperhead.processes.realms.travel import (
    build_travel_network,
    smooth_cartographic_run,
)
from atlas.generation.copperhead.processes.settlements import (
    RegionalSettlementContext,
    place,
)
from atlas.generation.copperhead.processes.settlements import (
    refine as refine_settlements,
)
from atlas.generation.copperhead.processes.settlements.ground import (
    LocusKind,
    PhysicalLocus,
    SettlementGround,
)
from atlas.generation.copperhead.products.realms import OVERLAND_WAY_KINDS, Realms, Way, Ways
from atlas.generation.copperhead.scale import Quality, Scale
from atlas.generation.copperhead.subjects import Family, Subject
from atlas.generation.tables import ItemOdds


def _synthetic_world(
    *,
    east_current: float = 0.0,
    hazard_wall: bool = False,
    rare_gold: bool = True,
) -> tuple[SettlementGround, RealmGround, View]:
    width_m, height_m, step = 2_800_000.0, 1_800_000.0, 35_000.0
    xs = np.arange(-width_m / 2, width_m / 2, step, dtype=np.float64)
    ys = np.arange(-height_m / 2, height_m / 2, step, dtype=np.float64)
    grid = Grid(xs, ys, step)
    ny, nx = len(ys), len(xs)
    xx, yy = np.meshgrid(xs, ys)

    # Two landmasses separated by a central strait so maritime lanes & currents visibly operate.
    west = (xx >= -1_250_000.0) & (xx <= -180_000.0) & (np.abs(yy) <= 720_000.0)
    east = (xx >= 180_000.0) & (xx <= 1_250_000.0) & (np.abs(yy) <= 720_000.0)
    dry = west | east
    marine = ~dry

    heights = np.where(dry, 140.0 + 420.0 * np.exp(-(((yy - 260_000.0) / 180_000.0) ** 2)), -350.0)
    warmth = np.full((ny, nx), 17.0, dtype=np.float64) - 4.0 * (yy / height_m)
    season = np.full((ny, nx), 12.0, dtype=np.float64)
    rain = np.full((ny, nx), 1.0, dtype=np.float64)
    aridity = np.clip(0.22 + 0.12 * (xx / width_m), 0.10, 0.55)
    fertility = np.where(dry, 0.72, 0.0)
    wooded = np.where(dry, 0.42, 0.0)
    stone = np.where(dry, 0.45, 0.0)
    metal = np.where(dry & (xx < -650_000.0), 0.85, 0.15)
    clay = np.where(dry, 0.40, 0.0)
    river = np.where(dry & (np.abs(yy + 180_000.0) < 90_000.0), 0.88, 0.08)
    beasts = np.zeros((ny, nx), dtype=np.float64)
    magic = {c: np.zeros((ny, nx), dtype=np.float64) for c in Craft}
    magic[Craft.HALLOWED] = np.where(
        dry & (np.hypot(xx - 720_000.0, yy + 160_000.0) < 140_000.0), 0.88, 0.0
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
        PhysicalLocus((-210_000.0, -180_000.0), LocusKind.MOUTH, 0.95, "estuary"),
        PhysicalLocus((210_000.0, -180_000.0), LocusKind.MOUTH, 0.95, "estuary"),
        PhysicalLocus((-860_000.0, -180_000.0), LocusKind.CONFLUENCE, 0.88),
        PhysicalLocus((-820_000.0, 260_000.0), LocusKind.RESOURCE, 0.92, "Iron"),
        PhysicalLocus((780_000.0, 240_000.0), LocusKind.RESOURCE, 0.92, "Coal"),
        PhysicalLocus((720_000.0, -160_000.0), LocusKind.SANCTUARY, 0.90),
    )
    area_km2 = float(dry.sum()) * (step / 1000.0) ** 2
    s_ground = SettlementGround(atlas=atlas, loci=loci, area_km2=area_km2)

    hazard_field = np.zeros((ny, nx), dtype=np.float64)
    hazards: tuple[HazardZone, ...] = ()
    if hazard_wall:
        # Place an intense beast hunting ground right in the middle of the western continent.
        dist = np.hypot(xx + 560_000.0, yy - 60_000.0)
        hazard_field = np.where(dry, np.clip(1.0 - dist / 240_000.0, 0.0, 0.95), 0.0)
        hazards = (
            HazardZone(
                point=(-560_000.0, 60_000.0),
                radius_m=240_000.0,
                severity=0.95,
                label="Fire-setting giant feathered hunter",
                realm_key="land",
            ),
        )

    resources: list[ResourceDeposit] = [
        ResourceDeposit((-820_000.0, 260_000.0), "Iron", "Metals", "Tools", 0.92, 6),
        ResourceDeposit((780_000.0, 240_000.0), "Coal", "Fuel", "Smelting", 0.90, 4),
        ResourceDeposit((-320_000.0, 320_000.0), "Straight timber", "Timber", "Masts", 0.85, 5),
    ]
    if rare_gold:
        resources.append(ResourceDeposit((860_000.0, 200_000.0), "Gold", "Metals", "Coin", 0.96, 1))

    r_ground = RealmGround(
        atlas=atlas,
        period=None,
        ocean_east=np.full((ny, nx), east_current, dtype=np.float64),
        ocean_north=np.zeros((ny, nx), dtype=np.float64),
        ocean_storminess=np.zeros((ny, nx), dtype=np.float64),
        wind_east=np.full((ny, nx), east_current * 8.0, dtype=np.float64),
        wind_north=np.zeros((ny, nx), dtype=np.float64),
        ice_mask=np.zeros((ny, nx), dtype=bool),
        river_nav=river,
        eco_drag=np.ones((ny, nx), dtype=np.float64),
        hazard_field=hazard_field,
        hazards=hazards,
        resources=tuple(resources),
        veil_links=(),
        ecosystems=(),
    )
    bounds = (float(xs[0]), float(ys[0]), float(xs[-1]), float(ys[-1]))
    view = View(Scale(bounds=bounds), box(*bounds), None)
    return s_ground, r_ground, view


def test_way_and_polity_catalogues_are_registered_for_ui_weighing() -> None:
    listings = {table.id: table for table in catalogues()}
    assert "wayKinds" in listings
    assert "polityForms" in listings
    assert listings["wayKinds"].group == "realms"
    assert listings["polityForms"].group == "realms"
    assert len(listings["wayKinds"].items) == len(WAYS)
    assert len(listings["polityForms"].items) == len(POLITIES)

    hwy_odds = TypeAdapter(list[ItemOdds]).validate_python(
        query(
            {
                "method": "odds",
                "request": {
                    "catalogue": "wayKinds",
                    "inputs": "WayConditions",
                    "values": {
                        "landShare": 1.0,
                        "traffic": 0.9,
                        "imperialBacking": 0.95,
                        "hazard": 0.05,
                    },
                },
            }
        )
    )
    by_way = {row.id: row.share for row in hwy_odds}
    assert by_way[WayKind.IMPERIAL_HIGHWAY.value] > by_way[WayKind.CARAVAN_TRACK.value]

    league_odds = TypeAdapter(list[ItemOdds]).validate_python(
        query(
            {
                "method": "odds",
                "request": {
                    "catalogue": "polityForms",
                    "inputs": "PolityConditions",
                    "values": {
                        "commerce": 0.95,
                        "maritimeShare": 0.90,
                        "culturalPluralism": 0.85,
                        "scaleIndex": 0.60,
                    },
                },
            }
        )
    )
    by_polity = {row.id: row.share for row in league_odds}
    assert (
        by_polity[PolityForm.MERCHANT_LEAGUE.value] > by_polity[PolityForm.STEPPE_CONFEDERACY.value]
    )


def test_ocean_currents_and_winds_create_directional_sea_lane_asymmetry() -> None:
    s_ground, r_calm, view = _synthetic_world(east_current=0.0)
    _, r_east, _ = _synthetic_world(east_current=0.95)
    cultures = settle_cultures(view, s_ground.atlas.survey(19), seed=19, options=CultureControls())
    settled = place(view, s_ground, cultures, seed=19, controls=SettlementControls(density=1.2))

    ways_calm, _ = build(view, r_calm, settled, cultures, RealmsRun(19))
    ways_east, _ = build(view, r_east, settled, cultures, RealmsRun(19))

    sea_calm = [
        w.domain
        for w in ways_calm.routes.resolved
        if w.domain.kind in (WayKind.COASTAL_LANE, WayKind.OCEAN_LANE)
    ]
    sea_east = [
        w.domain
        for w in ways_east.routes.resolved
        if w.domain.kind in (WayKind.COASTAL_LANE, WayKind.OCEAN_LANE)
    ]
    assert sea_east, "Expected maritime corridors crossing the central strait"
    max_asym_calm = max((w.asymmetric_ratio for w in sea_calm), default=1.0)
    max_asym_east = max(w.asymmetric_ratio for w in sea_east)
    assert max_asym_east > max_asym_calm + 0.15


def test_hazards_exclude_lethal_wilds_from_realm_territories_and_raise_escort_routes() -> None:
    s_ground, r_haz, view = _synthetic_world(hazard_wall=True)
    cultures = settle_cultures(view, s_ground.atlas.survey(29), seed=29, options=CultureControls())
    settled = place(view, s_ground, cultures, seed=29, controls=SettlementControls(density=1.2))

    ways, realms = build(view, r_haz, settled, cultures, RealmsRun(29))
    assert realms.polities.resolved
    assert ways.routes.resolved

    # The core of the bold apex-hunter hazard must remain outside every realm's territory polygon.
    hunter_core = Point(-560_000.0, 60_000.0)
    for subj in realms.polities.resolved:
        assert not subj.geometry.contains(hunter_core), (
            f"Realm {subj.domain.name} lazily painted over bold apex-hunter core"
        )


def test_resources_drive_named_trade_goods_and_imperial_controls_shape_realms() -> None:
    s_ground, r_ground, view = _synthetic_world(east_current=0.35, rare_gold=True)
    cultures = settle_cultures(view, s_ground.atlas.survey(37), seed=37, options=CultureControls())
    settled = place(view, s_ground, cultures, seed=37, controls=SettlementControls(density=1.2))

    pin_id = UUID("aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee")
    pinned_controls = RealmsControls(
        imperial_reach=1.35,
        fragmentation=0.75,
        pins=(
            RealmPin(
                id=pin_id,
                name="Dominion of Test",
                point=(-210_000.0, -180_000.0),
                form=PolityForm.IMPERIAL_BUREAUCRACY,
            ),
        ),
    )
    ways_emp, realms_emp = build(view, r_ground, settled, cultures, RealmsRun(37, pinned_controls))
    _, realms_frag = build(
        view,
        r_ground,
        settled,
        cultures,
        RealmsRun(37, RealmsControls(imperial_reach=0.65, fragmentation=1.8)),
    )

    # Concrete rare and industrial commodities flow across corridors and ledgers.
    all_goods = {g for w in ways_emp.routes.resolved for g in w.domain.goods}
    assert any(g in all_goods for g in ("Gold", "Iron", "Coal", "Straight timber"))
    assert len(ways_emp.ledgers) == len(settled.places.resolved)
    assert all(lg.prosperity > 0.0 for lg in ways_emp.ledgers)

    # Author pin preserved with unique names and valid facts.
    polities = [s.domain for s in realms_emp.polities.resolved]
    assert any(p.id == pin_id and p.name == "Dominion of Test" for p in polities)
    assert len({p.name for p in polities}) == len(polities)
    assert all("form" in p.facts() and "wealth" in p.facts() for p in polities)
    assert all(
        "kind" in w.domain.facts() and "goods" in w.domain.facts() for w in ways_emp.routes.resolved
    )

    # Higher fragmentation with lower reach produces smaller average realms or more polities/unclaimed.
    mean_emp = sum(len(p.settlement_ids) for p in polities) / max(1, len(polities))
    frag_polities = [s.domain for s in realms_frag.polities.resolved]
    mean_frag = sum(len(p.settlement_ids) for p in frag_polities) / max(1, len(frag_polities))
    assert mean_emp >= mean_frag

    # Regional refinement preserves established ways and realms overlapping a child crop.
    child_bounds = (-1_000_000.0, -600_000.0, 400_000.0, 500_000.0)
    child_view = View(Scale(bounds=child_bounds), box(*child_bounds), None)
    refined_w = refine_ways(child_view, ways_emp)
    refined_r = refine_realms(child_view, realms_emp)
    assert refined_w.routes.resolved
    assert refined_r.polities.resolved
    assert {w.id for w in refined_w.routes.resolved}.issubset(
        {w.id for w in ways_emp.routes.resolved}
    )
    assert {r.id for r in refined_r.polities.resolved}.issubset(
        {r.id for r in realms_emp.polities.resolved}
    )


def test_glacier_adapted_realms_claim_glaciated_fantasy_land_with_non_circular_borders() -> None:
    s_ground, r_base, view = _synthetic_world(east_current=0.2, rare_gold=True)
    # Cover part of the northern western continent with an Aurora-lit glacier.
    xx, yy = np.meshgrid(r_base.x_coords, r_base.y_coords)
    glacier = r_base.dry & (xx < -300_000.0) & (yy > 180_000.0)
    r_glac = RealmGround(
        atlas=r_base.atlas,
        period=r_base.period,
        ocean_east=r_base.ocean_east,
        ocean_north=r_base.ocean_north,
        ocean_storminess=r_base.ocean_storminess,
        wind_east=r_base.wind_east,
        wind_north=r_base.wind_north,
        ice_mask=glacier,
        river_nav=r_base.river_nav,
        eco_drag=r_base.eco_drag,
        hazard_field=r_base.hazard_field,
        hazards=r_base.hazards,
        resources=r_base.resources,
        veil_links=(),
        ecosystems=(),
    )
    cultures = settle_cultures(view, s_ground.atlas.survey(41), seed=41, options=CultureControls())
    settled = place(view, s_ground, cultures, seed=41, controls=SettlementControls(density=1.2))
    _, realms = build(view, r_glac, settled, cultures, RealmsRun(41))

    assert realms.polities.resolved
    # At least one realm must genuinely span onto the glaciated northern terrain.
    glac_pts = np.argwhere(glacier)[::4]
    claimed_ice = sum(
        1
        for r, c in glac_pts
        if any(
            p.geometry.contains(
                Point(float(r_glac.x_coords[int(c)]), float(r_glac.y_coords[int(r)]))
            )
            for p in realms.polities.resolved
        )
    )
    assert claimed_ice > 0, "Expected fantasy realms to claim glaciated land rather than zeroing it"

    # Polsby-Popper compactness must stay well below a perfect circle (1.0), even on rectangular islands.
    compactness = [
        4.0 * np.pi * float(p.geometry.area) / max(1.0, float(p.geometry.length) ** 2)
        for p in realms.polities.resolved
    ]
    assert float(min(compactness)) < 0.72
    assert float(np.median(compactness)) < 0.85


def test_regional_realms_refinement_sharpens_borders_and_routes_feeders() -> None:
    s_world, r_world, world_view = _synthetic_world(east_current=0.25, rare_gold=True)
    cultures = settle_cultures(
        world_view, s_world.atlas.survey(23), seed=23, options=CultureControls()
    )
    w_setts = place(
        world_view, s_world, cultures, seed=23, controls=SettlementControls(density=1.2)
    )
    w_ways, w_realms = build(world_view, r_world, w_setts, cultures, RealmsRun(23))

    # Zoom into the western continent + strait edge at ~2.5x finer grid resolution.
    c_bounds = (-1_200_000.0, -680_000.0, -100_000.0, 560_000.0)
    c_step = 16_000.0
    xs = np.arange(c_bounds[0], c_bounds[2], c_step, dtype=np.float64)
    ys = np.arange(c_bounds[1], c_bounds[3], c_step, dtype=np.float64)
    xx, yy = np.meshgrid(xs, ys)
    ny, nx = xx.shape
    coast_x = -180_000.0 - 45_000.0 * np.sin(yy / 140_000.0)
    dry = (xx <= coast_x) & (np.abs(yy) <= 660_000.0)
    marine = ~dry
    heights = np.where(dry, 140.0 + 420.0 * np.exp(-(((yy - 260_000.0) / 180_000.0) ** 2)), -300.0)
    river = np.where(dry & (np.abs(yy + 180_000.0) < 75_000.0), 0.88, 0.12)
    c_atlas = Atlas(
        grid=Grid(xs, ys, c_step),
        wraps=False,
        dry=dry,
        marine=marine,
        heights=heights,
        weather={
            "warmth_c": np.full((ny, nx), 17.0, dtype=np.float64),
            "season_c": np.full((ny, nx), 12.0, dtype=np.float64),
            "rain_m": np.full((ny, nx), 1.0, dtype=np.float64),
            "aridity": np.full((ny, nx), 0.20, dtype=np.float64),
        },
        ground={
            "fertility": np.where(dry, 0.76, 0.0),
            "wooded": np.where(dry, 0.40, 0.0),
            "stone": np.where(dry, 0.45, 0.0),
            "clay": np.where(dry, 0.40, 0.0),
            "metal": np.where(dry & (xx < -650_000.0), 0.85, 0.15),
        },
        access={"coast": marine.astype(float), "river": river, "beasts": np.zeros((ny, nx))},
        magic={c: np.zeros((ny, nx), dtype=np.float64) for c in Craft},
    )
    c_loci = (
        PhysicalLocus((-540_000.0, -180_000.0), LocusKind.CONFLUENCE, 0.92),
        PhysicalLocus((-480_000.0, 210_000.0), LocusKind.BASIN, 0.86),
        PhysicalLocus((-980_000.0, 80_000.0), LocusKind.RESOURCE, 0.90, "Iron"),
        PhysicalLocus((-260_000.0, 240_000.0), LocusKind.BAY, 0.88),
    )
    c_s_ground = SettlementGround(
        atlas=c_atlas,
        loci=c_loci,
        area_km2=float(dry.sum()) * (c_step / 1000.0) ** 2,
    )
    c_r_ground = RealmGround(
        atlas=c_atlas,
        period=None,
        ocean_east=np.full((ny, nx), 0.25, dtype=np.float64),
        ocean_north=np.zeros((ny, nx), dtype=np.float64),
        ocean_storminess=np.zeros((ny, nx), dtype=np.float64),
        wind_east=np.full((ny, nx), 2.0, dtype=np.float64),
        wind_north=np.zeros((ny, nx), dtype=np.float64),
        ice_mask=np.zeros((ny, nx), dtype=bool),
        river_nav=river,
        eco_drag=np.ones((ny, nx), dtype=np.float64),
        hazard_field=np.zeros((ny, nx), dtype=np.float64),
        hazards=(),
        resources=r_world.resources,
        veil_links=(),
        ecosystems=(),
    )
    c_view = View(Scale(bounds=c_bounds), box(*c_bounds), None)
    c_setts = refine_settlements(
        c_view,
        w_setts,
        c_s_ground,
        cultures,
        RegionalSettlementContext(
            seed=23,
            controls=SettlementControls(density=1.2),
            civil=field_over(c_s_ground, Society(w_setts, w_ways, w_realms, cultures)),
            parent_span_m=world_view.scale.span,
            parent_ways=w_ways,
            parent_realms=w_realms,
        ),
    )
    c_ways, c_realms = refine_realms_and_ways(
        c_view,
        (w_ways, w_realms),
        c_r_ground,
        (c_setts, cultures),
        RegionalRealmsContext(
            seed=23,
            roads=roadwork(c_r_ground, Society(c_setts, None, w_realms, cultures), s_world.step_m),
            controls=RealmsControls(),
            parent_span_m=world_view.scale.span,
            parent_step_m=s_world.step_m,
        ),
    )

    assert c_realms.polities.resolved
    assert {r.id for r in c_realms.polities.resolved}.issubset(
        {r.id for r in w_realms.polities.resolved}
    )
    geoms = [r.geometry for r in c_realms.polities.resolved]
    for i in range(len(geoms)):
        for j in range(i + 1, len(geoms)):
            overlap_km2 = float(geoms[i].intersection(geoms[j]).area) / 1e6
            assert overlap_km2 < 1.0, f"Overlapping sharpened realm borders ({overlap_km2:.1f} km2)"

    owned = {sid for r in c_realms.polities.resolved for sid in r.domain.settlement_ids}
    all_child_ids = {s.id for s in c_setts.places.resolved}
    assert all_child_ids.issubset(owned | set(c_realms.unclaimed_ids))
    assert len(c_ways.ledgers) == len(c_setts.places.resolved)

    w_way_ids = {w.id for w in w_ways.routes.resolved}
    c_way_ids = {w.id for w in c_ways.routes.resolved}
    assert len(c_way_ids - w_way_ids) >= 1, "Expected new regional feeder ways on child map"


def test_realms_cylindrical_seam_continuity_and_negative_seed() -> None:
    s_base, r_base, _ = _synthetic_world(east_current=0.25, rare_gold=True)
    grid = r_base.atlas.grid
    west = float(grid.x[0])
    width = len(grid.x) * grid.step
    south = float(grid.y[0])
    north = south + len(grid.y) * grid.step
    chart = Scale(bounds=(west, south, west + width, north), cylindrical=True)
    wrapping_atlas = Atlas(
        grid=grid,
        wraps=True,
        dry=r_base.atlas.dry,
        marine=r_base.atlas.marine,
        heights=r_base.atlas.heights,
        weather=r_base.atlas.weather,
        ground=r_base.atlas.ground,
        access=r_base.atlas.access,
        magic=r_base.atlas.magic,
    )
    s_wrap = SettlementGround(
        atlas=wrapping_atlas,
        loci=s_base.loci,
        area_km2=s_base.area_km2,
        chart=chart,
    )
    r_wrap = RealmGround(
        atlas=wrapping_atlas,
        period=width,
        ocean_east=r_base.ocean_east,
        ocean_north=r_base.ocean_north,
        ocean_storminess=r_base.ocean_storminess,
        wind_east=r_base.wind_east,
        wind_north=r_base.wind_north,
        ice_mask=r_base.ice_mask,
        river_nav=r_base.river_nav,
        eco_drag=r_base.eco_drag,
        hazard_field=r_base.hazard_field,
        hazards=r_base.hazards,
        resources=r_base.resources,
        veil_links=(),
        ecosystems=(),
        chart=chart,
    )
    view = View(chart, box(*chart.bounds), None)
    cultures = settle_cultures(
        view, wrapping_atlas.survey(-17), seed=-17, options=CultureControls()
    )
    settled = place(view, s_wrap, cultures, seed=-17, controls=SettlementControls(density=1.2))
    ways, realms = build(view, r_wrap, settled, cultures, RealmsRun(-17))
    assert ways.routes.resolved
    assert realms.polities.resolved

    # Travel wander field wraps continuously across the east-west seam.
    travel = build_travel_network(r_wrap, settled, -17, RealmsControls())
    wander = travel.grid.wander
    seam_jump = float(np.max(np.abs(wander[:, 0] - wander[:, -1])))
    interior_step = float(np.max(np.abs(np.diff(wander, axis=1))))
    assert seam_jump <= interior_step * 2.5 + 0.05


def _child_realm_grounds(
    bounds: tuple[float, float, float, float],
    step: float,
    loci: tuple[PhysicalLocus, ...],
    resources: tuple[ResourceDeposit, ...],
    *,
    coast_x_offset: float = -180_000.0,
) -> tuple[SettlementGround, RealmGround]:
    xs = np.arange(bounds[0], bounds[2], step, dtype=np.float64)
    ys = np.arange(bounds[1], bounds[3], step, dtype=np.float64)
    xx, yy = np.meshgrid(xs, ys)
    ny, nx = xx.shape
    coast_x = coast_x_offset - 40_000.0 * np.sin(yy / 140_000.0)
    dry = (xx <= coast_x) & (np.abs(yy) <= 680_000.0)
    marine = ~dry
    heights = np.where(dry, 140.0 + 380.0 * np.exp(-(((yy - 260_000.0) / 180_000.0) ** 2)), -300.0)
    river = np.where(dry & (np.abs(yy + 180_000.0) < 75_000.0), 0.88, 0.12)
    atlas = Atlas(
        grid=Grid(xs, ys, step),
        wraps=False,
        dry=dry,
        marine=marine,
        heights=heights,
        weather={
            "warmth_c": np.full((ny, nx), 17.0, dtype=np.float64),
            "season_c": np.full((ny, nx), 12.0, dtype=np.float64),
            "rain_m": np.full((ny, nx), 1.0, dtype=np.float64),
            "aridity": np.full((ny, nx), 0.20, dtype=np.float64),
        },
        ground={
            "fertility": np.where(dry, 0.78, 0.0),
            "wooded": np.where(dry, 0.40, 0.0),
            "stone": np.where(dry, 0.45, 0.0),
            "clay": np.where(dry, 0.40, 0.0),
            "metal": np.where(dry & (xx < -650_000.0), 0.85, 0.15),
        },
        access={"coast": marine.astype(float), "river": river, "beasts": np.zeros((ny, nx))},
        magic={c: np.zeros((ny, nx), dtype=np.float64) for c in Craft},
    )
    s_ground = SettlementGround(
        atlas=atlas,
        loci=loci,
        area_km2=float(dry.sum()) * (step / 1000.0) ** 2,
    )
    r_ground = RealmGround(
        atlas=atlas,
        period=None,
        ocean_east=np.full((ny, nx), 0.25, dtype=np.float64),
        ocean_north=np.zeros((ny, nx), dtype=np.float64),
        ocean_storminess=np.zeros((ny, nx), dtype=np.float64),
        wind_east=np.full((ny, nx), 2.0, dtype=np.float64),
        wind_north=np.zeros((ny, nx), dtype=np.float64),
        ice_mask=np.zeros((ny, nx), dtype=bool),
        river_nav=river,
        eco_drag=np.ones((ny, nx), dtype=np.float64),
        hazard_field=np.zeros((ny, nx), dtype=np.float64),
        hazards=(),
        resources=resources,
        veil_links=(),
        ecosystems=(),
    )
    return s_ground, r_ground


def test_realms_offscreen_reach_quality_refinement_pins_metrics_and_checkpoint() -> None:
    s_world, r_world, world_view = _synthetic_world(east_current=0.25, rare_gold=True)
    cultures = settle_cultures(
        world_view, s_world.atlas.survey(23), seed=23, options=CultureControls()
    )
    w_setts = place(
        world_view, s_world, cultures, seed=23, controls=SettlementControls(density=1.2)
    )
    w_ways, w_realms = build(world_view, r_world, w_setts, cultures, RealmsRun(23))

    # Physical geometry-derived Radii survive addressable() on world maps.
    assert len(addressable(w_ways.routes)) == len(w_ways.routes.resolved)
    assert len(addressable(w_realms.polities)) == len(w_realms.polities.resolved)

    # Off-screen realm/way within Effect reach survives Family.within.
    first_realm = w_realms.polities.resolved[0]
    _minx, miny, maxx, maxy = first_realm.geometry.bounds
    near_box = box(maxx + 20_000.0, miny, maxx + 300_000.0, maxy)
    near_view = View(Scale(bounds=near_box.bounds), near_box, None)
    assert first_realm.id in {s.id for s in refine_realms(near_view, w_realms).polities.resolved}

    # Quality refinement DRAFT -> FINE at identical bounds refines realms/ways and honors pins.
    world_bounds = world_view.scale.bounds
    fine_view = View(Scale(bounds=world_bounds, quality=Quality.FINE), box(*world_bounds), None)
    fine_setts = refine_settlements(
        fine_view,
        w_setts,
        s_world,
        cultures,
        RegionalSettlementContext(
            seed=23,
            controls=SettlementControls(density=1.2),
            civil=field_over(s_world, Society(w_setts, w_ways, w_realms, cultures)),
            parent_ways=w_ways,
            parent_realms=w_realms,
        ),
    )
    pin_id = UUID("cccccccc-dddd-4eee-8fff-111111111111")
    sample_pt = (
        float(fine_setts.places.resolved[-1].centre.x),
        float(fine_setts.places.resolved[-1].centre.y),
    )
    fine_ways, fine_realms = refine_realms_and_ways(
        fine_view,
        (w_ways, w_realms),
        r_world,
        (fine_setts, cultures),
        RegionalRealmsContext(
            seed=23,
            roads=roadwork(r_world, Society(fine_setts, None, w_realms, cultures), s_world.step_m),
            controls=RealmsControls(
                pins=(RealmPin(id=pin_id, name="Freehold of Pin", point=sample_pt),)
            ),
            parent_step_m=s_world.step_m,
        ),
    )
    assert any(r.id == pin_id and r.pinned for r in fine_realms.polities.resolved)
    assert len(fine_ways.routes.resolved) > len(w_ways.routes.resolved)

    # Refined realm population & wealth reflect newly attached child settlements.
    prior_by_id = {r.id: r.domain for r in w_realms.polities.resolved}
    grew = False
    for subj in fine_realms.polities.resolved:
        if subj.id in prior_by_id:
            prev = prior_by_id[subj.id]
            if len(subj.domain.settlement_ids) > len(prev.settlement_ids):
                assert subj.domain.urban_population > prev.urban_population
                assert subj.domain.population > prev.population
                assert subj.domain.wealth >= prev.wealth
                grew = True
    assert grew

    # Zero overlap between any pair of refined realm territories (including pinned realms).
    geoms = [r.geometry for r in fine_realms.polities.resolved]
    for i in range(len(geoms)):
        for j in range(i + 1, len(geoms)):
            assert float(geoms[i].intersection(geoms[j]).area) / 1e6 < 0.5

    # Checkpoint round-trip preserves Ways & Realms cleanly.
    dec_ways = checkpoint.decode(checkpoint.encode(fine_ways))
    dec_realms = checkpoint.decode(checkpoint.encode(fine_realms))
    assert isinstance(dec_ways, Ways)
    assert isinstance(dec_realms, Realms)
    assert {w.id for w in dec_ways.routes.resolved} == {w.id for w in fine_ways.routes.resolved}
    assert {r.id for r in dec_realms.polities.resolved} == {
        r.id for r in fine_realms.polities.resolved
    }


def test_realms_multiscale_nested_vs_direct_and_uncapped_parent_hubs() -> None:
    s_world, r_world, world_view = _synthetic_world(east_current=0.25, rare_gold=True)
    cultures = settle_cultures(
        world_view, s_world.atlas.survey(23), seed=23, options=CultureControls()
    )
    w_setts = place(
        world_view, s_world, cultures, seed=23, controls=SettlementControls(density=1.2)
    )
    w_ways, w_realms = build(world_view, r_world, w_setts, cultures, RealmsRun(23))

    # 5x crop around western hub + several nearby local towns so hub can receive > 2 feeders.
    mid_bounds = (-1_150_000.0, -580_000.0, -120_000.0, 520_000.0)
    mid_loci = (
        PhysicalLocus((-600_000.0, -240_000.0), LocusKind.CONFLUENCE, 0.92),
        PhysicalLocus((-480_000.0, 120_000.0), LocusKind.BASIN, 0.90),
        PhysicalLocus((-920_000.0, 40_000.0), LocusKind.RESOURCE, 0.92, "Iron"),
        PhysicalLocus((-340_000.0, -340_000.0), LocusKind.BASIN, 0.90),
        PhysicalLocus((-620_000.0, 280_000.0), LocusKind.BASIN, 0.88),
        PhysicalLocus((-320_000.0, 260_000.0), LocusKind.BAY, 0.90),
    )
    mid_s, mid_r = _child_realm_grounds(mid_bounds, 16_000.0, mid_loci, r_world.resources)
    mid_view = View(Scale(bounds=mid_bounds, quality=Quality.DRAFT), box(*mid_bounds), None)
    mid_setts = refine_settlements(
        mid_view,
        w_setts,
        mid_s,
        cultures,
        RegionalSettlementContext(
            seed=23,
            controls=SettlementControls(density=1.6),
            civil=field_over(mid_s, Society(w_setts, w_ways, w_realms, cultures)),
            parent_ways=w_ways,
            parent_realms=w_realms,
        ),
    )
    mid_ways, mid_realms = refine_realms_and_ways(
        mid_view,
        (w_ways, w_realms),
        mid_r,
        (mid_setts, cultures),
        RegionalRealmsContext(
            seed=23,
            roads=roadwork(mid_r, Society(mid_setts, None, w_realms, cultures), s_world.step_m),
            controls=RealmsControls(),
            parent_step_m=s_world.step_m,
        ),
    )

    # Deep 25x crop nested (1x->5x->25x) vs direct (1x->25x).
    deep_bounds = (-960_000.0, -360_000.0, -360_000.0, 180_000.0)
    deep_loci = (
        PhysicalLocus((-780_000.0, -200_000.0), LocusKind.CONFLUENCE, 0.92),
        PhysicalLocus((-520_000.0, -60_000.0), LocusKind.BASIN, 0.90),
        PhysicalLocus((-680_000.0, 80_000.0), LocusKind.BASIN, 0.90),
        PhysicalLocus((-440_000.0, -240_000.0), LocusKind.BASIN, 0.88),
    )
    deep_s, deep_r = _child_realm_grounds(deep_bounds, 6_000.0, deep_loci, r_world.resources)
    deep_view = View(Scale(bounds=deep_bounds, quality=Quality.DRAFT), box(*deep_bounds), None)

    nested_setts = refine_settlements(
        deep_view,
        mid_setts,
        deep_s,
        cultures,
        RegionalSettlementContext(
            seed=23,
            controls=SettlementControls(density=1.4),
            civil=field_over(deep_s, Society(mid_setts, mid_ways, mid_realms, cultures)),
            parent_ways=mid_ways,
            parent_realms=mid_realms,
        ),
    )
    nested_ways, nested_realms = refine_realms_and_ways(
        deep_view,
        (mid_ways, mid_realms),
        deep_r,
        (nested_setts, cultures),
        RegionalRealmsContext(
            seed=23,
            roads=roadwork(deep_r, Society(nested_setts, None, mid_realms, cultures), mid_s.step_m),
            controls=RealmsControls(),
            parent_step_m=mid_s.step_m,
        ),
    )

    direct_setts = refine_settlements(
        deep_view,
        w_setts,
        deep_s,
        cultures,
        RegionalSettlementContext(
            seed=23,
            controls=SettlementControls(density=1.4),
            civil=field_over(deep_s, Society(w_setts, w_ways, w_realms, cultures)),
            parent_ways=w_ways,
            parent_realms=w_realms,
        ),
    )
    direct_ways, direct_realms = refine_realms_and_ways(
        deep_view,
        (w_ways, w_realms),
        deep_r,
        (direct_setts, cultures),
        RegionalRealmsContext(
            seed=23,
            roads=roadwork(deep_r, Society(direct_setts, None, w_realms, cultures), s_world.step_m),
            controls=RealmsControls(),
            parent_step_m=s_world.step_m,
        ),
    )

    world_realm_ids = {r.id for r in w_realms.polities.resolved}
    assert {r.id for r in nested_realms.polities.resolved}.issubset(world_realm_ids)
    assert {r.id for r in direct_realms.polities.resolved}.issubset(world_realm_ids)
    assert nested_ways.routes.resolved
    assert direct_ways.routes.resolved

    # Verify all land roads stay on land inside the deep child grid.
    for way_subj in (*nested_ways.routes.resolved, *direct_ways.routes.resolved):
        med = WAY_BY_KEY[way_subj.domain.kind].medium
        if med in (WayMedium.LAND, WayMedium.RIVER) and isinstance(way_subj.geometry, LineString):
            for px, py in list(way_subj.geometry.coords)[1:-1]:
                if (
                    deep_bounds[0] <= px <= deep_bounds[2]
                    and deep_bounds[1] <= py <= deep_bounds[3]
                ):
                    rr, cc = deep_r.cell_of((float(px), float(py)))
                    assert bool(deep_r.land_mask[rr, cc])


def test_realms_controls_pydantic_validation() -> None:
    parsed = RealmsControls.model_validate(
        {
            "tradeScale": 1.4,
            "imperialReach": 1.2,
            "hazardAversion": 0.8,
            "seaWeight": 1.1,
            "fragmentation": 0.9,
            "pins": [
                {
                    "id": "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee",
                    "name": "Starhold",
                    "point": [10.0, 20.0],
                    "form": "city-state",
                }
            ],
        }
    )
    assert parsed.trade_scale == 1.4
    assert parsed.pins[0].point == (10.0, 20.0)
    assert parsed.pins[0].x == 10.0
    assert parsed.pins[0].y == 20.0

    with pytest.raises(ValidationError):
        RealmsControls(imperial_reach=0.0)
    with pytest.raises(ValidationError):
        RealmsControls(trade_scale=-1.0)
    with pytest.raises(ValidationError):
        RealmsControls(fragmentation=float("nan"))
    with pytest.raises(ValidationError):
        RealmPin(
            id=UUID("aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee"),
            name="",
            point=(0.0, 0.0),
        )


def test_realms_refinement_guards_offframe_trunk_medium_and_uncaps_parent_hub_feeders() -> None:
    s_world, r_world, world_view = _synthetic_world(east_current=0.2, rare_gold=True)
    cultures = settle_cultures(
        world_view, s_world.atlas.survey(23), seed=23, options=CultureControls()
    )
    w_setts = place(
        world_view, s_world, cultures, seed=23, controls=SettlementControls(density=1.2)
    )
    w_ways, w_realms = build(world_view, r_world, w_setts, cultures, RealmsRun(23))

    # Pick an unpinned world parent settlement and build a child crop with a marine bay right across
    # a synthetic off-frame land trunk chord plus 4 surrounding local towns to test >2 feeders.
    hub = next(s for s in w_setts.places.resolved if not s.pinned and float(s.centre.x) < -200_000)
    hx, hy = float(hub.centre.x), float(hub.centre.y)
    bounds = (hx - 260_000.0, hy - 260_000.0, hx + 260_000.0, hy + 260_000.0)
    step = 10_000.0
    xs = np.arange(bounds[0], bounds[2], step, dtype=np.float64)
    ys = np.arange(bounds[1], bounds[3], step, dtype=np.float64)
    xx, yy = np.meshgrid(xs, ys)
    ny, nx = xx.shape
    # Carve a coastal bay directly along y = hy + 160 km so a straight off-frame trunk crosses sea.
    bay = (np.abs(xx - hx) < 90_000.0) & (yy > hy + 120_000.0) & (yy < hy + 210_000.0)
    dry = ~bay
    marine = bay
    atlas = Atlas(
        grid=Grid(xs, ys, step),
        wraps=False,
        dry=dry,
        marine=marine,
        heights=np.where(dry, 140.0, -200.0),
        weather={
            "warmth_c": np.full((ny, nx), 17.0, dtype=np.float64),
            "season_c": np.full((ny, nx), 12.0, dtype=np.float64),
            "rain_m": np.full((ny, nx), 1.0, dtype=np.float64),
            "aridity": np.full((ny, nx), 0.20, dtype=np.float64),
        },
        ground={
            "fertility": np.where(dry, 0.85, 0.0),
            "wooded": np.where(dry, 0.35, 0.0),
            "stone": np.where(dry, 0.40, 0.0),
            "clay": np.where(dry, 0.40, 0.0),
            "metal": np.where(dry, 0.25, 0.0),
        },
        access={
            "coast": marine.astype(float),
            "river": np.full((ny, nx), 0.2),
            "beasts": np.zeros((ny, nx)),
        },
        magic={c: np.zeros((ny, nx), dtype=np.float64) for c in Craft},
    )
    loci = (
        PhysicalLocus((hx - 130_000.0, hy - 110_000.0), LocusKind.BASIN, 0.94),
        PhysicalLocus((hx + 130_000.0, hy - 110_000.0), LocusKind.BASIN, 0.94),
        PhysicalLocus((hx - 140_000.0, hy + 50_000.0), LocusKind.BASIN, 0.94),
        PhysicalLocus((hx + 140_000.0, hy + 50_000.0), LocusKind.BASIN, 0.94),
        PhysicalLocus((hx, hy - 160_000.0), LocusKind.CONFLUENCE, 0.94),
    )
    c_s_ground = SettlementGround(
        atlas=atlas, loci=loci, area_km2=float(dry.sum()) * (step / 1000.0) ** 2
    )
    c_r_ground = RealmGround(
        atlas=atlas,
        period=None,
        ocean_east=np.zeros((ny, nx), dtype=np.float64),
        ocean_north=np.zeros((ny, nx), dtype=np.float64),
        ocean_storminess=np.zeros((ny, nx), dtype=np.float64),
        wind_east=np.zeros((ny, nx), dtype=np.float64),
        wind_north=np.zeros((ny, nx), dtype=np.float64),
        ice_mask=np.zeros((ny, nx), dtype=bool),
        river_nav=np.full((ny, nx), 0.2, dtype=np.float64),
        eco_drag=np.ones((ny, nx), dtype=np.float64),
        hazard_field=np.zeros((ny, nx), dtype=np.float64),
        hazards=(),
        resources=r_world.resources,
        veil_links=(),
        ecosystems=(),
    )
    c_view = View(Scale(bounds=bounds, quality=Quality.FINE), box(*bounds), None)
    c_setts = refine_settlements(
        c_view,
        w_setts,
        c_s_ground,
        cultures,
        RegionalSettlementContext(
            seed=23,
            controls=SettlementControls(density=0.5),
            civil=field_over(c_s_ground, Society(w_setts, w_ways, w_realms, cultures)),
            parent_ways=w_ways,
            parent_realms=w_realms,
        ),
    )

    # Inject an off-frame parent land trunk way cutting straight across the child marine bay.
    off_a = UUID("dddddddd-1111-4222-8333-000000000001")
    off_b = UUID("dddddddd-1111-4222-8333-000000000002")
    trunk_id = UUID("dddddddd-1111-4222-8333-000000000099")
    trunk_geom = LineString([(hx - 350_000.0, hy + 165_000.0), (hx + 350_000.0, hy + 165_000.0)])
    trunk_way = Way(
        id=trunk_id,
        first=off_a,
        second=off_b,
        kind=WayKind.TRADE_ROAD,
        length_km=700.0,
        travel_days=12.0,
        return_days=12.0,
        traffic=5.0,
    )
    # A second road leaves the frame for a town that this map still knows about but cannot route to.
    far = max(w_setts.places.resolved, key=lambda s: s.centre.distance(hub.centre))
    assert not c_view.frame.buffer(step).covers(far.centre)
    c_setts = replace(
        c_setts,
        places=replace(
            c_setts.places,
            subjects=(*(s for s in c_setts.places.subjects if s.id != far.id), far),
        ),
    )
    far_pair = {hub.id, far.id}
    far_way = replace(
        trunk_way,
        id=UUID("dddddddd-1111-4222-8333-000000000098"),
        first=hub.id,
        second=far.id,
    )
    far_line = LineString([hub.centre, (hx - 60_000.0, hy - 400_000.0), far.centre])
    others = [w for w in w_ways.routes.resolved if {w.domain.first, w.domain.second} != far_pair]
    aug_ways = Ways(
        routes=Family(
            subjects=(*others, known_way(trunk_way, trunk_geom), known_way(far_way, far_line)),
            resolve_m=w_ways.routes.resolve_m,
        ),
        ledgers=w_ways.ledgers,
    )

    c_ways, _ = refine_realms_and_ways(
        c_view,
        (aug_ways, w_realms),
        c_r_ground,
        (c_setts, cultures),
        RegionalRealmsContext(
            seed=23,
            roads=roadwork(c_r_ground, Society(c_setts, None, w_realms, cultures), s_world.step_m),
            controls=RealmsControls(),
            parent_step_m=s_world.step_m,
        ),
    )

    # 1. Off-frame land trunk way was guarded and re-routed around the marine bay onto child land.
    guarded = next(w for w in c_ways.routes.resolved if w.id == trunk_id)
    assert isinstance(guarded.geometry, LineString)
    for px, py in list(guarded.geometry.coords)[1:-1]:
        if bounds[0] <= px <= bounds[2] and bounds[1] <= py <= bounds[3]:
            rr, cc = c_r_ground.cell_of((float(px), float(py)))
            assert bool(c_r_ground.land_mask[rr, cc]), "Off-frame land road cut across child bay"

    # The road to the far town leaves where its parent did, not at the nearest corner of the map.
    leaving = next(w for w in c_ways.routes.resolved if w.id == far_way.id)
    gate = far_line.intersection(c_view.frame.boundary)
    assert leaving.geometry.distance(gate) < 2 * step
    corners = [Point(x, y) for x in bounds[::2] for y in bounds[1::2]]
    assert min(leaving.geometry.distance(c) for c in corners) > 5 * step

    # 2. Unpinned parent hub received > 2 feeder ways (never capped by MAX_FEEDERS_PER_NEW_SITE=2).
    parent_way_ids = {w.id for w in aug_ways.routes.resolved}
    hub_feeders = [
        w
        for w in c_ways.routes.resolved
        if w.id not in parent_way_ids and hub.id in (w.domain.first, w.domain.second)
    ]
    assert len(hub_feeders) >= 3, (
        f"Expected >=3 feeders on unpinned parent hub, got {len(hub_feeders)}"
    )


def test_cartographic_smoothing_and_perimeter_penalty_prevent_staircases_and_edge_hugging() -> None:
    """Smooth roads avoid 45/90 grid staircases, stay off crop perimeters and never clip lakes."""
    step = 10_000.0
    xs = np.arange(-250_000.0, 260_000.0, step, dtype=np.float64)
    ys = np.arange(-200_000.0, 210_000.0, step, dtype=np.float64)
    xx, yy = np.meshgrid(xs, ys)
    ny, nx = xx.shape

    # Inland lake sits in the south-central valley; a gentle ridge sits just south of the northern
    # crop edge so an unpenalized router would hug row ny-1 instead of stepping inland.
    lake = np.hypot(xx, yy + 40_000.0) <= 55_000.0
    dry = ~lake
    marine = np.zeros((ny, nx), dtype=bool)
    heights = np.where(
        dry,
        120.0 + 280.0 * np.exp(-(((xx) / 90_000.0) ** 2 + ((yy - 165_000.0) / 35_000.0) ** 2)),
        -40.0,
    )
    # Curved navigable river looping around the north side of the lake.
    river_y = 35_000.0 + 45_000.0 * np.cos(xx / 110_000.0)
    river = np.where(dry & (np.abs(yy - river_y) <= 22_000.0), 0.90, 0.04)

    atlas = Atlas(
        grid=Grid(xs, ys, step),
        wraps=False,
        dry=dry,
        marine=marine,
        heights=heights,
        weather={
            "warmth_c": np.full((ny, nx), 16.0, dtype=np.float64),
            "season_c": np.full((ny, nx), 10.0, dtype=np.float64),
            "rain_m": np.full((ny, nx), 1.0, dtype=np.float64),
            "aridity": np.full((ny, nx), 0.20, dtype=np.float64),
        },
        ground={
            "fertility": np.where(dry, 0.80, 0.0),
            "wooded": np.where(dry, 0.30, 0.0),
            "stone": np.where(dry, 0.40, 0.0),
            "clay": np.where(dry, 0.40, 0.0),
            "metal": np.where(dry, 0.30, 0.0),
        },
        access={"coast": np.zeros((ny, nx)), "river": river, "beasts": np.zeros((ny, nx))},
        magic={c: np.zeros((ny, nx), dtype=np.float64) for c in Craft},
    )
    loci = (
        PhysicalLocus((-180_000.0, 155_000.0), LocusKind.BASIN, 0.92),
        PhysicalLocus((180_000.0, 155_000.0), LocusKind.BASIN, 0.92),
        PhysicalLocus((-170_000.0, 35_000.0), LocusKind.CONFLUENCE, 0.95),
        PhysicalLocus((170_000.0, 35_000.0), LocusKind.CONFLUENCE, 0.95),
    )
    s_ground = SettlementGround(atlas=atlas, loci=loci, area_km2=float(dry.sum()) * 100.0)
    r_ground = RealmGround(
        atlas=atlas,
        period=None,
        ocean_east=np.zeros((ny, nx), dtype=np.float64),
        ocean_north=np.zeros((ny, nx), dtype=np.float64),
        ocean_storminess=np.zeros((ny, nx), dtype=np.float64),
        wind_east=np.zeros((ny, nx), dtype=np.float64),
        wind_north=np.zeros((ny, nx), dtype=np.float64),
        ice_mask=np.zeros((ny, nx), dtype=bool),
        river_nav=river,
        eco_drag=np.ones((ny, nx), dtype=np.float64),
        hazard_field=np.zeros((ny, nx), dtype=np.float64),
        hazards=(),
        resources=(),
        veil_links=(),
        ecosystems=(),
    )
    bounds = (float(xs[0]), float(ys[0]), float(xs[-1]), float(ys[-1]))
    view = View(Scale(bounds=bounds), box(*bounds), None)
    cultures = settle_cultures(view, atlas.survey(51), seed=51, options=CultureControls())
    pins = (
        SettlementPin(
            id=UUID("11111111-1111-4111-8111-000000000001"),
            name="Northwest Watch",
            point=(-180_000.0, 155_000.0),
            tier=SettlementTier.TOWN,
        ),
        SettlementPin(
            id=UUID("11111111-1111-4111-8111-000000000002"),
            name="Northeast Watch",
            point=(180_000.0, 155_000.0),
            tier=SettlementTier.TOWN,
        ),
        SettlementPin(
            id=UUID("11111111-1111-4111-8111-000000000003"),
            name="Westford",
            point=(-170_000.0, 35_000.0),
            tier=SettlementTier.CITY,
        ),
        SettlementPin(
            id=UUID("11111111-1111-4111-8111-000000000004"),
            name="Eastford",
            point=(170_000.0, 35_000.0),
            tier=SettlementTier.CITY,
        ),
    )
    settled = place(
        view, s_ground, cultures, seed=51, controls=SettlementControls(density=1.4, pins=pins)
    )
    travel = build_travel_network(r_ground, settled, 51, RealmsControls())
    rgrid = travel.grid

    assert travel.corridors, "Expected routed corridors across synthetic valley"
    # 1. Verify perimeter penalty keeps corridor interiors off the outer 2 cells of non-wrapping grids.
    for corr in travel.corridors:
        interior_nodes = corr.path_nodes[2:-2]
        if not interior_nodes:
            continue
        edge_hits = sum(
            1
            for node in interior_nodes
            if divmod(node, rgrid.cols)[0] in (0, 1, rgrid.rows - 2, rgrid.rows - 1)
            or divmod(node, rgrid.cols)[1] in (0, 1, rgrid.cols - 2, rgrid.cols - 1)
        )
        assert edge_hits == 0, f"Corridor hugged artificial crop perimeter ({edge_hits} cells)"

    # 2. Straight diagonal staircase collapses cleanly without 45/90 grid kinks.
    straight_stair = [(-150_000.0 + i * step, 20_000.0 + (i // 2) * step) for i in range(18)]
    collapsed = smooth_cartographic_run(straight_stair, rgrid, WayMedium.LAND)
    assert collapsed[0] == straight_stair[0]
    assert collapsed[-1] == straight_stair[-1]
    assert len(collapsed) < len(straight_stair) // 2

    # 3. Curved path skirting the lake rounds smoothly into off-grid vertices without clipping water.
    curved_stair = [
        *[(-150_000.0 + i * step, -60_000.0 + (i // 3) * step) for i in range(8)],
        *[(-70_000.0 + i * step, 25_000.0 + (i // 2) * step) for i in range(10)],
        *[(30_000.0 + i * step, 75_000.0 - (i // 2) * step) for i in range(10)],
    ]
    smoothed = smooth_cartographic_run(curved_stair, rgrid, WayMedium.LAND)
    assert smoothed[0] == curved_stair[0]
    assert smoothed[-1] == curved_stair[-1]
    assert len(smoothed) >= 5
    off_grid = sum(
        1
        for px, py in smoothed[1:-1]
        if abs(((px - float(rgrid.x[0])) / step) - round((px - float(rgrid.x[0])) / step)) > 0.05
        or abs(((py - float(rgrid.y[0])) / step) - round((py - float(rgrid.y[0])) / step)) > 0.05
    )
    assert off_grid >= 2, "Expected Chaikin smoothing to move vertices smoothly off grid centers"
    for px, py in smoothed[1:-1]:
        node = rgrid.node_of((px, py))
        rr, cc = divmod(node, rgrid.cols)
        assert bool(rgrid.land[rr, cc]), "Smoothed land road clipped into inland lake"


def road_groups(roads: list[Subject[Way]]) -> list[set[int]]:
    """Groups of roads that touch, directly or through others."""
    parts: list[set[int]] = []
    for i, road in enumerate(roads):
        touching = [
            p for p in parts if any(road.geometry.distance(roads[j].geometry) < 1 for j in p)
        ]
        parts = [p for p in parts if p not in touching] + [{i}.union(*touching)]
    return parts


def test_county_feeder_roads_do_not_inflate_to_imperial_highways_and_world_retains_wilds() -> None:
    """County village feeders never become imperial highways, and world maps keep unclaimed wilds."""
    s_world, r_world, world_view = _synthetic_world(east_current=0.2, hazard_wall=True)
    cultures = settle_cultures(
        world_view, s_world.atlas.survey(31), seed=31, options=CultureControls()
    )
    w_setts = place(
        world_view, s_world, cultures, seed=31, controls=SettlementControls(density=1.2)
    )
    w_ways, w_realms = build(world_view, r_world, w_setts, cultures, RealmsRun(31))

    # 1. Genuine unclaimed wild space remains on world maps (not wall-to-wall 100% painted).
    dry_km2 = float(r_world.land_mask.sum()) * (r_world.step_m / 1000.0) ** 2
    claimed_km2 = sum(float(r.geometry.area) / 1e6 for r in w_realms.polities.resolved)
    unclaimed_share = max(0.0, 1.0 - claimed_km2 / max(1.0, dry_km2))
    assert unclaimed_share >= 0.15, (
        f"Expected genuine unclaimed wilderness (>=15%), got {unclaimed_share:.1%}"
    )

    # 2. County/regional feeder roads involving towns or outposts (<15k) never classify as IMPERIAL_HIGHWAY.
    child_bounds = (-1_100_000.0, -560_000.0, -220_000.0, 480_000.0)
    child_loci = (
        PhysicalLocus((-920_000.0, -320_000.0), LocusKind.BASIN, 0.90),
        PhysicalLocus((-720_000.0, -60_000.0), LocusKind.CONFLUENCE, 0.92),
        PhysicalLocus((-520_000.0, 180_000.0), LocusKind.BASIN, 0.90),
        PhysicalLocus((-360_000.0, -280_000.0), LocusKind.BASIN, 0.88),
        PhysicalLocus((-820_000.0, 320_000.0), LocusKind.BASIN, 0.88),
    )
    c_s, c_r = _child_realm_grounds(child_bounds, 14_000.0, child_loci, r_world.resources)
    c_view = View(Scale(bounds=child_bounds, quality=Quality.FINE), box(*child_bounds), None)
    c_setts = refine_settlements(
        c_view,
        w_setts,
        c_s,
        cultures,
        RegionalSettlementContext(
            seed=31,
            controls=SettlementControls(density=1.8),
            civil=field_over(c_s, Society(w_setts, w_ways, w_realms, cultures)),
            parent_ways=w_ways,
            parent_realms=w_realms,
        ),
    )
    c_ways, _ = refine_realms_and_ways(
        c_view,
        (w_ways, w_realms),
        c_r,
        (c_setts, cultures),
        RegionalRealmsContext(
            seed=31,
            roads=roadwork(c_r, Society(c_setts, None, w_realms, cultures), s_world.step_m),
            controls=RealmsControls(),
            parent_step_m=s_world.step_m,
        ),
    )

    parent_way_ids = {w.id for w in w_ways.routes.resolved}
    sett_by_id = {s.id: s.domain for s in c_setts.places.resolved}
    # Every new road leads, through others, to an older road or a town on an inherited route.
    roads = [w for w in c_ways.routes.resolved if w.domain.kind in OVERLAND_WAY_KINDS]
    ends = {uid for w in w_ways.routes.resolved for uid in (w.domain.first, w.domain.second)}
    towns = [s.centre for s in c_setts.places.resolved if s.id in ends]
    for group in road_groups(roads):
        assert any(
            roads[i].id in parent_way_ids
            or any(roads[i].geometry.distance(town) < 14_000.0 for town in towns)
            for i in group
        )
    new_feeders = [w.domain for w in c_ways.routes.resolved if w.id not in parent_way_ids]
    assert new_feeders, "Expected newly routed county feeder ways"
    for feeder in new_feeders:
        if feeder.kind is WayKind.IMPERIAL_HIGHWAY:
            su = sett_by_id.get(feeder.first)
            sv = sett_by_id.get(feeder.second)
            assert su is not None
            assert sv is not None
            assert su.population >= 15_000
            assert sv.population >= 15_000
            assert su.tier in (SettlementTier.CITY, SettlementTier.METROPOLIS)
            assert sv.tier in (SettlementTier.CITY, SettlementTier.METROPOLIS)
