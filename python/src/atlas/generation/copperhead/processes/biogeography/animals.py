"""Work out which animal lives in a place from the place itself."""

from collections import Counter
from dataclasses import dataclass, field, replace
from math import atan2, exp, hypot, log, pi
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import Mask, key
from atlas.generation.copperhead.catalogues.ecosystems import EVERY
from atlas.generation.copperhead.catalogues.wildlife import BUILDS, FEEDINGS
from atlas.generation.copperhead.chance import ranked
from atlas.generation.copperhead.products.biogeography import Animal

from .ground import Ground

# Where each hardship starts to shape an animal, and where it could be no worse.
COLD_C, BITTER_C = 0.0, -14.0
HOT_C, SCORCHING_C = 28.0, 40.0
# Slope against the usual slope of a map's land.
STEEP, SHEER = 2.0, 6.0
# Animals that must find food together before a population can last.
LASTING = 150.0
KG_PER_TONNE, M2_PER_KM2 = 1000.0, 1e6
WINDS = (
    "eastern", "northeastern", "northern", "northwestern",
    "western", "southwestern", "southern", "southeastern",
)  # fmt: skip
# Nearer the middle of a land than this share of its breadth is its heart.
MIDDLE = 0.15


@dataclass(frozen=True)
class Bestiary:
    """What the ground makes of the animals on it."""

    ground: Ground

    def hardship(self, held: Mask) -> str:
        """The hardest thing about living here, or nothing."""
        ground, inputs = self.ground, self.ground.inputs
        if not (held & ground.open).any():
            return "nothing"
        own = held & ground.open
        usual = max(float(np.median(ground.steep[ground.open])), 1e-9)

        def between(value: float, starts: float, worst: float) -> float:
            return (value - starts) / (worst - starts)

        trials = {
            "cold": between(float(np.median(inputs.winter_c.ravel()[own])), COLD_C, BITTER_C),
            "heat": between(float(np.median(inputs.summer_c.ravel()[own])), HOT_C, SCORCHING_C),
            "drought": float(np.median(ground.drought[own])) - 0.2,
            "flood": 2 * float(np.median(ground.wet[own])) - 0.3,
            "steep ground": between(float(np.median(ground.steep[own])) / usual, STEEP, SHEER),
        }
        worst = max(trials, key=lambda k: trials[k])
        return worst if trials[worst] > 0 else "nothing"

    def feeding(self, held: Mask) -> str:
        """What the growth here feeds best, leaving out hunters."""
        own = held & self.ground.open
        food = {k: float(self.ground.food[k][own].sum()) for k in FEEDINGS if k != "hunter"}
        return max(food, key=lambda k: food[k])

    def room(self, held: Mask, feeds: str) -> float:
        """Kilograms each animal can reach where only so many can feed."""
        fed = np.maximum(self.ground.food[feeds], self.ground.spell)[held].sum()
        tonnes = fed * self.ground.cell_m2 / M2_PER_KM2 / FEEDINGS[feeds].room_km2
        return KG_PER_TONNE * float(tonnes) / LASTING

    def ashore(self, cell: int) -> int:
        """The nearest living ground to a spot."""
        ground = self.ground
        if ground.open.item(cell):
            return cell
        return int(np.where(ground.open, ground.level.distance(cell), np.inf).argmin())

    def where(self, cell: int, *, on_land: bool = True) -> str:
        """The country round a spot, in the words of someone reading the map."""
        ground = self.ground
        x, y = ground.level.points
        # A strait is known by the land beside it.
        cell = self.ashore(cell) if on_land else cell
        ashore = not ground.sea.item(cell)
        same = np.flatnonzero(ground.lands == ground.lands.item(cell) if ashore else ground.sea)
        west, east = float(x[same].min()), float(x[same].max())
        south, north = float(y[same].min()), float(y[same].max())
        across = (x.item(cell) - (west + east) / 2) / max(east - west, 1.0)
        up = (y.item(cell) - (south + north) / 2) / max(north - south, 1.0)
        side = WINDS[round(atan2(up, across) / (pi / 4)) % len(WINDS)]
        wind = "central" if hypot(across, up) < MIDDLE else side
        cover = ground.cover.item(cell)
        water = "sea" if ground.sea.item(cell) else "lake country"
        return f"{wind} {EVERY.members[cover].name if cover >= 0 else water}"


def sized(low: float, high: float, draw: float) -> float:
    return exp(log(low) + draw * (log(high) - log(low)))


@dataclass
class Builds:
    """Builds already used on this map, so that no two animals who feed alike look alike."""

    used: Counter[tuple[str, str]] = field(default_factory=Counter[tuple[str, str]])

    def dressed(self, uid: UUID, animal: Animal) -> Animal:
        """The animal with a build that suits how it feeds and copes."""
        fits = [
            b
            for b in BUILDS[animal.body.moves]
            if animal.feeds in b.feeds and animal.copes in b.copes
        ]
        options = {i: (b.key, 1.0) for i, b in enumerate(fits or BUILDS[animal.body.moves])}
        order = ranked(0, "animal build", [(key(uid, "build"), options)])[0]
        build = min(order, key=lambda b: self.used[animal.feeds, b])
        self.used[animal.feeds, build] += 1
        return replace(animal, build=build)
