"""Towns, roads and realms on supplied ground, with the real civilization field over them."""

from collections.abc import Iterable
from uuid import UUID

import numpy as np
from shapely import Point
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.realms import PolityForm, WayKind
from atlas.generation.copperhead.catalogues.settlements import SettlementRole, tier_for_population
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.civilization import Society, Survey
from atlas.generation.copperhead.processes.cultures.sampling import Atlas
from atlas.generation.copperhead.processes.realms.ground import RealmGround
from atlas.generation.copperhead.processes.roads import Reach, Roads
from atlas.generation.copperhead.processes.settlements.ground import SettlementGround
from atlas.generation.copperhead.processes.settlements.land import Land
from atlas.generation.copperhead.products.civilization import Civilization
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.realms import Realm, Realms, TradeLedger, Way, Ways
from atlas.generation.copperhead.products.settlements import (
    Settlement,
    Settlements,
    SiteSupports,
)
from atlas.generation.copperhead.subjects import Family, Radii, Subject

type Box = tuple[float, float, float, float]
WIDE: Box = (-200_000.0, -100_000.0, 200_000.0, 100_000.0)
WIDE_STEP = 2_500.0
NO_CULTURES = Cultures(Family(), ())
NOBODY = Society(Settlements(Family()), None, None, NO_CULTURES)


def plain_country(
    frame: Box = WIDE, step: float = WIDE_STEP, ridge: tuple[float, float] | None = None
) -> SettlementGround:
    """Even green country. A ridge runs north at one x, with a single pass at one y."""
    xs = np.arange(frame[0] + step / 2, frame[2], step)
    ys = np.arange(frame[1] + step / 2, frame[3], step)
    x, y = np.meshgrid(xs, ys)
    even = np.ones(x.shape)
    heights = 100 * even
    if ridge:
        gap = 1 - np.exp(-(((y - ridge[1]) / 8_000.0) ** 2))
        heights = heights + 3_500.0 * gap * np.exp(-(((x - ridge[0]) / 8_000.0) ** 2))
    atlas = Atlas(
        grid=Grid(xs, ys, step),
        wraps=False,
        dry=even > 0,
        marine=even < 0,
        heights=heights,
        weather={
            "warmth_c": 15 * even,
            "season_c": 12 * even,
            "rain_m": even,
            "aridity": 0.2 * even,
        },
        ground={
            "fertility": 0.6 * even,
            "wooded": 0.2 * even,
            "stone": 0.2 * even,
            "clay": 0.2 * even,
            "metal": 0.1 * even,
        },
        access={"coast": 0 * even, "river": 0 * even, "beasts": 0.2 * even},
        magic=dict.fromkeys(Craft, 0 * even),
    )
    return SettlementGround(atlas, (), float(even.sum()) * (step / 1_000) ** 2)


def quiet_ground(ground: SettlementGround) -> RealmGround:
    """The same country in calm weather, with no hazard but its own animals."""
    calm = np.zeros(ground.shape)
    return RealmGround(
        atlas=ground.atlas,
        period=None,
        ocean_east=calm,
        ocean_north=calm,
        ocean_storminess=calm,
        wind_east=calm,
        wind_north=calm,
        ice_mask=calm > 0,
        river_nav=calm,
        eco_drag=np.ones(ground.shape),
        hazard_field=calm,
        hazards=(),
        resources=(),
        veil_links=(),
        ecosystems=(),
    )


def field_over(
    ground: SettlementGround,
    society: Society = NOBODY,
    parent: Civilization | None = None,
    seed: int = 1,
) -> Civilization:
    return Survey(seed, Land(ground), quiet_ground(ground), society, parent).field()


def roadwork(
    ground: RealmGround,
    society: Society,
    parent_step_m: float | None = None,
    seed: int = 1,
    rivers: Iterable[Reach] = (),
) -> Roads:
    """Road builders on this ground, before any road is laid."""
    country = SettlementGround(ground.atlas, (), 1.0)
    survey = Survey(seed, Land(country), ground, society, None)
    return Roads(survey, society.settlements.places.resolved, parent_step_m, tuple(rivers))


def town(number: int, at: tuple[float, float], people: int = 9_000) -> Subject[Settlement]:
    uid = UUID(int=number)
    place = Settlement(
        id=uid,
        name=f"Town {number}",
        tier=tier_for_population(people),
        role=SettlementRole.MARKET,
        secondary_roles=(),
        population=people,
        density_km2=0.0,
        urban_capable=True,
        catchment_km=0.0,
        supports=SiteSupports(),
        causes=(),
    )
    return Subject(uid, Point(at), Radii(5_000.0, 5_000.0), place, body=Point(at))


def places(*towns: Subject[Settlement]) -> Settlements:
    return Settlements(Family(subjects=towns))


def roads(
    lines: Iterable[BaseGeometry] = (), wants: Iterable[TradeLedger] = (), traffic: float = 140.0
) -> Ways:
    laid = tuple(
        Subject(
            UUID(int=5_000 + i),
            line.centroid,
            Radii(10_000.0, 50_000.0),
            Way(
                id=UUID(int=5_000 + i),
                first=UUID(int=1),
                second=UUID(int=2),
                kind=WayKind.IMPERIAL_HIGHWAY,
                length_km=line.length / 1_000,
                travel_days=1.0,
                return_days=1.0,
                traffic=traffic,
                quality=0.8,
            ),
            body=line,
        )
        for i, line in enumerate(lines)
    )
    return Ways(Family(subjects=laid), tuple(wants))


def wanting(number: int, *goods: str) -> TradeLedger:
    """What one town's merchants look for."""
    return TradeLedger(UUID(int=number), (), goods, (), 1.0, 1.0)


def realm(number: int, ground: BaseGeometry, *held: int) -> Subject[Realm]:
    uid = UUID(int=number)
    towns = tuple(UUID(int=h) for h in held)
    state = Realm(uid, f"Realm {number}", PolityForm.FEUDAL_KINGDOM, towns[0], towns)
    return Subject(uid, ground.centroid, Radii(60_000.0, 120_000.0), state, body=ground)


def realms(*held: Subject[Realm]) -> Realms:
    return Realms(Family(subjects=held))
