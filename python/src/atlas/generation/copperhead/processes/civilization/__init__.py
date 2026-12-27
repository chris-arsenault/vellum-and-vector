"""Build the civilization field over the towns, roads and realms a map already has.

It is made the way rivers are. Country people leave their land by the easiest ground, their paths
join, and the country divides between the towns they end at. A finer map inherits the towns, the
paths and the wants that cross its edge, and works out the rest over its own ground.
"""

from collections.abc import Sequence
from dataclasses import dataclass
from functools import cached_property
from math import log
from uuid import UUID

import numpy as np
import shapely as geo
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask, key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.chance import fields
from atlas.generation.copperhead.grid import Grid, crossings
from atlas.generation.copperhead.processes.cultures.sampling import touched
from atlas.generation.copperhead.processes.realms.ground import RealmGround
from atlas.generation.copperhead.processes.settlements.land import (
    FRONTIER_M,
    Land,
    Town,
    busy,
    rise,
)
from atlas.generation.copperhead.products.civilization import (
    Bazaar,
    Civilization,
    Hearth,
    Paths,
    Want,
)
from atlas.generation.copperhead.products.cultures.people import Cultures, People
from atlas.generation.copperhead.products.cultures.traits import MagicStance
from atlas.generation.copperhead.products.realms import OVERLAND_WAY_KINDS, Realms, Way, Ways
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.subjects import Subject

from .journeys import NOWHERE, Journeys, Network, Sources, cells_of, easiest, rim

# Awkward ground is slow to cross, but its better corners can still be farmed, so a living there
# suffers by this power of what travel does.
SPOILT = 0.35
# Naismith's rule: climbing 600 m takes as long as walking 5 km on the flat.
CLIMB = 5_000.0 / 600.0
# A slope read over long steps misses the ups and downs between. Ground is rough at this power.
ROUGHNESS = 0.85
WALKED_M = 100.0
# Going on a made road, by boat on a river, and under sail, against walking on the flat.
ROAD_GOING, RIVER_GOING, SAIL_GOING = 0.45, 0.5, 0.2
# Loading a boat takes as long as this much walking, less where there is a harbour.
EMBARK_M = 25_000.0
# Snow and ice, thirst, and places people fear, as shares added to the going.
ICE_GOING, THIRST_GOING, FEAR_GOING = 5.0, 1.5, 3.0
# Rough country between the landforms a map can show. Each size of patch, from the broadest
# down, makes the going harder or easier by this much, and small patches matter as much as large.
BROKEN = 0.8
BROKEN_M = 90_000.0
# Going that puts nobody off, and how sharply people avoid anything worse.
EASY_GOING, SHUNNED = 1.0, 1.5
# Guards, customs and suspicion at a border.
BORDER_M = 15_000.0
# Doors through the Veil cost a few days' preparation.
DOOR_M = 60_000.0
# Country people carry produce about this far before it is eaten, sold or spoiled.
CARRIED_M = 60_000.0
# Merchants carry what the world wants several weeks.
TRADED_M = 800_000.0
# A town this large can finance half of what it wants.
BUYER_PEOPLE = 20_000.0
# A town already selling a good will open another source of it, less keenly than one lacking it.
SELLER_SHARE = 0.6
# Living country, in full square kilometres, that sends enough people by to keep a track busy.
TRODDEN_KM2 = 150.0
# Good land supports a few people whom no market reaches.
ALONE = 0.12
# Travellers on a busy road find and use nearly everything beside it, for an hour's walk around.
ROADSIDE = 0.8
ROADSIDE_M = 5_000.0
# Fewer travellers than this leave no custom behind them.
FAINT = 0.03
# An officer's word is half kept at this distance over level ground.
WRIT_M = 45_000.0
# Beside a border, two laws compete.
CONTESTED = 0.6
# Merchants' wants are worked out on ground this many cells coarser. This changes speed only.
MARKET_STRIDE = 4
WAYS_OF_LIFE = ("grain", "roots", "herds", "fishing", "mining", "wild")
# Every people does a little of everything.
ODD_JOBS = 0.05


