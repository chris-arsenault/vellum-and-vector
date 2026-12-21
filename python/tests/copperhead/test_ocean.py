"""Exercise the marine process on constructed basins and coastal cuts."""

from dataclasses import replace
from uuid import UUID

import numpy as np
import pytest
import shapely as geo
from worlds import calm

from atlas.generation import checkpoint
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.fields import WAKE_C, BeamOrigin, MarineForce
from atlas.generation.copperhead.catalogues.magic.fields import Locus, Pressure
from atlas.generation.copperhead.catalogues.magic.pressure import marine_force
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import climate, continents
from atlas.generation.copperhead.products.climate import (
    CurrentControls,
    Ocean,
    PinnedCurrent,
    Wind,
    WindControls,
)
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.transport import Arrivals

DEFAULT_CURRENT = CurrentControls()
PLANET = Scale(cylindrical=False)
SOURCE = UUID(int=73)


def marine(
    land: Continents,
    shore: continents.Coast,
    wind: Wind,
    layer: Pressure,
) -> climate.SeaInputs:
    """Water under plain, still air. A test changes only what it is about."""
    grid = shore.surface.grid
    s = climate.Stations(
        wind.grid,
        shore.surface.sample(*wind.grid.points()),
        grid.linear(shore.distance, *wind.grid.points()),
        wraps=False,
        chart=PLANET,
    )
    force = marine_force(layer, grid, shore.distance, s.grid, s.coast)
    still = np.zeros_like(s.coast)
    sky = climate.StormGround(still, still, still)
    return climate.SeaInputs(land, grid, shore.distance, s, wind, force, lambda flow, _: flow, sky)


def pressure(grid: Grid, energy: Field) -> Pressure:
    zero = np.zeros_like(energy)
    y, x = np.unravel_index(energy.argmax(), energy.shape)
    pos = (grid.x.item(int(x)), grid.y.item(int(y)))
    sites = (Locus(SOURCE, pos, 1.0, grid.step, (0.0,)),) if energy.any() else ()
    rows = (
        np.array([[energy.argmax(), 0.0, 1.0, 1.0, 0.0, 0.0, 0.0]]) if sites else np.empty((0, 7))
    )
    return Pressure(sites, Arrivals(grid, wraps=False, rows=rows), energy, energy, zero, zero, zero)


def air(grid: Grid, coast: Field) -> Wind:
    heights = np.where(coast > 0, 200.0, -4000.0)
    stations = climate.Stations(grid, heights, coast, wraps=False, chart=PLANET)
    return climate.world_wind(calm(stations), 3, WindControls())[0]


def test_western_boundary_current_transports_heat_and_eastern_coast_upwells() -> None:
    grid = Grid.cover(PLANET.bounds, 50000)
    x, _ = grid.points()
    coast = np.maximum(1.5e6 - x, x - 4.5e6)
    land = Continents(
        3,
        PLANET,
        (
            Landmass(UUID(int=1), geo.box(0, 0, 1.5e6, 3e6)),
            Landmass(UUID(int=2), geo.box(4.5e6, 0, 6e6, 3e6)),
        ),
    )
    w = air(grid, coast)
    # Hold trade winds and westerlies steady. An equatorward coastal wind
    # drives offshore transport on the eastern side of both gyres.
    stations = climate.Stations(grid, w.height_m, coast, wraps=False, chart=PLANET)
    angle = np.radians(stations.latitudes())
    east = -np.cos(3.6 * angle) + x * 0
    north = -np.sin(3 * angle) * np.exp(-(((x - 4.5e6) / 4e5) ** 2))
    w = replace(w, surface=replace(w.surface, east=east, north=north, speed=np.hypot(east, north)))
    shore = continents.Coast(Surface(grid, w.height_m), coast, (coast > 0.0).astype(float))
    ocean = climate.ocean(marine(land, shore, w, pressure(grid, x * 0)), DEFAULT_CURRENT)
    # Keep wind (including its cached ground) fixed. Shoaling the actual bed
    # leaves less cold water for offshore winds to bring to the surface.
    shallow = replace(shore, surface=Surface(grid, np.maximum(w.height_m, -10.0)))
    shelf = climate.ocean(marine(land, shallow, w, pressure(grid, x * 0)), DEFAULT_CURRENT)
    lat = stations.latitudes()[:, 0]
    for sign in (1, -1):
        band = (sign * lat > 24) & (sign * lat < 34)
        poleward = sign * ocean.surface.north[band]
        assert poleward[:, 30:39].max() > 2 * (-poleward[:, 81:90].min())
        assert poleward[:, 52:68].mean() < 0
        assert ocean.upwelling[band, 89].mean() > ocean.upwelling[band, 30].mean() + 0.1
        assert shelf.temperature_c[band, 89].mean() > ocean.temperature_c[band, 89].mean() + 0.5
        temperate = (sign * lat > 37) & (sign * lat < 46)
        assert (
            ocean.temperature_c[temperate, 31].mean()
            > ocean.temperature_c[temperate, 88].mean() + 4
        )
    assert not ocean.storminess.any()
    assert not ocean.surface.speed[coast > 0].any()


