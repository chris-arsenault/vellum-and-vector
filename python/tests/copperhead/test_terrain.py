"""Terrain changes, inherited relief and measurements on constructed ground."""

from dataclasses import replace

import numpy as np
from shapely import LineString, Point, box
from worlds import relief, stand

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.landforms.impacts import (
    PEAK_RING,
    SCALLOPED,
    ImpactStyle,
)
from atlas.generation.copperhead.catalogues.landforms.mountains import MountainStyle
from atlas.generation.copperhead.catalogues.landforms.plans import Spine
from atlas.generation.copperhead.catalogues.substrate import Spectra
from atlas.generation.copperhead.families.landforms import feature
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.coherence import (
    Anchor,
    Collar,
    Constraints,
    Grade,
    finish,
    measure,
)
from atlas.generation.copperhead.products.landforms import (
    Feature,
    Formation,
    Group,
    Raised,
    Section,
)
from atlas.generation.copperhead.products.relief import Relief
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.materials.rock import Rock

HOST = identity(7, "host")


def plain() -> Surface:
    return Surface(Grid.cover((0.0, 0.0, 41000.0, 41000.0), 1000.0), np.full((41, 41), 400.0))


def site(f: Formation) -> Feature:
    centre = Point(20500, 20500)
    return replace(feature(identity(HOST, f.kind), centre, f), body=centre.buffer(f.width * 0.5))


def test_later_cut_uses_the_graded_surface_and_only_its_own_window() -> None:
    ground = plain()
    strip = ground.window((19000.0, 0.0, 22000.0, 41000.0))
    assert strip
    z = strip.read(ground.heights)
    levee = strip.edit("add", np.full_like(z, 200.0))
    terrace = strip.edit("blend", np.full_like(z, 400.0), 0.5)
    raised = strip.edit("raise", np.full_like(z, 450.0))
    built = ground.apply([levee, terrace, raised])
    assert 490 < built.heights[20, 20] < 510
    channel = strip.edit("lower", np.full_like(z, 300.0))
    cut = built.apply([channel])
    assert cut.heights[20, 20] < 310
    assert cut.heights[20, 10] > 390


def test_coherence_keeps_the_boundary_and_new_coast_and_applies_local_constraints() -> None:
    ground = plain()
    x, _ = ground.grid.points()
    distance = x - 10000.0
    constraints = Constraints(
        anchors=(Anchor(Point(20500, 20500), 1100.0, 5000.0),),
        grades=(Grade(box(16000.0, 14000.0, 29000.0, 26000.0), 700.0, 2000.0),),
    )
    result = finish(ground, distance, constraints, Collar(np.full_like(x, 250.0))).heights
    assert result[20, 20] > 1050
    assert 690 < result[20, 27] < 710
    assert result[20, 32] < 410
    assert result[20, -1] < 260
    assert result[:, 0].max() < 0
    assert result[:, 11].min() > 0


def test_edge_blend_respects_a_new_beach_on_the_same_side_of_sea_level() -> None:
    ground = plain()
    bed = Surface(ground.grid, np.full_like(ground.heights, -6.0))
    weights = np.ones_like(bed.heights)
    weights[:10] = 0.002
    z = finish(
        bed,
        np.full_like(weights, -500.0),
        Constraints(),
        Collar(np.full_like(weights, -3500.0), weights),
    ).heights
    assert z[0, 20] > -20
    assert z[-1, 20] < -3400


def test_connected_summits_use_final_saddle_and_wrap_only_longitude() -> None:
    ground = plain()
    z = ground.heights
    z[20, 0] = 1700.0
    z[20, -1] = 1300.0
    z[20, 1:9] = 800.0
    z[20, 9] = 1200.0
    peaks = measure(ground, wraps=False, raised={HOST: np.array([20 * 41 + 9], dtype=np.int64)})
    assert len(peaks.peaks) == 3
    summit = peaks.peaks.item(peaks.hosts[HOST], 3)
    assert 390 < summit < 410
    assert len(measure(ground, wraps=True, raised={}).peaks) == 2


