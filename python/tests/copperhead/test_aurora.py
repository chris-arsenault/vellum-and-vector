"""Aurora as light, stored charge and oriented material on supplied beds."""

from dataclasses import replace
from math import pi

import numpy as np

from atlas.generation.copperhead.catalogues.magic.aurora import cleave, deposit
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.magic import Shoreland, crystallize
from atlas.generation.copperhead.products.magic import Aurora
from atlas.generation.copperhead.products.provinces import ROCK_KEYS, Samples
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.materials.rock import Rock

WORLD = Scale(bounds=(0, 0, 256000, 128000))
GRID = Grid.cover(WORLD.bounds, 1000)


def bed(grid: Grid, rock: Rock = Rock.QUARTZITE, grain: float = 0.0) -> Samples:
    size = len(grid.x) * len(grid.y)
    ids = np.zeros(size, dtype=np.int64)
    return Samples(ids, ids, np.full_like(ids, ROCK_KEYS.index(rock)), np.full(size, grain))


def test_the_same_sky_charges_different_beds_and_leaves_dark_crystal() -> None:
    quartz = deposit(7, WORLD, GRID, bed(GRID), None)
    basalt = deposit(7, WORLD, GRID, bed(GRID, Rock.BASALT), None)
    lit = quartz.incident > 0.4
    assert lit.any()
    assert np.any(quartz.incident < 0.001)
    assert basalt.incident[lit].mean() > 0.4
    assert quartz.retained[lit].mean() > 3 * basalt.retained[lit].mean()
    assert quartz.crystal.mean() > 2 * basalt.crystal.mean()
    assert np.any((quartz.retained < 0.01) & (quartz.crystal > 0.8))


def spent() -> Aurora:
    layer = deposit(12, WORLD, GRID, bed(GRID), None)
    dark = np.zeros_like(layer.incident)
    return replace(layer, incident=dark, retained=dark, exposure=dark + 1, crystal=dark + 0.9)


def test_offscreen_drainage_crosses_longitude_into_an_unlit_crop() -> None:
    parent = spent()
    # The last illuminated column lies just west of the join. The first
    # child centre is beyond even the parent interpolation footprint.
    light = parent.incident.copy()
    light[:, -1] = 1
    grid = Grid.cover((500, 30000, 16500, 46000), 250)
    child = deposit(12, WORLD, grid, bed(grid), replace(parent, incident=light))
    assert child.incident.max() < 0.001
    assert child.retained[:, 0].mean() > 0.001
    assert child.retained[:, -1].max() < 0.001
    assert child.crystal[:, -1].mean() > 0.8


def test_spent_crystal_still_facets_a_peak_along_the_host_grain() -> None:
    layer = spent()
    x, y = GRID.points()
    z = 500 + 800 * np.exp(-((x - 128500) ** 2 + (y - 64500) ** 2) / 4.5e6)
    shore = np.full_like(z, 50000)
    a, _ = cleave(layer, z, shore)
    b, _ = cleave(replace(layer, axis=layer.axis + pi / 4), z, shore)
    assert a[64, 131] > 200
    # Between the two cleavage axes a corner projects farther than the
    # middle of a face. Turning the grain exchanges corner and face.
    assert a[68, 132] > b[68, 132] + 100
    assert b[64, 134] > a[64, 134] + 15
    assert a.min() < -50


def test_refinement_keeps_the_plane_and_does_not_reapply_broad_relief() -> None:
    parent = spent()
    # Both bearings describe the same cleavage. Signed vector interpolation
    # would cancel them at the middle of the child.
    axis = parent.axis.copy()
    axis[:, :128] = pi
    grid = Grid.cover((96000, 32000, 160000, 96000), 250)
    x, y = grid.points()
    z = 1000 + 700 * np.exp(-((x - 128000) ** 2 + (y - 64000) ** 2) / 1e8)
    z[:, :50] = -300
    shore = x - 108500
    child, change = crystallize(
        12, WORLD, Shoreland(Surface(grid, z), shore), bed(grid), replace(parent, axis=axis)
    )
    surface = Surface(grid, z).raised(change.metres)
    assert np.cos(2 * child.axis).min() > 0.95
    assert child.retained.max() < 0.001
    assert child.crystal.mean() > 0.8
    assert surface.heights[:, :50].max() < -299
    assert np.abs(surface.heights[80:176, 80:176] - z[80:176, 80:176]).mean() < 1
