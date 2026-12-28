"""Inspect magical quantities directly on a flat site."""

import numpy as np
from scipy.ndimage import distance_transform_edt
from shapely import Point
from worlds import sanctuaries

from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.catalogues import magic
from atlas.generation.copperhead.catalogues.fields import Drift
from atlas.generation.copperhead.catalogues.magic.fire import DEPOSITS
from atlas.generation.copperhead.catalogues.magic.greenwood import colonize
from atlas.generation.copperhead.catalogues.magic.hallowed import Parting, enclosure
from atlas.generation.copperhead.catalogues.magic.medium import Influence, Style
from atlas.generation.copperhead.families.magic import (
    Host,
    Occurrence,
    Origin,
    Source,
    compose,
    establish,
    refine,
)
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.patches import Deformation
from atlas.generation.copperhead.processes.magic import square, window
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.subjects import Radii, Subject

REGION = Scale(bounds=(-16000, -16000, 16000, 16000), cylindrical=False, latitudes=None)
GRID = Grid.cover(REGION.bounds, REGION.width / 96)
X, Y = GRID.points()


def site(name: str, style: Style = (1, 1, 1), inputs: tuple[Influence, ...] = ()) -> Occurrence:
    return establish(
        Origin(identity(7, name), 7, (0, 0), magic.MODELS[name], style), REGION, GRID, inputs
    )


def test_spent_fire_loses_flow_but_retains_the_fractures_and_buried_stock() -> None:
    young = site("fire", (0, 1, 0))
    old = site("fire", (0, 1, 2))
    fields = old.pattern.fields
    assert fields["veins"].mean() < young.pattern.fields["veins"].mean() * 0.5
    assert fields["spent"].max() > 0.35
    assert fields["buried"].max() > 0.15
    assert old.pattern.paths[0].id == young.pattern.paths[0].id
    assert old.subject.geometry.area > 0


def test_refinement_preserves_the_source_outside_a_window_and_branches_from_its_vein() -> None:
    root = site("fire", (0, 1, 0))
    line = root.pattern.paths[0].geometry
    at = line.interpolate(0.61, normalized=True)
    half = 1300
    child = Scale(
        bounds=(at.x - half, at.y - half, at.x + half, at.y + half),
        cylindrical=False,
        latitudes=None,
    )
    assert not child.frame.contains(root.subject.centre)
    local = refine(root, child, Grid.cover(child.bounds, child.width / 96))
    assert local is not None
    assert local.subject.id == root.subject.id
    inherited = {p.id for p in root.pattern.paths}
    assert any(p.id in inherited for p in local.pattern.paths)
    assert any(p.id not in inherited and p.parent in inherited for p in local.pattern.paths)
    assert local.pattern.fields["veins"].max() > 0.25


def test_greenwood_needs_a_living_connection_across_a_barrier() -> None:
    soil = np.ones((45, 45))
    root = np.zeros_like(soil)
    root[22, 8] = 1
    soil[:, 22] = 0
    severed, _, _ = colonize(root, soil, np.ones_like(soil), 38)
    soil[21:24, 22] = 1
    joined, age, _ = colonize(root, soil, np.ones_like(soil), 38)
    assert severed[:, 30:].max() < 0.01
    assert joined[:, 30:].mean() > 0.25
    assert age[22, 8] > age[22, 33]


def test_an_older_colony_recruits_reservoirs_and_leaves_dormant_stock() -> None:
    young = site("greenwood", (0, 0, 0))
    mature = site("greenwood", (0, 0, 2))
    assert mature.subject.geometry.area > young.subject.geometry.area * 1.25
    assert mature.pattern.fields["dormant"].max() > 0.1
    assert mature.pattern.fields["connections"].max() > 0.5


def test_refining_a_full_reservoir_does_not_grow_a_second_colony_on_top() -> None:
    mature = site("greenwood", (0, 0, 2))
    # Already richer than these roots can produce, even at full occupancy.
    mature.pattern.fields["reservoirs"].fill(4.0)
    child = Scale(bounds=(-4000, -4000, 4000, 4000), cylindrical=False, latitudes=None)
    local = refine(mature, child, Grid.cover(child.bounds, child.width / 96))
    assert local is not None
    fields = local.pattern.fields
    assert fields["connections"].max() > 0.5
    assert fields["reservoirs"].max() < 4.1