def test_overlapping_sections_do_not_stack_and_inherited_relief_only_adds_detail() -> None:
    ground = plain()
    rift = site(
        Formation(
            Group.STRUCTURE,
            "rift",
            HOST,
            Rock.BASALT,
            0.0,
            30000.0,
            30000.0,
            -240.0,
            Section.RIFT,
            None,
        )
    )
    second = replace(rift, id=identity(HOST, "second"))
    carved = relief(ground, None, (rift, second)).terrain
    single = relief(ground, None, (rift,)).terrain
    assert carved.heights[20, 20] < 200
    assert carved.heights[20, 20] > 0.9 * single.heights[20, 20]
    coarse = Surface(Grid.cover((0.0, 0.0, 40000.0, 40000.0), 4000.0), np.full((10, 10), 400.0))
    parent = stand(coarse, sites=(rift,)).adding(Raised({}, {}))
    refined = relief(carved, ground.heights, (rift,), parent=parent).terrain
    assert refined.heights[20, 20] > 0.8 * carved.heights[20, 20]
    assert np.max(np.abs(refined.heights - carved.heights)) > 10


def test_mountain_and_impact_apply_in_geological_order_and_supply_actual_summits() -> None:
    ground = plain()
    peak = site(
        Formation(
            Group.OROGEN,
            "range",
            HOST,
            Rock.BASALT,
            0.0,
            36000.0,
            36000.0,
            1700.0,
            MountainStyle(0.0, 0.5, Spine()),
            None,
        )
    )
    crater = site(
        Formation(
            Group.IMPACT,
            "impact",
            HOST,
            Rock.BASALT,
            0.0,
            18000.0,
            18000.0,
            1100.0,
            ImpactStyle(SCALLOPED, 0.12, PEAK_RING),
            None,
        )
    )
    world = relief(ground, None, (peak,))
    raised = world.terrain
    result = measure(raised, wraps=False, raised=world.raised.cells)
    assert result.peaks[result.hosts[peak.id], 2] > 700.0
    hit = relief(ground, None, (crater, peak)).terrain
    change = hit.heights - raised.heights
    assert change.min() < -100
    assert change.max() > 50


def test_refined_grade_keeps_a_parent_valley_and_allows_new_land() -> None:
    parent = plain()
    parent.heights[:, 15:25] = 75.0
    parent.heights[:, :6] = -80.0
    grid = Grid.cover((0.0, 0.0, 30000.0, 30000.0), 250.0)
    x, y = grid.points()
    slope = Surface(grid, 300.0 + 0.001 * x + 10.0 * np.sin(y / 230.0))
    child = parent.refine(slope, x - 1000.0)
    assert child.heights[:, 80].mean() < 100
    assert child.heights[:, 45].mean() > 370
    assert np.ptp(child.heights[:, 80]) > 10
    assert child.heights[:, 10].min() > 250


def test_trench_refinement_changes_the_seafloor_only_inside_its_support() -> None:
    ground = plain()
    x, y = ground.grid.points()
    distance = y - 22500.0
    bed = Surface(ground.grid, np.where(distance < 0, -1200.0, 80.0))
    trench = site(
        Formation(
            Group.STRUCTURE,
            "trench",
            HOST,
            Rock.BASALT,
            0.0,
            30000.0,
            30000.0,
            -2500.0,
            Section.TRENCH,
            None,
            marine=True,
        )
    )
    coarse = Surface(Grid.cover((0.0, 0.0, 40000.0, 40000.0), 8000.0), np.full((5, 5), -1200.0))
    parent = stand(coarse, sites=(trench,)).adding(Raised({}, {}))
    child = relief(bed, distance, (trench,), parent=parent).terrain
    change = child.heights - bed.heights
    outside = (distance >= 0) | (np.hypot(x - 20500, y - 20500) > 15000)
    assert np.max(np.abs(change[outside])) < 1.0
    assert change.min() < -80
    assert change.max() > 80


def test_parent_trench_cannot_raise_or_lower_a_child_beach() -> None:
    parent = plain()
    x, y = parent.grid.points()
    parent.heights[:, :20] = -4500
    shore = parent.sample(x + 300, y)
    assert shore[20, 19] < -2500
    assert 300 < shore[20, 20] < 450
    assert parent.sample(x - 300, y)[20, 20] > 200


