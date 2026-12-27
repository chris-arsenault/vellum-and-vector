"""Places are founded by someone, often far away, who wants a particular thing that is here."""

from dataclasses import dataclass, replace
from functools import cache
from uuid import UUID

import numpy as np
from shapely import LineString, Point, box
from shapely.geometry.base import BaseGeometry
from societies import NO_CULTURES, field_over, places, roads, town, wanting
from societies import realms as held_by

from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.realms import PolityForm
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementControls,
    SettlementRole,
)
from atlas.generation.copperhead.catalogues.ventures import Aim
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.civilization import Society
from atlas.generation.copperhead.processes.cultures import settle
from atlas.generation.copperhead.processes.cultures.sampling import Atlas
from atlas.generation.copperhead.processes.settlements import place
from atlas.generation.copperhead.processes.settlements.ground import (
    Haunt,
    LocusKind,
    PhysicalLocus,
    SettlementGround,
)
from atlas.generation.copperhead.processes.settlements.land import Road, Town
from atlas.generation.copperhead.processes.settlements.powers import Power, Powers
from atlas.generation.copperhead.processes.settlements.surroundings import Surroundings
from atlas.generation.copperhead.processes.settlements.ventures import (
    Founded,
    Prospectus,
    Settling,
    Venture,
)
from atlas.generation.copperhead.products.civilization import Civilization
from atlas.generation.copperhead.products.cultures.people import People
from atlas.generation.copperhead.products.cultures.traits import (
    CraftPractice,
    MagicProfile,
    MagicStance,
    WarStance,
)
from atlas.generation.copperhead.products.realms import Realm
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.scale import Quality, Scale
from atlas.generation.copperhead.subjects import Radii, Subject

STEP = 1_500.0
FRAME = (-120_000.0, -60_000.0, 120_000.0, 60_000.0)
RESOLVE_M = 1_100.0
WEST = box(-120_000.0, -60_000.0, 0.0, 60_000.0)
EAST = box(0.0, -60_000.0, 120_000.0, 60_000.0)
CAPITAL = town(101, (-60_000.0, 0.0), 30_000)
FAR_AWAY = box(500_000.0, 0.0, 700_000.0, 200_000.0)


def _country(
    loci: tuple[PhysicalLocus, ...] = (),
    magic: dict[Craft, tuple[float, float]] | None = None,
    haunts: tuple[Haunt, ...] = (),
    frame: tuple[float, float, float, float] = FRAME,
    step: float = STEP,
) -> SettlementGround:
    """Even, green, gently watered country, with nothing in it but what a test puts there."""
    xs = np.arange(frame[0], frame[2], step)
    ys = np.arange(frame[1], frame[3], step)
    x, y = np.meshgrid(xs, ys)
    flat = np.ones(x.shape)
    fields = {
        craft: np.exp(-(((x - at[0]) ** 2 + (y - at[1]) ** 2) / 15_000.0**2))
        for craft, at in (magic or {}).items()
    }
    atlas = Atlas(
        grid=Grid(xs, ys, step),
        wraps=False,
        dry=flat > 0,
        marine=flat < 0,
        heights=100 * flat,
        weather={
            "warmth_c": 15 * flat,
            "season_c": 12 * flat,
            "rain_m": flat,
            "aridity": 0.2 * flat,
        },
        ground={
            "fertility": 0.6 * flat,
            "wooded": 0.2 * flat,
            "stone": 0.2 * flat,
            "clay": 0.2 * flat,
            "metal": 0.1 * flat,
        },
        access={"coast": 0 * flat, "river": 0 * flat, "beasts": 0.2 * flat},
        magic=fields,
    )
    return SettlementGround(atlas, loci, 28_800.0, haunts=haunts)


@cache
def _people() -> People:
    ground = _country()
    view = View(Scale(bounds=FRAME, quality=Quality.DRAFT), box(*FRAME), None)
    roster = settle(view, ground.atlas.survey(5), seed=5, options=CultureControls()).roster
    return roster[0].people


