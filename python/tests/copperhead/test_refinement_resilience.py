"""Regression tests for upstream Copperhead refinement and publication crashes."""

from dataclasses import replace

import numpy as np
import pytest
import shapely as geo
from societies import NO_CULTURES, places, plain_country, quiet_ground, roadwork
from worlds import chart, stand

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.river_work import HORSESHOE, Geology
from atlas.generation.copperhead.catalogues.water import YEAR, Controls, RequiredFall, channel
from atlas.generation.copperhead.catalogues.wildlife import HOME, LAND, TRAITS, Form
from atlas.generation.copperhead.families.cascades import (
    Stretches,
    inherited_hosts,
    resolve_falls,
)
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import water
from atlas.generation.copperhead.processes.civilization import Society
from atlas.generation.copperhead.processes.cultures.sampling import touched
from atlas.generation.copperhead.processes.roads import sampled
from atlas.generation.copperhead.processes.roads.courses import Courses
from atlas.generation.copperhead.processes.water.profiles import Junctions, anchors, fit
from atlas.generation.copperhead.processes.water.routing import Boundary
from atlas.generation.copperhead.processes.water.shores import banked
from atlas.generation.copperhead.products.biogeography import (
    Animal,
    Biogeography,
    Population,
    Site,
)
from atlas.generation.copperhead.products.ice import Ice, Meltwater, Transport
from atlas.generation.copperhead.products.shores import Arm
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.products.water import Cascade, Profile, River
from atlas.generation.copperhead.subjects import Family, Radii, Subject
from atlas.generation.wildlife_layers import wildlife


def _profile(levels: list[float], fixed: list[bool] | None = None) -> Profile:
    n = len(levels)
    along = np.linspace(0.0, 1000.0 * (n - 1), n, dtype=np.float64)
    xy = np.column_stack((along, np.zeros(n, dtype=np.float64)))
    arr = np.asarray(levels, dtype=np.float64)
    frozen = np.zeros(n, dtype=bool)
    pins = np.zeros(n, dtype=bool) if fixed is None else np.asarray(fixed, dtype=bool)
    return Profile(xy, along, along.copy(), arr.copy(), arr.copy(), arr - 2.0, frozen, pins)


def test_locked_river_anchors_reconcile_sub_sea_level_and_conflicting_grades() -> None:
    # Bug 1: sub-sea-level locked anchor (-4.88 m vs 0.00 m), upstream/downstream
    # conflict (55.35 m vs 55.70 m), and reserved cascade drop (182.82 m vs 184.60 m).
    profile_a = _profile([55.35, 55.50, 55.70])
    profile_b = _profile([182.82, 175.0, 164.60])
    profile_c = _profile([1.0, -2.0, -4.88])

    elevation = np.array([55.35, 55.70, 182.82, 164.60, 1.0, -4.88], dtype=np.float64)
    fixed = np.array([True, True, True, True, True, True], dtype=bool)
    lower = np.minimum(0.0, elevation)
    nodes = Junctions(elevation, fixed, lower, reserved={2: 20.0}, grades={})
    nodes.connect({0: (1, profile_a), 2: (3, profile_b), 4: (5, profile_c)})

    # Downstream lake/exit level holds and upstream anchor rises to stay monotone.
    assert nodes.elevation[1] == pytest.approx(55.70)
    assert nodes.elevation[0] >= nodes.elevation[1]
    # Reserved waterfall drop of 20 m is preserved above the downstream anchor.
    assert nodes.elevation[3] == pytest.approx(164.60)
    assert nodes.elevation[2] == pytest.approx(184.60)
    # Below-sea-level closed lake sink stays at -4.88 m without raising ValueError.
    assert nodes.elevation[5] == pytest.approx(-4.88)
    assert nodes.elevation[4] == pytest.approx(1.0)

    for head, end, raw in ((0, 1, profile_a), (2, 3, profile_b), (4, 5, profile_c)):
        fitted = fit(raw, nodes.elevation.item(head), nodes.elevation.item(end))
        assert np.all(np.diff(fitted.level) <= 1e-7)

    # Interior noisy protected cells also stay monotone between valid start and end.
    noisy = _profile([60.0, 55.0, 57.5, 52.0], fixed=[False, True, True, False])
    clamped = fit(noisy, 60.0, 52.0)
    assert np.all(np.diff(clamped.level) <= 1e-7)
    assert clamped.level[0] == pytest.approx(60.0)
    assert clamped.level[-1] == pytest.approx(52.0)


