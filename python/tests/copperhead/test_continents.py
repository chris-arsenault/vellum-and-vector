"""Physical and ownership checks on small, explicit continental inputs."""

from dataclasses import replace
from itertools import pairwise
from math import atan2, tau

import numpy as np
import pytest
from shapely import Point, box

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues import forms
from atlas.generation.copperhead.catalogues.coasts import Wonders
from atlas.generation.copperhead.families.resolution import Family, Radii, Subject
from atlas.generation.copperhead.processes.continents import (
    CoastContext,
    Conditions,
    Controls,
    Declaration,
    Instructions,
    Trace,
    adopt,
    region,
    resolve,
    world,
)
from atlas.generation.copperhead.processes.continents.breakup import HotSpot, OpenWater, rift
from atlas.generation.copperhead.processes.continents.growth import FREE, PINNED, WET, Territory
from atlas.generation.copperhead.processes.continents.mesh import Mesh
from atlas.generation.copperhead.processes.continents.passages import passages
from atlas.generation.copperhead.products.continents import (
    Continents,
    IslandDomain,
    Landmass,
)
from atlas.generation.copperhead.products.origins import OceanicIsland, Rifted, ShelfIsland
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.shapes import ZERO, BySize, Motif, Roughness
from atlas.generation.copperhead.spatial import coords, polygons, union

PLAIN = Scale(bounds=(0.0, 0.0, 800000.0, 400000.0), cylindrical=False, latitudes=None)
MAIN = identity(7, "main")
PIN = Landmass(MAIN, box(50000, 50000, 250000, 350000))


def test_land_budget_drives_the_complete_process() -> None:
    trace = Trace()
    low = world(7, PLAIN, Controls(count=2, land_fraction=0.18))
    high = world(7, PLAIN, Controls(count=2, land_fraction=0.54), trace=trace)
    assert high.surface.area > low.surface.area * 1.6
    assert high.surface.is_valid
    assert high.coast.length > PLAIN.width
    assert trace.skeletons
    assert trace.stages["growth"]
    assert any(m.reaches for m in high.land)
    assert high.islands.distributions
    assert high.islands.resolved
    assert any(isinstance(m.origin, OceanicIsland) for m in high.land)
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
    assert adopted.notices
    assert any(m.id == island.id for m in adopted.land)
    assert all(m.id != rejected.id for m in adopted.land)
    (declared,) = adopted.islands.subjects
    assert declared.id == island.id
    assert declared.body is not None
    assert declared.pinned
    assert declared.domain.form is None
    child = region(adopted, adopted.scale.window((600000, 150000, 700000, 250000)))
    assert [s.id for s in child.islands.subjects] == [island.id]
    assert child.islands.resolved[0].domain == declared.domain
    assert child.islands.resolved[0].body == child.land[0].geometry
    with pytest.raises(ValueError, match="pinned height"):
        adopt(8, PLAIN, Instructions(pins=(PIN,), heights=((PIN.geometry.centroid, -1.0),)))


def test_refinement_obeys_causes_and_preserves_parent_crossings() -> None:
    parent = Continents(6, PLAIN, (PIN,))
    child = region(
        parent,
        parent.scale.window((210000, 180000, 290000, 220000)),
        context=CoastContext(
            conditions=(Conditions(Point(245000, 200000), 350, 0.0, Wonders(steam=1.0)),)
        ),
    )
    assert child.land[0].id == MAIN
    assert child.land[0].reaches
    assert all(r.form == "steam-fractured" for r in child.land[0].reaches)
    assert child.coast.length > 40000
    assert child.coast.distance(Point(250000, 180000)) < child.scale.detail
    assert child.coast.distance(Point(250000, 220000)) < child.scale.detail
    assert parent.land[0].geometry.equals(PIN.geometry)


