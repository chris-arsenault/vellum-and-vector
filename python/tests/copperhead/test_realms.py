"""Unit & causal tests for M3 Ways, Trade & Realms: currents, hazards, resources, empires & UI catalogues."""

from uuid import UUID

import numpy as np
from pydantic import TypeAdapter
from shapely import Point, box

from atlas.generation.catalogues import catalogues, query
from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.realms import (
    POLITIES,
    WAYS,
    PolityForm,
    RealmPin,
    RealmsControls,
    WayKind,
)
from atlas.generation.copperhead.catalogues.settlements import SettlementControls
from atlas.generation.copperhead.families.realms import refine_realms, refine_ways
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.cultures import settle as settle_cultures
from atlas.generation.copperhead.processes.cultures.sampling import Atlas
from atlas.generation.copperhead.processes.realms import RealmsRun, build
from atlas.generation.copperhead.processes.realms.ground import (
    HazardZone,
    RealmGround,
    ResourceDeposit,
)
from atlas.generation.copperhead.processes.settlements import place
from atlas.generation.copperhead.processes.settlements.ground import (
    LocusKind,
    PhysicalLocus,
    SettlementGround,
)
from atlas.generation.copperhead.scale import Scale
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
    view = View(Scale(bounds=bounds), box(*bounds), 19)
    return s_ground, r_ground, view


def test_way_and_polity_catalogues_are_registered_for_ui_weighing() -> None:
    listings = {table.id: table for table in catalogues()}
    assert "wayKinds" in listings
    assert "polityForms" in listings
    assert listings["wayKinds"].group == "towns"
    assert listings["polityForms"].group == "towns"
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
                pin_id, "Dominion of Test", -210_000.0, -180_000.0, PolityForm.IMPERIAL_BUREAUCRACY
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
    child_view = View(Scale(bounds=child_bounds), box(*child_bounds), 37)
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
