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


def weather(
    grid: Grid, height: Field, *, water_c: float = 10.0, onshore: bool = True
) -> climate.ThermalInputs:
    x, _ = grid.points()
    s = climate.Stations(grid, height, x - SHORE, wraps=False, chart=PLANET)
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
        terrain_shelter=zero,
    )
    water = zero + water_c
    return climate.ThermalInputs(s, wind, water, climate.Links(), lambda flow: flow)


def inside(air: climate.ThermalInputs, parent: Wind) -> climate.ThermalInputs:
    """The same air on a crop of a larger map."""
    return replace(air, exterior=parent)


def test_warm_water_changes_downwind_coast_more_than_interior() -> None:
    x, _ = GRID.points()
    m = weather(GRID, np.zeros_like(x))
    cold = climate.temperature(m, 7)
    heated = replace(m, water_c=m.water_c + np.where(x < SHORE, 8.0, 0.0))
    warm = climate.temperature(heated, 7)
    warming = warm.background_c - cold.background_c
    assert warming.item(25, 23) > 5
    assert warming.item(25, 90) < 2
    offshore = climate.temperature(weather(GRID, np.zeros_like(x), onshore=False), 7)
    assert offshore.seasonal_range_c.item(25, 36) > cold.seasonal_range_c.item(25, 36) + 3


def test_pass_admits_marine_air_and_offscreen_ridge_still_shelters_crop() -> None:
    x, y = GRID.points()
    ridge = np.where((x > 5e5) & (x < 6e5), 3000.0, 0.0)
    gap = np.where(np.abs(y - 5e5) < 5e4, 0.0, ridge)
    closed, open_pass = weather(GRID, ridge, water_c=15), weather(GRID, gap, water_c=15)
    lee = climate.temperature(closed, 7)
    exposed = climate.temperature(open_pass, 7)
    assert lee.maritime_cost_m.item(25, 36) > exposed.maritime_cost_m.item(25, 36) + 2e5
    crop = Grid.cover((650000, 460000, 750000, 540000), 4000)
    local = weather(crop, np.zeros_like(crop.points()[0]), water_c=0)
    behind = climate.temperature(inside(local, closed.wind), 7, parent=lee)
    through = climate.temperature(inside(local, open_pass.wind), 7, parent=exposed)
    assert behind.seasonal_range_c.mean() > through.seasonal_range_c.mean() + 3


def test_a_door_brings_the_air_of_a_distant_sea() -> None:
    x, _ = GRID.points()
    entry, leaving = (110000.0, 510000.0), (1.51e6, 510000.0)
    warm = replace(weather(GRID, np.zeros_like(x)), water_c=np.where(x < 2e5, 26.0, 10.0))
    links = climate.Links((Door(entry, leaving),), (entry, leaving))
    plain = climate.temperature(warm, 7)
    joined = climate.temperature(replace(warm, links=links), 7)
    row, col = 25, 75
    assert joined.seasonal_range_c.item(row, col) < plain.seasonal_range_c.item(row, col) - 4
    # The air keeps the warmth of the water where it entered.
    assert joined.marine_c.item(row, col) > plain.marine_c.item(row, col) + 8
    assert joined.maritime_cost_m.item(row, col) < 1000
    assert abs(joined.marine_c.item(row, 22) - plain.marine_c.item(row, 22)) < 0.01
    # A map around the far opening alone still feels the sea beyond it.
    crop = Grid.cover((1.46e6, 460000, 1.56e6, 560000), 4000)
    local = weather(crop, np.zeros_like(crop.points()[0]), water_c=0)
    far = replace(
        local,
        stations=replace(local.stations, coast=np.full_like(local.water_c, 1e6)),
        links=climate.Links((), (leaving,)),
        exterior=warm.wind,
    )
    inland = climate.temperature(far, 7, parent=joined)
    assert inland.maritime_cost_m.min() < 20000


def test_massif_retains_heat_and_enclosed_floor_has_larger_swing() -> None:
    x, y = GRID.points()
    radius = np.hypot(x - 1.21e6, y - 5.1e5)

    def solve(height: Field) -> Thermal:
        return climate.temperature(weather(GRID, height, water_c=15), 7)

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
    natural = climate.temperature(weather(GRID, np.full_like(energy, 1000.0), water_c=15), 7)
    change = (
        natural.adjustment_c + fire.warming_c(energy) - aurora.cooling_c(incident, incident * 0)
    )
    assert change.item(25, 60) > 3
    assert change.item(25, 61) < -4
    assert change.item(25, 65) < -8


