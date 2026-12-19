"""Isolate the physical responses of the production air-temperature process."""

from dataclasses import replace

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.interactions import HEAT
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import climate
from atlas.generation.copperhead.processes.world import PHYSICS
from atlas.generation.copperhead.products.climate import (
    Bearing,
    Circulation,
    Flow,
    ThermalControls,
    Wind,
)
from atlas.generation.copperhead.products.questions import Sites
from atlas.generation.copperhead.scale import Scale

PLANET = Scale(bounds=(0, 0, 2e6, 1e6), latitudes=(30, 50), cylindrical=False)
GRID = Grid.cover(PLANET.bounds, 20_000)
SHORE = 400_000.0


def model(grid: Grid, height: Field, *, onshore: bool = True) -> climate.ThermalModel:
    x, _ = grid.points()
    s = climate.Stations(grid, height, x - SHORE, wraps=False, period=None)
    zero = np.zeros_like(x)
    east = np.full_like(x, 1.0 if onshore else -1.0)
    flow = Flow(east, zero, np.abs(east))
    wind = Wind(
        grid,
        wraps=False,
        circulation=Circulation(zero, zero, flow),
        surface=flow,
        shelter=zero,
        height_m=height,
    )
    return climate.ThermalModel(s, PLANET, wind, zero, ThermalControls(), lambda field: field)


def test_warm_water_changes_downwind_coast_more_than_interior() -> None:
    x, _ = GRID.points()
    m = model(GRID, np.zeros_like(x))
    water = np.full_like(x, 10.0)
    cold = m.solve(7, water)
    warm = m.solve(7, water + np.where(x < SHORE, 8.0, 0.0))
    warming = warm.background_c - cold.background_c
    assert warming.item(25, 23) > 5
    assert warming.item(25, 90) < 2
    offshore = model(GRID, np.zeros_like(x), onshore=False).solve(7, water)
    assert offshore.seasonal_range_c.item(25, 36) > cold.seasonal_range_c.item(25, 36) + 3


def test_pass_admits_marine_air_and_offscreen_ridge_still_shelters_crop() -> None:
    x, y = GRID.points()
    ridge = np.where((x > 5e5) & (x < 6e5), 3000.0, 0.0)
    gap = np.where(np.abs(y - 5e5) < 5e4, 0.0, ridge)
    closed, open_pass = model(GRID, ridge), model(GRID, gap)
    sea = np.full_like(x, 15.0)
    lee = closed.solve(7, sea)
    exposed = open_pass.solve(7, sea)
    assert lee.maritime_cost_m.item(25, 36) > exposed.maritime_cost_m.item(25, 36) + 2e5
    crop = Grid.cover((650000, 460000, 750000, 540000), 4000)
    flat = np.zeros_like(crop.points()[0])
    local = model(crop, flat)
    behind = local.solve(7, flat, lee, closed.wind)
    through = local.solve(7, flat, exposed, open_pass.wind)
    assert behind.seasonal_range_c.mean() > through.seasonal_range_c.mean() + 3


def test_massif_retains_heat_and_enclosed_floor_has_larger_swing() -> None:
    x, y = GRID.points()
    radius = np.hypot(x - 1.21e6, y - 5.1e5)
    water = np.full_like(x, 15.0)
    plateau = model(GRID, np.where(radius < 4e5, 2000.0, 0.0)).solve(7, water)
    peak = model(GRID, np.where(radius < 2e4, 2000.0, 0.0)).solve(7, water)
    ring = model(GRID, np.where((radius > 1e5) & (radius < 4e5), 2000.0, 0.0)).solve(7, water)
    plain = model(GRID, np.zeros_like(x)).solve(7, water)
    assert plateau.background_c.item(25, 60) > peak.background_c.item(25, 60) + 2
    assert ring.seasonal_range_c.item(25, 60) > plain.seasonal_range_c.item(25, 60) + 4
    assert peak.adjustment_c.item(25, 60) < -10


def test_narrow_source_survives_and_incident_aurora_cools() -> None:
    fine = Grid.cover(PLANET.bounds, 2000)
    heat = np.zeros_like(fine.points()[0])
    heat[251, 601] = 3
    heat[251, 611] = 0.2
    energy = GRID.strongest(fine, heat, wraps=False)
    incident = np.zeros_like(energy)
    incident[25, 65] = 1

    zero = np.zeros_like(energy)
    sites = Sites(
        GRID,
        GRID,
        wraps=False,
        native_fields={
            "terrain": lambda: zero,
            "fire.energy.active": lambda: energy,
            "aurora.incident": lambda: incident,
            "salt.deposit": lambda: zero,
        },
        book=PHYSICS,
        locations={},
    )
    # Strong cores overcome a kilometre of elevation cooling. Faint veins do not.
    m = model(GRID, np.full_like(energy, 1000.0))
    air = replace(m, source_c=sites.ask(HEAT)).solve(7, np.full_like(energy, 15.0))
    assert air.adjustment_c.item(25, 60) > 3
    assert air.adjustment_c.item(25, 61) < -4
    assert air.adjustment_c.item(25, 65) < -8


def test_refinement_replaces_local_heat_and_applies_anchor_once() -> None:
    x, _ = GRID.points()
    center = (1.21e6, 5.1e5)
    anchor = Bearing(center=center, radius_metres=80000, value=30)
    controls = ThermalControls(anchors=(anchor,))
    m = replace(
        model(GRID, np.full_like(x, 1000.0)), source_c=np.full_like(x, 4.0), controls=controls
    )
    old = m.solve(7, np.full_like(x, 10.0))
    grid = Grid.cover((1110000, 410000, 1310000, 610000), 4000)
    ground = np.full_like(grid.points()[0], 1000.0)
    local = replace(model(grid, ground), source_c=np.full_like(ground, 4.0), controls=controls)
    child = local.solve(7, ground, old, m.wind)
    px, py = np.array([center[0] + 40000]), np.array([center[1]])
    before, after = old.sample(px, py), child.sample(px, py)
    assert abs(after.mean_c.item() - before.mean_c.item()) < 1
    assert after.summer_c.item() > after.mean_c.item() > after.winter_c.item()
    cooled = replace(local, source_c=np.zeros_like(ground)).solve(7, ground, old, m.wind)
    assert cooled.sample(px, py).mean_c.item() < after.mean_c.item() - 1


def test_offshore_depth_cannot_warm_a_mixed_shore_station() -> None:
    x, _ = GRID.points()
    depth = np.where(x < SHORE + GRID.step, -800.0, 0.0)
    air = model(GRID, depth).solve(7, np.full_like(x, 15.0))
    assert air.adjustment_c.item(25, 20) < 1


def test_child_edge_uses_resolved_terrain_and_magic() -> None:
    parent = model(GRID, np.zeros_like(GRID.points()[0]))
    old = parent.solve(7, parent.stations.height_m)
    grid = Grid.cover((1110000, 410000, 1310000, 610000), 4000)
    x, _ = grid.points()
    ground = np.where(x < 1150000, 1200.0, 0.0)
    source = np.zeros_like(x)
    source[-1, -1] = 4.0
    source[0, -1] = -3.0
    local = replace(model(grid, ground), source_c=source)
    child = local.solve(7, ground, old, parent.wind)
    assert child.adjustment_c.item(-1, -1) > 3
    assert child.adjustment_c.item(0, -1) < -2
    assert child.adjustment_c.item(25, 0) < -5