@cache
def _town() -> Settlement:
    ground = _country((PhysicalLocus((0.0, 0.0), LocusKind.CONFLUENCE, 0.9),))
    view = View(Scale(bounds=FRAME, quality=Quality.DRAFT), box(*FRAME), None)
    cultures = settle(view, ground.atlas.survey(5), seed=5, options=CultureControls())
    controls = SettlementControls(density=1.0)
    return place(view, ground, cultures, seed=5, controls=controls).places.resolved[0].domain


def _realm(
    number: int,
    ground: BaseGeometry,
    *,
    rivals: tuple[int, ...] = (),
    crafts: tuple[tuple[Craft, MagicStance], ...] = (),
) -> Power:
    practices = tuple(CraftPractice(c, stance, 0.02, "guild", 0.5) for c, stance in crafts)
    people = replace(_people(), magic=MagicProfile(practices, None))
    people = replace(people, war=replace(people.war, stance=WarStance.CONQUER))
    uid = UUID(int=number)
    realm = Realm(
        id=uid,
        name=f"Realm {number}",
        form=PolityForm.FEUDAL_KINGDOM,
        capital_id=UUID(int=number + 100),
        settlement_ids=(),
        population=900_000,
        rural_population=300_000,
        rivals=tuple(UUID(int=r) for r in rivals),
    )
    size = Radii(100_000.0, 100_000.0)
    return Power(Subject(uid, ground.centroid, size, realm, body=ground), people, None)


@dataclass(frozen=True)
class Buyer:
    """A great town far off the map, and the good its merchants look for."""

    good: str
    at: tuple[float, float]


@cache
def _abroad(buyer: Buyer) -> Civilization:
    """The world map's field, with the buyer standing in it."""
    wide = _country(frame=(-1_000_000.0, -400_000.0, 3_400_000.0, 400_000.0), step=20_000.0)
    port = town(900, buyer.at, 90_000)
    return field_over(
        wide, Society(places(port), roads(wants=[wanting(900, buyer.good)]), None, NO_CULTURES)
    )


def _ventures(
    ground: SettlementGround,
    realms: tuple[Power, ...] = (),
    buyer: Buyer | None = None,
    resolve_m: float = RESOLVE_M,
    towns: tuple[Subject[Settlement], ...] = (),
) -> tuple[Surroundings, tuple[Venture, ...]]:
    line = LineString([(-120_000.0, 0.0), (120_000.0, 0.0)])
    shapes = tuple(r.ground for r in realms)
    held = held_by(*(r.realm for r in realms))
    society = Society(places(*towns), roads([line], traffic=40.0), held, NO_CULTURES)
    civil = field_over(ground, society, _abroad(buyer) if buyer else None)
    standing = tuple(Town(t.id, t.centre, t.domain.population, devout=False) for t in towns)
    land = Surroundings(ground, standing, (Road(line, 40.0),), (), shapes, civil, {})
    return land, Prospectus(3, box(*FRAME), land, Powers(realms, {}, {}), resolve_m).ventures()


def _found(
    ground: SettlementGround,
    realms: tuple[Power, ...] = (),
    buyer: Buyer | None = None,
    answered: frozenset[str] = frozenset(),
) -> tuple[Founded, ...]:
    land, ventures = _ventures(ground, realms, buyer)
    return Settling(land, RESOLVE_M, frozenset(), answered).found(ventures)


def _aims(places: tuple[Founded, ...], aim: Aim) -> list[Venture]:
    return [v for p in places for v in p.ventures if v.aim is aim]


def _haunt(*traits: str, across: float = 24_000.0, number: int = 77) -> Haunt:
    home = Point(-60_000.0, 20_000.0).buffer(across / 2)
    return Haunt(UUID(int=number), "Great herd", traits, dangerous=False, home=home, parts={})


