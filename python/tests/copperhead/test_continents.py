"""Physical and ownership checks on small, explicit continental inputs."""

import numpy as np
import pytest
from shapely import Point, box

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.families.resolution import Family, Radii, Subject
from atlas.generation.copperhead.processes.continents import (
    Conditions,
    Controls,
    Declaration,
    Instructions,
    Trace,
    adopt,
    growth,
    region,
    world,
)
from atlas.generation.copperhead.products.continents import Continents, IslandDomain, Landmass
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import union

PLAIN = Scale(bounds=(0.0, 0.0, 800000.0, 400000.0), cylindrical=False, latitudes=None)
MAIN = identity(7, "main")
PIN = Landmass(MAIN, box(50000, 50000, 250000, 350000))


def test_land_budget_drives_the_complete_process() -> None:
    trace = Trace()
    low = world(7, PLAIN, Controls(count=2, land_fraction=0.18))
    high = world(7, PLAIN, Controls(count=2, land_fraction=0.54), trace=trace)
    assert high.surface.area > low.surface.area * 1.6
    assert high.surface.is_valid and high.coast.length > PLAIN.width
    assert trace.skeletons and trace.stages["growth"]
    assert any(m.reaches for m in high.land)
    assert high.islands.distributions and high.islands.resolved
    assert all(m.origin.track is not None for m in high.land if m.origin.kind == "oceanic")
    assert all(
        a.geometry.intersection(b.geometry).area == 0
        for i, a in enumerate(high.land)
        for b in high.land[:i]
    )


def test_pin_survives_growth_and_a_declaration_needs_free_water() -> None:
    result = world(8, PLAIN, Controls(count=2), Instructions(pins=(PIN,)))
    assert any(m.id == MAIN and m.pinned and m.geometry.equals(PIN.geometry) for m in result.land)
    island = Declaration(identity(8, "offshore"), Point(650000, 200000), 15000)
    rejected = Declaration(identity(8, "overlap"), Point(100000, 120000), 12000)
    adopted = adopt(8, PLAIN, Instructions(pins=(PIN,), declarations=(island, rejected)))
    assert adopted.notices and any(m.id == island.id for m in adopted.land)
    assert all(m.id != rejected.id for m in adopted.land)
    with pytest.raises(ValueError, match="pinned height"):
        adopt(8, PLAIN, Instructions(pins=(PIN,), heights=((PIN.geometry.centroid, -1.0),)))


def test_refinement_obeys_causes_and_preserves_parent_crossings() -> None:
    parent = Continents(6, PLAIN, (PIN,))
    child = region(
        parent,
        (210000, 180000, 290000, 220000),
        conditions=(Conditions(Point(245000, 200000), 350, 0.0, (1.0, 0.0, 0.0)),),
    )
    assert child.land[0].id == MAIN
    assert child.land[0].reaches and all(r.form == "steam-fractured" for r in child.land[0].reaches)
    assert child.coast.length > 40000
    assert child.coast.distance(Point(250000, 180000)) < child.scale.detail
    assert child.coast.distance(Point(250000, 220000)) < child.scale.detail
    assert parent.land[0].geometry.equals(PIN.geometry)


def test_finer_child_resolves_existing_subject_in_place() -> None:
    subject = Subject(
        identity(MAIN, "isle"),
        Point(275000, 200000),
        Radii(600, 600),
        IslandDomain(MAIN, "continentalIsle", (600, 300), 0, 0.55),
        landmark=True,
    )
    family = Family(subjects=(subject,))
    parent = Continents(9, PLAIN, (PIN,), family)
    assert subject.radii.extent_m < PLAIN.detail and family.pending
    child = region(parent, (240000, 180000, 320000, 220000))
    assert any(m.id == subject.id and m.geometry.covers(subject.centre) for m in child.land)
    assert any(s.id == subject.id for s in child.islands.resolved)


def test_longitude_seam_is_neither_a_coast_nor_a_second_ocean() -> None:
    scale = Scale(bounds=PLAIN.bounds, latitudes=(-90.0, 90.0))
    land = Landmass(MAIN, box(200000, 0, 600000, 400000))
    product = Continents(3, scale, (land,))
    assert len(product.waters) == 1 and product.waters[0].open
    distance = product.distance(np.array([[100.0, 200000.0], [400000.0, 200000.0]]))
    assert distance.item(0) < -150000 and distance.item(1) > 150000
    child = region(product, (760000, 100000, 840000, 200000))
    assert not child.land


def test_passages_open_inland_seas_without_crossing_protected_land() -> None:
    mesh = growth.mesh(1, PLAIN, Controls(), union([]))
    for i in range(len(mesh.sites)):
        x, y = mesh.sites.item(i, 0), mesh.sites.item(i, 1)
        r = (x - 400000) ** 2 + (y - 200000) ** 2
        mesh.owners[i] = 0 if 60000**2 < r < 140000**2 else growth.FREE
    assert not growth.passages(mesh, 2).is_empty
    assert len(growth.components(mesh, True)) == 1
    mesh.owners = [
        growth.PIN
        if 60000**2
        < (mesh.sites.item(i, 0) - 400000) ** 2 + (mesh.sites.item(i, 1) - 200000) ** 2
        < 140000**2
        else growth.FREE
        for i in range(len(mesh.sites))
    ]
    assert growth.passages(mesh, 2).is_empty


def test_overlapping_children_share_the_same_parent_reach() -> None:
    parent = Continents(6, PLAIN, (PIN,))
    south = region(parent, (210000, 140000, 290000, 210000))
    north = region(parent, (210000, 190000, 290000, 260000))
    a = {r.causes.key: r for r in south.land[0].reaches}
    b = {r.causes.key: r for r in north.land[0].reaches}
    shared = a.keys() & b.keys()
    assert shared
    assert all(a[k].form == b[k].form and a[k].centre == b[k].centre for k in shared)
    assert a.keys() - shared and b.keys() - shared


def test_rift_moves_intact_blocks_only_where_they_have_room() -> None:
    from atlas.generation.copperhead.processes.continents.breakup import rift

    m = Landmass(MAIN, box(150000, 120000, 650000, 280000))
    split = rift(m, union([]), 1.0, 1000.0, PLAIN)
    assert split.origin.axis and split.origin.axis.length > 0
    assert split.geometry.difference(m.geometry).area > 0.01 * m.geometry.area
    assert split.geometry.geom_type == "MultiPolygon"
    blocked = rift(m, PLAIN.frame, 1.0, 1000.0, PLAIN)
    assert blocked.origin.kind == "continental"
    assert blocked.geometry.equals(m.geometry)