def test_water_solve_handles_below_sea_level_closed_basin() -> None:
    # End-to-end check through anchors() and measure() on an endorheic depression below 0 m.
    grid = Grid.cover((0, -2500, 12000, 2500), 500)
    x, y = grid.points()
    z = np.where((x > 5500) & (x < 9500), -20.0 + np.abs(x - 7500) * 0.002, (12000 - x) * 0.004)
    z = z + np.abs(y) * 0.02
    zero = np.zeros_like(z)
    ground = water.Ground(
        Surface(grid, z),
        np.zeros_like(z, dtype=bool),
        np.zeros_like(z, dtype=bool),
        zero,
        wraps=False,
    )
    supply = water.Supply(
        zero, zero + 28.0, zero, (Meltwater(identity(7, "src"), (1000, 0), 0.1 * YEAR),), zero
    )
    network = water.solve(water.Inputs(7, chart(grid), Controls()), ground, supply)
    assert network.lakes.resolved
    assert any(lake.domain.stage_m < 0.0 for lake in network.lakes.resolved)
    assert network.rivers.resolved
    for river in network.rivers.resolved:
        assert np.all(np.diff(river.domain.profile.level) <= 1e-7)

    # Explicit Boundary.levels below sea level should also be held cleanly by anchors().
    boundary = Boundary(
        zero.ravel(),
        zero.ravel(),
        np.zeros_like(z, dtype=bool),
        {},
        {},
        np.full_like(z, -np.inf),
        zero.ravel(),
        zero.ravel(),
        levels={0: -4.88},
    )
    nodes = anchors(ground, boundary, _empty_pools(ground, network), {})
    assert nodes.lower[0] <= -4.88


def _empty_pools(ground: water.Ground, network: water.Water) -> water.balance.Pools:
    n = int(network.drainage.basins.max()) + 1
    return water.balance.Pools(
        network.drainage,
        np.full(n, -4.88, dtype=np.float64),
        np.zeros(n, dtype=np.float64),
        np.zeros(n, dtype=bool),
        network.drainage.basins,
        np.zeros(ground.marine.size, dtype=np.float64),
    )


def test_banked_handles_invalid_bowtie_gain_and_self_crossing_arm() -> None:
    # Bug 2A: invalid polygon gain and self-intersecting arm line must not raise TopologyException.
    bowtie = geo.Polygon([(0.0, -20.0), (40.0, 20.0), (40.0, -20.0), (0.0, 20.0)])
    assert not bowtie.is_valid
    arm_line = geo.LineString(
        [(-10.0, 0.0), (30.0, 0.0), (20.0, 10.0), (20.0, -10.0), (150.0, 0.0)]
    )
    arm = Arm(identity(1, "arm"), arm_line, 1.0, 10.0, 3.0, terminal=True)
    outer = geo.box(-50.0, -50.0, 200.0, 50.0).difference(geo.make_valid(bowtie))
    result = banked(arm, bowtie, outer)
    assert isinstance(result.line, geo.LineString)
    assert not result.line.is_empty


def test_orphaned_inherited_cascade_is_skipped_while_explicit_pin_still_raises() -> None:
    # Bug 2B: an inherited cascade whose parent river is absent in the child tile is skipped
    # in both inherited_hosts() and resolve_falls(), while explicit user pins remain strict.
    grid = Grid.cover((0.0, -1000.0, 5000.0, 1000.0), 500.0)
    scale = chart(grid)
    view = View(scale, scale.frame)

    present_id = identity(7, "present-river")
    missing_id = identity(7, "missing-river")
    cells = np.array([10, 11, 12, 13], dtype=np.int64)
    profile = _profile([100.0, 90.0, 80.0, 70.0])
    present_reach = River(
        channel(0.01, 25.0),
        cells,
        15.0,
        1e7,
        0.01,
        None,
        "external",
        "perennial",
        25.0,
        0.0,
        survey=profile,
    )
    present_line = geo.LineString(profile.xy)
    present_subject = Subject(
        present_id, present_line.centroid, Radii(20.0, 20.0), present_reach, body=present_line
    )
    rivers = Family[River](subjects=(present_subject,))

    orphan_id = identity(7, "orphan-fall")
    orphan = Subject(
        orphan_id,
        geo.Point(1500.0, 0.0),
        Radii(20.0, 200.0),
        Cascade(missing_id, HORSESHOE, 500.0, 15.0, 20.0, 1),
        uncertainty_m=100.0,
    )
    prior_falls = Family[Cascade](subjects=(orphan,))

    updated, reserved = inherited_hosts(rivers, prior_falls, view)
    assert reserved == {}
    assert len(updated.resolved) == 1

    model = Stretches(
        {r.id: r for r in updated.resolved}, Geology(None, None, None), {}, grid.step, {}
    )
    resolved = resolve_falls(view, model, prior_falls, ())
    assert all(f.id != orphan_id for f in resolved.resolved)

    explicit = RequiredFall(
        id=identity(7, "explicit-fall"),
        kind="waterfall",
        point=(1500.0, 0.0),
        river=missing_id,
        dropM=15.0,
        toleranceM=100.0,
    )
    with pytest.raises(ValueError, match="available descent"):
        resolve_falls(view, model, Family[Cascade](), (explicit,))


