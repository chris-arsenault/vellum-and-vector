"""Geological mechanisms on small supplied topologies."""

from dataclasses import replace
from math import pi

import numpy as np
import pytest
from shapely import LineString, box

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.geography import PathSystem, Strand
from atlas.generation.copperhead.catalogues.tectonics import FAULTING, SUBDUCTION, Role
from atlas.generation.copperhead.families.provinces import Suite, province
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.continents.terrain import Coast
from atlas.generation.copperhead.processes.provinces import (
    Controls,
    Declaration,
    Instructions,
    region,
    world,
)
from atlas.generation.copperhead.processes.provinces.terrain import develop
from atlas.generation.copperhead.processes.provinces.terranes import Fabric, partition
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.origins import OceanicIsland, Rifted, ShelfIsland
from atlas.generation.copperhead.products.provinces import CRUST_KEYS, Structure
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.materials.crust import Crust

PLAIN = Scale(bounds=(0, 0, 2e6, 1e6), latitudes=None, cylindrical=False)
MAIN = Landmass(identity(1, "land"), box(2e5, 2e5, 1e6, 8e5))
LAND = Continents(1, PLAIN, (MAIN,))
ACTIVE = Controls(activity=1.0)


def test_active_margin_and_offset_spreading_share_their_sources() -> None:
    quiet = world(1, LAND, Controls(activity=0.0))
    active = world(1, LAND, ACTIVE)
    assert not quiet.paths
    arc = next(t for t in active.paths if t.domain.role == Role.ARC)
    assert any(
        t.domain.system == arc.domain.system
        and t.domain.role == Role.TRENCH
        and t.geometry.disjoint(LAND.surface)
        for t in active.paths
    )
    host = next(p for p in active.blocks if p.id == arc.domain.host)
    passive = next(p for p in quiet.blocks if p.id == host.id)
    assert passive.domain.crust == Crust.SEDIMENTARY
    assert host.domain.crust == Crust.VOLCANIC
    assert passive.geometry.intersection(host.geometry).area > 0.99 * host.geometry.area
    # The inland axis is represented once, including in the influence query.
    assert (
        len(
            [
                t
                for t in active.paths
                if t.domain.system == arc.domain.system and t.domain.role == Role.ARC
            ]
        )
        == 1
    )
    axes = {t.id: t.domain.role for t in active.paths}
    nodes = {node for e in active.edges if axes[e.trace] == Role.RIDGE for node in (e.start, e.end)}
    assert any(
        e.start in nodes and e.end in nodes for e in active.edges if axes[e.trace] == Role.TRANSFORM
    )
    assert all(
        t.geometry.difference(LAND.surface).length < 1
        for t in active.paths
        if t.domain.role in (Role.SUTURE, Role.RIFT, Role.FAULT)
    )
    pinned = world(1, LAND, ACTIVE, Instructions(pins=(host,)), roll=1)
    assert any(p.pinned and p.id == host.id for p in pinned.blocks)
    assert all(
        pinned.locate(
            np.array(
                [
                    [x, y]
                    for x in range(210000, 1000000, 50000)
                    for y in range(210000, 800000, 50000)
                ]
            )
        )
        >= 0
    )
    rerolled = world(1, LAND, ACTIVE, roll=1)
    assert rerolled.seed != active.seed
    assert not any(
        p.id == host.id and p.geometry.intersection(host.geometry).area > 0.9 * host.geometry.area
        for p in rerolled.blocks
    )


def test_contact_growth_turns_with_grain_and_retains_the_broad_blocks() -> None:
    host = box(0, 0, 1e6, 1e6)

    def grow(angle: float, s: Scale) -> float:
        blocks = partition(host, Fabric(9, angle, 1e6), 12, s)
        assert len(blocks) > 6
        width = sum((g.bounds[2] - g.bounds[0]) * g.area for g, _, _ in blocks)
        height = sum((g.bounds[3] - g.bounds[1]) * g.area for g, _, _ in blocks)
        return width / height

    assert grow(0.0, PLAIN) > 1.3 * grow(pi / 2, PLAIN)
    coarse = partition(host, Fabric(9, 0.0, 1e6), 12, PLAIN.model_copy(update={"adaptive": 1}))
    fine = partition(host, Fabric(9, 0.0, 1e6), 12, PLAIN)
    shared = sum(max(a.intersection(b).area for b, _, _ in fine) for a, _, _ in coarse)
    assert shared > 0.8 * host.area