def test_child_shapes_wavelengths_just_below_parent_resolution(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    # Only the 8 km octave moves this straight shore. The world resolves down
    # to 14 km, so the child must include it even though parent detail is 7 km.
    item = forms.COAST_BY_KEY["steam-fractured"]
    profile = replace(
        item.character,
        roughness=Roughness(BySize(((6000.0, 0.0), (8000.0, 0.2), (10000.0, 0.0)))),
        inlets=Motif(),
        capes=Motif(),
        bodies=replace(item.character.bodies, rate=ZERO),
    )
    monkeypatch.setitem(forms.COAST_BY_KEY, item.key, replace(item, character=profile))
    parent = Continents(6, Scale(), (Landmass(MAIN, box(1e6, 1e6, 3e6, 2e6)),))
    child = region(
        parent,
        parent.scale.window((2800000.0, 1300000.0, 3200000.0, 1700000.0)),
        context=CoastContext(
            conditions=(Conditions(Point(2900000.0, 1500000.0), 350, 0.0, Wonders(steam=1.0)),)
        ),
    )
    main = next(m for m in child.land if m.id == MAIN)
    shore = main.geometry.boundary.difference(child.domain.boundary)
    assert np.max(np.abs(coords(shore)[:, 0] - 3e6)) > child.scale.detail


def test_finer_child_resolves_existing_subject_in_place() -> None:
    subject = Subject(
        identity(MAIN, "isle"),
        Point(275000, 200000),
        Radii(600, 600),
        IslandDomain(MAIN, "continentalIsle", (600, 300), 0, 0.55),
    )
    family = Family(subjects=(subject,))
    parent = Continents(9, PLAIN, (PIN,), family)
    assert subject.radii.extent_m < PLAIN.detail
    assert family.pending
    child = region(parent, parent.scale.window((240000, 180000, 320000, 220000)))
    assert any(m.id == subject.id and m.geometry.covers(subject.centre) for m in child.land)
    assert any(s.id == subject.id for s in child.islands.resolved)


def test_longitude_seam_is_neither_a_coast_nor_a_second_ocean() -> None:
    scale = Scale(bounds=PLAIN.bounds, latitudes=(-90.0, 90.0))
    land = Landmass(MAIN, box(200000, 0, 600000, 400000))
    product = Continents(3, scale, (land,))
    assert len(product.waters) == 1
    assert product.waters[0].open
    distance = product.distance(np.array([[100.0, 200000.0], [400000.0, 200000.0]]))
    assert distance.item(0) < -150000
    assert distance.item(1) > 150000
    child = region(product, product.scale.window((760000, 100000, 840000, 200000)))
    assert not child.land


def test_passages_open_inland_seas_without_crossing_protected_land() -> None:
    mesh = Mesh.cast(1, PLAIN, Controls())
    distance = mesh.distances(mesh.lattice.owners(np.array([400000.0, 200000.0])).item())
    ring = (distance > 60000) & (distance < 140000)
    broken = Territory(mesh, [0 if ring.item(i) else FREE for i in range(ring.size)])
    assert not passages(broken, 2).is_empty
    assert len(broken.basins(WET)) == 1
    protected = Territory(mesh, [PINNED if ring.item(i) else FREE for i in range(ring.size)])
    assert passages(protected, 2).is_empty


def test_child_coast_uses_the_parent_landmass_and_reach_forms() -> None:
    root = Continents(6, PLAIN, (PIN,))
    parent = region(root, root.scale.window((210000, 140000, 290000, 210000)))
    child = region(parent, parent.scale.window((238000, 160000, 262000, 190000)))
    coast = next(m for m in parent.land if m.id == MAIN)
    refined = next(m for m in child.land if m.id == coast.id)
    forms = {r.form for r in coast.reaches}
    assert refined.reaches
    assert all(r.causes.parent in forms for r in refined.reaches)


def test_skerries_form_patches_and_refine_without_shedding_more_islets() -> None:
    # A circular coast gives every bearing the same opportunity for skerries.
    centre = Point(400000, 200000)
    scale = PLAIN.model_copy(update={"latitudes": (60.0, 70.0)})
    island = Landmass(MAIN, centre.buffer(6000), ShelfIsland())
    parent = Continents(13, scale, (island,))
    child = region(parent, parent.scale.window((360000, 160000, 440000, 240000)))
    rocks = child.land[0].detached
    assert rocks is not None
    pieces = polygons(rocks)
    assert len(pieces) > 20
    bearings = sorted(atan2(p.centroid.y - centre.y, p.centroid.x - centre.x) for p in pieces)
    # Leave a broad stretch of open water even along a densely broken coast.
    assert max(b - a for a, b in pairwise([*bearings, bearings[0] + tau])) > tau / 6

    # Follow a cluster away from the source shore through two further crops.
    rock = max(pieces, key=lambda p: p.area)
    x, y = rock.centroid.x, rock.centroid.y
    for radius in (1600, 800):
        parent = child
        child = region(
            parent, parent.scale.window((x - radius, y - radius, x + radius, y + radius))
        )
        assert child.land[0].detached is not None
        assert child.surface.intersection(rock).area > rock.area / 2
        assert all(p.intersects(parent.surface) for p in polygons(child.surface))
    assert (
        child.surface.symmetric_difference(rocks.intersection(child.domain)).area > rock.area / 20
    )


def test_rift_moves_intact_blocks_only_where_they_have_room() -> None:

    m = Landmass(MAIN, box(150000, 120000, 650000, 280000))
    split = rift(m, union([]), 1.0, 1000.0, PLAIN)
    assert isinstance(split.origin, Rifted)
    assert split.origin.axis.length > 0
    assert split.geometry.difference(m.geometry).area > 0.01 * m.geometry.area
    assert split.geometry.geom_type == "MultiPolygon"
    blocked = rift(m, PLAIN.frame, 1.0, 1000.0, PLAIN)
    assert blocked.origin == m.origin
    assert blocked.geometry.equals(m.geometry)


def test_atoll_members_keep_their_course_identity_across_crops() -> None:

    points = np.array([(320000.0, 200000.0), (390000.0, 200000.0), (460000.0, 200000.0)])
    chain = forms.Chain(
        "atoll-ring",
        points,
        np.column_stack((points, np.tile([8000.0, 4000.0, 0.0], (3, 1)))),
        [
            np.array(Point(x, 200000.0).buffer(2000.0).exterior.coords)
            for x in (320000.0, 390000.0, 460000.0)
        ],
    )
    founding = HotSpot(MAIN, 8000.0)
    sea = OpenWater(PLAIN, union([]))
    all_members = founding.members(chain, sea, 0.55)
    crossed = replace(chain, outlines=[chain.outlines[i] for i in (0, 0, 2)])
    clear = founding.members(crossed, sea, 0.55)
    assert [m.isle.id for m in clear] == [all_members[i].isle.id for i in (0, 2)]
    blocked = OpenWater(PLAIN, box(300000, 190000, 340000, 210000))
    visible = founding.members(chain, blocked, 0.55)
    assert len(visible) == 2
    assert [m.isle.id for m in visible] == [m.isle.id for m in all_members[1:]]
    world = resolve(
        Continents(1, PLAIN, tuple(m.land for m in all_members)),
        Controls(),
        chains=tuple(m.isle for m in all_members),
    )
    child = region(world, world.scale.window((370000, 160000, 500000, 240000)))
    assert len(child.land) == 2
    assert {s.id for s in child.islands.resolved} == {m.id for m in child.land}
    assert all(m.origin == all_members[0].land.origin for m in child.land)
    assert all(s.parent == MAIN and s.domain.form == "outerIslet" for s in child.islands.resolved)
