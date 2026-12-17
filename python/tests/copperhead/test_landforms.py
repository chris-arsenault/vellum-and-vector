"""Landform resolution on supplied structure, with no world simulation."""

from dataclasses import replace
from math import pi

import numpy as np
from shapely import LineString, Point, box

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.landforms import settings
from atlas.generation.copperhead.catalogues.landforms.impacts import ImpactStyle
from atlas.generation.copperhead.catalogues.landforms.volcanics import VolcanicStyle
from atlas.generation.copperhead.catalogues.tectonics import SPREADING, SUBDUCTION, Role
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.families.landforms import feature
from atlas.generation.copperhead.families.provinces import province
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.families.systems import route
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import landforms
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.landforms import Formation, Group, Section
from atlas.generation.copperhead.products.provinces import Structure
from atlas.generation.copperhead.products.relief import Relief
from atlas.generation.copperhead.scale import Scale
from atlas.generation.materials.crust import Crust
from atlas.generation.materials.rock import Rock

WORLD = Scale(bounds=(0, 0, 1e6, 1e6), latitudes=None, cylindrical=False)
HOST = identity(1, "plain")
EMPTY = landforms.Controls(density=0.0)


def plain(scale: Scale, crust: Crust = Crust.SHIELD) -> tuple[Continents, Structure]:
    land = Continents(1, scale, (Landmass(HOST, scale.frame),))
    block = province(HOST, HOST, scale.frame, crust, pi / 3)
    return land, Structure(1, scale, WORLD, Family(subjects=(block,)), Family())


def test_marine_sections_use_established_axes_and_excavate_the_trench() -> None:
    land = Continents(1, WORLD, (Landmass(HOST, box(0, 0, 1e6, 190000)),))
    rock = province(HOST, HOST, WORLD.frame, Crust.OCEAN_BASALT, 0.0)
    trench = route(
        HOST,
        HOST,
        SUBDUCTION,
        LineString([(2e5, 2e5), (8e5, 2e5)]),
        50000,
        "trench",
        role=Role.TRENCH,
    )
    ridge = route(HOST, HOST, SPREADING, LineString([(2e5, 6e5), (8e5, 6e5)]), 50000, "ridge")
    st = Structure(1, WORLD, WORLD, Family(subjects=(rock,)), Family(subjects=(trench, ridge)))
    w = landforms.world(1, land, st, EMPTY)
    assert len(w.families) == 4
    t, r = w.sections
    assert t.domain.source == trench.id and r.domain.source == ridge.id
    assert t.geometry.intersection(land.surface).area == 0
    z = Relief(t).sample(Grid.cover((4e5, 2e5, 6e5, 2.5e5), 2000)).relief_m
    assert z.min() < -500 and z.max() > 50
    raised = Relief(r).sample(Grid.cover((4e5, 5.5e5, 6e5, 6.5e5), 2000)).relief_m
    assert raised.max() > 500 and raised.min() >= 0


def test_population_refines_existing_support_and_keeps_the_largest_platform() -> None:
    land, st = plain(WORLD, Crust.SEDIMENTARY)
    # Keep the whole tract visible. Only the resolution changes.
    coarse = Scale(bounds=(0, 0, 4e6, 4e6), latitudes=None, cylindrical=False)
    st = replace(st, chart=coarse)
    w = landforms.world(7, replace(land, scale=coarse), replace(st, scale=coarse))
    old = w.families[Group.PLATFORM]
    main = max(old.resolved, key=lambda s: s.geometry.area)
    local = landforms.region(w, land, st)
    new = local.families[Group.PLATFORM]
    assert new.distributions[0].id == old.distributions[0].id
    assert any(s.id == main.id and s.domain == main.domain for s in new.resolved)
    assert any(s.id not in old.distributions[0].placed and s.parent is None for s in new.resolved)
    assert any(s.domain.model == Section.BASIN and s.domain.relief < 0 for s in local.formations)


