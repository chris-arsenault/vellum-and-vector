"""Landform resolution on supplied structure, with no world simulation."""

from dataclasses import replace
from itertools import pairwise
from math import pi

import numpy as np
from shapely import LineString, MultiPolygon, Point, Polygon, box, maximum_inscribed_circle
from worlds import relief

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues.geography import PathSystem, Strand
from atlas.generation.copperhead.catalogues.landforms import settings
from atlas.generation.copperhead.catalogues.landforms.constituents import constituents
from atlas.generation.copperhead.catalogues.landforms.crests import UNGROWN
from atlas.generation.copperhead.catalogues.landforms.definition import BUTTES, RIFT_WALL, SPURS
from atlas.generation.copperhead.catalogues.landforms.impacts import (
    PEAK_RING,
    SCALLOPED,
    ImpactStyle,
)
from atlas.generation.copperhead.catalogues.landforms.mountains import MountainStyle
from atlas.generation.copperhead.catalogues.landforms.plans import Spine
from atlas.generation.copperhead.catalogues.landforms.plateaus import (
    MASSIVE,
    PlateauStyle,
    Tableland,
)
from atlas.generation.copperhead.catalogues.landforms.volcanics import (
    CALDERA,
    FISSURE,
    INTACT,
    SHIELD,
    Edifice,
    Plumbing,
    VolcanicStyle,
)
from atlas.generation.copperhead.catalogues.magic import fire, greenwood
from atlas.generation.copperhead.catalogues.magic.medium import bedrock
from atlas.generation.copperhead.catalogues.tectonics import FAULTING, SPREADING, SUBDUCTION, Role
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.families.landforms import Population, feature
from atlas.generation.copperhead.families.magic import Host, compose
from atlas.generation.copperhead.families.magic import Population as MagicPopulation
from atlas.generation.copperhead.families.population import Distribution, members
from atlas.generation.copperhead.families.provinces import Suite, province
from atlas.generation.copperhead.families.resolution import (
    Family,
    Localization,
    Occupied,
    Radii,
    Subject,
    View,
    open_distributions,
    resolve,
)
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import landforms, magic
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.landforms import (
    Feature,
    Formation,
    Group,
    Landforms,
    Section,
)
from atlas.generation.copperhead.products.magic import FireLayer, SaltLayer, Source
from atlas.generation.copperhead.products.provinces import Structure
from atlas.generation.copperhead.products.relief import Relief
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.materials.crust import Crust
from atlas.generation.materials.rock import Rock

WORLD = Scale(bounds=(0, 0, 1e6, 1e6), latitudes=None, cylindrical=False)
HOST = identity(1, "plain")
EMPTY = landforms.Controls(density=0.0)


def plain(scale: Scale, crust: Crust = Crust.SHIELD) -> tuple[Continents, Structure]:
    land = Continents(1, scale, (Landmass(HOST, scale.frame),))
    block = province(HOST, HOST, scale.frame, Suite(crust, pi / 3))
    return land, Structure(1, scale, WORLD, Family(subjects=(block,)), Family())


def formed(
    seed: int,
    land: Continents,
    st: Structure,
    controls: landforms.Controls = landforms.DEFAULT,
    pins: tuple[Feature, ...] = (),
) -> Landforms:
    return landforms.place(landforms.unplaced(seed, land.scale, controls), land, st, pins)


