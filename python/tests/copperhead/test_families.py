"""Follow physical island populations through a real parent and its children."""

from dataclasses import replace

from shapely import LineString, Point, Polygon, box

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.coasts import BY_KEY as COASTS
from atlas.generation.copperhead.catalogues.coasts import Causes
from atlas.generation.copperhead.catalogues.islands import BY_KEY, OUTLINE_DRAWS, Setting
from atlas.generation.copperhead.catalogues.tectonics import Margin
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.families import resolution
from atlas.generation.copperhead.families.islands import Islands, Isle, Shelf, occurrence
from atlas.generation.copperhead.families.population import members
from atlas.generation.copperhead.families.resolution import Effect, Family, Occupied, Search
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.processes.continents import (
    Controls,
    Declaration,
    Instructions,
    declare,
    region,
    resolve,
)
from atlas.generation.copperhead.products.continents import Continents, IslandDomain, Landmass
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.shapes import Frame, realize
from atlas.generation.copperhead.spatial import Geometry, GroundIndex, union

PLAIN = Scale(bounds=(0, 0, 800000, 400000), cylindrical=False, latitudes=None)
MAIN = identity(7, "main")
PIN = Landmass(MAIN, box(50000, 50000, 250000, 350000), pinned=True)


def test_shelf_population_survives_direct_and_nested_refinement() -> None:
    # A long shelf is unresolved on the parent. A nearby island outside
    # both crops makes it more likely that smaller peers appear along it.
    coarse = PLAIN.model_copy(update={"bounds": (0.0, 0.0, 8e6, 4e6)})
    pin = replace(PIN, geometry=box(100000, 100000, 140000, 1700000))
    world = Continents(7, coarse, (pin,))
    neighbour = Declaration(identity(7, "neighbour"), Point(510000, 800000), 200000)
    root = resolve(declare(world, Instructions(declarations=(neighbour,))), Controls())
    d = root.islands.distributions[0]
    sequence = list(members(d))
    assert sequence[0].magnitude > sequence[-1].magnitude
    assert sum(m.magnitude for m in sequence) <= d.budget * 1.01
    assert len(sequence) > len(root.islands.subjects)
    assert not d.placed
    crop = (130000.0, 300000.0, 220000.0, 1200000.0)
    direct = region(root, root.scale.window(crop))
    quiet = region(resolve(world, Controls()), world.scale.window(crop))
    assert len(direct.islands.resolved) > 5 + len(quiet.islands.resolved)
    intermediate = region(root, root.scale.window((90000, 120000, 240000, 1450000)))
    assert not root.islands.within(intermediate.domain).subjects
    nested = region(intermediate, intermediate.scale.window(crop))
    for parent, child in ((root, direct), (root, intermediate), (intermediate, nested)):
        prior = parent.islands.distributions[0]
        current = child.islands.distributions[0]
        assert current.id == prior.id
        assert prior.placed <= current.placed
        assert current.placed
        assert current.placed.issubset(m.id for m in members(prior))
        assert all(
            s.radii.localize_m >= child.scale.resolve_m
            for s in child.islands.subjects
            if s.id in current.placed - prior.placed
        )
    inherited = {s.id for s in intermediate.islands.subjects if nested.domain.covers(s.centre)}
    assert inherited
    assert inherited.issubset(s.id for s in nested.islands.subjects)
    # A retained shelf cannot place one of its own members again after a crop
    # has removed the member's actual position from view.
    shelf_only = replace(direct.islands, subjects=())
    replay = resolve(replace(direct, land=(), islands=shelf_only), Controls())
    assert direct.islands.distributions[0].placed.isdisjoint(s.id for s in replay.islands.subjects)


def test_detail_does_not_spend_satellites_until_constituents_can_be_placed() -> None:
    isle = occurrence(
        identity(6, "isle"),
        Point(400000, 200000),
        IslandDomain(MAIN, "continentalIsle", (27000.0, 9000.0), 0.0, 0.55),
    )
    root = resolve(Continents(13, PLAIN, (), Family(subjects=(isle,))), Controls())
    whole = root.islands.resolved[0]
    size = whole.radii.constituent_m
    assert size
    assert root.scale.detail < size < root.scale.resolve_m
    assert not whole.decomposed
    child = region(root, root.scale.window((300000, 120000, 500000, 280000)))
    assert any(s.id == whole.id and s.decomposed for s in child.islands.resolved)
    parts = [s for s in child.islands.resolved if s.parent == whole.id]
    assert parts
    assert all(p.uncertainty_m == 0 for p in parts)
    assert any(m.reaches for m in child.land if m.id in {s.id for s in parts})
    again = resolve(child, Controls())
    assert {s.id for s in again.islands.subjects} == {s.id for s in child.islands.subjects}


