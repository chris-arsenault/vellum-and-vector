"""Rain on constructed seas, ridges and interiors."""

from dataclasses import replace

import numpy as np
from worlds import calm

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.fields import Door
from atlas.generation.copperhead.catalogues.magic import aurora, fire
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import climate
from atlas.generation.copperhead.products.climate import (
    Bearing,
    MoistureControls,
    WindControls,
)
from atlas.generation.copperhead.scale import Scale

PLANET = Scale(cylindrical=False)
GRID = Grid.cover(PLANET.bounds, 60000)
X, Y = GRID.points()
WEST = WindControls(bearing_degrees=0)


def row(latitude: float) -> int:
    """The station row nearest a latitude."""
    found = [PLANET.latitude(GRID.y.item(i)) or 0.0 for i in range(len(GRID.y))]
    return int(np.abs(np.array(found) - latitude).argmin())


def mean(values: Field, latitude: float, west: float, east: float) -> float:
    """A field's mean along one latitude between two eastings."""
    span = values[row(latitude), :]
    return float(span[(GRID.x > west) & (GRID.x < east)].mean())


def weather(
    coast: Field,
    heights: Field,
    controls: WindControls | None = None,
    pressure: Field | None = None,
    grid: Grid = GRID,
) -> climate.MoistureInputs:
    s = climate.Stations(grid, heights, coast, wraps=False, chart=PLANET)
    air = calm(s)
    if pressure is not None:
        air = replace(air, pressure=pressure, settled=pressure)
    wind, _ = climate.world_wind(air, 3, controls or WindControls())
    warmth = s.sea_level_air() + coast * 0
    quiet = np.zeros_like(coast)
    ground = climate.Exchange(quiet, quiet)
    return climate.MoistureInputs(s, wind, warmth, warmth, quiet, quiet, ground, ())


def shore(at: float, height_m: float = 200.0) -> tuple[Field, Field]:
    """Sea to the west of a point and low land to the east."""
    coast = X - at
    return coast, np.where(coast > 0, height_m, -4000.0)


def test_rain_falls_where_air_rises_and_over_warm_water() -> None:
    def rain(air: climate.MoistureInputs, latitude: float) -> float:
        return mean(climate.moisture(air, 3).annual_mm, latitude, 0, 6e6)

    sea = weather(X * 0 - 1e6, X * 0 - 4000)
    assert rain(sea, 56) > 1.2 * rain(sea, 30)
    poleward = weather(X * 0 - 1e6, X * 0 - 4000, WindControls(bearing_degrees=90))
    equatorward = weather(X * 0 - 1e6, X * 0 - 4000, WindControls(bearing_degrees=270))
    assert rain(poleward, 40) > 1.5 * rain(equatorward, 40)
    assert rain(sea, 40) > 1.2 * rain(replace(sea, water_c=sea.water_c - 8), 40)


def test_the_windward_side_of_a_ridge_is_wet_and_turning_the_wind_swaps_it() -> None:
    coast = np.minimum(X - 1e6, 5e6 - X)
    heights = np.where(coast > 0, 100 + 2600 * np.exp(-(((X - 3e6) / 1.2e5) ** 2)), -4000.0)
    west, east = (2.7e6, 2.9e6), (3.2e6, 3.4e6)
    for bearing, wet, dry in ((0, west, east), (180, east, west)):
        air = weather(coast, heights, WindControls(bearing_degrees=bearing))
        rain = climate.moisture(air, 3).annual_mm
        assert mean(rain, 45, *wet) > 1.5 * mean(rain, 45, *dry)


def test_interiors_take_the_rain_of_the_air_above_them() -> None:
    coast = np.minimum(X - 1.5e6, 4.5e6 - X)
    made = climate.moisture(weather(coast, np.where(coast > 0, 20 + coast * 2e-4, -4000.0)), 3)
    dryness = made.sample(X, Y).aridity
    humid, desert = (mean(dryness, latitude, 2.8e6, 3.2e6) for latitude in (4, 26))
    assert desert > 0.45
    assert desert > humid + 0.2


def test_fire_country_draws_rain_and_aurora_holds_a_dry_high() -> None:
    coast, heights = shore(1e6)
    site = np.where(np.hypot(X - 1.5e6, Y - GRID.y.item(row(20))) < 2.5e5, 1.0, 0.0)

    def rain(pressure: Field) -> float:
        made = climate.moisture(weather(coast, heights, pressure=pressure), 3)
        return mean(made.annual_mm, 20, 1.3e6, 1.7e6)

    plain = rain(0 * site)
    assert rain(fire.pressure_change(3 * site)) > 1.3 * plain
    assert rain(aurora.pressure_change(site)) < 0.75 * plain