def test_a_city_off_the_map_opens_a_mine_here_only_for_what_it_wants() -> None:
    ore = PhysicalLocus((40_000.0, 30_000.0), LocusKind.RESOURCE, 0.9, "Iron", 4_000.0)
    ground = _country((ore,))
    far = (400_000.0, 0.0)
    wanted = _found(ground, buyer=Buyer("Iron", far))
    works = _aims(wanted, Aim.WORK)
    assert len(works) == 1
    assert "Town 900" in works[0].why
    assert wanted[0].at.distance(Point(ore.point)) < 10_000.0
    assert not _aims(_found(ground, buyer=Buyer("Silver", far)), Aim.WORK)
    distant = _aims(_found(ground, buyer=Buyer("Iron", (3_000_000.0, 0.0))), Aim.WORK)
    assert not distant or distant[0].people < works[0].people / 4


def test_a_harbour_grows_where_ships_put_in() -> None:
    plain = _country()
    x, _ = plain.grid.points()
    coast = replace(plain, atlas=replace(plain.atlas, dry=x < 60_000.0, marine=x >= 60_000.0))
    call = (59_000.0, 30_000.0)
    lane = Road(LineString([(90_000.0, -60_000.0), call, (90_000.0, 60_000.0)]), 80.0, (), (call,))
    quiet, _ = _ventures(coast)

    def ports(sailing: Road) -> list[Founded]:
        land = replace(quiet, lanes=(sailing,))
        sent = Prospectus(3, box(*FRAME), land, Powers((), {}, {}), RESOLVE_M).ventures()
        places = Settling(land, RESOLVE_M, frozenset()).found(sent)
        return [p for p in places if _aims((p,), Aim.PROVISION)]

    assert [p.at.distance(Point(call)) < 15_000.0 for p in ports(lane)] == [True]
    assert not ports(replace(lane, calls=()))


def test_a_standing_metropolis_serves_ports_inside_its_built_footprint() -> None:
    """A ship call on a standing city's own waterfront does not spawn a duplicate harbor inside it."""
    plain = _country()
    x, _ = plain.grid.points()
    coast = replace(plain, atlas=replace(plain.atlas, dry=x < 60_000.0, marine=x >= 60_000.0))
    city_at = Point(56_500.0, 30_000.0)
    metropolis = Town(UUID(int=99), city_at, 250_000, devout=False, extent_m=8_500.0)
    dock_call = (59_000.0, 30_000.0)
    distant_call = (59_000.0, -35_000.0)
    lane = Road(
        LineString([(90_000.0, -60_000.0), distant_call, dock_call, (90_000.0, 60_000.0)]),
        80.0,
        (),
        (dock_call, distant_call),
    )
    quiet, _ = _ventures(coast)
    land = replace(quiet, towns=(metropolis,), lanes=(lane,))
    sent = Prospectus(3, box(*FRAME), land, Powers((), {}, {}), RESOLVE_M).ventures()
    places = Settling(land, RESOLVE_M, frozenset()).found(sent)
    harbours = [p for p in places if _aims((p,), Aim.PROVISION)]
    assert harbours
    assert all(p.at.distance(city_at) > metropolis.extent_m for p in harbours)
    assert any(p.at.distance(Point(distant_call)) < 15_000.0 for p in harbours)


def test_a_town_grows_where_goods_change_from_cart_to_barge() -> None:
    plain = _country()
    landing = (-59_000.0, 30_000.0)
    river = LineString([(-150_000.0, 30_000.0), landing, (150_000.0, 30_000.0)])
    watered = replace(plain, river_geoms=(river,))
    quiet, _ = _ventures(watered)

    def towns(traffic: float) -> list[Founded]:
        boats = Road(river, traffic, ("Salt",), (landing,), river=True)
        land = replace(quiet, lanes=(boats,))
        sent = Prospectus(3, box(*FRAME), land, Powers((), {}, {}), RESOLVE_M).ventures()
        places = Settling(land, RESOLVE_M, frozenset()).found(sent)
        return [p for p in places if _aims((p,), Aim.PROVISION)]

    [busy] = towns(80.0)
    assert busy.role is SettlementRole.RIVER_HUB
    assert busy.at.distance(Point(landing)) < 15_000.0
    assert not towns(0.01)