def test_narrow_exchange_needs_connected_water() -> None:
    grid = Grid.cover(PLANET.bounds, 100000)
    x, y = grid.points()
    rock = geo.box(2.8e6, 0, 3.2e6, 3e6)
    gate = geo.box(2.7e6, 1.45e6, 3.3e6, 1.55e6)
    path = PinnedCurrent(
        id=SOURCE, points=((2e6, 1.5e6), (4e6, 1.5e6)), widthMetres=50000, strength=1.0
    )
    controls = CurrentControls(pinned_routes=(path,))
    for opened in (False, True):
        shape = rock.difference(gate) if opened else rock
        land = Continents(3, PLANET, (Landmass(UUID(int=1), shape),))
        coast = land.distance(np.column_stack((x.ravel(), y.ravel()))).reshape(x.shape)
        wind = air(grid, coast)
        fine = Grid.cover(PLANET.bounds, 20000)
        px, py = fine.points()
        distance = land.distance(np.column_stack((px.ravel(), py.ravel()))).reshape(px.shape)
        shore = continents.Coast(Surface(fine, distance), distance, px * 0)
        layer = pressure(fine, px * 0)
        ocean = climate.ocean(marine(land, shore, wind, layer), DEFAULT_CURRENT)
        if opened:
            assert any(
                p.path.crosses(gate) and not p.path.intersects(shape) for p in ocean.passages
            )
        else:
            assert not ocean.passages
            with pytest.raises(ValueError, match="connected water"):
                climate.ocean(marine(land, shore, wind, layer), controls)


def test_pressure_storm_enters_child_and_leaves_no_heat_in_the_natural_sea() -> None:
    grid = Grid.cover(PLANET.bounds, 100000)
    x, y = grid.points()
    coast = np.full_like(x, -1e6)
    wind = air(grid, coast)
    flow = replace(wind.surface, east=np.ones_like(x), north=x * 0, speed=np.ones_like(x))
    wind = replace(wind, surface=flow)
    shore = continents.Coast(Surface(grid, wind.height_m), coast, x * 0)
    energy = np.exp(-((x - 1.05e6) ** 2 + (y - 1.55e6) ** 2) / 1e10)
    land = Continents(3, PLANET, ())
    ocean = climate.ocean(marine(land, shore, wind, pressure(grid, energy)), DEFAULT_CURRENT)
    assert ocean.temperature_c[15, 10] < ocean.carried_c[15, 10]
    assert ocean.storms
    assert ocean.storms[0].source == SOURCE
    parent = checkpoint.decode(checkpoint.encode(ocean))
    assert isinstance(parent, Ocean)
    no_sources = replace(pressure(grid, energy), sources=())
    control = climate.ocean(marine(land, shore, wind, no_sources), DEFAULT_CURRENT)
    for centre in (1.05e6, 1.85e6, 2.85e6):
        frame = PLANET.model_copy(update={"bounds": (centre - 2e5, 1.35e6, centre + 2e5, 1.75e6)})
        child = replace(land, scale=frame)
        fine = Grid.cover(frame.bounds, 20000)
        a, b = fine.points()
        sea = np.full_like(a, -1e6)
        layer = replace(pressure(fine, a * 0), intensity=grid.linear(energy, a, b))
        # Keep the same eastward wind so equatorial upwelling cannot mask the heat.
        local = air(fine, sea)
        local = replace(
            local,
            surface=replace(
                local.surface, east=np.ones_like(a), north=a * 0, speed=np.ones_like(a)
            ),
        )
        cropped = continents.Coast(Surface(fine, local.height_m), sea, a * 0)
        inputs = marine(child, cropped, local, layer)
        region = climate.ocean(inputs, DEFAULT_CURRENT, parent)
        if frame.frame.contains(geo.Point(1.05e6, 1.55e6)):
            assert (region.temperature_c - region.carried_c).max() < 0.01
        elif frame.frame.intersects(parent.passages[0].path):
            # The source lies outside this crop. Remove it at the parent,
            # keeping the child's local field and the parent flux unchanged.
            without = climate.ocean(inputs, DEFAULT_CURRENT, control)
            delta = region.surface.east - without.surface.east
            assert np.count_nonzero(delta > 0.1) > delta.size / 4
        else:
            assert region.storminess.max() > 0.4
            assert region.storms[0].source == SOURCE