def test_structural_displacement_preserves_local_grade_and_tapers_at_the_tips() -> None:

    ground = plain()
    x, _ = ground.grid.points()
    slope = Surface(ground.grid, 90.0 + x * 0.005)
    axis = LineString([(-14000.0, 0.0), (14000.0, 0.0)])
    f = Formation(
        Group.STRUCTURE,
        "rift",
        HOST,
        Rock.BASALT,
        0.0,
        axis.length,
        12000.0,
        -1800.0,
        Section.RIFT,
        None,
        axis=axis,
        half_widths=(2400.0, 10000.0),
    )
    valley = replace(site(f), body=box(0, 0, 41000, 41000))
    inland = np.full_like(x, 50000.0)
    carved = relief(slope, inland, (valley,)).terrain.heights
    drop = slope.heights - carved
    assert drop[20, 20] > 100
    assert carved[20, 13] > 10
    assert carved[20, 27] > carved[20, 13] + 5
    assert drop[20, 36] < 1
    assert 0 < drop[20, 33] < drop[20, 20]
    assert drop[23, 27] > drop[23, 13] + 40
    ridge = replace(valley, domain=replace(f, model=Section.RIDGE, marine=True, relief=2400.0))
    sea = Surface(ground.grid, -slope.heights)
    raised = relief(sea, -inland, (ridge,)).terrain.heights
    assert raised.max() < -5
    assert (raised - sea.heights).max() > 80


def test_narrow_deep_section_has_room_for_a_coastal_slope() -> None:

    ground = plain()
    x, _ = ground.grid.points()
    bed = Surface(ground.grid, np.full_like(x, -40.0))
    axis = LineString([(-18000.0, 0.0), (18000.0, 0.0)])
    f = Formation(
        Group.STRUCTURE,
        "trench",
        HOST,
        Rock.BASALT,
        0.0,
        axis.length,
        10000.0,
        -4500.0,
        Section.TRENCH,
        None,
        axis=axis,
        marine=True,
    )
    trench = replace(site(f), body=box(0, 15000, 41000, 26000))
    z = relief(bed, 10500.0 - x, (trench,)).terrain.heights
    assert z[20, 11] > -200
    assert z[20, 26] < -1500


def test_broad_shelf_develops_depth_even_without_a_nearby_ocean() -> None:

    grid = Grid.cover((0, 0, 60000, 4000), 1000)
    fields = Spectra(7, Scale(), grid)
    offshore, _ = grid.points()
    zero = np.zeros_like(offshore)
    for distance in (1.8e6, np.inf):
        sea = fields.sea(offshore, np.ones_like(zero), zero, zero, np.full_like(zero, distance))
        assert sea[0, 0] > -1
        assert sea[0, 10] < -5
        assert sea[0, -1] < sea[0, 10] - 20


def test_region_refines_the_ridges_its_parent_grew() -> None:
    ground = Surface(Grid.cover((0.0, 0.0, 80000.0, 80000.0), 1000.0), np.full((80, 80), 400.0))
    form = Formation(
        Group.OROGEN,
        "range",
        HOST,
        Rock.BASALT,
        0.0,
        60000.0,
        30000.0,
        1700.0,
        MountainStyle(0.0, 0.5, Spine()),
        None,
    )
    centre = Point(40000, 40000)
    range_ = replace(feature(identity(HOST, "range"), centre, form), body=centre.buffer(20000))
    parent = relief(ground, None, (range_,))
    whole = parent.raised.crests[range_.id]
    assert [n.zoom for n in whole.networks] == [1.0]

    grid = Grid.cover((36000.0, 36000.0, 44000.0, 44000.0), 200.0)
    flat = Surface(grid, np.full((len(grid.y), len(grid.x)), 400.0))
    region = relief(flat, None, (range_,), parent=parent)
    grown = region.raised.crests[range_.id]
    assert grown.networks[0] is whole.networks[0]
    assert len(grown.networks[-1].bands) == 2
    assert len(whole.networks) == 1

    # The ridges the parent raised are the ones the region draws in finer detail.
    patch, _ = Relief(range_).develop(grid, whole)
    raised = parent.terrain.heights_on(grid, wraps=False) - 400.0
    assert np.corrcoef(patch.relief_m.ravel(), raised.ravel()).item(0, 1) > 0.7

    moved = replace(range_, domain=replace(form, bearing=1.0))
    redrawn = relief(flat, None, (moved,), parent=parent)
    assert redrawn.raised.crests[range_.id].networks[0] is not whole.networks[0]
