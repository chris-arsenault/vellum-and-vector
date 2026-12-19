"""Directional arrivals on controlled shelves, including unsampled barriers."""

from dataclasses import replace
from math import pi

import numpy as np
import shapely as geo
from shapely import Polygon, box

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.magic.pressure import (
    Seabed,
    excavate,
    propagate,
    sources,
)
from atlas.generation.copperhead.families.population import members
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.magic import crush
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.magic import Locus, Pressure
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale

BASIN = Scale(bounds=(0, -80000, 320000, 80000), latitudes=None, cylindrical=False)
EAST = Locus(identity(1, "west"), (12000, 0), 1.0, 48000.0, (0.0,))
WEST = Locus(identity(2, "east"), (308000, 0), 1.0, 48000.0, (pi,))


def shelf(*banks: Polygon, chart: Scale = BASIN, step: float = 1000) -> Seabed:
    land = Continents(
        7, chart, tuple(Landmass(identity(i, "bank"), g) for i, g in enumerate(banks))
    )
    grid = Grid.cover(chart.bounds, step)
    z = np.where(geo.intersects_xy(land.surface, *grid.points()), 120.0, -220.0)
    shore = land.distance(np.column_stack([a.ravel() for a in grid.points()])).reshape(z.shape)
    return Seabed(land, Surface(grid, z), np.zeros(z.shape, dtype=np.int64), shore)


def front(*sites: Locus) -> Pressure:
    return propagate(shelf(), sites, None)


def test_opposed_beams_have_load_without_net_motion() -> None:
    both = front(EAST, WEST)
    centre = np.s_[75:85, 150:170]
    assert both.intensity[centre].mean() > 1
    assert np.abs(both.flux_x[centre]).mean() < 0.1
    assert both.opposition[centre].mean() > 1
    assert front(EAST).opposition.max() < 0.01


def test_child_island_screens_only_the_intercepted_part_of_an_offscreen_beam() -> None:
    parent = front(EAST)
    chart = BASIN.model_copy(update={"bounds": (75000.0, -48000.0, 235000.0, 48000.0)})
    # A 200 m island lies between sampled water columns on a 1 km grid.
    bed = shelf(box(150100, -18000, 150300, 18000), chart=chart)
    ground = bed.surface
    assert ground.heights.max() < 0
    offshore = replace(bed, shore=np.full_like(ground.heights, -10000))
    child, change = crush(offshore, BASIN, parent)
    assert child.sources[0].id == EAST.id
    assert child.intensity[40:56, 100:].mean() < 0.05
    assert child.intensity[72:80, 100:].mean() > 0.3
    assert child.opposition[40:56, :60].mean() > 0.5
    # The contact transfers far more than open water along the same front.
    assert child.absorption[40:56, 75].mean() > 10 * child.absorption[40:56, 35].mean()
    # Same sampling footprint as the parent. No second broad excavation.
    assert Surface(ground.grid, ground.heights + change.metres).heights.min() > -221


def test_tapered_strait_focuses_force_and_excavates_its_approach() -> None:
    banks = tuple(
        Polygon([(90000, s * 80000), (200000, s * 15000), (270000, s * 15000), (270000, s * 80000)])
        for s in [-1, 1]
    )
    bed = shelf(*banks)
    layer = propagate(bed, (EAST,), None)
    cut, _ = excavate(layer, bed)
    throat = np.s_[72:88, 188:210]
    assert layer.intensity[throat].mean() > 1.4 * front(EAST).intensity[throat].mean()
    assert cut[throat].mean() < cut[72:88, 50:80].mean() - 5
    assert cut[bed.shore > 0].min() > -0.01


def test_a_closed_basin_does_not_emit_pressure() -> None:
    ring = box(*BASIN.bounds).difference(box(20000, -70000, 300000, 70000))
    assert isinstance(ring, Polygon)
    bed = shelf(ring)
    deep = np.where(bed.surface.heights < 0, -4000.0, bed.surface.heights)
    assert not sources(replace(bed, surface=Surface(bed.surface.grid, deep), shore=deep), members)


def test_beam_flank_crosses_two_crops_without_its_source_or_axis() -> None:
    incoming = front(EAST)
    for bounds, step in (
        ((90000, 24000, 150000, 48000), 500),
        ((98000, 32000, 120000, 41000), 250),
    ):
        chart = BASIN.model_copy(update={"bounds": bounds})
        incoming = propagate(shelf(chart=chart, step=step), incoming.sources, None, incoming)
        assert incoming.flux_x.mean() > 0.25
        assert incoming.sources[0].id == EAST.id


def test_beam_continues_over_the_longitude_join() -> None:
    chart = Scale(bounds=BASIN.bounds)
    source = Locus(EAST.id, (300000, 0), 1.0, 30000.0, (0.0,))
    layer = propagate(shelf(chart=chart), (source,), chart.width)
    assert layer.flux_x[70:90, :20].mean() > 0.7


def test_depth_gradient_turns_the_beam_toward_shallow_water() -> None:
    bed = shelf()
    grid = bed.surface.grid
    _, y = grid.points()
    tilted = replace(bed, surface=Surface(grid, -700 + y / 300))
    layer = propagate(tilted, (EAST,), None)
    assert layer.flux_y[70:90, 100:130].mean() > 0.1


def test_transmitted_force_fades_inland() -> None:
    layer = propagate(shelf(box(150000, -80000, 325000, 80000)), (EAST,), None)
    inland = layer.flux_x[70:90, 155:165].mean()
    assert 0.02 < inland < layer.flux_x[70:90, 125:135].mean() / 2
    assert layer.flux_x[70:90, 290:300].mean() < inland / 2
