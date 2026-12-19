"""Exercise the marine process on constructed basins and coastal cuts."""

from dataclasses import replace
from uuid import UUID

import numpy as np
import pytest
import shapely as geo

from atlas.generation import checkpoint
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.magic.fields import Locus, Pressure
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import climate, continents
from atlas.generation.copperhead.processes.world import PHYSICS
from atlas.generation.copperhead.products.climate import (
    CurrentControls,
    Ocean,
    PinnedCurrent,
    Wind,
    WindControls,
)
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.questions import Book, Sites
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.transport import Arrivals

DEFAULT_CURRENT = CurrentControls()
PLANET = Scale(cylindrical=False)
SOURCE = UUID(int=73)


def circulate(
    land: Continents,
    chart: Scale,
    shore: continents.Coast,
    wind: Wind,
    layer: Pressure,
    controls: CurrentControls = DEFAULT_CURRENT,
    parent: Ocean | None = None,
) -> Ocean:
    zero = np.zeros_like(shore.distance)
    fields = {
        "terrain": lambda: shore.surface.heights,
        "coast.distance": lambda: shore.distance,
        "pressure.intensity": lambda: layer.intensity,
        "pressure.flux.east": lambda: layer.flux_x,
        "pressure.flux.north": lambda: layer.flux_y,
        "salt.dissolved": lambda: zero,
        "hallowed.sanctity": lambda: zero,
    }
    sites = Sites(
        wind.grid,
        shore.surface.grid,
        wind.wraps,
        fields,
        PHYSICS,
        {"pressure.sources": layer.origins},
    )
    return climate.currents(land, chart, sites, wind, controls, parent)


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
    stations = climate.Stations(grid, heights, coast, wraps=False, period=None)
    return climate.world_wind(
        stations,
        PLANET,
        3,
        WindControls(),
        Sites(
            grid,
            grid,
            wraps=False,
            native_fields={"coast.distance": lambda: coast},
            book=Book(()),
            locations={},
        ),
    )[0]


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
    angle = np.radians(climate.PlanetaryGrid(PLANET, grid, coast).latitudes())
    east = -np.cos(3.6 * angle) + x * 0
    north = -np.sin(3 * angle) * np.exp(-(((x - 4.5e6) / 4e5) ** 2))
    w = replace(w, surface=replace(w.surface, east=east, north=north, speed=np.hypot(east, north)))
    shore = continents.Coast(Surface(grid, w.height_m), coast, (coast > 0.0).astype(float))
    ocean = circulate(land, PLANET, shore, w, pressure(grid, x * 0))
    # Keep wind (including its cached ground) fixed. Shoaling the actual bed
    # leaves less cold water for offshore winds to bring to the surface.
    shallow = replace(shore, surface=Surface(grid, np.maximum(w.height_m, -10.0)))
    shelf = circulate(land, PLANET, shallow, w, pressure(grid, x * 0))
    lat = climate.PlanetaryGrid(PLANET, grid, coast).latitudes()[:, 0]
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
        ocean = circulate(land, PLANET, shore, wind, layer)
        if opened:
            assert any(
                p.path.crosses(gate) and not p.path.intersects(shape) for p in ocean.passages
            )
        else:
            assert not ocean.passages
            with pytest.raises(ValueError, match="connected water"):
                circulate(land, PLANET, shore, wind, layer, controls)


def test_pressure_storm_enters_child_without_reapplying_parent_heat() -> None:
    grid = Grid.cover(PLANET.bounds, 100000)
    x, y = grid.points()
    coast = np.full_like(x, -1e6)
    wind = air(grid, coast)
    flow = replace(wind.surface, east=np.ones_like(x), north=x * 0, speed=np.ones_like(x))
    wind = replace(wind, surface=flow)
    shore = continents.Coast(Surface(grid, wind.height_m), coast, x * 0)
    energy = np.exp(-((x - 1.05e6) ** 2 + (y - 1.55e6) ** 2) / 1e10)
    land = Continents(3, PLANET, ())
    ocean = circulate(land, PLANET, shore, wind, pressure(grid, energy))
    assert ocean.temperature_c[15, 10] > ocean.carried_c[15, 10] + 4
    assert ocean.storms
    assert ocean.storms[0].source == SOURCE
    parent = checkpoint.decode(checkpoint.encode(ocean))
    assert isinstance(parent, Ocean)
    no_sources = replace(pressure(grid, energy), sources=())
    control = circulate(land, PLANET, shore, wind, no_sources)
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
        region = circulate(child, PLANET, cropped, local, layer, parent=parent)
        if frame.frame.contains(geo.Point(1.05e6, 1.55e6)):
            assert 4 < (region.temperature_c - region.carried_c).max() < 7
        elif frame.frame.intersects(parent.passages[0].path):
            # The source lies outside this crop. Remove it at the parent,
            # keeping the child's local field and the parent flux unchanged.
            without = circulate(child, PLANET, cropped, local, layer, parent=control)
            delta = region.surface.east - without.surface.east
            assert np.count_nonzero(delta > 0.1) > delta.size / 4
        else:
            assert region.storminess.max() > 0.8
            assert region.storms[0].source == SOURCE


def test_flux_peak_keeps_both_components_from_the_same_wave() -> None:
    fine = Grid.cover((0.0, 0.0, 4.0, 4.0), 1.0)
    stations = Grid.cover((0.0, 0.0, 4.0, 4.0), 2.0)
    east, north = (np.zeros((4, 4)) for _ in range(2))
    east[0, 0], north[0, 0] = -1.0, 0.1
    north[0, 1] = 0.9
    u, v = stations.strongest_vector(fine, east, north, wraps=False)
    assert u[0, 0] < -0.9
    assert 0 < v[0, 0] < 0.2