def test_an_authored_temperature_holds_over_magic_heat_on_every_scale() -> None:
    x, _ = GRID.points()
    center = (1.21e6, 5.1e5)
    anchor = Bearing(center=center, radius_metres=80000, value=30)
    controls = ThermalControls(anchors=(anchor,))
    m = weather(GRID, np.full_like(x, 1000.0))
    old = climate.temperature(m, 7, controls)
    grid = Grid.cover((1110000, 410000, 1310000, 610000), 4000)
    ground = np.full_like(grid.points()[0], 1000.0)
    child = climate.temperature(inside(weather(grid, ground), m.wind), 7, controls, old)
    heat = np.full_like(x, 4.0), np.full_like(ground, 4.0)
    px, py = np.array([center[0] + 40000]), np.array([center[1]])
    before, after = (
        old.sample(px, py, heat[0], x * 0 + 1),
        child.sample(px, py, heat[1], ground * 0 + 1),
    )
    assert abs(after.mean_c.item() - before.mean_c.item()) < 1
    assert child.sample(px, py, ground * 0, ground * 0 + 1).mean_c.item() < after.mean_c.item() - 1
    px, py = np.array([center[0]]), np.array([center[1]])
    assert abs(child.sample(px, py, heat[1], ground * 0 + 1).mean_c.item() - 30) < 0.5


def test_offshore_depth_cannot_warm_a_mixed_shore_station() -> None:
    x, _ = GRID.points()
    depth = np.where(x < SHORE + GRID.step, -800.0, 0.0)
    air = climate.temperature(weather(GRID, depth, water_c=15), 7)
    assert air.adjustment_c.item(25, 20) < 1


def test_child_edge_uses_resolved_terrain() -> None:
    parent = weather(GRID, np.zeros_like(GRID.points()[0]), water_c=0)
    old = climate.temperature(parent, 7)
    grid = Grid.cover((1110000, 410000, 1310000, 610000), 4000)
    x, _ = grid.points()
    ground = np.where(x < 1150000, 1200.0, 0.0)
    local = inside(weather(grid, ground, water_c=0), parent.wind)
    child = climate.temperature(local, 7, parent=old)
    assert child.adjustment_c.item(25, 0) < -5


def test_a_fast_southerly_carries_tropical_heat_into_cold_country() -> None:
    chart = Scale(cylindrical=False)
    grid = Grid.cover(chart.bounds, 100000)
    x, _ = grid.points()
    ground = x * 0
    air = weather(grid, ground)
    stations = climate.Stations(grid, ground, x + 1e6, wraps=False, chart=chart)

    def blowing(speed: float) -> Field:
        surface = Flow(ground, ground + speed, ground + abs(speed))
        wind = replace(air.wind, surface=surface)
        result = climate.temperature(replace(air, wind=wind, stations=stations), 7)
        return result.background_c

    jet = blowing(3.0)
    breeze = blowing(0.3)
    assert jet[-2, :].mean() > breeze[-2, :].mean() + 15
    assert jet[15, :].mean() < breeze[15, :].mean() - 10


def test_plumes_follow_wind_and_a_crop_keeps_the_remote_source() -> None:
    x, y = GRID.points()
    air = weather(GRID, x * 0)
    hot = fire.warming_c(np.where((x > 6e5) & (x < 7e5) & (y > 5e5), 5.0, 0.0))
    cold = -aurora.cooling_c(np.where((x > 6e5) & (x < 7e5) & (y < 5e5), 1.0, 0.0), x * 0)
    surface = Flow(x * 0 + 3, x * 0, x * 0 + 3)
    wind = replace(air.wind, surface=surface)
    sky = replace(air, wind=wind, sources=(("fire", hot), ("aurora", cold)))
    broad = climate.temperature(sky, 7)
    plumes = dict(broad.plumes)
    assert plumes["fire"][35, 65] > 4
    assert plumes["aurora"][12, 65] < -1
    assert plumes["fire"][12, 65] < 0.1
    assert plumes["fire"][35, 20] < 0.1
    crop = Grid.cover((1.2e6, 6e5, 1.4e6, 8e5), 5000)
    local = inside(weather(crop, np.zeros_like(crop.points()[0])), wind)
    child = climate.temperature(local, 7, parent=broad)
    assert dict(child.plumes)["fire"].mean() > 4
