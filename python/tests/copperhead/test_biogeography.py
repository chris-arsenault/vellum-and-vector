"""Animals settle in country that suits them, and what is true of them changes that country."""

from collections.abc import Callable
from dataclasses import replace
from uuid import UUID

import numpy as np
import pytest
import shapely as geo

from atlas.generation.copperhead.arrays import Field, Indices, identity
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, LANDSCAPES
from atlas.generation.copperhead.catalogues.wildlife import (
    AIR,
    FAR,
    HOME,
    LAND,
    ROAD,
    TRAITS,
    WATER,
    Form,
    Quantity,
)
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.biogeography import Inputs, Stream, develop, worn
from atlas.generation.copperhead.processes.biogeography.animals import Bestiary
from atlas.generation.copperhead.processes.biogeography.drawing import Plan
from atlas.generation.copperhead.processes.biogeography.ground import Ground
from atlas.generation.copperhead.processes.biogeography.homes import Home, Settled
from atlas.generation.copperhead.products.biogeography import Animal, Biogeography
from atlas.generation.copperhead.products.ecosystems import (
    Downwind,
    Earth,
    Ecosystems,
    Felt,
    Worn,
)
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Family

WORLD = Scale(bounds=(0, 0, 3e6, 1.5e6), cylindrical=False)
MASSED, ROOTED = Form(1.0, 1.0, 1.0), Form(1.0, 0.0, 1.0)
type Shape = Callable[[Field, Field], Field]


def growing(name: str) -> int:
    return EVERY.members.index(LANDSCAPES[name])


def flat(x: Field, _: Field) -> Field:
    return np.full_like(x, 200.0)


def country(
    scale: Scale = WORLD, heights: Shape = flat, cover: Shape | None = None, arid: float = 0.0
) -> Inputs:
    """Land with the heights and growth given at each point."""
    grid = Grid.cover(scale.bounds, scale.width / 150)
    x, y = grid.points()
    ground = heights(x, y)
    marine = ground < 0
    chosen = cover(x, y) if cover else np.full_like(x, growing("steppe"))
    held: Indices = np.where(marine, -1, chosen).astype(np.int64)
    nothing = np.zeros_like(x)
    made = Ecosystems(
        grid,
        wraps=False,
        cover=held,
        soil=np.where(marine, -1, 0),
        earth=Earth(*(nothing for _ in Earth._fields)),
        stand_years=nothing,
        downwind=Downwind(*(nothing for _ in Downwind._fields)),
        felt=Felt(*(nothing for _ in Felt._fields)),
        presence=nothing,
        places=Family(),
        lands=Family(),
        strangers=(),
        strange=marine & False,
    )
    return Inputs(
        7,
        View(scale, scale.frame),
        WORLD,
        Surface(grid, ground),
        marine,
        nothing,
        nothing + 22,
        nothing + 6,
        nothing + arid,
        nothing,
        np.where(marine, 0.3, 0.0),
        (),
        wraps=False,
        ecosystems=made,
    )


def coast(x: Field, _: Field) -> Field:
    return np.where(x < 4e5, -100.0, 100.0 + x / 10_000)


def river(*falls: tuple[float, float]) -> tuple[Stream, ...]:
    """A river running west to the sea in two reaches, and on under it."""
    mouth, head = UUID(int=1), UUID(int=2)
    lower = geo.LineString([(1.2e6, 7e5), (2e5, 7e5)])
    upper = geo.LineString([(2.2e6, 7e5), (1.2e6, 7e5)])
    return (
        Stream(mouth, lower, None, from_open_water=True, discharge=900.0, gradient=0.001),
        Stream(
            head, upper, mouth, from_open_water=False, discharge=500.0, gradient=0.004, falls=falls
        ),
    )


def watered(*falls: tuple[float, float]) -> Inputs:
    return replace(country(heights=coast), streams=river(*falls))


def settled(inputs: Inputs, realm: str, form: Form, *traits: str, home_m: float = 3e5) -> Settled:
    ground = Ground(inputs)
    uid = identity(7, f"{realm}/{traits}")
    plan = Plan(uid, realm, form, tuple(TRAITS[t] for t in traits), home_m)
    found = Home(ground, Bestiary(ground), plan).settled()
    assert found
    return found