def test_marine_sections_use_established_axes_and_excavate_the_trench() -> None:
    land = Continents(1, WORLD, (Landmass(HOST, box(0, 0, 1e6, 190000)),))
    rock = province(HOST, HOST, WORLD.frame, Suite(Crust.OCEAN_BASALT, 0.0))
    trench = Strand(PathSystem(HOST, HOST, SUBDUCTION), Role.TRENCH, 50000, "trench").along(
        LineString([(200000.0, 200000.0), (800000.0, 200000.0)])
    )
    ridge = Strand.primary(PathSystem(HOST, HOST, SPREADING), 50000, "ridge").along(
        LineString([(200000.0, 600000.0), (800000.0, 600000.0)])
    )
    st = Structure(1, WORLD, WORLD, Family(subjects=(rock,)), Family(subjects=(trench, ridge)))
    w = formed(1, land, st, EMPTY)
    assert len(w.families) == 4
    t, r = w.sections
    assert t.domain.source == trench.id
    assert r.domain.source == ridge.id
    assert t.geometry.intersection(land.surface).area == 0
    z = Relief(t).sample(Grid.cover((4e5, 2e5, 6e5, 2.5e5), 2000)).relief_m
    assert z.min() < -500
    assert z.max() > 50
    raised = Relief(r).sample(Grid.cover((4e5, 5.5e5, 6e5, 6.5e5), 2000)).relief_m
    assert raised.max() > 500
    assert raised.min() >= 0


def test_population_refines_existing_support_and_keeps_the_largest_platform() -> None:
    land, st = plain(WORLD, Crust.SEDIMENTARY)
    # Keep the whole tract visible. Only the resolution changes.
    coarse = Scale(bounds=(0, 0, 4e6, 4e6), latitudes=None, cylindrical=False)
    st = replace(st, chart=coarse)
    w = formed(7, replace(land, scale=coarse), replace(st, scale=coarse))
    old = w.families[Group.PLATFORM]
    main = max(old.resolved, key=lambda s: s.geometry.area)
    local = landforms.place(w, land, st)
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
        VolcanicStyle(INTACT, 0.15, SHIELD),
        None,
        heat=0.7,
        heat_reach=55000,
    )
    s = feature(identity(HOST, "vent"), Point(5e5, 5e5), f, 0.1)
    w = formed(7, *plain(WORLD), EMPTY, (s,))
    assert not w.parts
    child = Scale(bounds=(503000, 494000, 515000, 506000), latitudes=None, cylindrical=False)
    local = landforms.place(w, *plain(child))
    assert any(p.domain.kind == "flank vent" and p.parent == s.id for p in local.parts)
    outside = Scale(bounds=(525000, 494000, 535000, 506000), latitudes=None, cylindrical=False)
    edge = landforms.place(w, *plain(outside))
    (carried,) = edge.formations
    assert carried.id == s.id
    assert carried.pinned
    assert carried.geometry.disjoint(outside.frame)
    patch = Relief(carried).sample(Grid.cover(outside.bounds, 500))
    assert not np.any(patch.coverage)
    assert patch.heat.max() > 0.1


def test_older_track_members_lose_heat_and_relief() -> None:
    at = settings.Ground(
        HOST,
        3e8,
        0.1,
        -6.0,
        settings.Tectonics(Role.TRACK, 0.05, 0.0, 0.0, 0.0),
        settings.Bedrock(Crust.OCEAN_BASALT, Rock.BASALT, 0.0, 0.0),
    )
    young = settings.volcano(at, landforms.DEFAULT, Stream(17))
    old = settings.volcano(
        replace(at, tectonics=replace(at.tectonics, station=0.95)), landforms.DEFAULT, Stream(17)
    )
    assert young.kind == old.kind == "seamount"
    assert young.heat > old.heat
    assert young.relief > old.relief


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
        ImpactStyle(SCALLOPED, 0.12, PEAK_RING),
        None,
    )
    s = feature(identity(HOST, "impact"), Point(50000, 50000), f, 0.24)
    w = formed(5, land, st, EMPTY, (s,))
    (impact,) = w.formations
    (ring,) = w.parts
    assert ring.parent == impact.id
    assert ring.domain.kind == "peak ring"
    z = Relief(impact).sample(Grid.cover(land.scale.bounds, 800)).relief_m
    assert z.min() < -100
    assert z.max() > 100


