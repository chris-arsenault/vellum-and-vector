"""Magic bends every process through the world, without the process knowing about it."""

from dataclasses import replace

import numpy as np
import pytest
from worlds import chart, sanctuaries, stand

from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.catalogues import magic
from atlas.generation.copperhead.catalogues.fields import Door, Drift
from atlas.generation.copperhead.catalogues.magic import aurora, salt, veil
from atlas.generation.copperhead.families.magic import Occurrence, Origin, establish
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.patches import Deformation
from atlas.generation.copperhead.processes.stages import NAMES, STAGES, rewind
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.landforms import Raised
from atlas.generation.copperhead.products.magic import Dislocation
from atlas.generation.copperhead.products.provinces import Structure
from atlas.generation.copperhead.products.terrain import Surface

GRID = Grid.cover((-16000, -16000, 16000, 16000), 32000 / 96)
X, Y = GRID.points()


def hallowed_site() -> Occurrence:
    origin = Origin(identity(7, "hallowed"), 7, (0, 0), magic.MODELS["hallowed"], (1, 1, 1))
    return establish(origin, chart(GRID), GRID)


def holy_ground() -> tuple[World, Field]:
    ground = Surface(GRID, np.full_like(X, 1500.0))
    wards = sanctuaries(ground, hallowed_site())
    w = stand(ground).adding(wards)
    w = w.adding(Structure(7, w.scale, w.scale, Family(), Family()))
    return w, wards.shell.whole[0]


def test_an_invented_uplift_piles_up_on_the_rim_of_a_sanctuary() -> None:
    w, strength = holy_ground()
    rise = np.full_like(X, 100.0)
    after = w.deform("invented", Deformation(rise))
    change = after.terrain.heights - w.terrain.heights
    inside, rim = strength > 0.8, after.elevation.change("hallowed") > 1
    assert change[inside].mean() < 25
    assert change[rim].max() > 130
    assert not np.any(rim & inside)
    # The lineage tells the invented rise from the diversion.
    assert np.array_equal(after.elevation.change("invented"), rise)
    # What an author places stays where it was placed.
    placed = w.settle("invented", w.terrain.raised(rise))
    assert not np.any(placed.elevation.change("hallowed"))


def test_an_invented_heat_goes_around_a_sanctuary() -> None:
    w, _ = holy_ground()
    heat = np.full_like(w.stations.coast, 10.0)
    arrived = w.carry(heat)
    inside = w.barrier.protected > 0.9
    assert inside.any()
    assert arrived[inside].mean() < 2
    assert arrived.max() > 13
    # Cold piles up the same way.
    assert np.allclose(w.carry(-heat), -arrived)


def test_a_sanctuary_off_the_map_still_turns_the_wind() -> None:
    w, _ = holy_ground()
    # A finer map of the ground just west of the sanctuary.
    crop = Grid.cover((-16000, -4000, -14000, 4000), 250)
    flat = np.full((len(crop.y), len(crop.x)), 1500.0)
    child = stand(Surface(crop, flat)).adding(sanctuaries(Surface(crop, flat)))
    child = child.adding(Structure(7, w.scale, child.scale, Family(), Family()))
    wind = Drift(np.ones_like(child.stations.coast), np.zeros_like(child.stations.coast))
    assert not child.barrier.protected.any()
    assert child.parting(None)(wind, wind.east) is wind
    turned = child.parting(w)(wind, wind.east)
    assert turned.speed.min() < 0.7
    assert np.abs(turned.north).max() > 0.2


def test_magic_changes_how_freely_the_wind_blows_and_how_far_the_seasons_swing() -> None:
    bare, full = np.zeros(1), np.ones(1)
    assert aurora.stillness(full) < 0.7 < aurora.stillness(bare)
    assert salt.smoothness(full) > 1.1
    assert salt.seasonal_swing(full, bare) > 1.2
    assert salt.seasonal_swing(bare, full) < 0.8
    # Charged ground stays cold once the light has moved on.
    assert aurora.cooling_c(bare, full) > 1


def test_ground_without_magic_moves_exactly_as_asked() -> None:
    w = stand(Surface(GRID, np.full_like(X, 1500.0)))
    rise = 10 * np.sin(X / 3000)
    after = w.deform("invented", Deformation(rise))
    assert np.array_equal(after.terrain.heights, w.terrain.heights + rise)


def test_rewinding_a_stage_restores_the_ground_and_drops_later_products() -> None:
    w = stand(Surface(GRID, np.full_like(X, 1500.0)))
    formed = w.deform("relief", Deformation(X * 0 + 300)).adding(Raised({}, {}))
    torn = formed.settle("veil", formed.terrain.raised(X * 0 + 7))
    torn = torn.adding(Dislocation(w.placed, None))
    back = rewind(torn, "veil")
    assert back.find(Dislocation) is None
    assert back.find(Raised) is not None
    assert np.array_equal(back.terrain.heights, formed.terrain.heights)
    start = rewind(torn, "relief")
    assert start.find(Raised) is None
    assert np.array_equal(start.terrain.heights, w.terrain.heights)
    with pytest.raises(ValueError, match="Raised has not been generated"):
        _ = start.raised


def test_every_stage_makes_products_of_its_own() -> None:
    kinds = [kind for stage in STAGES for kind in stage.produces]
    assert len(kinds) == len(set(kinds))
    assert len(NAMES) == len(set(NAMES))


def test_air_falls_through_a_door_from_high_pressure_to_low() -> None:
    tear = identity(7, "tear")
    west = veil.Opening(identity(7, "west"), tear, (0.0, 0.0))
    east = veil.Opening(identity(7, "east"), identity(7, "other"), (9000.0, 0.0))
    alone = veil.Opening(identity(7, "alone"), tear, (5000.0, 0.0))
    joined = (replace(west, partner=east.id), replace(east, partner=west.id), alone)
    for sign in (1.0, -1.0):
        (door,) = veil.doors(joined, lambda point, sign=sign: sign * point[0])
        assert door == (Door(east.point, west.point) if sign > 0 else Door(west.point, east.point))