def test_roads_segmentize_guards_degenerate_and_single_point_lines() -> None:
    # Bug 3: 1-point, empty, and zero-length duplicate-point lines in sea_of / sampled / Courses.
    plain = plain_country((-50_000.0, -50_000.0, 50_000.0, 50_000.0), 5_000.0)
    x, _ = plain.grid.points()
    dry = x < 0.0
    ground = quiet_ground(replace(plain, atlas=replace(plain.atlas, dry=dry, marine=~dry)))
    roads = roadwork(ground, Society(places(), None, None, NO_CULTURES))

    for degenerate in (
        np.empty((0, 2), dtype=np.float64),
        np.array([[10_000.0, 0.0]], dtype=np.float64),
        np.array([[10_000.0, 0.0], [10_000.0, 0.0]], dtype=np.float64),
    ):
        offing = roads.sea_of(degenerate)
        assert offing.shape == (roads.dry.size,)

    zero_line = geo.LineString([(10_000.0, 0.0), (10_000.0, 0.0)])
    pts = sampled(zero_line, 5_000.0)
    assert pts.shape == (2, 2)

    courses = Courses(plain.grid, dry, None, (), {}, lambda p: np.zeros((len(p), 2)))
    assert courses.leaves_land(np.array([[-10_000.0, 0.0]], dtype=np.float64)) is False
    assert (
        courses.leaves_land(np.array([[10_000.0, 0.0], [10_000.0, 0.0]], dtype=np.float64)) is True
    )
    assert courses.leaves_land(np.empty((0, 2), dtype=np.float64)) is False


def test_cultures_touched_handles_degenerate_zero_length_and_point_shapes() -> None:
    # Bug 4: zero-length lines, collapsed rings/polygons, Points, empties, and MultiLineStrings.
    grid = Grid.cover((0.0, 0.0, 400.0, 400.0), 100.0)
    shapes = [
        geo.LineString(),
        geo.Point(50.0, 50.0),
        geo.LineString([(150.0, 150.0), (150.0, 150.0)]),
        geo.MultiLineString([[(50.0, 250.0), (250.0, 250.0)], [(350.0, 350.0), (350.0, 350.0)]]),
        geo.Polygon([(250.0, 50.0), (250.0, 50.0), (250.0, 50.0), (250.0, 50.0)]),
        geo.LinearRing([(50.0, 350.0), (50.0, 350.0), (50.0, 350.0), (50.0, 350.0)]),
    ]
    strengths = [0.2, 0.4, 0.6, 0.8, 0.9, 0.5]
    result = touched(grid, shapes, strengths)
    assert result.shape == (len(grid.y), len(grid.x))
    assert result[0, 0] == pytest.approx(0.4)
    assert result[1, 1] == pytest.approx(0.6)
    assert result[2, 1] == pytest.approx(0.8)
    assert result[3, 3] == pytest.approx(0.8)
    assert result[0, 2] == pytest.approx(0.9)
    assert result[3, 0] == pytest.approx(0.5)


def test_wildlife_publication_skips_site_whose_parent_population_is_absent() -> None:
    # Bug 5: fine-crop Biogeography can retain a Site whose parent Population was clipped out.
    grid = Grid.cover((0.0, 0.0, 1000.0, 1000.0), 250.0)
    z = np.full((len(grid.y), len(grid.x)), 100.0, dtype=np.float64)
    zero = np.zeros_like(z)
    empty_idx = np.empty(0, dtype=np.int64)
    empty_val = np.empty(0, dtype=np.float64)
    world = stand(Surface(grid, z)).adding(
        Ice(
            grid,
            wraps=False,
            glaciers=Family(),
            thickness=zero,
            sea=zero,
            marine=np.zeros_like(z, dtype=bool),
            relict=zero,
            retained_snow_m=zero,
            deposits_m=zero,
            displacement=zero,
            charge=zero,
            ground_charge=zero,
            transport=Transport(empty_idx, empty_idx, empty_val, empty_val, empty_val, empty_val),
            meltwater=(),
            drowned=geo.Polygon(),
        )
    )

    kept_id = identity(7, "kept-pop")
    missing_id = identity(7, "missing-pop")
    kept_pop = Subject(
        kept_id,
        geo.Point(500.0, 500.0),
        Radii(200.0, 200.0),
        Population(
            LAND,
            Form(0.2, 0.2, 0.2),
            (next(iter(TRAITS)),),
            Animal("grazer", "cold", "shaggy", 80.0),
            "northern plain",
            300.0,
            (500.0, 500.0),
        ),
        body=geo.box(200.0, 200.0, 800.0, 800.0),
    )
    kept_site = Subject(
        identity(7, "kept-site"),
        geo.Point(400.0, 400.0),
        Radii(50.0, 50.0),
        Site(HOME, "Burrows", 50.0),
        parent=kept_id,
        body=geo.box(350.0, 350.0, 450.0, 450.0),
    )
    orphan_site = Subject(
        identity(7, "orphan-site"),
        geo.Point(600.0, 600.0),
        Radii(50.0, 50.0),
        Site(HOME, "Trail", 50.0),
        parent=missing_id,
        body=geo.box(550.0, 550.0, 650.0, 650.0),
    )
    bio = Biogeography(
        grid,
        populations=Family(subjects=(kept_pop,)),
        sites=Family(subjects=(kept_site, orphan_site)),
        silences=Family(),
    )
    marks = list(wildlife(world.adding(bio)))
    ids = {m.id for m in marks}
    assert kept_id in ids
    assert kept_site.id in ids
    assert orphan_site.id not in ids
