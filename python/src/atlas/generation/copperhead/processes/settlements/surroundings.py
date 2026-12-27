"""The land with its towns, roads and realms, read together."""

from collections.abc import Mapping
from dataclasses import dataclass
from functools import cached_property
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import Field, Mask
from atlas.generation.copperhead.processes.cultures.sampling import touched
from atlas.generation.copperhead.products.civilization import Civilization, Paths
from atlas.generation.copperhead.products.cultures.people import People
from atlas.generation.copperhead.spatial import union

from .effort import Effort
from .land import FRONTIER_M, QUIET_TOWN_M, Land, Road, Town, busy
from .powers import Folk

# A lord's word carries about as far as a day's ride.
WRIT_M = 35_000.0
# People go past a small market or landing to a great one within this share of its country.
DRAWN = 0.25
# Alone means out of sight and sound of a road.
QUIET_ROAD_M = 6_000.0


@dataclass(frozen=True)
class Surroundings(Land):
    """The land with its towns, roads and realms, and the civilization field that joins them."""

    towns: tuple[Town, ...]
    roads: tuple[Road, ...]
    lanes: tuple[Road, ...]
    realms: tuple[BaseGeometry, ...]
    civil: Civilization
    peoples: Mapping[UUID, People]

    @cached_property
    def folk(self) -> Folk:
        return Folk(self.peoples, self.civil)

    def leaning(self, reason: str) -> Field:
        """How far local custom favours one way of living."""
        return self.folk.leaning(reason)

    # The people already here.

    @cached_property
    def effort(self) -> Effort:
        # Boats cross open water as if it were level ground.
        return Effort(self.ground.grid, np.where(self.ground.atlas.dry, self.slope, 0.0))

    @cached_property
    def on_road(self) -> Mask:
        return touched(self.ground.grid, [r.line for r in self.roads]) > 0

    @cached_property
    def road_m(self) -> Field:
        return self.distance_to(self.on_road)

    @cached_property
    def from_road_m(self) -> Field:
        """The way from the nearest road, longer over broken ground."""
        return self.effort.from_cells(self.on_road)

    @cached_property
    def passing(self) -> Field:
        """How busy the nearest road is."""
        shapes = [r.line for r in self.roads]
        on_road = touched(self.ground.grid, shapes, [busy(r.traffic) for r in self.roads])
        if not on_road.any():
            return on_road
        nearest = ndi.distance_transform_edt(
            on_road <= 0, return_distances=False, return_indices=True
        )
        return on_road[tuple(np.asarray(nearest))]

    @cached_property
    def frontier(self) -> Field:
        shapes = [b for g in self.realms if not (b := g.boundary).is_empty]
        away = self.distance_to(touched(self.ground.grid, shapes) > 0)
        return np.exp(-((away / FRONTIER_M) ** 2))

    @cached_property
    def held(self) -> Field:
        """Ground inside any realm."""
        if not self.realms:
            return np.zeros(self.ground.shape)
        return geo.contains_xy(union(self.realms), *self.lines).astype(np.float64)

    @cached_property
    def untaken(self) -> Field:
        """Trade that no greater town nearby already draws to itself."""
        reach = self.civil.of_town(np.array([h.reach_m for h in self.civil.hearths]), 1.0)
        return 1 - np.exp(-((self.civil.away / (DRAWN * reach)) ** 2))

    @property
    def paths(self) -> Paths:
        """The ways country people take to town."""
        return self.civil.paths

    @property
    def roadside(self) -> Field:
        return self.civil.beside

    @property
    def peopled(self) -> Field:
        """Chance that anyone would find and use this ground at all."""
        return self.civil.contact

    @property
    def life(self) -> Field:
        """How strongly country people hold this ground."""
        return self.civil.life

    @cached_property
    def lawless(self) -> Field:
        """No town near enough to send riders, and no realm that would."""
        writ = np.exp(-((self.civil.away / WRIT_M) ** 2))
        return (1 - writ) * (1 - self.civil.law)

    @cached_property
    def quiet(self) -> Field:
        """Out of sight and sound of travellers, and hours from any town."""
        road = 1 - np.exp(-((self.road_m / QUIET_ROAD_M) ** 2))
        town = 1 - np.exp(-((self.civil.away / QUIET_TOWN_M) ** 2))
        return road * town


def disc(town: Town, share: float) -> BaseGeometry:
    return town.at.buffer(share * town.reach_m)


__all__ = ["Surroundings", "disc"]
