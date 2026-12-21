"""Read the ground, water and weather an ecosystem would find on each exposed cell."""

from dataclasses import dataclass
from functools import cached_property
from math import ceil

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.catalogues.ecosystems import Controls
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS
from atlas.generation.copperhead.catalogues.magic.veil import Opening
from atlas.generation.copperhead.catalogues.water import YEAR
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.products.climate import Flow
from atlas.generation.copperhead.products.ecosystems import Ecosystems, Felt
from atlas.generation.copperhead.products.ice import Ice
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.products.water import Water
from atlas.generation.copperhead.scale import Scale
from atlas.generation.materials.rock import ROCKS

from .land import Country, Edge, edges, ramp
from .soil import Ground

SOIL_YIELD = np.array([ROCKS[k].soil_yield for k in ROCK_KEYS])
TEXTURE = np.array([ROCKS[k].weathered_texture for k in ROCK_KEYS])
PERMEABILITY = np.array([ROCKS[k].permeability for k in ROCK_KEYS])
BASES = np.array([ROCKS[k].bases for k in ROCK_KEYS])
ROCK_SALT = np.array([ROCKS[k].salt for k in ROCK_KEYS])

# Loose ground over ordinary bedded rock in a warm, wet climate, in metres.
MANTLE_M = 1.5
# Slope that strips a mantle to a third of its depth, and slopes that hold river mud and silt.
STRIPPING, FLOODED, SETTLING = 0.035, 0.004, 0.012
# Ground over which slopes and the hollows between them share one soil.
SLOPE_REACH_M = 4_000.0
# Distance over which half the dust falls out of the wind.
DUST_M = 260_000.0
# Ways back along the wind, in tenths of that distance.
DUST_STEPS = 30
# Flow in cubic metres a second that waters most of the ground beside it.
RIVER_M3S = 60.0
# Fresh river and wind deposits are a mix of silt and clay with this texture and food.
FRESH_M, FRESH_SAND, FRESH_BASES = 1.5, 0.22, 0.62
# Ice thinner than this leaves the ground open.
OPEN_ICE_M = 1.0
# Distance a buried stream feeds the ground on both sides.
SEEP_M = 6_000.0
SCOUR_M = 500.0


def weathered(yields: Field, mean_c: Field, rain_m: Field, slope: Field) -> Field:
    """Warm rain rots rock. Steep ground sheds what forms."""
    warmth = np.clip(np.exp2((mean_c - 14) / 14), 0.2, 1.6)
    pace = 0.3 + 0.7 * ramp(rain_m / 1.3) * warmth
    return MANTLE_M * yields * pace * np.exp(-slope / STRIPPING)


def dust(source: Field, wind: tuple[Field, Field], reach: float, *, wraps: bool) -> Field:
    """Follow the wind back to every place that could have supplied this one.

    Half of what the wind carries falls within `reach`, which is in cells.
    """
    rows, cols = (v.astype(np.float64) for v in np.indices(source.shape))
    east, north = wind
    speed = np.maximum(np.hypot(east, north), 1e-9)
    u, v = east / speed, north / speed
    stride = max(1.0, reach / 10)
    total = np.zeros_like(source)
    mode = "grid-wrap" if wraps else "constant"
    for k in range(DUST_STEPS):
        at = np.stack((rows, cols))
        rows = rows - stride * ndi.map_coordinates(v, at, order=1, mode="nearest")
        cols = cols - stride * ndi.map_coordinates(u, at, order=1, mode="nearest")
        fallen = float(np.exp2(-(k + 1) * stride / reach))
        here = ndi.map_coordinates(source, np.stack((rows, cols)), order=1, mode=mode)
        total += fallen * here
    return total * stride / reach


def seeping(held: Field, reach: float, edges: tuple[Edge, Edge]) -> Field:
    """The most that any buried water near each cell can feed it. The reach is in cells."""
    span = np.arange(-ceil(3 * reach), ceil(3 * reach) + 1, dtype=np.float64)
    # Filters take whole numbers, so the fall is in thousandths of a natural logarithm.
    fall = np.rint(-500 * (span / reach) ** 2).astype(np.int64)
    depth = 1000 * np.log(np.maximum(held, 1e-9))
    along, across = edges
    depth = ndi.grey_dilation(depth, structure=fall[:, None], mode=along)
    depth = ndi.grey_dilation(depth, structure=fall[None, :], mode=across)
    return np.exp(depth / 1000)