def done(inputs: Inputs, *found: Settled) -> Worn:
    grid = inputs.surface.grid
    populations = Family(subjects=tuple(f.subject for f in found))
    sites = Family(subjects=tuple(s for f in found for s in f.sites))
    return worn(inputs, Biogeography(grid, populations, sites, Family()))[0]


def parts(found: Settled) -> dict[str, Geometry]:
    return {s.domain.kind: s.geometry for s in found.sites}


def test_a_roaming_herd_has_two_countries_and_a_road_between_them() -> None:
    roams = parts(settled(country(), LAND, MASSED, "turns from iron"))
    stays = parts(settled(country(), LAND, ROOTED, "turns from iron"))
    assert set(roams) == {HOME, FAR, ROAD}
    assert roams[ROAD].distance(roams[HOME]) < 5e4
    assert roams[ROAD].distance(roams[FAR]) < 5e4
    assert set(stays) == {HOME}


def test_an_animal_lives_where_what_it_seeks_is() -> None:
    def wooded_east(x: Field, _: Field) -> Field:
        return np.where(x > 2e6, growing("broadleaf forest"), growing("steppe"))

    feller = settled(country(cover=wooded_east), LAND, ROOTED, "fells trees")
    assert feller.subject.centre.x > 1.9e6


def test_overlapping_homes_are_allowed() -> None:
    def island(x: Field, y: Field) -> Field:
        return np.where(np.hypot(x - 1.5e6, y - 7.5e5) < 2.5e5, 200.0, -3_000.0)

    inputs = country(heights=island)
    one = settled(inputs, LAND, ROOTED, "fells trees")
    other = settled(inputs, LAND, ROOTED, "salts its bed")
    assert one.subject.geometry.intersects(other.subject.geometry)


def test_effects_add_up_in_any_order() -> None:
    inputs = country()
    one = settled(inputs, LAND, ROOTED, "fells trees", "feeds the ground")
    other = settled(inputs, LAND, MASSED, "grazes to the root")
    both, swapped = done(inputs, one, other), done(inputs, other, one)
    alone = done(inputs, one)
    assert np.allclose(both.cleared, swapped.cleared)
    assert both.cleared.sum() > 1.5 * alone.cleared.sum()


def test_every_quantity_a_trait_pushes_has_a_field_to_land_in() -> None:
    assert {q.value for q in Quantity} == set(Worn._fields)
    for t in TRAITS.values():
        assert {p.where for p in t.pushes} <= {HOME, FAR, ROAD, *(w.key for w in t.works)}


def test_a_dam_drowns_the_valley_and_dries_the_river_only_as_far_as_the_shore() -> None:
    inputs = watered()
    dam = settled(inputs, LAND, ROOTED, "dams rivers")
    made = parts(dam)
    change = done(inputs, dam)
    assert change.flooded.max() > 5
    assert change.parched.max() > 1
    assert made["failing-river"].bounds[0] > 3.8e5


def test_wells_stand_along_the_road_in_dry_country() -> None:
    inputs = country(arid=0.9)
    herd = settled(inputs, LAND, MASSED, "digs wells")
    wells = [s.geometry for s in herd.sites if s.domain.kind == "beast-well"]
    road = parts(herd)[ROAD]
    assert len(wells) > 2
    assert all(w.distance(road) < 6e4 for w in wells)
    assert done(inputs, herd).springs.max() > 3


def test_mountain_eaters_cut_a_ridge_down_to_its_foot_and_no_lower() -> None:
    def ridge(x: Field, _: Field) -> Field:
        return 200 + 1_800 * np.exp(-(((x - 1.5e6) / 6e4) ** 2))

    inputs = country(heights=ridge)
    eater = settled(inputs, LAND, ROOTED, "eats mountains")
    moved = done(inputs, eater).height_m
    after = inputs.surface.heights.ravel() + moved
    assert moved.min() < -200
    assert after.min() >= inputs.surface.heights.min() - 1e-6


def test_a_reef_never_breaks_the_surface() -> None:
    inputs = country(heights=coast)
    builder = settled(inputs, WATER, ROOTED, "builds reefs")
    moved = done(inputs, builder).height_m
    after = inputs.surface.heights.ravel() + moved
    assert moved.max() > 20
    assert after[inputs.marine.ravel()].max() < 0


def test_fish_climb_to_the_falls_that_stop_them_and_past_low_ones() -> None:
    stopped = settled(watered((6e5, 40.0)), WATER, MASSED, "dies upriver")
    upper = settled(watered(), WATER, MASSED, "dies upriver")
    assert ROAD in parts(stopped)
    assert parts(upper)[ROAD].bounds[2] > 2e6
    assert done(watered(), upper).fed.max() > 3


