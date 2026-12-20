"""Climate behavior on supplied ground, without generating a map."""

import numpy as np
from worlds import calm

from atlas.generation import checkpoint
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.magic import aurora, fire
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.processes import climate
from atlas.generation.copperhead.products.climate import (
    Atmosphere,
    Bearing,
    Circulation,
    Flow,
    Wind,
    WindControls,
)
from atlas.generation.copperhead.scale import Scale


def test_shared_historical_climate() -> None:
    planet = Planet(glaciation=0.7)
    past = climate.history(7, planet)
    warm, cold, wet = past.high_stand, past.glacial_maximum, past.pluvial
    assert warm.age_years > cold.age_years > wet.age_years
    assert warm.sea_level_m > 0 > wet.sea_level_m > cold.sea_level_m
    assert warm.summer_cooling_c < 0 < wet.summer_cooling_c < cold.summer_cooling_c
    assert wet.rain > 1 > cold.rain
    glacial = planet.glacial_air(40)
    assert glacial is not None
    assert glacial < planet.sea_level_air(40) - 40
    mild = climate.history(7, Planet(glaciation=0.1))
    assert mild.glacial_maximum.summer_cooling_c < cold.summer_cooling_c / 2
    assert mild.pluvial.sea_level_m > wet.sea_level_m


def test_ocean_trades_westerlies_and_seasonal_coasts() -> None:
    chart = Scale()
    grid = Grid.cover(chart.bounds, 50000)
    x, _ = grid.points()
    coast = np.maximum(1.5e6 - x, x - 4.5e6)
    s = climate.Stations(grid, np.zeros_like(x), coast, wraps=True, chart=chart)
    lat = s.latitudes()
    controls = WindControls()
    pressure = climate.planetary_pressure(s, 3, controls, np.zeros_like(x))
    circulation = climate.circulation(s, pressure, controls)
    wind = circulation.background
    assert wind.east[np.abs(lat[:, 0]) < 18].mean() < -0.25
    assert wind.east[np.abs(lat[:, 0]) > 40].mean() > 0.25
    for sign in (1, -1):
        trades = (lat[:, 0] * sign > 8) & (lat[:, 0] * sign < 18)
        assert sign * wind.north[trades].mean() < 0
    band = (lat[:, 0] > 23) & (lat[:, 0] < 35)
    assert wind.north[band, 38:46].mean() > wind.north[band, 74:82].mean() + 0.2
    reversal = circulation.seasonal_reversal
    assert reversal[:, 30].max() > 0.3
    assert reversal[:, 60].max() < 0.05


def test_opposing_magic_cells_and_finite_fire_stock() -> None:
    chart = Scale()
    grid = Grid.cover(chart.bounds, 50000)
    x, _ = grid.points()
    s = climate.Stations(grid, np.zeros_like(x), x, wraps=True, chart=chart)
    charge = np.zeros_like(x)
    charge[27:32, 38:43] = 1.0
    c = WindControls()
    plain = climate.planetary_pressure(s, 7, c, np.zeros_like(x))
    low = climate.planetary_pressure(s, 7, c, fire.pressure_change(charge))
    high = climate.planetary_pressure(s, 7, c, aurora.pressure_change(charge))
    assert low.surface[29, 40] < plain.surface[29, 40] - 0.5
    assert low.forcing.min() > -2.0
    assert high.surface[29, 40] > plain.surface[29, 40] + 0.5
    assert fire.geothermal((1, 0, 0))
    assert not fire.geothermal((2, 0, 0))
    assert not fire.geothermal((1, 0, 2))


def eastward(grid: Grid, z: Field, parent: Wind | None = None) -> Wind:
    s = climate.Stations(grid, z, np.ones_like(z), wraps=False, chart=Scale(cylindrical=False))
    air = (
        parent.broad(*grid.points())
        if parent
        else Circulation(z * 0, z * 0, Flow(z * 0 + 1, z * 0, z * 0 + 1))
    )
    return climate.expose(s, air, WindControls(), parent)


def test_ridge_outside_both_crops_still_shelters_without_repeated_drag() -> None:
    grid = Grid.cover((0, 0, 800000, 400000), 10000)
    x, _ = grid.points()
    wind = eastward(grid, np.where((x > 300000) & (x < 330000), 2500.0, 100.0))
    assert wind.surface.speed[20, 29] < wind.surface.speed[20, 10]
    assert wind.surface.speed[20, 32] > wind.surface.speed[20, 10]
    # A retained product must be sufficient, even when the original terrain is gone.
    sky = Atmosphere(climate.history(3, Planet()), wind, WindControls())
    restored = checkpoint.decode(checkpoint.encode(sky))
    assert isinstance(restored, Atmosphere)
    child = Grid.cover((340000, 180000, 440000, 220000), 2000)
    ground = np.full_like(child.points()[0], 100.0)
    lee = eastward(child, ground, restored.wind)
    assert lee.shelter[10, 6] > 0.55
    assert lee.surface.speed[10, 6] < 0.4 * lee.surface.speed[10, -1]
    small = Grid.cover((350000, 190000, 356000, 196000), 200)
    nested = eastward(small, np.full_like(small.points()[0], 100.0), lee)
    assert nested.shelter.mean() > 0.55
    assert 0.75 < lee.surface.speed[10, -1] < 0.85
    assert nested.surface.speed.mean() > 0.06