@dataclass(frozen=True)
class Society:
    """The towns, roads, realms and peoples standing when the field is made."""

    settlements: Settlements
    ways: Ways | None
    realms: Realms | None
    cultures: Cultures

    def hearth(self, s: Subject[Settlement]) -> Hearth:
        ledger = self.ways.ledger_of(s.id) if self.ways else None
        wants: dict[str, float] = {}
        if ledger:
            purse = s.domain.population / (s.domain.population + BUYER_PEOPLE)
            wants = dict.fromkeys(ledger.exports, SELLER_SHARE * purse)
            wants |= dict.fromkeys((*ledger.strategic_resources, *ledger.imports), purse)
        local = self.realms.local_faiths_of(s.id) if self.realms else ()
        reach = Town(s.id, s.centre, s.domain.population, devout=False).reach_m
        return Hearth(
            s.id,
            s.domain.name,
            (s.centre.x, s.centre.y),
            s.domain.population,
            reach,
            s.domain.primary_culture,
            local[0][0] if local else s.domain.primary_faith,
            wants,
        )

    def hearths(self, known: tuple[Hearth, ...] = ()) -> tuple[Hearth, ...]:
        """Towns the parent map knew keep their place in the list, and new ones follow."""
        old = {h.id for h in known}
        return (
            *known,
            *(self.hearth(s) for s in self.settlements.places.resolved if s.id not in old),
        )

    def overland(self) -> list[tuple[BaseGeometry, Way]]:
        """Every road that people walk or drive."""
        if self.ways is None:
            return []
        return [
            (s.geometry, s.domain)
            for s in self.ways.routes.resolved
            if s.domain.kind in OVERLAND_WAY_KINDS and not s.geometry.is_empty
        ]

    def claims(self) -> tuple[BaseGeometry, ...]:
        """The ground each realm holds."""
        return tuple(self.realms.polity_geometries()) if self.realms else ()

    def governed(self) -> dict[UUID, int]:
        """The realm that holds each town."""
        if self.realms is None:
            return {}
        return {
            town: i
            for i, realm in enumerate(self.realms.polities.resolved)
            for town in realm.domain.settlement_ids
        }