def test_established_sites_resettle_but_locked_positions_and_claims_survive() -> None:
    subject = occurrence(
        identity(9, "isle"),
        Point(249500, 200000),
        IslandDomain(MAIN, "outerIslet", (600.0, 400.0), 0.0, 0.55),
    )
    uncertain = replace(subject, uncertainty_m=24000.0)
    world = Continents(7, PLAIN, (PIN,), Family(subjects=(uncertain,)))
    quiet = Controls(roughness=0, fragmentation=0)
    moved = resolve(world, quiet).islands.subjects[0]
    assert moved.id == uncertain.id
    assert moved.centre.x > 250000
    assert moved.uncertainty_m < uncertain.uncertainty_m
    locked = replace(uncertain, pinned=True)
    kept = resolve(replace(world, islands=Family(subjects=(locked,))), quiet)
    assert kept.islands.subjects[0].centre == locked.centre
    occupied = Occupied()
    occupied.hold(moved.id, moved.centre, moved.radii.extent_m)
    assert occupied.blocked(MAIN, moved.centre, 100)
    assert not occupied.blocked(moved.id, moved.centre, 100)


def test_effect_can_reach_inside_a_crop_from_an_external_subject() -> None:
    s = occurrence(MAIN, Point(100, 100), IslandDomain(MAIN, "outerIslet", (20.0, 10.0), 0.0, 0.55))
    crop = box(500, 0, 900, 200)
    assert not Family(subjects=(s,)).within(crop).subjects
    held = replace(s, effects=(Effect(600.0, "test"),))
    assert Family(subjects=(held,)).within(crop).subjects


def test_planet_controls_feed_catalogue_rules_before_terrain_exists() -> None:
    fjord = COASTS["fjord"]
    normal = Causes(1, Planet().glacial_air(35.0), Margin.CONTINENTAL, relief=900.0)
    ice = replace(normal, cold=Planet(glaciation=0.8).glacial_air(35.0))
    assert fjord.weight(ice) > 0.5
    assert fjord.weight(normal) == 0.0
    assert Planet().glacial_air(None) is None
    unknown = Causes(1, None, Margin.SHELF)
    skerry = COASTS["skerry-strandflat"]
    assert fjord.weight(unknown) == skerry.weight(unknown) == 0.0
    assert skerry.weight(replace(unknown, cold=ice.cold)) > 0.5
    assert COASTS["headland-and-bay"].weight(unknown) > 0
    assert Planet(latitude_contrast_c=30).sea_level_air(60) > Planet().sea_level_air(60)
    warm = Setting(1, 0.1, 0.85, 0.15, 0.95, 0.6, 0.8)
    atoll = BY_KEY["coralAtollIsle"]
    assert atoll.weight(warm) > atoll.weight(replace(warm, warmth=0.3))
    keys = BY_KEY["peninsulaKeyChain"]
    assert keys.weight(warm) > keys.weight(replace(warm, cape_curvature=0.05))
    sound = BY_KEY["soundForelandIsle"]
    assert sound.weight(replace(warm, offshore_share=0.1)) > sound.weight(warm)


def test_catalogue_composes_breached_rings_and_cross_bars_from_generic_primitives() -> None:
    frame = Frame((0.0, 0.0), (6000.0, 2500.0), 0.0, 100.0)
    draw = keyed(3, "outline", [5], OUTLINE_DRAWS)[0, :]
    arc = BY_KEY["coralAtollIsle"].compose(frame, 0.95, 0.2, draw)
    keys = BY_KEY["peninsulaKeyChain"]
    bars = keys.compose(frame, 0.9, 0.2, draw)
    shoals = keys.compose(frame, 0.3, 0.2, draw)
    assert len(bars) > len(shoals)
    assert any(abs(p.frame.bearing) > 1.0 for p in bars)
    rings = realize([arc, bars])
    reef = union(Polygon(r) for r in rings[0])
    assert reef.area > 0
    assert reef.distance(Point(0, 0)) > 1000
    assert all(Polygon(r).is_valid for r in rings[1])


def test_foreland_forks_open_at_either_tip_and_keep_the_core_intact() -> None:
    frame = Frame((0.0, 0.0), (6000.0, 1200.0), 0.0, 100.0)
    draws = keyed(3, "outline", [5, 6], OUTLINE_DRAWS).copy()
    draws[:, 0] = 0.0
    draws[:, 4] = [0.25, 0.75]
    item = BY_KEY["soundForelandIsle"]
    rings = realize([item.compose(frame, 0.5, 0.2, draws[i, :]) for i in range(len(draws))])
    for direction, group in zip((1, -1), rings, strict=True):
        body = Polygon(group[0])
        assert body.is_valid
        assert body.contains(Point(0, 0))
        assert body.contains(Point(-direction * 5000, 0))
        assert not body.contains(Point(direction * 5000, 0))


def test_site_search_uses_both_sides_and_excludes_the_mainland() -> None:

    model = Islands(Continents(7, PLAIN, (PIN,)), 0.55, 0.36, lambda land: land)
    sites = model.sites([Search(MAIN, Point(250000, 200000), 24000.0, 600.0)])[0]
    assert sites
    assert all(s.point.x > 250000 for s in sites)
    assert max(s.point.x for s in sites) - min(s.point.x for s in sites) > 5000


