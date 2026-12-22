"""Families spread until something stops them, and kinds live where their way of living works."""

from collections.abc import Callable
from dataclasses import replace

import numpy as np
import pytest

from atlas.generation.copperhead.arrays import Field, Indices, identity
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, LANDSCAPES
from atlas.generation.copperhead.catalogues.wildlife import STOCKS, WAYS
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.biogeography import Inputs, develop
from atlas.generation.copperhead.processes.biogeography.habitat import Habitat
from atlas.generation.copperhead.processes.biogeography.kinds import LASTING, Draw, fitted
from atlas.generation.copperhead.products.biogeography import Biogeography, Lineage
from atlas.generation.copperhead.products.ecosystems import Downwind, Earth, Ecosystems, Felt
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.subjects import Family

WORLD = Scale(bounds=(0, 0, 3e6, 1.5e6), cylindrical=False)
type Shape = Callable[[Field, Field], Field]


def growing(name: str) -> int:
    return EVERY.members.index(LANDSCAPES[name])


def flat(x: Field, _: Field) -> Field:
    return np.full_like(x, 200.0)


def mild(x: Field, _: Field) -> Field:
    return np.full_like(x, 14.0)


def country(
    scale: Scale = WORLD,
    heights: Shape = flat,
    mean_c: Shape = mild,
    cover: Shape | None = None,
) -> Inputs:
    """Land with the heights, warmth and growth given at each point."""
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
    view = View(scale, scale.frame)
    surface = Surface(grid, ground)
    return Inputs(
        7, view, WORLD, surface, marine, nothing, mean_c(x, y), wraps=False, ecosystems=made
    )


def cost_across(stock: str, heights: Shape = flat, mean_c: Shape = mild) -> float:
    """What it costs a family to go from the west of the land to the east."""
    habitat = Habitat(country(heights=heights, mean_c=mean_c))
    kind = STOCKS[stock]
    pace = habitat.crossing(kind, habitat.climate(14.0, kind.breadth_c))
    rows, cols = habitat.whole.shape
    west = rows // 2 * cols + 5
    return habitat.arrival(west, pace).item(west + cols - 10)


def strait(depth_m: float) -> Shape:
    return lambda x, _: np.where(np.abs(x - 1.5e6) < 6e4, -depth_m, 200.0)


def test_a_deep_strait_parts_walkers_but_not_fliers() -> None:
    assert np.isfinite(cost_across("hoofed", strait(40.0)))
    assert np.isinf(cost_across("hoofed", strait(2_000.0)))
    assert np.isfinite(cost_across("feathered", strait(2_000.0)))


def test_a_cold_range_is_a_long_way_round_and_a_pass_lets_a_family_through() -> None:
    def divide(x: Field, _: Field) -> Field:
        return np.where(np.abs(x - 1.5e6) < 1e5, -20.0, 14.0)

    def breached(x: Field, y: Field) -> Field:
        return np.where(np.abs(y - 7.5e5) < 6e4, 14.0, divide(x, y))

    level, walled, passed = (cost_across("hoofed", mean_c=m) for m in (mild, divide, breached))
    assert walled > 1.5 * level
    assert passed < 1.2 * level


def test_an_animal_grows_no_larger_than_its_country_can_feed() -> None:
    grazer = WAYS["grazer"]
    roomy, small = 4e11, 2e9
    assert fitted(grazer, 6_000.0, roomy) == (6_000.0, False)
    size, dwarfed = fitted(grazer, 6_000.0, small)
    assert dwarfed
    assert size < 1_000
    # The herd that lasts has room for every one of its members.
    assert size / 1000 * LASTING * grazer.room_km2 <= small / 1e6 * 1.001
    # Nothing in a tree's size depends on how much ground its kind holds.
    assert fitted(WAYS["tree"], 60.0, small) == (60.0, False)


def test_what_a_kind_is_comes_from_chance_and_its_family_alone() -> None:
    lineage = Lineage("furred", 14.0, ())
    drawn = [Draw.of(identity(5, str(i)), lineage) for i in range(300)]
    assert {d.way.key for d in drawn} == set(STOCKS["furred"].ways)
    share = np.mean([d.strangeness == "wondrous" for d in drawn])
    assert 0.08 < share < 0.3
    assert max(d.size for d in drawn) <= STOCKS["furred"].largest


@pytest.fixture(scope="module")
def world() -> Biogeography:
    # Grass in the west and forest in the east, with an island no walker can reach.
    def heights(_: Field, y: Field) -> Field:
        return np.where((y > 1.35e6) & (y < 1.45e6), -3_000.0, 200.0)

    def cover(x: Field, _: Field) -> Field:
        return np.where(x < 1.5e6, growing("steppe"), growing("broadleaf forest"))

    return develop(country(heights=heights, cover=cover))


def test_kinds_live_in_the_growth_their_way_of_living_needs(world: Biogeography) -> None:
    grazers: list[float] = []
    foresters: list[float] = []
    for s in world.species.subjects:
        x = s.geometry.centroid.x
        if s.domain.way.key in {"grazer", "grass"}:
            grazers.append(x)
        elif s.domain.way.key in {"tree climber", "canopy glider", "tree"}:
            foresters.append(x)
    assert max(grazers, default=0.0) < 1.6e6
    assert min(foresters, default=3e6) > 1.4e6
    assert grazers or foresters


def test_every_kind_stays_in_the_country_its_family_reached(world: Biogeography) -> None:
    reached = {s.id: s.geometry.buffer(6e4) for s in world.lineages.subjects}
    assert world.species.subjects
    for s in world.species.subjects:
        assert s.geometry.difference(reached[s.domain.lineage]).area < 0.05 * s.geometry.area


def test_open_ground_has_no_animals_only_in_silent_country_or_out_of_reach(
    world: Biogeography,
) -> None:
    beasts = [s for s in world.lineages.subjects if s.domain.animal]
    assert beasts
    assert world.animals.max() <= len(beasts)
    # Most of the land is alive. Silence is the exception.
    assert np.mean(world.animals > 0) > 0.6


def test_a_finer_map_keeps_its_kinds_and_adds_rarer_ones(world: Biogeography) -> None:
    window = WORLD.window((1.0e6, 3e5, 1.9e6, 1.05e6))

    def cover(x: Field, _: Field) -> Field:
        return np.where(x < 1.5e6, growing("steppe"), growing("broadleaf forest"))

    finer = develop(country(window, cover=cover), world)
    before = {s.id: s.domain for s in world.species.subjects}
    kept = [s for s in finer.species.subjects if s.id in before]
    fresh = [s for s in finer.species.subjects if s.id not in before]
    assert kept
    assert all(replace(s.domain, magic=()) == replace(before[s.id], magic=()) for s in kept)
    assert fresh
    assert max(s.domain.range_m2 for s in fresh) < max(d.range_m2 for d in before.values())
    assert {s.domain.lineage for s in fresh} <= {s.id for s in finer.lineages.subjects}