def test_offscreen_vent_retains_heat_and_resolves_flanks_only_at_finer_scale() -> None:
    f = Formation(
        Group.VOLCANO,
        "shield",
        HOST,
        Rock.BASALT,
        0.0,
        40000,
        40000,
        2100,
        VolcanicStyle(0.0, 0.15, "shield"),
        None,
        heat=0.7,
        heat_reach=55000,
    )
    s = feature(identity(HOST, "vent"), Point(5e5, 5e5), f, 0.1)
    w = landforms.world(7, *plain(WORLD), EMPTY, pins=(s,))
    assert not w.parts
    child = Scale(bounds=(503000, 494000, 515000, 506000), latitudes=None, cylindrical=False)
    local = landforms.region(w, *plain(child))
    assert any(p.domain.kind == "flank vent" and p.parent == s.id for p in local.parts)
    outside = Scale(bounds=(525000, 494000, 535000, 506000), latitudes=None, cylindrical=False)
    edge = landforms.region(w, *plain(outside))
    (carried,) = edge.formations
    assert carried.id == s.id and carried.pinned and carried.geometry.disjoint(outside.frame)
    patch = Relief(carried).sample(Grid.cover(outside.bounds, 500))
    assert not np.any(patch.coverage) and patch.heat.max() > 0.1


def test_older_track_members_lose_heat_and_relief() -> None:
    at = settings.Ground(
        HOST,
        3e8,
        Crust.OCEAN_BASALT,
        Rock.BASALT,
        0.1,
        Role.TRACK,
        0.05,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        -6.0,
        True,
    )
    young = settings.volcano(at, landforms.DEFAULT, Stream(17))
    old = settings.volcano(replace(at, station=0.95), landforms.DEFAULT, Stream(17))
    assert young.kind == old.kind == "seamount"
    assert young.heat > old.heat and young.relief > old.relief


def test_peak_ring_is_part_of_one_signed_impact() -> None:
    land, st = plain(Scale(bounds=(0, 0, 100000, 100000), latitudes=None, cylindrical=False))
    f = Formation(
        Group.IMPACT,
        "peak_ring",
        HOST,
        Rock.GRANITE,
        0.0,
        40000,
        40000,
        1700,
        ImpactStyle(1, 0.12, "peak_ring"),
        None,
    )
    s = feature(identity(HOST, "impact"), Point(50000, 50000), f, 0.24)
    w = landforms.world(5, land, st, EMPTY, pins=(s,))
    (impact,) = w.formations
    (ring,) = w.parts
    assert ring.parent == impact.id and ring.domain.kind == "peak ring"
    z = Relief(impact).sample(Grid.cover(land.scale.bounds, 800)).relief_m
    assert z.min() < -100 and z.max() > 100


def test_compression_favours_fold_belts_in_bedded_rock() -> None:
    ground = settings.Ground(
        source=HOST,
        area=8e9,
        crust=Crust.SEDIMENTARY,
        rock=Rock.SHALE,
        bearing=0.0,
        role=Role.SUTURE,
        station=0.5,
        compression=1.0,
        extension=0.0,
        bedding=0.95,
        contact=0.0,
        junction=0.0,
        cold=10.0,
        marine=False,
    )

    def folds(site: settings.Ground) -> int:
        return sum(
            settings.orogen(site, landforms.DEFAULT, Stream(i)).kind == "fold belt"
            for i in range(48)
        )

    rift = replace(ground, role=Role.RIFT, compression=0.0, extension=1.0)
    assert folds(ground) > 2 * folds(rift)


def test_established_range_reserves_its_strike_and_ground() -> None:
    from atlas.generation.copperhead.catalogues.landforms.mountains import MountainStyle
    from atlas.generation.copperhead.families.landforms import Population
    from atlas.generation.copperhead.families.population import Distribution
    from atlas.generation.copperhead.families.resolution import Occupied, open_distributions

    f = Formation(
        Group.OROGEN,
        "cordillera",
        HOST,
        Rock.BASALT,
        0.0,
        80000.0,
        10000.0,
        1600.0,
        MountainStyle(0.0, 0.5, "spine"),
        None,
    )
    s = feature(HOST, Point(50000, 50000), f)
    held = Occupied()
    claim = Population.claim(s)
    held.hold(s.id, s.centre, f.width, claim)
    other = identity(HOST, "other")
    assert held.blocked(other, Point(85000, 50000), 1000)
    assert not held.blocked(other, Point(50000, 60000), 1000)
    tract = Distribution(other, HOST, WORLD.frame, 1e9, 10000, 1000, 0.4, 0.2)
    claims = ((s.centre, claim.cost),)
    opened = open_distributions((), [tract], claims)
    assert 0 < opened[0].budget < 0.5 * tract.budget
    assert open_distributions(tuple(opened), [tract], claims) == opened
    from atlas.generation.copperhead.families.population import members

    (spent,) = open_distributions(tuple(opened), [tract], claims, incoming=claims)
    assert not list(members(spent))


