"""Follow physical island populations through a real parent and its children."""

from dataclasses import replace

from shapely import Point, Polygon, box

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.coasts import BY_KEY as COASTS
from atlas.generation.copperhead.catalogues.coasts import Causes
from atlas.generation.copperhead.catalogues.islands import BY_KEY, OUTLINE_DRAWS, Setting
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.families.islands import Islands, occurrence
from atlas.generation.copperhead.families.population import members
from atlas.generation.copperhead.families.resolution import Effect, Family, Occupied
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.processes.continents import Controls, region, resolve
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.shapes import Frame, realize
from atlas.generation.copperhead.spatial import union

PLAIN = Scale(bounds=(0, 0, 800000, 400000), cylindrical=False, latitudes=None)
MAIN = identity(7, "main")
PIN = Landmass(MAIN, box(50000, 50000, 250000, 350000), pinned=True)


def test_shelf_population_survives_direct_and_nested_refinement() -> None:
    root = resolve(Continents(7, PLAIN, (PIN,)), Controls())
    d = root.islands.distributions[0]
    sequence = list(members(d))
    assert sequence[0].magnitude > sequence[-1].magnitude
    assert sum(m.magnitude for m in sequence) <= d.budget * 1.01
    assert len(sequence) > len(root.islands.subjects)
    crop = (230000.0, 130000.0, 310000.0, 280000.0)
    direct = region(root, crop)
    nested = region(region(root, (190000, 95000, 370000, 320000)), crop)
    old = {s.id for s in root.islands.subjects}
    new = {s.id for s in direct.islands.subjects} - old
    assert new and new.intersection(s.id for s in nested.islands.subjects)
    assert new.issubset(m.id for m in sequence)
    assert all(w.islands.distributions[0].id == d.id for w in (direct, nested))
    assert all(
        s.radii.localize_m >= direct.scale.resolve_m for s in direct.islands.subjects if s.id in new
    )


def test_detail_does_not_spend_satellites_until_constituents_can_be_placed() -> None:
    isle = occurrence(
        identity(6, "isle"),
        MAIN,
        Point(400000, 200000),
        BY_KEY["continentalIsle"],
        (27000.0, 9000.0),
        0.0,
        0.55,
    )
    root = resolve(Continents(13, PLAIN, (), Family(subjects=(isle,))), Controls())
    whole = root.islands.resolved[0]
    size = whole.radii.constituent_m
    assert size and root.scale.detail < size < root.scale.resolve_m
    assert not whole.decomposed
    child = region(root, (300000, 120000, 500000, 280000))
    assert any(s.id == whole.id and s.decomposed for s in child.islands.resolved)
    parts = [s for s in child.islands.resolved if s.parent == whole.id]
    assert parts and all(p.anchor and p.anchor.host == whole.id for p in parts)
    assert any(m.reaches for m in child.land if m.id in {s.id for s in parts})
    again = resolve(child, Controls())
    assert {s.id for s in again.islands.subjects} == {s.id for s in child.islands.subjects}


def test_established_sites_resettle_but_locked_positions_and_claims_survive() -> None:
    subject = occurrence(
        identity(9, "isle"),
        MAIN,
        Point(249500, 200000),
        BY_KEY["outerIslet"],
        (600.0, 400.0),
        0.0,
        0.55,
    )
    uncertain = replace(subject, uncertainty_m=24000.0)
    world = Continents(7, PLAIN, (PIN,), Family(subjects=(uncertain,)))
    quiet = Controls(roughness=0, fragmentation=0)
    moved = resolve(world, quiet).islands.subjects[0]
    assert moved.id == uncertain.id and moved.centre.x > 250000
    assert moved.uncertainty_m < uncertain.uncertainty_m
    locked = replace(uncertain, pinned=True)
    kept = resolve(replace(world, islands=Family(subjects=(locked,))), quiet)
    assert kept.islands.subjects[0].centre == locked.centre
    occupied = Occupied()
    occupied.hold(moved.id, moved.centre, moved.radii.extent_m)
    assert occupied.blocked(MAIN, moved.centre, 100)
    assert not occupied.blocked(moved.id, moved.centre, 100)


def test_effect_can_reach_inside_a_crop_from_an_external_subject() -> None:
    s = occurrence(MAIN, MAIN, Point(100, 100), BY_KEY["outerIslet"], (20.0, 10.0), 0.0, 0.55)
    crop = box(500, 0, 900, 200)
    assert not Family(subjects=(s,)).within(crop).subjects
    held = replace(s, effects=(Effect(600.0, "test"),))
    assert Family(subjects=(held,)).within(crop).subjects


def test_planet_controls_feed_catalogue_rules_before_terrain_exists() -> None:
    fjord = COASTS["fjord"]
    normal = Causes(1, Planet().glacial_air(35.0), "continental", relief=900.0)
    ice = replace(normal, cold=Planet(glaciation=0.8).glacial_air(35.0))
    assert fjord.weight(ice) > 0.5 and fjord.weight(normal) == 0.0
    assert Planet().glacial_air(None) is None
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
    assert reef.area > 0 and reef.distance(Point(0, 0)) > 1000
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
        assert body.is_valid and body.contains(Point(0, 0))
        assert body.contains(Point(-direction * 5000, 0))
        assert not body.contains(Point(direction * 5000, 0))


def test_site_search_uses_both_sides_and_excludes_the_mainland() -> None:
    from atlas.generation.copperhead.families.resolution import Search

    model = Islands(Continents(7, PLAIN, (PIN,)), 0.55, 0.36, lambda land: land)
    sites = model.sites([Search(MAIN, Point(250000, 200000), 24000.0, 600.0)])[0]
    assert sites and all(s.point.x > 250000 for s in sites)
    assert max(s.point.x for s in sites) - min(s.point.x for s in sites) > 5000
