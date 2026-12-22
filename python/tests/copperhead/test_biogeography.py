"""Animals are placed where the ground gives them a reason to be and a use to a map."""

from collections.abc import Callable
from dataclasses import replace
from uuid import UUID

import numpy as np
import pytest
import shapely as geo

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, LANDSCAPES
from atlas.generation.copperhead.catalogues.wildlife import ANCHORS, USES
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.biogeography import Inputs, Stream, develop
from atlas.generation.copperhead.processes.biogeography.animals import Bestiary
from atlas.generation.copperhead.processes.biogeography.fish import Fish
from atlas.generation.copperhead.processes.biogeography.ground import Ground
from atlas.generation.copperhead.processes.biogeography.herds import Herds
from atlas.generation.copperhead.processes.biogeography.maker import Maker
from atlas.generation.copperhead.products.biogeography import Animal, Biogeography, Site
from atlas.generation.copperhead.products.ecosystems import Downwind, Earth, Ecosystems, Felt
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.subjects import Family, Subject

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
    warmth = mean_c(x, y)
    return Inputs(
        7,
        view,
        WORLD,
        surface,
        marine,
        nothing,
        warmth + 8,
        warmth - 8,
        nothing,
        nothing,
        np.where(marine, 0.3, 0.0),
        (),
        wraps=False,
        ecosystems=made,
    )


def maker(inputs: Inputs) -> Maker:
    ground = Ground(inputs)
    return Maker(ground, Bestiary(ground))


def bridged(x: Field, y: Field) -> Field:
    """Two lands joined only by a neck through the deep sea between them."""
    sea = (np.abs(x - 1.5e6) < 1e5) & (np.abs(y - 7.5e5) > 6e4)
    return np.where(sea, -2_000.0, 200.0)


def colder_east(x: Field, _: Field) -> Field:
    # The east starves animals in winter and the west does not.
    return np.where(x > 1.5e6, -2.0, 16.0)


def ends(sites: tuple[Subject[Site], ...]) -> list[float]:
    return [s.centre.x for s in sites if s.domain.kind == "pasture"]


def test_a_herd_is_placed_where_its_seasons_are_joined_by_one_narrow_way() -> None:
    journeys = Herds(maker(country(heights=bridged, mean_c=colder_east))).options()
    over = [j for j in journeys if len({x > 1.5e6 for x in ends(j.sites)}) > 1]
    assert over
    best = max(over, key=lambda j: j.value).subject.domain
    x, y = best.moment
    assert abs(x - 1.5e6) < 1.6e5
    assert abs(y - 7.5e5) < 1.2e5


def test_open_country_gives_a_herd_no_crossing_worth_marking() -> None:
    assert not Herds(maker(country(mean_c=colder_east))).options()


def river(*falls: tuple[float, float]) -> tuple[Stream, ...]:
    """A river running west to the sea in two reaches."""
    mouth, head = UUID(int=1), UUID(int=2)
    lower = geo.LineString([(1.2e6, 7e5), (2e5, 7e5)])
    upper = geo.LineString([(2.2e6, 7e5), (1.2e6, 7e5)])
    return (
        Stream(mouth, lower, None, from_open_water=True, discharge=900.0, gradient=0.001),
        Stream(
            head, upper, mouth, from_open_water=False, discharge=500.0, gradient=0.004, falls=falls
        ),
    )


def coast(x: Field, _: Field) -> Field:
    return np.where(x < 2e5, -400.0, x / 5_000)


def watered(streams: tuple[Stream, ...]) -> Inputs:
    return replace(country(heights=coast), streams=streams)


def test_fish_bunch_below_the_falls_that_stop_them_and_swim_past_low_ones() -> None:
    stopped = Fish(maker(watered(river((6e5, 40.0))))).options()
    passed = Fish(maker(watered(river((6e5, 2.0))))).options()
    assert "Falls" in stopped[0].subject.domain.purpose.because
    assert abs(stopped[0].subject.domain.moment[0] - 1.6e6) < 4e4
    assert "Falls" not in passed[0].subject.domain.purpose.because
    assert stopped[0].value > passed[0].value