def test_shelf_link_enclosed_water_and_origin_tracks() -> None:
    lake = box(4e5, 4e5, 6e5, 6e5)
    mainland = replace(
        MAIN,
        geometry=MAIN.geometry.difference(lake),
        origin=Rifted(axis=LineString([(1.1e6, 1e5), (1.1e6, 8e5)]), half_opening=1e4),
    )
    island = Landmass(
        identity(2, "islet"), box(1.25e6, 4e5, 1.3e6, 5e5), ShelfIsland(mainland=MAIN.id)
    )
    track = LineString([(1.4e6, 3e5), (1.6e6, 7e5)])
    oceanic = Landmass(
        identity(3, "islet"),
        box(1.45e6, 4e5, 1.5e6, 5e5),
        OceanicIsland(track=track, radius=4e4),
    )
    p = world(1, Continents(1, PLAIN, (mainland, island, oceanic)), ACTIVE)
    sample = p.sample(np.array([[5e5, 5e5], [1.15e6, 5e5], [1.46e6, 4.1e5]]))
    assert [CRUST_KEYS[sample.crust.item(i)] for i in range(len(sample.crust))] == [
        Crust.MARINE_SEDIMENT,
        Crust.SHELF_SEDIMENT,
        Crust.VOLCANIC,
    ]
    assert {Role.TRACK, Role.OPENING} <= {t.domain.role for t in p.paths}


def test_material_bodies_folded_bands_and_wrapped_positions() -> None:
    s = Scale(bounds=PLAIN.bounds)
    basin = province(
        identity(1, "basin"), MAIN.id, box(0, 0, 1e6, 1e6), Suite(Crust.SEDIMENTARY, 0.0)
    )
    belt = province(
        identity(1, "belt"), MAIN.id, box(1e6, 0, 2e6, 1e6), Suite(Crust.METAMORPHIC, 0.0)
    )
    p = Structure(5, s, s, Family(subjects=(basin, belt)), Family())
    y = np.arange(0.0, 1e6, 2000.0)
    points = np.column_stack((y * 0 + 5e5, y))
    assert len(np.unique(p.sample(points).rock)) >= 3
    ranks = p.sample(points - [1e6, 0.0])
    assert np.all(np.equal(ranks.crust, CRUST_KEYS.index(Crust.METAMORPHIC)))
    assert np.count_nonzero(np.diff(ranks.rock)) > 12
    assert p.locate(np.array([[0.0, -1.0]])).item() < 0
    assert p.locate(np.array([[0.0, -1.0]]), nearest=True).item() >= 0


def test_regional_subdivisions_use_the_interior_of_the_host() -> None:
    host = province(identity(1, "host"), MAIN.id, PLAIN.frame, Suite(Crust.SHIELD, 0.0))
    parent = Structure(1, PLAIN, PLAIN, Family(subjects=(host,)), Family())
    s = Scale(bounds=(1e5, 1e5, 5e5, 5e5), cylindrical=False, latitudes=None)
    land = Continents(1, s, (Landmass(MAIN.id, s.frame),))
    child = region(parent, land, ACTIVE)
    # Repeated representative points put all the new patches along the midline.
    northings = [b.geometry.centroid.y for b in child.blocks if b.parent == host.id]
    assert max(northings) - min(northings) > s.height / 4


def test_crossing_grows_connected_branch_and_retains_offscreen_influence() -> None:
    b = province(identity(1, "p"), MAIN.id, PLAIN.frame, Suite(Crust.SHIELD, 0.0))
    fault = Strand.primary(PathSystem(identity(1, "f"), b.id, FAULTING), 100000.0, "main").along(
        LineString([(10000.0, 500000.0), (1990000.0, 500000.0)])
    )
    outside = Strand.primary(
        PathSystem(identity(1, "arc"), b.id, SUBDUCTION), 50000.0, "outside"
    ).along(LineString([(10000.0, 620000.0), (1990000.0, 620000.0)]))
    parent = Structure(1, PLAIN, PLAIN, Family(subjects=(b,)), Family(subjects=(fault, outside)))
    s = Scale(bounds=(1e5, 4e5, 4e5, 6e5), cylindrical=False, latitudes=None)
    land = Continents(1, s, (Landmass(MAIN.id, s.frame),))
    child = region(parent, land, ACTIVE)
    assert any(p.parent == b.id for p in child.blocks)
    branch = next(t for t in child.paths if t.parent == fault.id)
    root = next(e for e in child.edges if e.trace == branch.id).start
    assert any(e.trace == fault.id and root in (e.start, e.end) for e in child.edges)
    assert not outside.geometry.intersects(s.frame)
    rows, ids, _ = child.influences(np.array([[2e5, 5.95e5], [2e5, 4.1e5]]))
    assert [
        int(rows.item(i)) for i in range(len(rows)) if child.paths[ids.item(i)].id == outside.id
    ] == [0]