def test_a_storm_needs_cold_air_grows_over_fire_and_is_pinned_by_aurora() -> None:
    grid = Grid.cover(PLANET.bounds, 100000)
    x, y = grid.points()
    # A deep sea in the west under a steady west wind, with low land from 2000 km on.
    coast = x - 2e6
    wind = air(grid, coast)
    flow = replace(wind.surface, east=np.ones_like(x), north=x * 0, speed=np.ones_like(x))
    wind = replace(wind, surface=flow)
    shore = continents.Coast(Surface(grid, wind.height_m), coast, (coast > 0).astype(float))
    energy = np.exp(-((x - 1.05e6) ** 2 + (y - 1.55e6) ** 2) / 1e10)
    land = Continents(3, PLANET, (Landmass(UUID(int=1), geo.box(2e6, 0, 6e6, 3e6)),))
    zero, inland = x * 0, np.where(np.abs(x - 2.7e6) < 4e5, 1.0, 0.0)

    def strength(air_c: float, heat: Field, curtains: Field) -> Field:
        sky = climate.StormGround(zero + air_c, heat, curtains)
        layer = pressure(grid, energy)
        inputs = replace(marine(land, shore, wind, layer), storms=sky)
        row: Field = climate.ocean(inputs, DEFAULT_CURRENT).storminess[15, :]
        return row

    plain = strength(5, zero, zero)
    beyond = 31
    assert plain[21] > plain[beyond] > 0.1
    assert strength(30, zero, zero)[21] < 0.1 < plain[21]
    assert strength(5, 3 * inland, zero)[beyond] > plain[beyond] + 0.2
    assert strength(5, zero, inland)[beyond] < 0.1


def test_a_storm_circling_over_fire_uses_up_the_heat_and_ends() -> None:
    grid = Grid.cover(PLANET.bounds, 100000)
    x, y = grid.points()
    wind = air(grid, x * 0 + 1e5)
    dx, dy = x - 3e6, y - 1.5e6
    away = np.maximum(np.hypot(dx, dy), 1.0)
    round_and_round = replace(
        wind.surface,
        east=(-dy - 0.2 * dx) / away,
        north=(dx - 0.2 * dy) / away,
        speed=np.ones_like(x),
    )
    wind = replace(wind, surface=round_and_round)
    shore = continents.Coast(Surface(grid, wind.height_m), x * 0 + 1e5, np.ones_like(x))
    land = Continents(3, PLANET, (Landmass(UUID(int=1), geo.box(*PLANET.bounds)),))
    chart = marine(land, shore, wind, pressure(grid, x * 0)).marine_chart()
    origin = BeamOrigin(SOURCE, (3.3e6, 1.5e6), (3.3e6, 1.5e6), (0.0, 1.0), 1.0)
    hot = climate.StormGround(x * 0, x * 0 + 5, x * 0)
    cold = climate.StormGround(x * 0, x * 0, x * 0)
    fed = chart.storm(origin, origin.centre, x * 0 + 0.5, hot)
    unfed = chart.storm(origin, origin.centre, x * 0 + 0.5, cold)
    assert fed is not None
    assert unfed is not None
    assert max(fed.powers) > max(unfed.powers) + 0.2
    assert fed.path.length > unfed.path.length
    assert fed.powers[-1] <= 0.2


def test_a_front_chills_the_shelf_and_leaves_a_warm_wake_in_the_deep() -> None:
    calm = np.zeros(2)
    force = MarineForce((), np.ones(2), calm, calm)
    depth = np.array([-60.0, -4500.0])
    change = WAKE_C * force.wake(depth) + climate.upwelling_c(0.65 * force.lift(depth))
    assert change[0] < -2
    assert change[1] > 3


def test_flux_peak_keeps_both_components_from_the_same_wave() -> None:
    fine = Grid.cover((0.0, 0.0, 4.0, 4.0), 1.0)
    stations = Grid.cover((0.0, 0.0, 4.0, 4.0), 2.0)
    east, north = (np.zeros((4, 4)) for _ in range(2))
    east[0, 0], north[0, 0] = -1.0, 0.1
    north[0, 1] = 0.9
    u, v = stations.strongest_vector(fine, east, north, wraps=False)
    assert u[0, 0] < -0.9
    assert 0 < v[0, 0] < 0.2