def test_a_wet_cycle_remobilizes_part_of_the_old_salt_and_opens_a_new_front() -> None:
    first = site("salt", (2, 1, 0)).pattern.fields
    later = site("salt", (2, 1, 2)).pattern.fields
    assert later["released"].mean() > first["released"].mean() + 0.01
    relic = first["deposit"] > 0.3
    assert later["deposit"][relic].mean() > 0.1
    assert later["recent"][~relic].max() > 0.15
    assert np.any((later["ancient"] > 0.3) & (later["recent"] < 0.05))


def test_a_tear_requires_interference_and_releases_strain_on_its_path() -> None:
    def contact(x: Field, b: Field) -> tuple[Influence, Influence]:
        return (
            Influence(identity(7, "greenwood"), np.exp(-((x + 3000) ** 2) / 18000000)),
            Influence(identity(7, "salt"), b),
        )

    assert not site("veil", inputs=contact(X, np.zeros_like(X))).pattern.paths
    tear = site("veil", inputs=contact(X, np.exp(-((X - 3000) ** 2) / 18000000)))
    assert len(tear.subject.domain.causes) == 2
    fields = tear.pattern.fields
    split = fields["seams"] > 0.3
    assert fields["residual"][split].mean() < fields["strain"][split].mean() * 0.5
    assert fields["east"].min() < -GRID.step
    assert fields["east"].max() > GRID.step

    # Resolve the same contact more finely. The original tear has already
    # spent the bulk of the strain along its path.
    child = Scale(bounds=(-3200, -3200, 3200, 3200), cylindrical=False, latitudes=None)
    grid = Grid.cover(child.bounds, child.width / 96)
    x, _ = grid.points()
    local = refine(tear, child, grid, contact(x, np.exp(-((x - 3000) ** 2) / 18000000)))
    assert local is not None
    resolved = local.pattern.fields
    seam = resolved["seams"] > 0.3
    assert resolved["strain"][seam].mean() < resolved["interference"][seam].mean() * 0.5


def test_breaching_the_circuit_exposes_the_interior_but_leaves_the_inner_ward() -> None:
    radius = np.hypot(X, Y)
    boundary = (((radius > 9000) & (radius < 10300)) | ((radius > 2000) & (radius < 3400))).astype(
        float
    )
    intact = enclosure(boundary)
    boundary[(X > 8000) & (np.abs(Y) < 1100)] = 0
    breached = enclosure(boundary)
    annulus = (radius > 4000) & (radius < 8000)
    assert intact[annulus].mean() > 0.8
    assert breached[annulus].mean() < 0.05
    assert breached[radius < 1500].mean() > 0.8


def test_hallowed_diverts_incident_force_to_the_flanks() -> None:
    ward = np.where(np.hypot(X, Y) < 5000, 1.0, 0.0)
    steady, quiet = np.ones_like(X), np.zeros_like(X)
    turned = Parting(ward, 0, wraps=False)(Drift(steady, quiet), steady)
    assert turned.speed[ward > 0].mean() < 0.1
    near, flank = np.abs(X) < 2000, (np.abs(Y) > 6000) & (np.abs(Y) < 9000)
    assert turned.speed[near & flank].min() > 1.1
    assert turned.speed[near & flank].max() > 1.3
    # Both sides share the load, with no thin spike where the stream meets the wall.
    assert turned.speed.max() < 3
    upwind = (X < -4000) & (X > -9000)
    assert turned.north[upwind & (Y > 2000) & (Y < 6000)].mean() > 0.2
    assert turned.north[upwind & (Y < -2000) & (Y > -6000)].mean() < -0.2
    lee, fetch = ((np.abs(Y) < 2000) & (sign * X > 7000) & (sign * X < 10000) for sign in (1, -1))
    assert turned.speed[lee].mean() < 0.6 * turned.speed[fetch].mean()