def test_divers_work_the_best_beds_they_can_reach_in_a_day() -> None:
    ground = _country()
    x, _ = ground.grid.points()
    coast = replace(ground, atlas=replace(ground.atlas, dry=x < 0, marine=x >= 0))
    rich = PhysicalLocus((70_000.0, 0.0), LocusKind.RESOURCE, 1.0, "Dye shell", 4_000.0)
    poor = PhysicalLocus((8_000.0, 30_000.0), LocusKind.RESOURCE, 0.4, "Dye shell", 4_000.0)
    buyer = Buyer("Dye shell", (-300_000.0, 0.0))
    ports = _found(replace(coast, loci=(rich, poor)), buyer=buyer)
    assert [p.role for p in ports] == [SettlementRole.HARBOR]
    assert ports[0].at.distance(Point(poor.point)) < 25_000.0
    assert not _aims(_found(replace(coast, loci=(rich,)), buyer=buyer), Aim.WORK)


def test_holy_ground_is_a_shrine_until_its_rulers_forbid_it() -> None:
    ground = _country((PhysicalLocus((-60_000.0, 30_000.0), LocusKind.SANCTUARY, 0.9),))
    open_faith = _found(ground, (_realm(1, WEST),))
    refused = _found(ground, (_realm(1, WEST, crafts=((Craft.HALLOWED, MagicStance.REFUSED),)),))
    assert _aims(open_faith, Aim.WORSHIP)
    assert not _aims(open_faith, Aim.HIDE)
    hidden = _aims(refused, Aim.HIDE)
    assert not _aims(refused, Aim.WORSHIP)
    assert hidden[0].role is SettlementRole.MONASTERY
    assert hidden[0].people < _aims(open_faith, Aim.WORSHIP)[0].people / 2


def test_magic_draws_its_practitioners_from_abroad_unless_the_land_refuses_them() -> None:
    ground = _country(magic={Craft.AURORA: (-60_000.0, 20_000.0)})
    scholars = _realm(2, FAR_AWAY, crafts=((Craft.AURORA, MagicStance.PRACTISED),))
    tolerant = _aims(_found(ground, (_realm(1, WEST), scholars)), Aim.CRAFT)
    assert [v.why for v in tolerant] == ["works aurora for Realm 2 on the land of Realm 1"]
    hostile = _realm(1, box(*FRAME), crafts=((Craft.AURORA, MagicStance.REFUSED),))
    assert not _aims(_found(ground, (hostile, scholars)), Aim.CRAFT)


def test_forts_stand_on_the_border_an_enemy_would_cross() -> None:
    ground = _country()
    enemies = _found(ground, (_realm(1, WEST, rivals=(2,)), _realm(2, EAST, rivals=(1,))))
    forts = [p for p in enemies if p.role is SettlementRole.FORTRESS]
    assert forts
    assert all(abs(p.at.x) < 45_000.0 for p in forts)
    friends = _found(ground, (_realm(1, WEST), _realm(2, EAST)))
    assert not _aims(friends, Aim.GUARD)


def test_an_enemy_far_off_the_map_is_watched_by_fewer_soldiers() -> None:
    def soldiers(rival_ground: BaseGeometry) -> float:
        _, sent = _ventures(
            _country(), (_realm(1, WEST, rivals=(2,)), _realm(2, rival_ground, rivals=(1,)))
        )
        return sum(v.people for v in sent if v.aim is Aim.GUARD and v.why.startswith("Realm 1"))

    distant = box(2_000_000.0, -60_000.0, 2_200_000.0, 60_000.0)
    assert soldiers(EAST) > 3 * soldiers(distant) > 0


SILVER = PhysicalLocus((-60_000.0, 20_000.0), LocusKind.RESOURCE, 0.9, "Silver", 4_000.0)


