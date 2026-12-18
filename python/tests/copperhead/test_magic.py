"""Inspect magical quantities directly on a flat site."""

import numpy as np

from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.catalogues import magic
from atlas.generation.copperhead.catalogues.magic.greenwood import colonize
from atlas.generation.copperhead.catalogues.magic.hallowed import crossing, enclosure
from atlas.generation.copperhead.catalogues.magic.medium import Influence, Style
from atlas.generation.copperhead.families.magic import Occurrence, establish, refine
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.scale import Scale

REGION = Scale(bounds=(-16000, -16000, 16000, 16000), cylindrical=False, latitudes=None)
GRID = Grid.cover(REGION.bounds, REGION.width / 96)
X, Y = GRID.points()


def site(name: str, style: Style = (1, 1, 1), inputs: tuple[Influence, ...] = ()) -> Occurrence:
    return establish(magic.MODELS[name], identity(7, name), 7, style, (0, 0), REGION, GRID, inputs)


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
    assert local is not None and local.subject.id == root.subject.id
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
    assert fields["east"].min() < -GRID.step and fields["east"].max() > GRID.step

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
    fields = site("hallowed", (2, 2, 0)).pattern.fields
    inside = fields["interior"] > 0.4
    assert "incoming" not in fields
    incoming = np.exp(-(((Y - 900) / 7900) ** 2))
    east, north = crossing(incoming, fields["sanctity"])
    assert east[inside].mean() < incoming[inside].mean() * 0.8
    assert (np.hypot(east, north) - incoming).max() > 0.25


def test_a_crossing_ridge_feeds_the_exposed_perimeter_even_on_refinement() -> None:
    from scipy.ndimage import distance_transform_edt

    from atlas.generation.copperhead.families.resolution import Family
    from atlas.generation.copperhead.processes.magic import Protection
    from atlas.generation.copperhead.products.magic import Layer
    from atlas.generation.copperhead.products.terrain import Surface

    sanctuary = site("hallowed")
    wards = Layer(Family(subjects=(sanctuary.subject,)), {sanctuary.subject.id: sanctuary}, None)
    distance = distance_transform_edt(sanctuary.pattern.fields["sanctity"] < 0.1)
    rim = (distance > 0) & (distance < 4)
    ridge = 200 * np.exp(-(((Y - 900) / 2700) ** 2))
    grade = Surface(GRID, 1500 + ridge)
    quiet = np.zeros_like(ridge)
    fresh = Protection(wards, grade, grade.heights)
    fresh(grade, quiet, (ridge, 7000.0))
    assert not np.any(fresh.change)
    for prior in (None, (ridge, 7000.0)):
        protection = Protection(wards, grade, grade.heights, wards)
        protection(grade, ridge if prior is None else quiet, prior)
        rise = protection.change[rim]
        # Most of the blocked ridge should reappear along a band of open
        # ground. A lone spike or a diffuse halo cannot satisfy both checks.
        assert rise.sum() > 0.55 * (ridge * protection.strength).sum()
        assert np.median(rise) > 20
        assert protection.change[distance > 9].max() < 10


def test_partial_sanctuary_keeps_the_inside_of_an_offscreen_circuit() -> None:
    root = site("hallowed", (2, 2, 0))
    fields = root.pattern.fields
    # Look through a small window inside a loop, away from the original anchor.
    k = np.argmax(fields["interior"] * np.hypot(X, Y) * (1 - fields["boundary"]))
    x, y = X.item(k), Y.item(k)
    child = Scale(bounds=(x - 450, y - 450, x + 450, y + 450), cylindrical=False, latitudes=None)
    assert not child.frame.contains(root.subject.centre)
    local = refine(root, child, Grid.cover(child.bounds, child.width / 48))
    assert local is not None and local.subject.id == root.subject.id
    assert local.pattern.fields["interior"].mean() > 0.3
    assert enclosure(local.pattern.fields["boundary"]).mean() < 0.1


def test_extra_padding_does_not_move_the_brine_front() -> None:
    from atlas.generation.copperhead.families.magic import compose
    from atlas.generation.copperhead.processes.magic import square

    pool = site("salt", (0, 1, 1))
    padded = compose(pool.subject, square(0, 0, 192, GRID.step), (), None)

    # Doubling the work area along each axis must not double the seepage range.
    def reach(o: Occurrence) -> float:
        x, y = o.grid.points()
        wet = o.pattern.fields["dissolved"] > o.subject.domain.model.reach
        radius: Field = np.hypot(x, y)[wet]
        return radius.item(int(np.argmax(radius)))

    radius = reach(pool)
    assert radius > 4000
    assert 0.85 * radius < reach(padded) < 1.15 * radius