def test_a_river_that_never_reaches_open_water_has_no_run() -> None:
    dry = tuple(replace(s, from_open_water=False) for s in river())
    assert not Fish(maker(watered(dry))).options()


def test_an_animal_is_named_from_how_it_lives_and_its_size() -> None:
    assert Animal("grazer", "cold", "horned", 4_000.0).title == "Giant shaggy horned grazer"
    assert Animal("hunter", "nothing", "silver", 5.0, body_key="fish").title == "Silver fish"


@pytest.fixture(scope="module")
def world() -> Biogeography:
    return develop(settled(WORLD))


def settled(scale: Scale) -> Inputs:
    def cover(x: Field, y: Field) -> Field:
        dry = np.where(y > 9e5, growing("stone desert"), growing("steppe"))
        return np.where(x < 7e5, growing("broadleaf forest"), dry)

    made = country(scale, bridged, colder_east, cover)
    x, y = made.surface.grid.points()
    marsh = np.where(np.hypot(x - 5e5, y - 1.1e6) < 9e4, 0.8, 0.0)
    return replace(made, wetland=marsh, streams=river((6e5, 40.0)))


def test_every_population_has_a_use_and_a_reason_of_its_own(world: Biogeography) -> None:
    majors = [s.domain for s in world.populations.subjects if s.domain.kin is None]
    assert majors
    assert {p.purpose.use_key for p in majors} <= set(USES)
    assert len({(p.role_key, p.purpose.because) for p in majors}) == len(majors)


def test_a_giant_hunter_waits_where_running_fish_bunch_up(world: Biogeography) -> None:
    runs = [s for s in world.populations.subjects if s.domain.role_key == "run"]
    hunters = [
        s
        for s in world.populations.subjects
        if s.domain.purpose.because == ANCHORS["falls"].because
    ]
    assert runs
    assert hunters
    assert hunters[0].geometry.buffer(3e4).contains(runs[0].centre)
    assert hunters[0].domain.animal.kg > 1_000


def test_most_land_holds_no_marked_population(world: Biogeography) -> None:
    stay = [
        s.geometry
        for s in world.populations.subjects
        if s.domain.role_key in {"megafauna", "resident"} and not s.domain.at_sea
    ]
    assert geo.union_all(stay).area < 0.35 * WORLD.frame.area


def test_a_finer_map_keeps_what_it_was_given_and_adds_smaller_populations(
    world: Biogeography,
) -> None:
    window = WORLD.window((1.0e6, 3e5, 2.0e6, 9e5))
    finer = develop(settled(window), world)
    before = {s.id: s.domain for s in world.populations.subjects}
    kept = [s for s in finer.populations.subjects if s.id in before]
    fresh = [s for s in finer.populations.subjects if s.id not in before]
    assert kept
    assert all(s.domain == before[s.id] for s in kept)
    held = [s.geometry.area for s in fresh if s.domain.role_key == "megafauna"]
    wide = [s.geometry.area for s in world.populations.subjects if s.domain.role_key == "megafauna"]
    assert fresh
    assert max(held, default=0.0) < max(wide)
    # The parent's sites stay with the populations that use them.
    owners = {s.id for s in finer.populations.subjects}
    assert all(s.parent in owners for s in finer.sites.subjects)


def test_no_herd_walks_over_an_ice_sheet() -> None:
    open_way = country(heights=bridged, mean_c=colder_east)
    x, _ = open_way.surface.grid.points()
    sheet = np.abs(x - 1.5e6) < 1e5
    grown = open_way.ecosystems
    bare = replace(grown, cover=np.where(sheet, -1, grown.cover))
    iced = replace(open_way, ice_m=np.where(sheet, 900.0, 0.0), ecosystems=bare)
    assert Herds(maker(open_way)).options()
    journeys = Herds(maker(iced)).options()
    assert all(len({x > 1.5e6 for x in ends(j.sites)}) == 1 for j in journeys)