def test_a_current_parts_around_sacred_water_without_crossing_land() -> None:
    ward = np.where(np.hypot(X, Y) < 4000, 1.0, 0.0)
    sea = np.where(np.abs(Y) < 8000, 1.0, 0.0)
    along = Drift(sea.copy(), np.zeros_like(X))
    turned = Parting(ward, 0, wraps=False)(along, sea)
    assert np.abs(turned.north[(np.abs(Y) > 7700) & (sea > 0)]).max() < 0.05
    assert turned.east[(np.abs(X) < 1000) & (np.abs(Y) > 5500) & (sea > 0)].min() > 1.2
    # Without a sanctuary nothing moves.
    assert Parting(0 * ward, 0, wraps=False)(along, sea) is along


def test_a_crossing_ridge_feeds_the_exposed_perimeter_even_on_refinement() -> None:

    sanctuary = site("hallowed")
    distance = distance_transform_edt(sanctuary.pattern.fields["sanctity"] < 0.1)
    rim = (distance > 0) & (distance < 4)
    ridge = 200 * np.exp(-(((Y - 900) / 2700) ** 2))
    quiet = np.zeros_like(ridge)
    grade = Surface(GRID, 1500 + ridge)
    inherited = Deformation(quiet, ridge, 7000.0)
    fresh = sanctuaries(grade, sanctuary).shell
    # A sanctuary first found on this map leaves the parent's ridge alone.
    assert fresh.turn(grade.heights, GRID.step, inherited) is None
    old = sanctuaries(grade, sanctuary, established=True).shell
    for shell, change in ((fresh, Deformation(ridge)), (old, inherited)):
        turned = shell.turn(grade.heights, GRID.step, change)
        assert turned is not None
        rise = turned[rim]
        # Most of the blocked ridge should reappear along a band of open
        # ground. A lone spike or a diffuse halo cannot satisfy both checks.
        assert rise.sum() > 0.55 * (ridge * shell.whole[0]).sum()
        assert np.median(rise) > 20
        assert turned[distance > 9].max() < 10


def test_partial_sanctuary_keeps_the_inside_of_an_offscreen_circuit() -> None:
    root = site("hallowed", (2, 2, 0))
    fields = root.pattern.fields
    # Look through a small window inside a loop, away from the original anchor.
    k = np.argmax(fields["interior"] * np.hypot(X, Y) * (1 - fields["boundary"]))
    x, y = X.item(k), Y.item(k)
    child = Scale(bounds=(x - 450, y - 450, x + 450, y + 450), cylindrical=False, latitudes=None)
    assert not child.frame.contains(root.subject.centre)
    local = refine(root, child, Grid.cover(child.bounds, child.width / 48))
    assert local is not None
    assert local.subject.id == root.subject.id
    assert local.pattern.fields["interior"].mean() > 0.3
    assert enclosure(local.pattern.fields["boundary"]).mean() < 0.1


def test_extra_padding_does_not_move_the_brine_front() -> None:

    pool = site("salt", (0, 1, 1))
    padded = compose(pool.subject, Host(square(0, 0, 192, GRID.step)))

    # Doubling the work area along each axis must not double the seepage range.
    def reach(o: Occurrence) -> float:
        x, y = o.grid.points()
        wet = o.pattern.fields["dissolved"] > o.subject.domain.model.reach
        radius: Field = np.hypot(x, y)[wet]
        return radius.item(int(np.argmax(radius)))

    radius = reach(pool)
    assert radius > 4000
    assert 0.85 * radius < reach(padded) < 1.15 * radius


def test_clipped_child_window_stays_bounded_for_wide_source_on_city_crop() -> None:
    wide = Subject(
        identity(9, "wide-fire"),
        Point(5_000.0, 5_000.0),
        Radii(95_000.0, 95_000.0),
        Source(DEPOSITS.model, 11, (0, 1, 1), ()),
    )
    city_scale = Scale(bounds=(0.0, 0.0, 9_400.0, 9_400.0), cylindrical=False, latitudes=None)
    grid = window(wide, city_scale, None, DEPOSITS, clipped=True)
    # Without child clipping, 95 km at ~7.8 m step would allocate >12,000 x 12,000 cells (>10 GiB).
    assert len(grid.x) < 1_600
    assert len(grid.y) < 1_600
    assert grid.step > 0.0