@dataclass(frozen=True)
class Air:
    """Weather on the terrain grid."""

    mean_c: Field
    swing_c: Field
    rain_m: Field
    demand_m: Field
    contrast: Field
    fog: Field
    storms: Field
    wind: Flow

    @property
    def dry(self) -> Field:
        """The share of the air's thirst that rain leaves unmet."""
        return np.clip(1 - self.rain_m / self.demand_m, 0.0, 1.0)


@dataclass(frozen=True)
class Spells:
    """How strongly each magic is felt on the terrain grid."""

    aurora: Field
    # Lattice that rock has already grown under the light.
    crystal: Field
    greenwood: Field
    salt: Field
    fire: Field
    hallowed: Field
    pressure: Field


@dataclass(frozen=True)
class Inputs:
    """What Ecosystems reads from the finished world. It changes none of it."""

    seed: int
    view: View
    chart: Scale
    surface: Surface
    marine: Mask
    rock: Indices
    water: Water
    ice: Ice
    air: Air
    spells: Spells
    openings: tuple[Opening, ...]
    controls: Controls

    def points(self) -> tuple[Field, Field]:
        return self.surface.grid.points()


@dataclass(frozen=True)
class Survey:
    """The same fields on the whole grid, before the exposed cells are picked out."""

    inputs: Inputs
    parent: Ecosystems | None = None

    @property
    def step(self) -> float:
        return self.inputs.surface.step

    @property
    def edges(self) -> tuple[Edge, Edge]:
        return edges(wraps=self.inputs.water.wraps)

    def blur(self, values: Field, reach_m: float) -> Field:
        return ndi.gaussian_filter(values, reach_m / self.step, mode=self.edges)

    def below(self, cells: Indices) -> Indices:
        """The cell that each cell drains to."""
        return self.inputs.water.below(cells)

    @cached_property
    def arriving(self) -> Felt | None:
        """Magic as the parent map felt it. A finer map cannot see sources beyond its edge."""
        if self.parent is None:
            return None
        parent, points = self.parent, self.inputs.points()
        return Felt._make(parent.read(v, *points) for v in parent.felt)

    @cached_property
    def lakes(self) -> Mask:
        return self.inputs.water.submerged() & ~self.inputs.marine

    @cached_property
    def exposed(self) -> Mask:
        return ~(self.inputs.marine | self.lakes | (self.inputs.ice.thickness > OPEN_ICE_M))

    @cached_property
    def height(self) -> Field:
        return np.where(self.inputs.marine, 0.0, self.inputs.surface.heights)

    @cached_property
    def slope(self) -> Field:
        north, east = np.asarray(np.gradient(self.height, self.step), dtype=np.float64)
        return self.blur(np.hypot(north, east), SLOPE_REACH_M) + 0.0004

    @cached_property
    def flow(self) -> Field:
        graph = self.inputs.water.drainage
        return np.where(self.exposed, graph.discharge.reshape(self.height.shape), 0.0)

    @cached_property
    def watered(self) -> Field:
        """The share of each cell's ground that a river or spring reaches."""
        return 1 - np.exp(-np.sqrt(self.flow / RIVER_M3S))

    @cached_property
    def old_rivers(self) -> Field:
        history = self.inputs.water.history
        if history is None:
            return np.zeros_like(self.height)
        return (history.former | history.intermittent).astype(np.float64)

    @cached_property
    def buried(self) -> Field:
        """Water out of reach of rain, in sunken rivers, springs and Greenwood roots."""
        shape, graph = self.height.shape, self.inputs.water.drainage
        lost = np.maximum(np.where(self.exposed, graph.forming.reshape(shape), 0.0) - self.flow, 0)
        under = np.reshape(graph.groundwater.discharge, shape)
        pores = 0.35 + PERMEABILITY[self.inputs.rock]
        held = 0.9 * (1 - np.exp(-np.sqrt((lost + 3 * under) / 12))) * pores
        held += 0.6 * self.old_rivers
        roots = 0.8 * np.tanh(2 * self.inputs.spells.greenwood)
        near = seeping(held, SEEP_M / self.step, self.edges)
        return np.clip(np.maximum(near, roots), 0.0, 1.0)

    @property
    def relict(self) -> Field:
        """How much ground old ice carried off."""
        return self.inputs.ice.relict

    @cached_property
    def scoured(self) -> Field:
        """Ground where old ice left fresh, broken rock."""
        return np.where(self.inputs.ice.thickness > OPEN_ICE_M, 0.0, np.tanh(self.relict / SCOUR_M))

    @cached_property
    def silt_m(self) -> Field:
        """Windblown silt. A finer map keeps what its parent caught from beyond the edge."""
        air = self.inputs.air
        if self.parent is not None:
            caught = self.parent.read(self.parent.earth.silt_m, *self.inputs.points())
        else:
            bare = ramp((air.dry - 0.70) / 0.2) * (0.3 + 0.7 * TEXTURE[self.inputs.rock])
            source = (0.7 * bare + 0.55 * self.scoured * ramp((air.mean_c + 4) / 8)) * self.exposed
            wind = air.wind
            caught = 2.0 * dust(
                source,
                (wind.east, wind.north),
                DUST_M / self.step,
                wraps=self.inputs.water.wraps,
            )
            caught *= ramp((0.80 - air.dry) / 0.2) * np.exp(-self.slope / SETTLING)
        return caught

    @cached_property
    def river_m(self) -> Field:
        """Mud and sand that rivers have laid down."""
        laid = self.inputs.water.deposits
        banks = 2.5 * self.watered * np.exp(-self.slope / FLOODED)
        return banks if laid is None else np.clip(laid, 0.0, 6.0) + banks

    @cached_property
    def salt(self) -> Field:
        shores, air = self.inputs.water.shores, self.inputs.air
        salt = np.maximum(
            ROCK_SALT[self.inputs.rock] * air.dry, np.tanh(3 * self.inputs.spells.salt)
        )
        if shores is not None:
            brine = shores.salinity * np.exp(-self.slope / FLOODED)
            salt = np.maximum(salt, brine * np.where(air.dry > 0, 1.0, 0.8))
        return np.clip(salt, 0.0, 1.0)

    @cached_property
    def wet(self) -> Field:
        shores = self.inputs.water.shores
        if shores is None:
            return np.zeros_like(self.height)
        return np.clip(shores.wetland, 0.0, 1.0)

    @cached_property
    def ground(self) -> Ground:
        air, rock = self.inputs.air, self.inputs.rock
        laid = np.clip(self.inputs.ice.deposits_m, 0.0, 6.0) + self.river_m + self.silt_m
        fresh = np.minimum(laid, FRESH_M) / FRESH_M
        mantle = weathered(SOIL_YIELD[rock], air.mean_c, air.rain_m, self.slope)
        greenwood = np.tanh(3 * self.inputs.spells.greenwood)
        bases = BASES[rock] * (1 - fresh) + FRESH_BASES * fresh + 0.08 * self.scoured
        return Ground(
            summer_c=air.mean_c + air.swing_c / 2,
            winter_c=air.mean_c - air.swing_c / 2,
            rain_m=air.rain_m,
            demand_m=air.demand_m,
            contrast=np.clip(air.contrast, 0.0, 1.0),
            seep_m=np.minimum(self.flow * YEAR / self.step**2, 0.7 * air.demand_m) * self.watered,
            deep=self.buried,
            wet=self.wet,
            mantle_m=mantle * (1 - 0.45 * self.scoured) + laid,
            sand=TEXTURE[rock] * (1 - fresh) + FRESH_SAND * fresh,
            bases=np.clip(bases, 0.0, 1.0),
            salt=self.salt,
            slope=self.slope,
            porous=PERMEABILITY[rock] * (1 - 0.6 * fresh),
            debris_m=0.16 * np.maximum(self.wet, greenwood),
        )

    def country(self) -> Country:
        """Rivers and steep ground are slow to cross, and so are patches the map cannot show."""
        inputs = self.inputs
        cells = np.flatnonzero(self.exposed)
        level = Country(
            inputs.surface.grid,
            cells,
            np.ones(cells.size),
            inputs.water.wraps,
            inputs.chart,
            inputs.seed,
        )
        slope, rivers = self.slope.ravel()[cells], self.watered.ravel()[cells]
        rough = np.exp(0.13 * level.pattern("travel", 260_000))
        toll = rough * (1 + 60 * slope) * (1 + 2.5 * rivers)
        return Country(level.grid, cells, toll, inputs.water.wraps, inputs.chart, inputs.seed)
