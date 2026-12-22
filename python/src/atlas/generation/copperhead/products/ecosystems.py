"""Living cover, the soil it keeps and the places people know the land by."""

from dataclasses import dataclass
from typing import NamedTuple
from uuid import UUID

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask
from atlas.generation.copperhead.catalogues.ecosystems import DIFFERENCES, EVERY, SOILS, Magic
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.subjects import Family

# Cells over which what grows here shares the ground with what grows beside it.
SHARED_CELLS = 0.8


@dataclass(frozen=True)
class Gifts:
    """What a place lends the country round it."""

    bases: float
    salt: float
    wet: float
    # Its shade, and the loose sand it gives to the wind.
    shade: float
    drift: float
    # The undergrowth it sends beneath its neighbours.
    sends: str


@dataclass(frozen=True)
class Place:
    """One landscape that exists once. A finer map inherits all of this."""

    family: str
    kind: str
    # What is true of this one and of no other in its family.
    difference: str
    great: bool
    area_m2: float
    # Half the width of the country where it gives way to its neighbours.
    margin_m: float
    gifts: Gifts

    @property
    def title(self) -> str:
        kind = self.kind[0].upper() + self.kind[1:]
        difference = DIFFERENCES[self.difference]
        # The name of a landscape already says which magic is in it.
        return f"{kind} {difference.words}" if difference.magic is None else kind


@dataclass(frozen=True)
class SoilLand:
    """A stretch of ground people remark on."""

    soil: str


class Earth(NamedTuple):
    """The soil under what finally grows, and nought on water and ice."""

    fertility: Field
    wet: Field
    organic_m: Field
    # Windblown silt, given for water too so a finer map can read up to its shores.
    silt_m: Field
    # Rain once everything standing has made its own weather.
    rain_m: Field


class Downwind(NamedTuple):
    """Weather and sand that places send past their margins, over land and water."""

    # The logarithm of the change in rain, shade against open country, and loose sand.
    rain: Field
    shade: Field
    grains: Field


class Felt(NamedTuple):
    """Each magic as growth feels it, from nought to one, with nought on water and ice."""

    fire: Field
    aurora: Field
    pressure: Field
    salt: Field
    greenwood: Field
    hallowed: Field


class Weather(NamedTuple):
    """The air on the other side of a tear."""

    summer_c: float
    winter_c: float
    rain_m: float
    demand_m: float
    contrast: float


@dataclass(frozen=True)
class Stranger:
    """Growth that came through a tear in the world, with the air it came in."""

    id: UUID
    point: XY
    # A row of the catalogue of ecosystems.
    member: int
    weather: Weather


class Worn(NamedTuple):
    """What animals have done to each cell, as pushes that add up in any order.

    Degrees, metres, rates and logarithms add to what was there. The rest pull a share
    towards one or nought, each against all the others.
    """

    winter_c: Field
    summer_c: Field
    rain: Field
    springs: Field
    parched: Field
    flooded: Field
    drained: Field
    fed: Field
    starved: Field
    salted: Field
    stripped: Field
    height_m: Field
    dispelled: Field
    spellbound: Field
    cleared: Field
    roofed: Field
    sown: Field


class Brought(NamedTuple):
    """Growth or magic carried in from somewhere else, and how strongly on each cell."""

    seeds: tuple[tuple[int, Field], ...]
    spells: tuple[tuple[Magic, Field], ...]


@dataclass(frozen=True)
class Ecosystems:
    grid: Grid
    wraps: bool
    # Rows of the catalogue of ecosystems and of soils, or -1 on water and ice.
    cover: Indices
    soil: Indices
    earth: Earth
    # Years since the growth on each cell was last cleared, nought where nothing stands.
    stand_years: Field
    downwind: Downwind
    felt: Felt
    # How strongly the nearest place is felt, from quiet country at nought.
    presence: Field
    places: Family[Place]
    lands: Family[SoilLand]
    strangers: tuple[Stranger, ...]
    # Ground held by what came through a tear.
    strange: Mask

    def __post_init__(self) -> None:
        if self.cover.max(initial=-1) >= EVERY.size or self.soil.max(initial=-1) >= len(SOILS):
            raise ValueError("Cover and soil must name entries of their catalogues")

    @property
    def exposed(self) -> Mask:
        return self.cover >= 0

    def read(self, values: Field, x: Field, y: Field) -> Field:
        return self.grid.linear(values, x, y, wraps=self.wraps)

    def growing(self, members: Indices, x: Field, y: Field) -> Field:
        """How much of the ground round here these held, without the squares of this grid."""
        held = np.isin(self.cover, members).astype(np.float64)
        across = "wrap" if self.wraps else "nearest"
        rounded = ndi.gaussian_filter(held, SHARED_CELLS, mode=("nearest", across))
        return self.read(rounded, x, y)


@dataclass(frozen=True)
class LivedIn:
    """Living cover and soil once the animals of the map have changed the ground beneath them."""

    ecosystems: Ecosystems
    # Ground whose growth is no longer what soil and weather alone would keep there.
    changed: Mask