def test_compression_favours_fold_belts_in_bedded_rock() -> None:
    ground = settings.Ground(
        HOST,
        8e9,
        0.0,
        10.0,
        settings.Tectonics(Role.SUTURE, 0.5, 1.0, 0.0, 0.0),
        settings.Bedrock(Crust.SEDIMENTARY, Rock.SHALE, 0.95, 0.0),
    )

    def folds(site: settings.Ground) -> int:
        return sum(
            settings.orogen(site, landforms.DEFAULT, Stream(i)).kind == "fold belt"
            for i in range(48)
        )

    rift = replace(
        ground, tectonics=replace(ground.tectonics, role=Role.RIFT, compression=0.0, extension=1.0)
    )
    assert folds(ground) > 2 * folds(rift)


def test_established_range_reserves_its_strike_and_ground() -> None:

    f = Formation(
        Group.OROGEN,
        "cordillera",
        HOST,
        Rock.BASALT,
        0.0,
        80000.0,
        10000.0,
        1600.0,
        MountainStyle(0.0, 0.5, Spine()),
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

    (spent,) = open_distributions(tuple(opened), [tract], claims, incoming=claims)
    assert not list(members(spent))


def test_child_uses_developed_parent_crests_without_a_sampler_or_patch() -> None:

    f = Formation(
        Group.OROGEN,
        "cordillera",
        HOST,
        Rock.BASALT,
        0.0,
        90000.0,
        40000.0,
        1600.0,
        MountainStyle(0.0, 0.5, Spine()),
        None,
    )
    s = feature(identity(HOST, "ridge"), Point(5e5, 5e5), f)
    w = formed(7, *plain(WORLD), EMPTY, (s,))
    (range_,) = w.formations
    grid = Grid.cover((496000, 496000, 504000, 504000), 100.0)
    patch, grown = Relief(range_).develop(grid, UNGROWN)
    assert patch.relief_m.max() > 100
    assert len(grown.networks) == 2
    first = max(grown.networks, key=lambda n: n.zoom)
    assert first.bands[0].radius > first.bands[1].radius
    crop = Scale(bounds=(499000, 499000, 501000, 501000), latitudes=None, cylindrical=False)
    local = landforms.place(w, *plain(crop))
    (child,) = local.formations
    patch, refined = Relief(child).develop(Grid.cover(crop.bounds, 25.0), grown)
    assert patch.relief_m.max() > 100
    last = max(refined.networks, key=lambda n: n.zoom)
    assert len(grown.networks) == 2
    assert len(last.bands) == 3
    assert last.bands[1].radius > last.bands[2].radius
    assert len(last.bands[-1].segments) > 0


def test_fissure_collapse_and_geographic_floor_follow_the_middle_vent() -> None:

    model = VolcanicStyle(CALDERA, 0.1, FISSURE)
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
    local = formed(7, *plain(crop), EMPTY, (site,))
    (floor,) = [p for p in local.parts if p.domain.kind == "caldera floor"]
    assert floor.geometry.contains(site.centre)
    assert not floor.geometry.covers(Point(492200, 500000))
    seed = key(site.id, "physical")
    edifice = Edifice.raised(FISSURE, seed, 512)
    plumbing = Plumbing.lay_out(FISSURE, seed)
    lost = CALDERA.fail(edifice.heights, edifice, plumbing, model.age).lost

    def roof(i: int) -> float:
        vent = plumbing.vents[i]
        return float(lost.ravel().item(np.argmin(edifice.warp.distance(vent.x, vent.y))))

    assert roof(3) > 0.8
    assert roof(0) < 0.2


def test_retreat_leaves_physical_buttes_on_one_exposed_face() -> None:

    f = Formation(
        Group.PLATFORM,
        "tableland",
        HOST,
        Rock.BASALT,
        0.0,
        90000.0,
        40000.0,
        1300.0,
        PlateauStyle(Tableland(0.0), 0.4, MASSIVE),
        None,
        flanks=BUTTES,
    )
    s = feature(identity(HOST, "table"), Point(5e5, 5e5), f, 0.2)
    w = formed(7, *plain(WORLD), EMPTY, (s,))
    assert w.parts
    for part in w.parts:
        assert part.parent == s.id
        assert part.domain.kind == "butte"
        assert part.centre.y > s.centre.y
        assert part in w.formations
        assert 0 < part.domain.relief < f.relief


def fold_belt(centre: Point) -> Feature:
    form = Formation(
        Group.OROGEN,
        "fold belt",
        HOST,
        Rock.BASALT,
        0.0,
        170000,
        100000,
        1800,
        MountainStyle(0.35, 0.5, Spine()),
        None,
        flanks=SPURS,
    )
    return feature(identity(HOST, "mountain"), centre, form)


def mineralized_range() -> tuple[Feature, Structure, FireLayer]:
    _, st = plain(WORLD)
    site = replace(
        fold_belt(Point(5e5, 5e5)),
        body=box(420000, 450000, 580000, 550000),
    )
    forms = Landforms(1, WORLD, EMPTY, {Group.OROGEN: Family(subjects=(site,))})
    return site, st, magic.fire_layer(st, forms)


def test_fire_protects_weathered_rock_inside_a_real_formation() -> None:
    site, _, deposits = mineralized_range()
    grid = Grid.cover((400000, 400000, 600000, 600000), 2000)
    strength = deposits.sample(grid, "hardening")
    normal = Relief(site).sample(grid).relief_m
    resistant = Relief(site).sample(grid, strength).relief_m
    gain = resistant - normal
    assert gain[strength > 0.1].mean() > 15
    assert gain[strength > 0.1].mean() > 5 * np.abs(gain[strength == 0]).mean()
    assert np.max(resistant[normal == 0]) < 1


def test_spent_ore_survives_a_crop_without_its_source_or_host() -> None:
    site, st, deposits = mineralized_range()
    old = next(
        o
        for o in deposits.values()
        if o.subject.domain.style[2] == 2 and o.subject.domain.host == site.id
    )
    strand = max(old.pattern.paths, key=lambda p: p.geometry.length)
    p = strand.geometry.interpolate(0.8, normalized=True)
    half = p.distance(old.subject.centre) / 3
    child = Scale(
        bounds=(p.x - half, p.y - half, p.x + half, p.y + half),
        cylindrical=False,
        latitudes=None,
        adaptive=1,
    )
    assert not child.frame.covers(old.subject.centre)
    local = magic.fire_layer(replace(st, scale=child), Landforms(1, child, EMPTY, {}), deposits)
    item = local[old.subject.id]
    assert item.subject.domain.host == site.id
    ids = {path.id for path in item.pattern.paths}
    assert strand.id in ids
    assert len(ids) == len(item.pattern.paths)
    grid = Grid.cover(child.bounds, child.width / 48)
    assert local.sample(grid, "spent").max() > 0.2
    assert local.sample(grid, "hardening").max() > 0.2


def test_fire_finishes_inside_its_work_grid() -> None:
    _, _, deposits = mineralized_range()
    assert deposits
    for o in deposits.values():
        edge = box(*o.grid.centres).boundary
        assert edge.disjoint(o.subject.geometry)
        reach = o.subject.effects[0].footprint
        assert reach is not None
        assert edge.disjoint(reach)
        assert all(edge.disjoint(path.geometry) for path in o.pattern.paths)


def test_connected_fire_crosses_provinces_and_retains_its_lineage_in_a_crop() -> None:
    west = province(HOST, HOST, box(0, 0, 5e5, 1e6), Suite(Crust.SHIELD, 0.0))
    east = province(identity(HOST, "east"), HOST, box(5e5, 0, 1e6, 1e6), Suite(Crust.VOLCANIC, 0.0))
    fault = identity(57, "fault")
    traces = tuple(
        Strand.primary(PathSystem(fault, HOST, FAULTING), 110000, str(x)).along(
            LineString([(x, 500000.0), (x + 400000.0, 500000.0)])
        )
        for x in (1e5, 5e5)
    )
    st = Structure(1, WORLD, WORLD, Family(subjects=(west, east)), Family(subjects=traces))
    parent = magic.fire_layer(st, Landforms(1, WORLD, EMPTY, {}))
    (system,) = parent.systems
    assert system.host == fault
    districts = [o for o in parent.values() if o.subject.parent == system.id]
    trunks = [next(p for p in o.pattern.paths if p.domain.kind == "trunk") for o in districts]
    assert len(trunks) > 2
    assert west.geometry.contains(districts[0].subject.centre)
    assert east.geometry.contains(districts[-1].subject.centre)
    assert all(a.geometry.distance(b.geometry) < 1 for a, b in pairwise(trunks))
    assert any(o.subject.domain.style[2] == 2 for o in districts)
    assert any(o.subject.domain.style[2] < 2 for o in districts)

    # Only the far end remains in view. No local tectonic trace is supplied.
    tip = districts[-1].subject
    child = Scale(
        bounds=tip.centre.buffer(30000).bounds, latitudes=None, cylindrical=False, adaptive=1
    )
    local = magic.fire_layer(
        replace(st, scale=child, systems=Family()), Landforms(1, child, EMPTY, {}), parent
    )
    assert districts[0].subject.id not in local
    assert local.systems[0].id == local[tip.id].subject.parent == system.id
    assert trunks[-1].id in {p.id for p in local[tip.id].pattern.paths}


def flat_ground(scale: Scale, cells: int) -> Surface:
    grid = Grid.cover(scale.bounds, scale.width / cells)
    return Surface(grid, np.full((cells, cells), 500.0))


def test_greenwood_needs_living_exchange_and_soluble_ground_to_lower_terrain() -> None:
    _, st = plain(WORLD, Crust.SEDIMENTARY)
    ground = flat_ground(WORLD, 500)
    colonies = magic.greenwood_layer(st, Landforms(1, WORLD, EMPTY, {}), ground)
    colony = max(colonies.values(), key=lambda o: o.pattern.fields["dissolution_m"].max())
    fields = colony.pattern.fields
    assert fields["dissolution_m"].max() > 10
    assert not np.any(fields["dissolution_m"][fields["connections"] == 0])
    rock = bedrock(st, colony.grid, colony.subject.domain.bearing)
    sealed = replace(rock, solubility=np.zeros_like(rock.solubility))
    other = compose(colony.subject, Host(colony.grid, sealed))
    assert other.pattern.fields["vitality"].max() > 0.5
    assert not np.any(other.pattern.fields["dissolution_m"])

    ids = colonies.keys()
    lowered = ground.raised(
        magic.displacement(colonies, ids, magic.Shoreland(ground, ground.heights)).metres
    )
    assert (ground.heights - lowered.heights).max() > 5
    # The parent grade already includes this cut. With no finer resolution
    # there is no new material to remove.
    held = magic.displacement(colonies, ids, magic.Shoreland(lowered, ground.heights), ground.step)
    assert np.max(np.abs(held.metres)) < 1
    ocean = magic.displacement(colonies, ids, magic.Shoreland(ground, -ground.heights))
    assert not np.any(ocean.metres)


def test_greenwood_refines_a_living_front_without_its_spring() -> None:
    _, st = plain(WORLD, Crust.SEDIMENTARY)
    colonies = magic.greenwood_layer(st, Landforms(1, WORLD, EMPTY, {}), flat_ground(WORLD, 500))
    colony = max(colonies.values(), key=lambda o: o.subject.geometry.area)
    spring = colony.subject.centre
    x, y = colony.grid.points()
    distance: Field = np.hypot(x - spring.x, y - spring.y)
    tip = int(np.argmax(distance * colony.pattern.fields["connections"]))
    cx, cy, radius = x.item(tip), y.item(tip), distance.item(tip) / 2
    child = Scale(
        bounds=(cx - radius, cy - radius, cx + radius, cy + radius),
        cylindrical=False,
        latitudes=None,
        adaptive=1,
    )
    assert not child.frame.covers(spring)
    ground = flat_ground(child, 128)
    local = magic.greenwood_layer(
        replace(st, scale=child), Landforms(1, child, EMPTY, {}), ground, colonies
    )
    assert local[colony.subject.id].subject.domain.host == HOST
    for channel in ("connections", "age", "dormant"):
        assert local.sample(ground.grid, channel, ids={colony.subject.id}).max() > 0.3


def test_parent_neighbourhood_biases_new_sources_on_the_same_ground() -> None:

    child = Scale(bounds=(0, 0, 100000, 100000), cylindrical=False, latitudes=None)
    _, st = plain(child, Crust.SEDIMENTARY)
    forms = Landforms(1, child, EMPTY, {})
    for habitat in (fire.DEPOSITS, greenwood.AQUIFERS):
        source = Source(habitat.model, 1, (0, 0, 0), ())
        # Keep the parent body outside the frame. Every source counted is new.
        counts: list[list[int]] = []
        for gap in (None, 100000, 10000):
            sites: tuple[Subject[Source], ...] = ()
            if gap is not None:
                sites = (
                    Subject(
                        identity(HOST, "neighbour"),
                        Point(-gap - 50000, 50000),
                        Radii(100000, 100000),
                        source,
                        body=box(-gap - 100000, 0, -gap, 100000),
                    ),
                )
            prior = Family(subjects=sites, resolve_m=WORLD.resolve_m)
            totals: list[int] = []
            for seed in range(32):
                model = MagicPopulation(replace(st, seed=seed), forms, habitat)
                family = resolve(
                    View(child, child.frame), prior, localization=Localization(population=model)
                )[0]
                totals.append(len(family.subjects))
            counts.append(totals)
        quiet, intermediate, close = counts
        assert 0 < sum(quiet) < sum(intermediate) < sum(close)
        assert quiet.count(0) > close.count(0) + 12


def salt_basin() -> tuple[Structure, Surface, SaltLayer]:
    _, st = plain(WORLD, Crust.SEDIMENTARY)
    st = replace(st, seed=7)
    ground = flat_ground(WORLD, 500)
    basin = Formation(
        Group.PLATFORM, "basin", HOST, Rock.SHALE, 0, 160000, 100000, -1000, Section.BASIN, None
    )
    site = replace(
        feature(identity(HOST, "basin"), Point(500000, 500000), basin),
        body=box(420000, 450000, 580000, 550000),
    )
    forms = Landforms(1, WORLD, EMPTY, {Group.PLATFORM: Family(subjects=(site,))})
    return st, ground, magic.salt_layer(st, forms, ground)


def test_only_confined_solid_salt_expands_the_grade_once() -> None:
    st, ground, deposits = salt_basin()
    deposit = max(deposits.values(), key=lambda o: o.subject.geometry.area)
    site = deposit.subject
    assert site.domain.host == identity(HOST, "basin")
    bed = bedrock(st, deposit.grid, site.domain.bearing, ground)
    fields = deposit.pattern.fields
    assert fields["released"].max() > 0.1
    assert fields["expansion_m"].max() > 10
    below_capacity = fields["deposit"] < bed.porosity
    assert fields["dissolved"][below_capacity].max() > 0.01
    assert not np.any(fields["expansion_m"][below_capacity])
    broken = replace(bed, jointing=np.ones_like(bed.jointing))
    vented = compose(site, Host(deposit.grid, broken))
    assert vented.pattern.fields["deposit"].max() > 0.5
    assert not np.any(vented.pattern.fields["expansion_m"])

    ids = deposits.keys()
    raised = ground.raised(
        magic.displacement(deposits, ids, magic.Shoreland(ground, ground.heights)).metres
    )
    assert (raised.heights - ground.heights).max() > 10
    inherited = magic.displacement(
        deposits, ids, magic.Shoreland(raised, ground.heights), ground.step
    )
    assert np.max(np.abs(inherited.metres)) < 1


def test_a_dry_rift_lays_its_salt_on_its_floor() -> None:
    _, st = plain(WORLD, Crust.SEDIMENTARY)
    st = replace(st, seed=7)
    ground = flat_ground(WORLD, 500)
    half = 60000.0
    rift = Formation(
        Group.STRUCTURE,
        "rift valley",
        HOST,
        Rock.SHALE,
        0,
        400000,
        2 * half,
        -1200,
        Section.RIFT,
        None,
        axis=LineString([(-200000, 0), (200000, 0)]),
    )
    site = replace(
        feature(identity(HOST, "rift"), Point(500000, 500000), rift),
        body=box(300000, 500000 - 1.6 * half, 700000, 500000 + 1.6 * half),
    )
    forms = Landforms(1, WORLD, EMPTY, {Group.STRUCTURE: Family(subjects=(site,))})
    pans = magic.salt_layer(st, forms, ground)
    assert len(pans) > 0
    assert all(p.subject.domain.host == site.id for p in pans.values())
    # Every pan lies inside the walls, none on the shoulders beyond them.
    assert all(abs(p.subject.centre.y - 500000) < RIFT_WALL * half for p in pans.values())
    largest = max(p.subject.radii.extent_m for p in pans.values())
    assert largest > half


def test_salt_refines_a_seep_outside_the_bed_without_the_basin() -> None:

    st, _, deposits = salt_basin()
    site = max(deposits.values(), key=lambda o: o.subject.geometry.area).subject
    footprints = {e.kind: e.footprint for e in site.effects if e.footprint is not None}
    seep = footprints["dissolved"].difference(footprints["deposit"].union(footprints["reserve"]))
    assert isinstance(seep, (Polygon, MultiPolygon))
    radius = maximum_inscribed_circle(seep)
    centre = Point(radius.coords[0])
    child = Scale(
        bounds=centre.buffer(radius.length / 2).bounds,
        cylindrical=False,
        latitudes=None,
        adaptive=1,
    )
    assert not child.frame.covers(site.centre)
    assert not child.frame.intersects(site.geometry)
    assert seep.covers(child.frame)
    ground = flat_ground(child, 64)
    local = magic.salt_layer(
        replace(st, scale=child), Landforms(1, child, EMPTY, {}), ground, deposits
    )
    assert local[site.id].subject.domain.host == site.domain.host
    assert local.sample(ground.grid, "dissolved", ids={site.id}).max() > site.domain.model.reach
    assert not np.any(local.sample(ground.grid, "expansion_m", ids={site.id}))


def test_sanctuary_redirects_only_new_tectonic_load_into_exposed_flanks() -> None:

    land, st = plain(WORLD)
    ground = flat_ground(WORLD, 500)
    wards = magic.hallowed_layer(
        st, Landforms(1, WORLD, EMPTY, {}), magic.Shoreland(ground, ground.heights)
    )
    strength, _ = wards.shell.whole
    k = int(strength.argmax())
    assert strength.item(k) > 0.6

    x, y = ground.grid.points()
    ridge = fold_belt(Point(x.item(k), y.item(k)))
    # Supply the position, then allow tectonic deformation as for a generated range.
    pinned = formed(7, land, st, EMPTY, (ridge,)).formations[0]
    authored = relief(ground, None, (pinned,), wards)
    assert not np.any(authored.elevation.change("hallowed"))
    sites = (replace(pinned, pinned=False),)
    made = relief(ground, None, sites, wards)
    uplift = made.elevation.change("relief")
    rim = made.elevation.change("hallowed")
    assert uplift.item(k) > 100
    assert (made.terrain.heights - ground.heights).item(k) < 0.5 * uplift.item(k)
    assert 50 < rim[strength < 0.1].max() < uplift.max()
    # At unchanged resolution the inherited grade already contains this response.
    held = replace(wards, inherited=frozenset(wards.keys()))
    again = relief(made.terrain, ground.heights, sites, held, parent=made)
    assert not np.any(again.elevation.change("hallowed"))


def test_relabelling_a_range_does_not_change_its_subordinate_relief() -> None:

    belt = fold_belt(Point(5e5, 5e5))
    belt = replace(belt, body=belt.centre.buffer(1000))
    labelled = replace(belt, domain=replace(belt.domain, kind="upland dome"))
    for host in (belt, labelled):
        spurs = constituents(host, landforms.DEFAULT, 1000)
        assert spurs
        assert all(not constituents(spur, landforms.DEFAULT, 1000) for spur in spurs)