def test_pass_and_slanted_barrier_steer_air() -> None:
    grid = Grid.cover((0, 0, 600000, 600000), 10000)
    x, y = grid.points()
    flat = eastward(grid, np.ones_like(x) * 100.0)
    saddle = eastward(grid, np.where(np.abs(y - 305000) > 15000, 1800.0, 100.0))
    assert saddle.surface.speed[30, 30] > flat.surface.speed[30, 30] * 1.25
    ramp = eastward(grid, np.clip((x + y - 500000) * 0.03, 0, 3000) + 100)
    assert ramp.surface.north[27, 27] < -0.2


def test_bearings_cross_the_chart_join_and_refine_locally() -> None:
    chart = Scale()
    grid = Grid.cover(chart.bounds, 50000)
    x, _ = grid.points()
    anchor = Bearing(center=(0.0, 1.5e6), radius_metres=400000, value=90)
    c = WindControls(bearing_degrees=0, bearings=(anchor,))
    s = climate.Stations(grid, x * 0, -x, wraps=True, chart=chart)
    w, _ = climate.world_wind(calm(s), 4, c)
    assert w.surface.north[30, 0] > 0.5
    assert w.surface.north[30, -1] > 0.5
    assert w.surface.east[30, 60] > 0.5
    assert w.surface.north[30, 60] < 0.05


def test_parent_obstacle_ahead_of_child_slows_air_only_near_the_edge() -> None:
    grid = Grid.cover((0, 0, 800000, 400000), 10000)
    x, _ = grid.points()
    parent = eastward(grid, np.where(x > 400000, 2200.0, 100.0))
    child = Grid.cover((300000, 150000, 400000, 250000), 2500)
    ground = np.full_like(child.points()[0], 100.0)
    flow = eastward(child, ground, parent)
    assert flow.surface.speed[20, -1] < 0.75 * flow.surface.speed[20, 10]
    assert flow.shelter[20, -1] < 0.05


def test_sampling_clamps_latitude_and_wraps_only_longitude() -> None:
    grid = Grid.cover((0, 0, 4, 3), 1)
    x, y = grid.points()
    data = x + 10 * y
    sample = grid.linear(data, np.array([0.0, 4.0, -0.5]), np.array([-5.0, 4.0, 0.5]), wraps=True)
    assert 6.9 < sample[0] < 7.1
    assert sample[1] > 26
    assert sample[2] > 8


def test_strong_sources_extend_pressure_beyond_their_local_wind() -> None:
    chart = Scale()
    grid = Grid.cover(chart.bounds, 50000)
    x, y = grid.points()
    s = climate.Stations(grid, x * 0, x, wraps=True, chart=chart)
    radius = np.hypot(x - 3e6, y - 2.25e6)
    source = (radius < 2e5).astype(float)
    ring = (radius > 5e5) & (radius < 6e5)
    local = climate.pressure_response(s, fire.pressure_change(8 * source))
    low = climate.regional_pressure(s, 7, fire.regional_pressure(8 * source))
    high = climate.regional_pressure(s, 7, aurora.regional_pressure(source))
    faint = climate.regional_pressure(s, 7, aurora.regional_pressure(0.1 * source))
    assert np.abs(local[ring]).max() < 0.01
    assert low[ring].mean() < -0.1
    assert high[ring].mean() > 0.05
    assert high[ring].mean() > 25 * faint[ring].mean()


def test_jet_keeps_strength_without_calming_distant_winds() -> None:
    chart = Scale()
    grid = Grid.cover(chart.bounds, 50000)
    x, y = grid.points()
    s = climate.Stations(grid, x * 0, x, wraps=True, chart=chart)
    controls = WindControls()
    source = (np.hypot(x - 3e6, y - 2.25e6) < 2e5).astype(float)
    forcing = fire.pressure_change(10 * source)
    forcing += climate.regional_pressure(s, 7, fire.regional_pressure(10 * source))
    control = climate.planetary_pressure(s, 7, controls, x * 0)
    forced = climate.planetary_pressure(s, 7, controls, forcing)
    old = climate.circulation(s, control, controls).background.speed
    new = climate.circulation(s, forced, controls).background.speed
    assert (new - old).max() > 2
    far = x < 5e5
    assert np.abs(new[far] - old[far]).max() < 0.05
