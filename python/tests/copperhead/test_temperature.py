"""Isolate the physical responses of the production air-temperature process."""

from dataclasses import replace

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.fields import Door
from atlas.generation.copperhead.catalogues.magic import aurora, fire
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import climate
from atlas.generation.copperhead.products.climate import (
    Bearing,
    Circulation,
    Flow,
    Thermal,
    ThermalControls,
    Wind,
)
from atlas.generation.copperhead.scale import Scale

PLANET = Scale(bounds=(0, 0, 2e6, 1e6), latitudes=(30, 50), cylindrical=False)
GRID = Grid.cover(PLANET.bounds, 20_000)
SHORE = 400_000.0


def model(
    grid: Grid, height: Field, *, water_c: float = 10.0, onshore: bool = True
) -> climate.ThermalModel:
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
    water = zero + water_c
    return climate.ThermalModel(
        s, PLANET, wind, water, ThermalControls(), climate.Links(), lambda flow: flow
    )


def test_warm_water_changes_downwind_coast_more_than_interior() -> None:
    x, _ = GRID.points()
    m = model(GRID, np.zeros_like(x))
    cold = m.solve(7)
    warm = replace(m, water_c=m.water_c + np.where(x < SHORE, 8.0, 0.0)).solve(7)
    warming = warm.background_c - cold.background_c
    assert warming.item(25, 23) > 5
    assert warming.item(25, 90) < 2
    offshore = model(GRID, np.zeros_like(x), onshore=False).solve(7)
    assert offshore.seasonal_range_c.item(25, 36) > cold.seasonal_range_c.item(25, 36) + 3


def test_pass_admits_marine_air_and_offscreen_ridge_still_shelters_crop() -> None:
    x, y = GRID.points()
    ridge = np.where((x > 5e5) & (x < 6e5), 3000.0, 0.0)
    gap = np.where(np.abs(y - 5e5) < 5e4, 0.0, ridge)
    closed, open_pass = model(GRID, ridge, water_c=15), model(GRID, gap, water_c=15)
    lee = closed.solve(7)
    exposed = open_pass.solve(7)
    assert lee.maritime_cost_m.item(25, 36) > exposed.maritime_cost_m.item(25, 36) + 2e5
    crop = Grid.cover((650000, 460000, 750000, 540000), 4000)
    local = model(crop, np.zeros_like(crop.points()[0]), water_c=0)
    behind = local.solve(7, lee, closed.wind)
    through = local.solve(7, exposed, open_pass.wind)
    assert behind.seasonal_range_c.mean() > through.seasonal_range_c.mean() + 3


def test_a_door_brings_the_air_of_a_distant_sea() -> None:
    x, _ = GRID.points()
    entry, leaving = (110000.0, 510000.0), (1.51e6, 510000.0)
    warm = replace(model(GRID, np.zeros_like(x)), water_c=np.where(x < 2e5, 26.0, 10.0))
    links = climate.Links((Door(entry, leaving),), (entry, leaving))
    plain, joined = warm.solve(7), replace(warm, links=links).solve(7)
    row, col = 25, 75
    assert joined.seasonal_range_c.item(row, col) < plain.seasonal_range_c.item(row, col) - 4
    assert joined.marine_c is not None
    assert plain.marine_c is not None
    # The air keeps the warmth of the water where it entered.
    assert joined.marine_c.item(row, col) > plain.marine_c.item(row, col) + 8
    assert joined.maritime_cost_m.item(row, col) < 1000
    assert abs(joined.marine_c.item(row, 22) - plain.marine_c.item(row, 22)) < 0.01
    # A map around the far opening alone still feels the sea beyond it.
    crop = Grid.cover((1.46e6, 460000, 1.56e6, 560000), 4000)
    local = model(crop, np.zeros_like(crop.points()[0]), water_c=0)
    inland = replace(
        local,
        stations=replace(local.stations, coast=np.full_like(local.water_c, 1e6)),
        links=climate.Links((), (leaving,)),
    ).solve(7, joined, warm.wind)
    assert inland.maritime_cost_m.min() < 20000


def test_massif_retains_heat_and_enclosed_floor_has_larger_swing() -> None:
    x, y = GRID.points()
    radius = np.hypot(x - 1.21e6, y - 5.1e5)

    def solve(height: Field) -> Thermal:
        return model(GRID, height, water_c=15).solve(7)

    plateau = solve(np.where(radius < 4e5, 2000.0, 0.0))
    peak = solve(np.where(radius < 2e4, 2000.0, 0.0))
    ring = solve(np.where((radius > 1e5) & (radius < 4e5), 2000.0, 0.0))
    plain = solve(np.zeros_like(x))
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
    # Strong cores overcome a kilometre of elevation cooling. Faint veins do not.
    natural = model(GRID, np.full_like(energy, 1000.0), water_c=15).solve(7)
    change = natural.adjustment_c + fire.warming_c(energy) - aurora.cooling_c(incident)
    assert change.item(25, 60) > 3
    assert change.item(25, 61) < -4
    assert change.item(25, 65) < -8


def test_an_authored_temperature_holds_over_magic_heat_on_every_scale() -> None:
    x, _ = GRID.points()
    center = (1.21e6, 5.1e5)
    anchor = Bearing(center=center, radius_metres=80000, value=30)
    controls = ThermalControls(anchors=(anchor,))
    m = replace(model(GRID, np.full_like(x, 1000.0)), controls=controls)
    old = m.solve(7)
    grid = Grid.cover((1110000, 410000, 1310000, 610000), 4000)
    ground = np.full_like(grid.points()[0], 1000.0)
    child = replace(model(grid, ground), controls=controls).solve(7, old, m.wind)
    heat = np.full_like(x, 4.0), np.full_like(ground, 4.0)
    px, py = np.array([center[0] + 40000]), np.array([center[1]])
    before, after = old.sample(px, py, heat[0]), child.sample(px, py, heat[1])
    assert abs(after.mean_c.item() - before.mean_c.item()) < 1
    assert after.summer_c.item() > after.mean_c.item() > after.winter_c.item()
    assert child.sample(px, py, ground * 0).mean_c.item() < after.mean_c.item() - 1
    px, py = np.array([center[0]]), np.array([center[1]])
    assert abs(child.sample(px, py, heat[1]).mean_c.item() - 30) < 0.5


def test_offshore_depth_cannot_warm_a_mixed_shore_station() -> None:
    x, _ = GRID.points()
    depth = np.where(x < SHORE + GRID.step, -800.0, 0.0)
    air = model(GRID, depth, water_c=15).solve(7)
    assert air.adjustment_c.item(25, 20) < 1


def test_child_edge_uses_resolved_terrain() -> None:
    parent = model(GRID, np.zeros_like(GRID.points()[0]), water_c=0)
    old = parent.solve(7)
    grid = Grid.cover((1110000, 410000, 1310000, 610000), 4000)
    x, _ = grid.points()
    ground = np.where(x < 1150000, 1200.0, 0.0)
    child = model(grid, ground, water_c=0).solve(7, old, parent.wind)
    assert child.adjustment_c.item(25, 0) < -5
