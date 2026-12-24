"""Unit tests proving density-driven siting, physical causes and Age-of-Discovery mixing for M2 Settlements."""

from uuid import UUID

import numpy as np
from pydantic import TypeAdapter
from shapely import box

from atlas.generation.catalogues import catalogues, query
from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.settlements import (
    ROLES,
    URBAN_POPULATION_GATE,
    SettlementControls,
    SettlementPin,
    SettlementRole,
    SettlementTier,
    tier_for_population,
)
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.families.settlements import refine
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.cultures import settle as settle_cultures
from atlas.generation.copperhead.processes.cultures.sampling import Atlas
from atlas.generation.copperhead.processes.settlements import place
from atlas.generation.copperhead.processes.settlements.ground import (
    EcosystemRegion,
    LocusKind,
    PhysicalLocus,
    SettlementGround,
)
from atlas.generation.copperhead.scale import Scale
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


def _view_for(ground: SettlementGround, seed: int = 7) -> View:
    g = ground.atlas.grid
    bounds = (float(g.x[0]), float(g.y[0]), float(g.x[-1]), float(g.y[-1]))
    return View(Scale(bounds=bounds), box(*bounds), seed)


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
    child_view = View(Scale(bounds=(-500_000.0, -500_000.0, 500_000.0, 500_000.0)), crop, 19)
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
