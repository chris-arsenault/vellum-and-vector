"""What the ground itself offers anyone who lives on it, and how far its towns reach."""

from collections.abc import Mapping
from dataclasses import dataclass
from functools import cached_property
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import Point
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import XY, Field, Mask
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.cultures.sampling import touched
from atlas.generation.copperhead.spatial import union

from .ground import GREAT_M3S, Haunt, PhysicalLocus, SettlementGround

# A day's walk out and back supplies a market town of this many people.
MARKET_REACH_M = 24_000.0
MARKET_PEOPLE = 2_000.0
# Feeding more mouths takes more land, but the wider ring also holds more of it.
REACH_GROWTH = 0.3
# Traffic at which a road is busy for its country.
BUSY_TRAFFIC = 40.0
FRONTIER_M = 12_000.0
# Nobody drops in on a place this many hours from the next town.
QUIET_TOWN_M = 16_000.0
WATERSIDE_M = 2_500.0
# Height that people lift water by hand, ditch or shallow well.
DITCH_M = 12.0
# A loaded cart must stop each night wherever it is, and does better beside water.
PLAIN_STOP, WATER_STOP = 0.4, 0.7
# Flow at which a river is as likely as not to stop a loaded cart. People and carts lose their
# footing where depth times speed passes about 0.6 m2/s. A natural channel is about 5 sqrt(flow)
# metres wide, so that is reached near 10 m3/s.
FORD_M3S = 10.0
# Boatmen live within a short walk of the landing.
CROSSING_M = 1_200.0
# Dry-country travellers can choose among any waters within half a day.
HALF_DAY_M = 12_000.0
# A well matters when several waters in a row would all have to fail.
WATER_CHOICES = 3
# Houses, yards and gardens of a village, from the middle outward.
VILLAGE_M = 500.0

# Share of settlers kept away by animals that kill on sight, great beasts, or a dead silence.
KILLER_DREAD, BEAST_DREAD, SILENT_DREAD = 0.95, 0.6, 0.8
KILLERS = frozenset({"kills on sight", "carries a plague"})
# Breadth of country in which such animals are met half as often as in a den.
WIDE_M = 60_000.0

WOODLAND_WORDS = (
    "forest",
    "wood",
    "grove",
    "taiga",
    "jungle",
    "mushroom",
    "mire",
    "swamp",
)


def busy(traffic: float) -> float:
    """Share of a road's travellers' needs that keep someone in business."""
    return max(0.0, traffic) / (max(0.0, traffic) + BUSY_TRAFFIC)


def rise(values: Field, low: float, high: float) -> Field:
    t = np.clip((values - low) / (high - low), 0.0, 1.0)
    return np.asarray(t * t * (3 - 2 * t), dtype=np.float64)


@dataclass(frozen=True)
class Town:
    """A place already standing, whose people feed, trade with and settle the country around."""

    id: UUID
    at: Point
    population: int
    devout: bool
    extent_m: float = 0.0
    """Physical built-up diameter in metres, kept clear of duplicate regional foundings."""

    @property
    def reach_m(self) -> float:
        return MARKET_REACH_M * (max(1.0, self.population) / MARKET_PEOPLE) ** REACH_GROWTH


@dataclass(frozen=True)
class Road:
    line: BaseGeometry
    traffic: float
    goods: tuple[str, ...] = ()
    calls: tuple[XY, ...] = ()
    """Where boats or ships put in between its towns."""
    river: bool = False