def test_founders_who_want_the_same_ground_share_one_place() -> None:
    ground = _country((SILVER,), haunts=(_haunt("salts its bed", across=3_000.0),))
    places = _found(ground, buyer=Buyer("Silver", (300_000.0, 0.0)))
    assert len(places) == 1
    assert {v.aim for v in places[0].ventures} == {Aim.WORK, Aim.TAKE}


def test_founders_with_a_wide_choice_lean_towards_ground_others_want() -> None:
    def beside_the_silver(good: str) -> int:
        near = 0
        for number in range(40):
            ground = _country((SILVER,), haunts=(_haunt("salts its bed", number=number),))
            places = _found(ground, buyer=Buyer(good, (300_000.0, 0.0)))
            near += sum(
                p.at.distance(Point(SILVER.point)) < 4_000.0
                for p in places
                if any(v.aim is Aim.TAKE for v in p.ventures)
            )
        return near

    assert beside_the_silver("Silver") > 1.5 * beside_the_silver("Tin")


def test_one_herd_founds_one_place_and_a_finer_map_founds_no_second() -> None:
    ground = _country(haunts=(_haunt("salts its bed", "prized horns", "blood heals"),))
    taken = _aims(_found(ground), Aim.TAKE)
    assert len(taken) == 1
    assert not _aims(_found(ground, answered=frozenset({taken[0].why})), Aim.TAKE)


def test_people_keep_away_from_beasts_that_kill() -> None:
    calm = _ventures(_country(haunts=(_haunt("prized horns"),)))[0]
    grim = _ventures(_country(haunts=(_haunt("kills on sight"),)))[0]
    at = calm.ground.cell_of((-60_000.0, 20_000.0))
    away = calm.ground.cell_of((60_000.0, 0.0))
    assert grim.peopled.item(at) < 0.6 * calm.peopled.item(at)
    assert grim.peopled.item(away) == calm.peopled.item(away)


def test_a_realm_governs_its_own_ground_in_towns_of_unequal_size() -> None:
    _, sent = _ventures(_country(), (_realm(1, WEST),), towns=(CAPITAL,))
    seats = [v for v in sent if v.aim is Aim.GOVERN]
    assert len(seats) > 3
    x = _country().grid.points()[0]
    assert all(x.ravel()[int(v.worth.argmax())] < 0 for v in seats)
    sizes = sorted(v.people for v in seats)
    assert sizes[-1] > 3 * sizes[0]


def test_a_broad_map_names_only_broad_districts() -> None:
    realm = (_realm(1, box(*FRAME)),)
    broad = [
        v
        for v in _ventures(_country(), realm, resolve_m=5_600.0, towns=(CAPITAL,))[1]
        if v.aim is Aim.GOVERN
    ]
    fine = [v for v in _ventures(_country(), realm, towns=(CAPITAL,))[1] if v.aim is Aim.GOVERN]
    assert 0 < len(broad) < len(fine) / 1.5


def test_boats_find_landings_on_a_wide_lake_and_none_on_a_pond() -> None:
    plain = _country()
    x, y = plain.grid.points()

    def landings(radius: float, *, sea: bool = False) -> list[Founded]:
        dry = np.hypot(x, y - 5_000.0) > radius
        water = replace(plain.atlas, dry=dry, marine=~dry & sea)
        land, sent = _ventures(replace(plain, atlas=water), towns=(CAPITAL,))
        places = Settling(land, RESOLVE_M, frozenset()).found(sent)
        return [p for p in places if _aims((p,), Aim.PROVISION)]

    ports = landings(25_000.0)
    assert len(ports) >= 2
    assert all(abs(p.at.distance(Point(0.0, 5_000.0)) - 25_000.0) < 6_000.0 for p in ports)
    assert all(p.role is SettlementRole.HARBOR for p in ports)
    assert sum(p.people for p in landings(3_000.0)) < 0.2 * sum(p.people for p in ports)
    assert not landings(25_000.0, sea=True)