def test_living_wood_wets_the_air_beyond_it_and_salt_dries_it() -> None:
    coast, heights = shore(1e6)
    belt = np.where(np.abs(X - 2.5e6) < 3e5, 1.0, 0.0)

    def rain(air: climate.MoistureInputs) -> float:
        return mean(climate.moisture(air, 3).annual_mm, 45, 3e6, 3.4e6)

    plain = weather(coast, heights, WEST)
    wood, salt = climate.Exchange(belt, 0 * belt), climate.Exchange(0 * belt, belt)
    assert rain(replace(plain, exchange=wood)) > 1.1 * rain(plain)
    assert rain(replace(plain, exchange=salt)) < 0.7 * rain(plain)


def test_a_door_lets_sea_air_rain_on_a_desert() -> None:
    coast, heights = shore(1e6, 1200.0)
    plain = weather(coast, heights, WEST)
    far = (GRID.x.item(80), GRID.y.item(row(45)))
    opened = replace(plain, doors=(Door((8e5, far[1]), far),))
    before, after = (climate.moisture(air, 3).annual_mm for air in (plain, opened))
    assert mean(after, 45, far[0] - 1e4, far[0] + 1e4) > 1.3 * mean(
        before, 45, far[0] - 1e4, far[0] + 1e4
    )
    assert np.allclose(after[:, :60], before[:, :60])


def test_a_refined_map_is_as_wet_as_its_parent_and_its_hills_move_the_rain() -> None:
    coast, heights = shore(1e6)
    world = weather(coast, heights, WEST)
    parent = climate.moisture(world, 3)
    fine = Grid.cover((2.4e6, 2.0e6, 3.0e6, 2.6e6), 15000)
    x, y = fine.points()
    hills = 200 + 500 * np.sin(x / 4e4) * np.sin(y / 5e4)
    local = replace(weather(x - 1e6, hills, WEST, grid=fine), exterior=world.wind)
    child = climate.moisture(local, 3, parent=parent)
    inherited = parent.sample(x, y).annual_mm
    assert abs(child.annual_mm.mean() / inherited.mean() - 1) < 0.05
    varied = child.annual_mm / inherited
    assert varied.max() > 1.15
    assert varied.min() < 0.9
    # Air entering at the edge holds what the parent left in it.
    held = parent.grid.linear(parent.vapour, x[:, 0], y[:, 0])
    assert np.abs(child.vapour[:, 0] / held - 1).max() < 0.25


def test_an_authored_rainfall_holds() -> None:
    coast, heights = shore(1e6)
    place = Bearing(center=(3e6, 1.5e6), radius_metres=4e5, value=40)
    dry = climate.moisture(weather(coast, heights), 3, MoistureControls(anchors=(place,)))
    point = np.array([3e6]), np.array([1.5e6])
    assert abs(dry.sample(*point).annual_mm.item() - 40) < 5


def test_rain_between_stations_is_rounded_wanders_and_invents_nothing() -> None:
    """One wet station among dry ones is a rounded patch rather than a diamond or a square."""
    coast, heights = shore(1e6)
    made = climate.moisture(weather(coast, heights), 3)
    rain = np.full_like(made.annual_mm, 100.0)
    rain[25, 50] = 2000.0
    lone = replace(made, annual_mm=rain)
    angle = np.linspace(0, 2 * np.pi, 72, endpoint=False)
    x = GRID.x.item(50) + GRID.step * np.cos(angle)
    y = GRID.y.item(25) + GRID.step * np.sin(angle)
    smooth, straight = GRID.broad(rain, x, y), GRID.linear(rain, x, y)
    assert np.std(smooth) < 0.2 * np.std(straight)
    fine = Grid.cover((GRID.x.item(45), GRID.y.item(20), GRID.x.item(55), GRID.y.item(30)), 6000)
    u, v = fine.points()
    here = lone.sample(u, v).annual_mm
    assert here.min() > 99.9
    assert here.max() < 2000
    assert abs((here - 100).sum() * fine.step**2 / (1900 * GRID.step**2) - 1) < 0.35
    # Its edge wanders, so points one station out are no longer all alike.
    assert np.std(lone.sample(x, y).annual_mm) > 3 * np.std(smooth)


def test_rain_meets_itself_across_the_longitude_join() -> None:
    scale = Scale()
    grid = Grid.cover(scale.bounds, 60000)
    x, _ = grid.points()
    s = climate.Stations(grid, 0 * x - 4000, 0 * x - 1e6, wraps=True, chart=scale)
    wind, _ = climate.world_wind(calm(s), 3, WindControls())
    warmth, quiet = s.sea_level_air() + 0 * x, 0 * x
    still = climate.Exchange(quiet, quiet)
    air = climate.MoistureInputs(s, wind, warmth, warmth, quiet, quiet, still, ())
    made = climate.moisture(air, 3)
    west = made.sample(np.full(len(grid.y), 1.0), grid.y).annual_mm
    east = made.sample(np.full(len(grid.y), scale.width - 1.0), grid.y).annual_mm
    assert np.abs(west / east - 1).max() < 0.01