@dataclass(frozen=True)
class Survey:
    """One map's ground and society, read together over the parent's field."""

    seed: int
    land: Land
    ground: RealmGround
    society: Society
    parent: Civilization | None = None
    boats: Field | None = None
    """How well each cell carries a boat along its river, against a great barge on still water."""

    # The ground people travel.

    @property
    def grid(self) -> Grid:
        return self.ground.atlas.grid

    @property
    def shape(self) -> tuple[int, int]:
        return self.ground.shape

    @property
    def cultures(self) -> Cultures:
        return self.society.cultures

    @cached_property
    def broken(self) -> Field:
        """Gullies, thickets and bogs too small to map. A finer map adds smaller ones."""
        x, y = self.grid.points()
        points = np.column_stack((x.ravel(), y.ravel()))
        total, breadth = np.zeros(x.size), BROKEN_M
        while breadth > self.grid.step:
            names = [key(self.seed, f"civilization.broken/{round(breadth)}")]

            def patches(q: Field, names: list[int] = names, breadth: float = breadth) -> Field:
                return fields("civilization.broken", names, q, breadth, 1)[0]

            total += BROKEN * self.ground.sample_field(points, patches)
            breadth /= 2
        return np.exp(total.reshape(self.shape))

    @cached_property
    def slope(self) -> Field:
        unseen = max(1.0, self.grid.step / WALKED_M) ** (1 - ROUGHNESS)
        return self.land.slope * unseen

    @cached_property
    def afloat(self) -> Mask:
        """Open water, whether sea or lake."""
        return ~self.ground.land_mask

    @property
    def ice(self) -> Mask:
        """Land under a glacier or an ice sheet."""
        return self.ground.ice_mask & self.ground.land_mask

    @cached_property
    def roads(self) -> tuple[Field, Field]:
        """How well made and how busy the road through each cell is."""
        lines = self.society.overland()
        shapes = [line for line, _ in lines]
        made = touched(self.grid, shapes, [0.5 + 0.5 * way.quality for _, way in lines])
        return made, touched(self.grid, shapes, [busy(way.traffic) for _, way in lines])

    @cached_property
    def thirst(self) -> Field:
        """How far travellers must carry their own water."""
        return rise(self.ground.aridity(), 0.35, 0.8) * (1 - self.land.waterside)

    @property
    def heights(self) -> Field:
        return self.ground.heights

    @cached_property
    def walk(self) -> Field:
        """What a metre of this ground is worth to someone on foot, with no road or boat."""
        g = self.ground
        return (
            (1 + CLIMB * self.slope)
            * g.eco_drag
            * self.broken
            * (1 + ICE_GOING * g.ice_mask + THIRST_GOING * self.thirst + FEAR_GOING * self.danger)
        )

    @cached_property
    def going(self) -> Field:
        """What a metre here is worth in metres of level walking."""
        g, walk = self.ground, self.walk
        if self.boats is not None:
            afloat = self.boats > 0
            walk = np.where(
                afloat, np.minimum(walk, RIVER_GOING / np.where(afloat, self.boats, 1.0)), walk
            )
        made, _ = self.roads
        walk = np.where(made > 0, np.minimum(walk, ROAD_GOING / np.maximum(made, 0.1)), walk)
        sail = SAIL_GOING * (1 + g.ocean_storminess + ICE_GOING * g.ice_mask)
        return np.where(self.afloat, sail, walk)

    @cached_property
    def ease(self) -> Field:
        """Share of the ground worth the trouble. Awkward ground is passed over beside any town."""
        return np.minimum(1.0, EASY_GOING / np.maximum(self.going, 1e-9)) ** SHUNNED

    @cached_property
    def nations(self) -> Indices:
        """The realm that claims each cell, or minus one where nobody does."""
        result = np.full(self.shape, -1, dtype=np.int64)
        x, y = self.grid.points()
        for i, shape in enumerate(self.society.claims()):
            if not shape.is_empty:
                result[geo.contains_xy(shape, x, y)] = i
        return result

    def away_from(self, shapes: Sequence[BaseGeometry]) -> Field:
        """How far each cell is from the nearest of some lines."""
        return self.land.distance_to(touched(self.grid, shapes) > 0)

    @property
    def wraps(self) -> bool:
        return self.ground.wraps

    @property
    def river(self) -> Field:
        return self.ground.river_nav

    @cached_property
    def streams(self) -> Mask:
        """Every watercourse the map draws, great or small."""
        rivers = [r for r in self.land.ground.river_geoms if not r.is_empty]
        return touched(self.grid, rivers) > 0

    def cells_at(self, x: Field, y: Field) -> tuple[Indices, Mask]:
        """The cell each point falls in, and whether it is on this map."""
        return cells_of(self.grid, x, y, self.period)

    def covers(self, at: XY) -> bool:
        return bool(cells_of(self.grid, np.array([at[0]]), np.array([at[1]]))[1].item())

    @cached_property
    def network(self) -> Network:
        doors = [
            (*self.ground.cell_of(v.entry), *self.ground.cell_of(v.exit))
            for v in self.ground.veil_links
            if self.covers(v.entry) and self.covers(v.exit)
        ]
        cols = self.shape[1]
        nations = np.where(self.afloat, -1, self.nations)
        return Network(
            self.grid,
            self.ground.wraps,
            self.going,
            {
                "shore": (self.afloat.astype(np.int64), EMBARK_M),
                "border": (nations, BORDER_M),
            },
            tuple((a * cols + b, c * cols + d, DOOR_M) for a, b, c, d in doors),
        )

    # Who the country looks to.

    @cached_property
    def hearths(self) -> tuple[Hearth, ...]:
        return self.society.hearths(self.parent.hearths if self.parent else ())

    @cached_property
    def period(self) -> float | None:
        """Breadth of the whole world, where a map may lie across its seam."""
        chart = self.ground.effective_chart()
        return chart.width if chart.cylindrical else None

    @cached_property
    def standing(self) -> tuple[Indices, Mask]:
        points = np.array([h.point for h in self.hearths]).reshape(-1, 2)
        return cells_of(self.grid, points[:, 0], points[:, 1], self.period)

    @cached_property
    def handicap(self) -> Field:
        """People pass a small market on the way to a great one, by the difference in reach."""
        reach = np.array([h.reach_m for h in self.hearths])
        return reach.max(initial=0.0) - reach

    def inherited(self, cost: Field, owner: Indices, start: Field) -> Sources:
        """Beyond the edge, the parent map already knows how far every town is."""
        if self.parent is None:
            return NOWHERE
        cells = rim(self.shape)
        x, y = (axis.ravel()[cells] for axis in self.grid.points())
        grid, wraps = self.parent.grid, self.parent.wraps
        whose = grid.nearest(owner, x, y, wraps=wraps)
        far = grid.linear(np.nan_to_num(cost, posinf=1e12), x, y, wraps=wraps)
        known = whose >= 0
        whose = whose[known]
        return Sources(cells[known], far[known] + start[whose], whose)

    @cached_property
    def home(self) -> Journeys:
        cells, inside = self.standing
        whose = np.flatnonzero(inside)
        here = Sources(cells[inside], self.handicap[inside], whose)
        if self.parent:
            beyond = self.inherited(self.parent.away, self.parent.hearth, self.handicap)
            here = here.joined(beyond)
        return self.network.journeys(here)

    @cached_property
    def away(self) -> Field:
        owner = self.home.owner
        held = np.where(owner >= 0, self.handicap[owner], 0.0) if self.hearths else 0.0
        return self.home.cost_m - held

    def of_hearth(self, values: Field) -> Field:
        """Each cell's share of something its own town decides."""
        if not values.size:
            return np.zeros(self.shape)
        return np.where(self.home.owner >= 0, values[self.home.owner], 0.0)

    @cached_property
    def peoples(self) -> list[People | None]:
        roster = {p.id: p.people for p in self.society.cultures.roster}
        return [roster.get(h.culture) if h.culture else None for h in self.hearths]

    # What holds people here, and what keeps them away.

    @cached_property
    def danger(self) -> Field:
        """Beasts, plague and silence. Refused magic is added once the people are known."""
        return np.maximum(self.land.dread, np.clip(self.ground.hazard_field, 0.0, 1.0) ** 2)

    @cached_property
    def refused(self) -> Field:
        fear = np.zeros(self.shape)
        for craft, strength in self.ground.magic.items():
            if strength.max() <= 0:
                continue
            refusing = np.array([float(refuses(p, craft)) for p in self.peoples])
            fear = np.maximum(fear, rise(strength, 0.2, 0.7) * self.of_hearth(refusing))
        return fear

    @cached_property
    def support(self) -> Field:
        """What this ground gives the people who live on it, by the livings they know."""
        land = self.land
        grass = (1 - land.woodland) * (1 - rise(self.ground.aridity(), 0.5, 0.9))
        gives = {
            "grain": land.fields,
            "roots": land.fields,
            "herds": 0.6 * grass * land.open_land,
            "fishing": land.waterside * land.open_land,
            "mining": self.ground.atlas.ground["metal"] * land.above_water,
            "wild": land.hunting,
        }
        result = np.zeros(self.shape)
        for way in WAYS_OF_LIFE:
            shares = np.array([p.livelihood.share(way) if p else ODD_JOBS for p in self.peoples])
            known = shares / (shares + USUAL_SHARE) if shares.size else shares
            result = 1 - (1 - result) * (1 - gives[way] * self.of_hearth(known))
        # Bog, scree and thicket take plots out of use even where the country looks open.
        return 1 - (1 - result) ** (self.broken**-SPOILT)

    @cached_property
    def market(self) -> Field:
        """How far a town's custom reaches along the way there."""
        reach = self.of_hearth(np.array([h.reach_m for h in self.hearths]))
        return np.exp(-self.away / np.maximum(reach, 1.0)) * self.ease

    @cached_property
    def flow(self) -> Field:
        """Living country upstream of each cell, in full square kilometres."""
        safe = (1 - self.danger) * (1 - self.refused)
        km2 = (self.grid.step / 1_000.0) ** 2
        given = self.support * (ALONE + (1 - ALONE) * self.market) * safe * km2
        return self.home.gather(given + self.arriving, CARRIED_M)

    @cached_property
    def arriving(self) -> Field:
        """People coming in over the edge, where the parent's paths enter."""
        result = np.zeros(self.shape)
        if self.parent is None:
            return result
        old = self.parent
        x, y = (axis.ravel() for axis in old.grid.points())
        target, going = old.paths.legs()
        period = len(old.grid.x) * old.grid.step if old.wraps else None
        entering, cells = crossings(self.grid, (x, y), (x[target], y[target]), period)
        cols = self.shape[1]
        reach = max(1, round(old.grid.step / self.grid.step))
        for source, cell in zip(entering.tolist(), cells.tolist(), strict=True):
            # The parent only knows the path to one of its own cells. It enters by the best ground.
            r, c = divmod(cell, cols)
            rows = slice(max(0, r - reach), r + reach + 1)
            across = slice(max(0, c - reach), c + reach + 1)
            nearby = self.going[rows, across]
            i, j = divmod(int(nearby.argmin()), nearby.shape[1])
            result[rows.start + i, across.start + j] += going.item(source)
        return result

    @cached_property
    def passing(self) -> Field:
        _, road = self.roads
        return 1 - (1 - road) * (1 - self.flow / (self.flow + TRODDEN_KM2))

    @cached_property
    def beside(self) -> Field:
        """Custom that travellers bring to the ground they can easily turn aside to."""
        busy_here = self.passing.ravel()
        cells = np.flatnonzero(busy_here > FAINT)
        cost = -ROADSIDE_M * np.log(busy_here[cells])
        off = self.network.journeys(Sources(cells, cost, cells))
        return np.exp(-off.cost_m / ROADSIDE_M)

    @cached_property
    def law_journeys(self) -> Journeys:
        governed = self.society.governed()
        cells, inside = self.standing
        whose = np.array([governed.get(h.id, -1) for h in self.hearths], dtype=np.int64)
        seats = inside & (whose >= 0)
        here = Sources(cells[seats], np.zeros(int(seats.sum())), whose[seats])
        if (old := self.parent) and (claims := self.society.claims()):
            realm = np.full(old.away.shape, 0, dtype=np.int64)
            none = np.zeros(len(claims))
            here = here.joined(self.inherited(old.lawful_m, realm, none))
        return self.network.journeys(here)

    @cached_property
    def frontier(self) -> Field:
        """Country within a morning's ride of another realm, or of nobody's land."""
        edges = [b for g in self.society.claims() if not (b := g.boundary).is_empty]
        away = self.away_from(edges)
        return np.exp(-((away / FRONTIER_M) ** 2))

    @cached_property
    def law(self) -> Field:
        """A realm's word carries as far as its riders, and is disputed at its edge."""
        claimed = self.nations >= 0
        ridden = 1 - (1 - self.ease) * (1 - self.beside)
        kept = ridden / (1 + (self.law_journeys.cost_m / WRIT_M) ** 2)
        return np.where(claimed, kept * (1 - (1 - CONTESTED) * self.frontier), 0.0)

    @cached_property
    def contact(self) -> Field:
        empty = (1 - self.market) * (1 - ROADSIDE * self.beside)
        alone = ALONE * (1 + self.law) * self.support
        return (1 - empty * (1 - alone)) * (1 - self.danger) * (1 - self.refused)

    # What the wider world asks for.

    @cached_property
    def bazaar(self) -> Network:
        """The same ground at a merchant's scale, crossed by its easier quarter."""

        def easier(blocks: Field) -> Field:
            return np.quantile(blocks, 0.25, axis=2)

        stride = MARKET_STRIDE
        rows, cols = (n // stride for n in self.shape)
        half = (stride - 1) / 2 * self.grid.step
        grid = Grid(
            self.grid.x[::stride][:cols] + half,
            self.grid.y[::stride][:rows] + half,
            self.grid.step * stride,
        )
        water = easiest(self.afloat.astype(np.float64), stride, lambda b: b.mean(axis=2))
        water = np.rint(water)
        return Network(
            grid,
            self.ground.wraps and self.shape[1] % stride == 0,
            easiest(self.going, stride, easier),
            {"shore": (water.astype(np.int64), EMBARK_M)},
        )

    def wants(self) -> dict[str, Want]:
        goods = sorted({good for h in self.hearths for good in h.wants})
        return {good: self.want(good) for good in goods}

    def want(self, good: str) -> Want:
        """Every buyer's agents set out at once. Each cell hears the loudest offer."""
        grid = self.bazaar.grid
        buyers = [i for i, h in enumerate(self.hearths) if h.wants.get(good, 0.0) > 0]
        points = np.array([self.hearths[i].point for i in buyers]).reshape(-1, 2)
        cells, inside = cells_of(grid, points[:, 0], points[:, 1], self.period)
        keen = np.array([-TRADED_M * log(self.hearths[i].wants[good]) for i in buyers])
        ends = Sources(cells[inside], keen[inside], np.array(buyers, dtype=np.int64)[inside])
        if old := self.parent:
            edge = rim(self.bazaar.going.shape)
            x, y = (axis.ravel()[edge] for axis in grid.points())
            strength, whose = old.bazaar.heard(good, x, y)
            heard = (strength > 0) & (whose >= 0)
            cost = -TRADED_M * np.log(strength[heard])
            ends = ends.joined(Sources(edge[heard], cost, whose[heard]))
        reached = self.bazaar.journeys(ends)
        return Want(np.exp(-reached.cost_m / TRADED_M), reached.owner)

    def field(self) -> Civilization:
        return Civilization(
            self.grid,
            self.ground.wraps,
            self.hearths,
            self.home.owner,
            self.away,
            Paths(self.home.toward, self.flow),
            self.beside,
            self.contact,
            self.contact * self.support,
            self.law,
            self.law_journeys.cost_m,
            np.maximum(self.danger, self.refused),
            Bazaar(self.bazaar.grid, self.bazaar.wraps, self.wants()),
        )


# Share of a people's living at which a trade is as common among them as among peoples at large.
USUAL_SHARE = 0.15


def refuses(people: People | None, craft: Craft) -> bool:
    if people is None:
        return False
    return any(p.craft is craft and p.stance is MagicStance.REFUSED for p in people.magic.crafts)


__all__ = [
    "CARRIED_M",
    "DOOR_M",
    "EMBARK_M",
    "ROUGHNESS",
    "TRADED_M",
    "WALKED_M",
    "Journeys",
    "Network",
    "Society",
    "Sources",
    "Survey",
    "cells_of",
    "easiest",
    "rim",
]