def test_child_uses_developed_parent_crests_without_a_sampler_or_patch() -> None:
    from atlas.generation.copperhead.catalogues.landforms.mountains import MountainStyle

    f = Formation(
        Group.OROGEN,
        "cordillera",
        HOST,
        Rock.BASALT,
        0.0,
        90000.0,
        40000.0,
        1600.0,
        MountainStyle(0.0, 0.5, "spine"),
        None,
    )
    s = feature(identity(HOST, "ridge"), Point(5e5, 5e5), f)
    w = landforms.world(7, *plain(WORLD), EMPTY, pins=(s,))
    (range_,) = w.formations
    grid = Grid.cover((496000, 496000, 504000, 504000), 100.0)
    assert Relief(range_).sample(grid).relief_m.max() > 100
    (first,) = range_.domain.crests.windows.values()
    assert first.bands[0].radius > first.bands[1].radius
    crop = Scale(bounds=(499000, 499000, 501000, 501000), latitudes=None, cylindrical=False)
    local = landforms.region(w, *plain(crop))
    (child,) = local.formations
    assert Relief(child).sample(Grid.cover(crop.bounds, 25.0)).relief_m.max() > 100
    last = max(child.domain.crests.windows.values(), key=lambda n: n.zoom)
    assert len(last.bands) == 3 and last.bands[1].radius > last.bands[2].radius
    assert len(last.bands[-1].segments) > 0


def test_fissure_collapse_and_geographic_floor_follow_the_middle_vent() -> None:
    from atlas.generation.copperhead.arrays import key
    from atlas.generation.copperhead.catalogues.landforms import volcanics

    model = VolcanicStyle(1.0, 0.1, "fissure")
    f = Formation(
        Group.VOLCANO,
        "caldera",
        HOST,
        Rock.BASALT,
        0.0,
        28000.0,
        12000.0,
        1200.0,
        model,
        None,
        heat_reach=16000.0,
    )
    site = feature(identity(HOST, "fissure"), Point(5e5, 5e5), f, 0.1)
    crop = Scale(bounds=(480000, 480000, 520000, 520000), latitudes=None, cylindrical=False)
    local = landforms.world(7, *plain(crop), EMPTY, pins=(site,))
    (floor,) = [p for p in local.parts if p.domain.kind == "caldera floor"]
    assert floor.geometry.contains(site.centre)
    assert not floor.geometry.covers(Point(492200, 500000))
    seed = key(site.id, "physical")
    base = volcanics.make_base(seed, model)
    parts = volcanics.build_flows_dikes_and_collapse(base, seed)
    _, _, mask = volcanics.apply_collapse(base["B"], base, parts, seed)

    def roof(i: int) -> float:
        x, y, _, _ = base["vents"][i]
        return float(mask.ravel().item(np.argmin(np.hypot(base["Xw"] - x, base["Yw"] - y))))

    assert roof(3) > 0.8 and roof(0) < 0.2


def test_retreat_leaves_physical_buttes_on_one_exposed_face() -> None:
    from atlas.generation.copperhead.catalogues.landforms.plateaus import PlateauStyle

    f = Formation(
        Group.PLATFORM,
        "tableland",
        HOST,
        Rock.BASALT,
        0.0,
        90000.0,
        40000.0,
        1300.0,
        PlateauStyle(0.0, 0.4, "massive"),
        None,
    )
    s = feature(identity(HOST, "table"), Point(5e5, 5e5), f, 0.2)
    w = landforms.world(7, *plain(WORLD), EMPTY, pins=(s,))
    assert w.parts
    for part in w.parts:
        assert part.parent == s.id and part.domain.kind == "butte"
        assert part.centre.y > s.centre.y
        assert part in w.formations and 0 < part.domain.relief < f.relief