def test_declared_area_and_guided_course_survive_refinement() -> None:
    shield = Declaration(identity(2, "shield"), Crust.SHIELD, box(3e5, 3e5, 5e5, 5e5))
    course = Declaration(
        identity(2, "arc"), Crust.VOLCANIC, LineString([(7e5, 4e5), (8e5, 6e5)]), 2e4
    )
    p = world(1, LAND, ACTIVE, Instructions(declarations=(shield, course)))
    assert any(t.pinned and t.domain.host == course.id for t in p.paths)
    child = region(
        p,
        Continents(
            1,
            Scale(bounds=(3.2e5, 3.2e5, 4.7e5, 4.7e5), latitudes=None, cylindrical=False),
            (replace(MAIN, geometry=box(3.2e5, 3.2e5, 4.7e5, 4.7e5)),),
        ),
    )
    assert child.blocks
    assert all(b.id == shield.id and b.pinned for b in child.blocks)
    with pytest.raises(ValueError, match="Conflicting"):
        world(1, LAND, instructions=Instructions(declarations=(shield, shield)))
    with pytest.raises(ValueError, match="shield or volcanic"):
        Declaration(shield.id, Crust.METAMORPHIC, shield.shape)


def test_changed_shore_preserves_bedding_and_assigns_both_sides() -> None:
    ground = province(
        identity(1, "ground"), MAIN.id, box(0, 0, 1e6, 1e6), Suite(Crust.SEDIMENTARY, 0.7)
    )
    basin = province(
        identity(1, "ocean"), MAIN.id, box(1e6, 0, 2e6, 1e6), Suite(Crust.OCEAN_BASALT, 0.0)
    )
    parent = Structure(2, PLAIN, PLAIN, Family(subjects=(ground, basin)), Family())
    frame = Scale(bounds=(8e5, 1e5, 1.2e6, 8e5), cylindrical=False, latitudes=None)
    shifted = replace(
        MAIN, geometry=box(8e5, 1e5, 1.1e6, 8e5).difference(box(9e5, 4e5, 1.1e6, 6e5))
    )
    volcano = OceanicIsland(track=LineString([(1.13e6, 2.5e5), (1.17e6, 2.5e5)]), radius=2e4)
    island = Landmass(identity(2, "emerged"), box(1.13e6, 2e5, 1.17e6, 3e5), volcano)
    child = region(parent, Continents(1, frame, (shifted, island)), Controls(diversity=0.0))
    sites = np.array([[1.05e6, 2e5], [9.5e5, 5e5], [1.15e6, 2.5e5]])
    sample = child.sample(sites)
    assert child.blocks[sample.province.item(0)].domain.layout == ground.id
    assert CRUST_KEYS[sample.crust.item(1)] == Crust.SHELF_SEDIMENT
    assert CRUST_KEYS[sample.crust.item(2)] == Crust.VOLCANIC


def test_wrapping_basin_is_one_host_on_both_sides_of_the_cut() -> None:
    s = Scale(bounds=PLAIN.bounds)
    land = Continents(1, s, (Landmass(MAIN.id, box(8e5, 0, 1.2e6, 1e6), ShelfIsland()),))
    p = world(2, land, ACTIVE)
    ids = p.locate(np.array([[100.0, 5e5], [s.width - 100.0, 5e5]]))
    assert ids.item(0) == ids.item(1)
    assert ids.item(0) >= 0
    assert any(t.domain.role == Role.RIDGE for t in p.paths)
    local = Scale(bounds=(1.95e6, 4e5, 2.05e6, 6e5), latitudes=None, cylindrical=False)
    child = region(p, Continents(1, local, ()))
    assert child.blocks[0].geometry.covers(local.frame)


def test_seafloor_inherits_a_shelf_break_beyond_two_crops() -> None:

    shelf = province(
        identity(4, "shelf"), MAIN.id, box(1e5, 0, 2e5, 1e6), Suite(Crust.SHELF_SEDIMENT, 0.0)
    )
    ocean = province(
        identity(4, "ocean"), MAIN.id, box(2e5, 0, 2e6, 1e6), Suite(Crust.OCEAN_BASALT, 0.0)
    )
    parent = Structure(4, PLAIN, PLAIN, Family(subjects=(shelf, ocean)), Family())

    def crop(source: Structure, left: float, right: float) -> Structure:
        scale = PLAIN.model_copy(update={"bounds": (left, 4e5, right, 5e5)})
        return region(source, Continents(4, scale, ()))

    child = crop(parent, 120000, 198000)
    nested = crop(child, 140000, 190000)
    # A true shelf break lies at 200 km. Neither the inland edge of the
    # shelf nor either crop boundary is an ocean contact.
    for s in (child, nested):
        grid = Grid.cover(s.scale.bounds, 2000)
        x, _ = grid.points()
        zero = np.zeros_like(x)
        coast = Coast(Surface(grid, zero), 100000 - x, zero)
        z = develop(coast, s, s.seed, 1.0).surface.heights
        assert z[:, -1].mean() < -140
        assert z[:, 0].mean() > -100
    # On the ocean side, a crop near the same contact still sees the slope.
    deep = crop(parent, 202000, 440000)
    grid = Grid.cover(deep.scale.bounds, 2000)
    x, _ = grid.points()
    zero = np.zeros_like(x)
    coast = Coast(Surface(grid, zero), 100000 - x, zero)
    z = develop(coast, deep, deep.seed, 1.0).surface.heights
    assert z[:, 0].mean() > -250
    assert z[:, -1].mean() < -2000