def test_detached_coastal_rocks_occupy_ground_without_funding_another_shelf() -> None:
    rock = Point(280000, 200000).buffer(3000)
    coast = replace(PIN, geometry=PIN.geometry.union(rock), detached=rock)
    world = Continents(7, PLAIN, (coast,))
    model = Islands(world, 0.55, 0.36, lambda land: land)
    assert not model.clear(rock.centroid, 500)
    assert len(model.shores) == 1
    assert model.shores[0].line.disjoint(rock)
    rocks_only = replace(world, land=(replace(coast, geometry=rock),))
    assert not Islands(rocks_only, 0.55, 0.36, lambda land: land).distributions()


def test_longer_shelf_supports_more_peers_at_the_same_physical_spacing() -> None:
    short, long = [
        Shelf(MAIN, LineString([(0, 0), (length, 0)]), 10000).population(1.0)
        for length in (100000, 400000)
    ]
    assert short.spacing_m == long.spacing_m
    assert len(list(members(long))) > len(list(members(short)))


def test_no_open_water_within_uncertainty_keeps_the_established_site_pending() -> None:
    s = occurrence(
        identity(6, "isle"),
        Point(244000, 200000),
        IslandDomain(MAIN, "outerIslet", (600.0, 400.0), 0.0, 0.55),
    )
    s = replace(s, uncertainty_m=1000.0)
    parent = Continents(13, PLAIN, (PIN,), Family(subjects=(s,)))
    w = resolve(parent, Controls(roughness=0, fragmentation=0))
    assert w.islands.pending == (s,)
    assert len(w.land) == 1


def test_unbuilt_whole_cannot_spawn_an_orphan_satellite_group() -> None:
    s = occurrence(
        identity(6, "isle"),
        Point(256000, 200000),
        IslandDomain(MAIN, "continentalIsle", (27000.0, 9000.0), 0.0, 0.55),
    )
    parent = Continents(13, PLAIN, (PIN,), Family(subjects=(s,)))
    child = region(
        parent,
        parent.scale.window((210000, 120000, 340000, 280000)),
        Controls(roughness=0, fragmentation=0),
    )
    assert child.islands.pending == (s,)
    assert not child.islands.resolved


def narrow_island() -> Isle:
    return occurrence(
        identity(7, "sound"),
        Point(400000, 200000),
        IslandDomain(MAIN, "soundForelandIsle", (2100.0, 370.0), 0.0, 0.55),
    )


def test_established_narrow_island_gets_banks_when_detail_allows() -> None:
    s = narrow_island()
    assert s.radii.localize_m > PLAIN.resolve_m
    assert s.radii.extent_m < PLAIN.detail
    root = resolve(Continents(13, PLAIN, (), Family(subjects=(s,))), Controls())
    assert root.islands.pending == (s,)
    child = region(root, root.scale.window((350000, 150000, 450000, 250000)))
    assert child.islands.resolved[0].id == s.id
    assert child.land[0].id == s.id


def test_child_draws_the_visible_end_of_an_established_offscreen_island() -> None:
    island = narrow_island()
    parent = resolve(Continents(13, PLAIN, (), Family(subjects=(island,))), Controls())
    assert parent.islands.pending == (island,)
    assert not parent.land
    child = region(parent, parent.scale.window((400100, 197000, 405100, 203000)))
    assert not child.domain.covers(island.centre)
    visible = next(s for s in child.islands.resolved if s.id == island.id)
    assert visible.centre == island.centre
    assert visible.body is not None
    assert child.domain.covers(visible.body)
    assert visible.body.intersects(child.domain.boundary)
    assert visible.body.covers(Point(401000, 200000))
    assert any(m.id == island.id and m.geometry == visible.body for m in child.land)


def test_effect_can_be_resolved_without_population_or_body_work() -> None:
    emitter = resolution.Subject(
        MAIN, Point(100, 100), resolution.Radii(20, 20), "source", effects=(Effect(600, "heat"),)
    )
    scale = Scale(bounds=(500, 0, 900, 200), cylindrical=False, latitudes=None)

    def footprint(s: resolution.Subject[str], e: Effect) -> Geometry:
        return s.centre.buffer(e.reach_m)

    def articulate(
        _subjects: list[resolution.Subject[str]],
    ) -> list[resolution.Articulation[str, object]]:
        raise AssertionError("Only the effect reaches this crop")

    family, ground = resolution.resolve(
        resolution.View(scale, scale.frame),
        Family(subjects=(emitter,)),
        realization=resolution.Realization(articulate=articulate, footprint=footprint),
    )
    area = family.subjects[0].effects[0].footprint
    assert area
    assert area.intersects(scale.frame)
    assert not ground
    assert not family.within(box(800, 0, 850, 200)).subjects


def test_ground_index_distinguishes_interior_water_and_dry_ground() -> None:
    shore = box(0, 0, 1200, 1200).difference(box(300, 300, 900, 900))
    ground = GroundIndex([shore])
    assert ground.distance(Point(200, 200)) == 0
    assert ground.distance(Point(600, 600)) > 250
    assert ground.distance(Point(1400, 600)) > 150