@dataclass(frozen=True)
class Land:
    """The ground itself, read for what it offers anyone who lives on it."""

    ground: SettlementGround

    @cached_property
    def lines(self) -> tuple[Field, Field]:
        return self.ground.grid.points()

    @property
    def grid(self) -> Grid:
        return self.ground.grid

    @property
    def shape(self) -> tuple[int, int]:
        return self.ground.shape

    @property
    def step_m(self) -> float:
        return self.ground.step_m

    @property
    def loci(self) -> tuple[PhysicalLocus, ...]:
        return self.ground.loci

    @property
    def haunts(self) -> tuple[Haunt, ...]:
        return self.ground.haunts

    @property
    def dry(self) -> Mask:
        return self.ground.atlas.dry

    @property
    def marine(self) -> Mask:
        return self.ground.atlas.marine

    @property
    def magic(self) -> Mapping[Craft, Field]:
        return self.ground.atlas.magic

    @property
    def river_share(self) -> Field:
        """Each river's flow as a share of a great one."""
        return self.ground.atlas.access["river"]

    def distance_to(self, cells: Mask) -> Field:
        if not cells.any():
            return np.full(cells.shape, np.inf)
        away = ndi.distance_transform_edt(~cells)
        return np.asarray(away, dtype=np.float64) * self.ground.step_m

    def distance_to_line(self, line: BaseGeometry) -> Field:
        return self.distance_to(touched(self.ground.grid, [line]) > 0)

    def around_mean(self, values: Field, cells: int) -> Field:
        return np.asarray(ndi.uniform_filter(values, 2 * cells + 1), dtype=np.float64)

    def around(self, values: Field, reach_m: float) -> Field:
        """The best value within reach of each cell."""
        width = 2 * max(1, round(reach_m / self.ground.step_m)) + 1
        return np.asarray(ndi.maximum_filter(values, size=width), dtype=np.float64)

    # The ground itself.

    @cached_property
    def open_land(self) -> Field:
        """Ice-free land warm enough in summer to live on."""
        atlas = self.ground.atlas
        summer = atlas.weather["warmth_c"] + 0.5 * atlas.weather["season_c"]
        land = atlas.dry & (summer > 0)
        if self.ground.ice_mask is not None:
            land &= ~self.ground.ice_mask
        return land.astype(np.float64)

    @cached_property
    def above_water(self) -> Field:
        """Dry ground, however cold or icy. Ore is worked under any sky."""
        return np.where(self.ground.atlas.dry, 1.0, 0.0)

    @cached_property
    def steep_country(self) -> Field:
        """Ranges and high shoulders, where the ways through are few."""
        return rise(self.ground.atlas.relief, 150.0, 600.0)

    @cached_property
    def thirst(self) -> Field:
        """Dry country where other water is far between, so everyone must know the wells."""
        dry = rise(self.ground.atlas.weather["aridity"], 0.4, 0.65)
        width = 2 * max(1, round(HALF_DAY_M / self.ground.step_m)) + 1
        near = ndi.uniform_filter(np.exp(-((self.lasting_m / WATERSIDE_M) ** 2)), width)
        return np.asarray(dry * (1 - near) ** WATER_CHOICES, dtype=np.float64)

    @cached_property
    def lasting_m(self) -> Field:
        """Distance to a lake, the sea or a river that runs all year."""
        flowing = self.ground.atlas.access["river"] > 0
        return self.distance_to(flowing | ~self.ground.atlas.dry)

    @cached_property
    def buildable(self) -> Field:
        """Share of the ground about a village where houses, yards and carts can stand."""
        level = (1 - rise(self.slope, 0.08, 0.25)) * self.open_land
        width = 2 * max(1, round(VILLAGE_M / self.ground.step_m)) + 1
        return np.asarray(ndi.uniform_filter(level, width), dtype=np.float64)

    @cached_property
    def slope(self) -> Field:
        rise_y, rise_x = np.gradient(self.ground.atlas.heights, self.ground.step_m)
        return np.asarray(np.hypot(rise_x, rise_y), dtype=np.float64)

    @cached_property
    def warmth(self) -> Field:
        return rise(self.ground.atlas.weather["warmth_c"], 1.0, 12.0)

    @cached_property
    def river_m(self) -> Field:
        shapes = [r for r in self.ground.river_geoms if not r.is_empty]
        return self.distance_to(touched(self.ground.grid, shapes) > 0)

    @cached_property
    def shore_m(self) -> Field:
        return self.distance_to(~self.ground.atlas.dry)

    @cached_property
    def waterside(self) -> Field:
        near = np.minimum(self.river_m, self.shore_m)
        side = np.exp(-((near / WATERSIDE_M) ** 2)) * self.low
        return np.maximum(side, np.clip(self.ground.atlas.access["river"], 0.0, 1.0))

    @cached_property
    def low(self) -> Field:
        """Ground hardly above its nearest water, which wells and ditches can reach."""
        shapes = [r for r in self.ground.river_geoms if not r.is_empty]
        water = (touched(self.ground.grid, shapes) > 0) | ~self.ground.atlas.dry
        if not water.any():
            return np.zeros(self.shape)
        nearest = ndi.distance_transform_edt(~water, return_distances=False, return_indices=True)
        heights = self.ground.atlas.heights
        above = np.maximum(0.0, heights - heights[tuple(np.asarray(nearest))])
        return np.exp(-above / DITCH_M)

    @cached_property
    def halt(self) -> Field:
        """How well a traveller rests here for the night."""
        return PLAIN_STOP + (WATER_STOP - PLAIN_STOP) * self.waterside

    @cached_property
    def crossing(self) -> Field:
        """How far a river stops the road. A brook is waded, and a great river needs a boat."""
        # The land survey records a river's flow as a share of a great one.
        share = np.clip(self.ground.atlas.access["river"], 0.0, 0.999)
        flow = GREAT_M3S * share / (1 - share)
        near = np.exp(-((self.river_m / CROSSING_M) ** 2))
        return self.around(flow / (flow + FORD_M3S), CROSSING_M) * near

    @cached_property
    def watered(self) -> Field:
        """Rain, or a river or lake where the rain fails."""
        return np.maximum(1 - rise(self.ground.atlas.weather["aridity"], 0.3, 0.6), self.waterside)

    @cached_property
    def woodland(self) -> Field:
        cover = np.clip(self.ground.atlas.ground["wooded"], 0.0, 1.0)
        shapes = [
            region.geometry
            for region in self.ground.ecosystems
            if any(word in region.kind.lower() for word in WOODLAND_WORDS)
        ]
        if not shapes:
            return cover
        # Named forests have glades. Their cover thins there but the forest continues.
        return np.maximum(cover, 0.7 * geo.contains_xy(union(shapes), *self.lines))

    @cached_property
    def shelter(self) -> Field:
        """Low land beside water that other land wraps around."""
        atlas = self.ground.atlas
        width = 2 * max(1, round(WATERSIDE_M / self.ground.step_m)) + 1
        land = ndi.uniform_filter(atlas.dry.astype(np.float64), size=width)
        beside = self.shore_m <= 1.5 * self.ground.step_m
        enclosed = rise(land, 0.35, 0.75)
        landing = 1 - rise(self.slope, 0.03, 0.16)
        return np.asarray(beside * enclosed * landing * self.buildable, dtype=np.float64)

    def waters(self, reach_m: float) -> Field:
        """Water that boats from each cell have to themselves, against an open coast.

        Both banks of a small lake fish the same water, so together they keep few boats.
        """
        dry = self.ground.atlas.dry
        width = 2 * max(1, round(reach_m / self.ground.step_m)) + 1
        water = ndi.uniform_filter((~dry).astype(np.float64), size=width)
        beach = dry & ndi.binary_dilation(~dry)
        shores = ndi.uniform_filter(beach.astype(np.float64), size=width) * width
        # Half of the view from a straight, open coast is water, and one shore crosses it.
        return np.minimum(1.0, 2 * water / np.maximum(shores, 1.0))

    @cached_property
    def fields(self) -> Field:
        """Warm, gentle, fertile, watered land that is not deep forest."""
        fertile = rise(self.ground.atlas.ground["fertility"], 0.25, 0.8)
        gentle = 1 - rise(self.slope, 0.03, 0.14)
        cleared = 1 - 0.7 * rise(self.woodland, 0.5, 1.0)
        return fertile * gentle * self.warmth * self.watered * cleared * self.open_land

    @cached_property
    def hunting(self) -> Field:
        """Standing timber, and better still with game in it."""
        game = np.clip(self.ground.wildlife_field(), 0.0, 1.0)
        return rise(self.woodland, 0.4, 0.8) * (0.4 + 0.6 * game) * self.open_land

    @cached_property
    def cover(self) -> Field:
        """Woods or broken country where a band can vanish."""
        broken = rise(self.ground.atlas.relief, 80.0, 400.0)
        return np.maximum(rise(self.woodland, 0.3, 0.8), broken)

    @cached_property
    def living(self) -> Field:
        """How well the country feeds those who stay, by field, herd, wood or net."""
        shore = np.exp(-((self.shore_m / WATERSIDE_M) ** 2)) * self.open_land
        return np.maximum.reduce([self.fields, 0.4 * self.hunting, 0.4 * shore])

    @cached_property
    def dread(self) -> Field:
        """Country people keep out of: beasts that kill, plague and silence."""
        x, y = self.lines
        fear = np.zeros(self.ground.shape)
        for haunt in self.ground.haunts:
            grim = max(
                KILLER_DREAD if KILLERS & set(haunt.traits) else 0.0,
                BEAST_DREAD if haunt.dangerous else 0.0,
            )
            if grim:
                # Beasts spread thin over a wide country are met less often.
                across = np.sqrt(haunt.home.area)
                grim *= WIDE_M / (WIDE_M + across)
                fear = np.maximum(fear, grim * geo.contains_xy(haunt.home, x, y))
        for shape in self.ground.silences:
            fear = np.maximum(fear, SILENT_DREAD * geo.contains_xy(shape, x, y))
        return np.minimum(fear, 1.0)

    @cached_property
    def striking(self) -> Field:
        """Holy ground, high shoulders, islands and old forest."""
        atlas = self.ground.atlas
        holy = atlas.magic.get(Craft.HALLOWED, np.zeros(self.ground.shape))
        old_wood = 0.6 * rise(self.woodland, 0.6, 0.95)
        return np.maximum.reduce([holy, 0.85 * self.steep_country, 0.9 * self.islands, old_wood])

    @cached_property
    def islands(self) -> Field:
        """Land that open water surrounds inside the map, small enough to be alone on."""
        labels, count = ndi.label(self.ground.atlas.dry)
        if count < 1:
            return np.zeros(self.ground.shape)
        cells = np.bincount(labels.ravel(), minlength=count + 1)
        across = np.sqrt(cells) * self.ground.step_m
        lonely = np.exp(-((across / QUIET_TOWN_M) ** 2))
        lonely[0] = 0
        rim = np.concatenate([labels[0], labels[-1], labels[:, 0], labels[:, -1]])
        lonely[np.unique(rim)] = 0
        return np.asarray(lonely[labels], dtype=np.float64)


__all__ = [
    "CROSSING_M",
    "FRONTIER_M",
    "QUIET_TOWN_M",
    "WOODLAND_WORDS",
    "Land",
    "Road",
    "Town",
    "busy",
    "rise",
]
