"""Physical shore distance on child maps with and without a visible coastline."""

import numpy as np
from shapely import Point, box

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.families.islands import Islands
from atlas.generation.copperhead.processes.continents import (
    Controls,
    Declaration,
    Instructions,
    region,
)
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.scale import Scale

PLAIN = Scale(bounds=(0, 0, 800000, 400000), cylindrical=False, latitudes=None)
MAIN = identity(7, "main")
LAND = Landmass(MAIN, box(50000, 50000, 250000, 350000), pinned=True)
PARENT = Continents(7, PLAIN, (LAND,))
QUIET = Controls(roughness=0, fragmentation=0)


def test_inland_and_offshore_children_retain_the_nearest_external_shore() -> None:
    inland = region(PARENT, PARENT.scale.window((237500, 197500, 242500, 202500)), QUIET)
    sea = region(PARENT, PARENT.scale.window((257500, 197500, 262500, 202500)), QUIET)
    assert inland.coast.is_empty
    assert sea.coast.is_empty
    assert not sea.land
    assert 9000 < inland.distance(np.array([[240000.0, 200000.0]])).item() < 11000
    assert -11000 < sea.distance(np.array([[260000.0, 200000.0]])).item() < -9000
    nested = region(sea, sea.scale.window((259900, 199900, 260100, 200100)), QUIET)
    assert -11000 < nested.distance(np.array([[260000.0, 200000.0]])).item() < -9000


def test_island_clearance_and_bearing_see_offscreen_ground() -> None:
    sea = region(PARENT, PARENT.scale.window((250100, 197500, 255100, 202500)), QUIET)
    model = Islands(sea, 0.55, 0.36, lambda land: land)
    p = Point(250500, 200000)
    assert not model.clear(p, 800)
    assert model.clear(p, 300)
    normal = model.normal(p, 200)
    assert normal
    assert normal[0] > 0.9


def test_peninsula_uses_both_visible_and_external_banks() -> None:
    strip = Landmass(MAIN, box(240000, 50000, 250000, 350000), pinned=True)
    parent = Continents(7, PLAIN, (strip,))
    child = region(parent, parent.scale.window((235000, 180000, 249800, 220000)), QUIET)
    assert not child.coast.is_empty
    distances = child.distance(np.array([[242000.0, 200000.0], [249500.0, 200000.0]]))
    assert 1500 < distances.item(0) < 2500
    assert 400 < distances.item(1) < 600


def test_island_appears_in_the_child_and_becomes_an_external_shore_for_its_child() -> None:
    island = Declaration(identity(7, "isle"), Point(270000, 200000), 2000)
    child = region(
        PARENT,
        PARENT.scale.window((255000, 185000, 285000, 215000)),
        QUIET,
        Instructions(declarations=(island,)),
    )
    assert child.distance(np.array([[270000.0, 200000.0]])).item() > 1500
    nested = region(child, child.scale.window((266000, 199000, 267500, 201000)), QUIET)
    assert not nested.land
    assert -1200 < nested.distance(np.array([[267000.0, 200000.0]])).item() < -800


def test_refined_inlet_replaces_the_old_shore_inside_the_child() -> None:
    bay = LAND.geometry.difference(box(240000, 190000, 260000, 210000))
    child = region(
        PARENT,
        PARENT.scale.window((220000, 170000, 280000, 230000)),
        QUIET,
        Instructions(pins=(Landmass(MAIN, bay),)),
    )
    # The former bank at x=250 km is now open water, far from the new inlet walls.
    assert child.distance(np.array([[249900.0, 200000.0]])).item() < -9000


def test_external_distance_uses_the_nearest_longitude_image() -> None:
    globe = Scale(bounds=PLAIN.bounds, latitudes=(-90, 90))
    west = Landmass(MAIN, box(5000, 50000, 40000, 350000), pinned=True)
    child = region(
        Continents(7, globe, (west,)), globe.window((797000, 180000, 802000, 220000)), QUIET
    )
    assert not child.land
    assert -6500 < child.distance(np.array([[799000.0, 200000.0]])).item() < -5500


def test_real_shore_on_the_crop_edge_still_counts() -> None:
    child = region(PARENT, PARENT.scale.window((250000, 180000, 260000, 220000)), QUIET)
    assert not child.land
    assert -1100 < child.distance(np.array([[251000.0, 200000.0]])).item() < -900