def test_no_herd_walks_over_an_ice_sheet() -> None:
    open_way = country()
    x, _ = open_way.surface.grid.points()
    sheet = np.abs(x - 1.5e6) < 1e5
    grown = open_way.ecosystems
    bare = replace(grown, cover=np.where(sheet, -1, grown.cover))
    iced = replace(open_way, ice_m=np.where(sheet, 900.0, 0.0), ecosystems=bare)
    road = parts(settled(iced, LAND, MASSED, "turns from iron"))[ROAD]
    assert len({px > 1.5e6 for px, _ in geo.get_coordinates(road)}) == 1


def test_birds_cross_a_sea_that_herds_cannot() -> None:
    def split(x: Field, y: Field) -> Field:
        near = (np.abs(np.abs(x - 1.5e6) - 8e5) < 2.5e5) & (np.abs(y - 7.5e5) < 2.5e5)
        return np.where(near, 200.0, -3_000.0)

    inputs = country(heights=split)
    birds = parts(settled(inputs, AIR, MASSED, "can be ridden"))
    herd = parts(settled(inputs, LAND, MASSED, "can be ridden"))
    assert (birds[HOME].centroid.x > 1.5e6) != (birds[FAR].centroid.x > 1.5e6)
    assert (herd[HOME].centroid.x > 1.5e6) == (herd[FAR].centroid.x > 1.5e6)


def test_an_animal_is_named_from_how_it_lives_and_its_size() -> None:
    assert Animal("grazer", "cold", "horned", 14_000.0).title == "giant horned grazer"
    title = settled(country(), LAND, ROOTED, "fells trees").subject.domain.title
    assert title.startswith("Tree-felling")
    assert title.endswith("herd")


def mixed(scale: Scale) -> Inputs:
    def cover(x: Field, _: Field) -> Field:
        return np.where(x < 1.2e6, growing("broadleaf forest"), growing("steppe"))

    return replace(country(scale, coast, cover), streams=river((6e5, 40.0)))


@pytest.fixture(scope="module")
def world() -> Biogeography:
    return develop(mixed(WORLD))


def test_a_world_has_animals_on_land_in_the_air_and_at_sea(world: Biogeography) -> None:
    found = [s.domain for s in world.populations.subjects]
    assert {p.realm_key for p in found} == {LAND, AIR, WATER}
    assert all(len(p.trait_keys) in {2, 3} for p in found)
    homes = sorted((p.home_m for p in found), reverse=True)
    assert homes[0] > 2 * homes[-1]


def test_a_finer_map_keeps_what_it_was_given_and_adds_smaller_populations(
    world: Biogeography,
) -> None:
    window = WORLD.window((1.0e6, 3e5, 2.0e6, 9e5))
    inputs = mixed(window)
    finer = develop(inputs, world)
    before = {s.id: s.domain for s in world.populations.subjects}
    kept = [s for s in finer.populations.subjects if s.id in before]
    fresh = [s for s in finer.populations.subjects if s.id not in before]
    assert kept
    assert all(s.domain == before[s.id] for s in kept)
    assert fresh
    widest = max(p.home_m for p in before.values())
    assert max(s.domain.home_m for s in fresh) < 0.5 * widest
    owners = {s.id for s in finer.populations.subjects}
    assert all(s.parent in owners for s in finer.sites.subjects)


def test_a_finer_map_finds_its_parents_animals_did_the_same_there(world: Biogeography) -> None:
    window = WORLD.window((1.0e6, 3e5, 2.0e6, 9e5))
    wide, close = mixed(WORLD), mixed(window)
    kept = develop(close, world)
    known = {s.id for s in world.populations.subjects}
    old = replace(
        kept,
        populations=Family(subjects=tuple(s for s in kept.populations.subjects if s.id in known)),
    )
    coarse, fine = worn(wide, world)[0], worn(close, old)[0]
    x, y = close.surface.grid.points()
    grid = wide.surface.grid
    for name in ("cleared", "fed", "parched"):
        there = grid.linear(getattr(coarse, name).reshape(wide.marine.shape), x, y, wraps=False)
        here = getattr(fine, name).reshape(x.shape)
        if there.max() > 0.1:
            assert np.abs(here - there).mean() < 0.35 * there.max()
