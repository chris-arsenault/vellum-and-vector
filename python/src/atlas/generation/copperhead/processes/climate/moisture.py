"""Rain, the water the air could take, its season and fog.

Air takes up water over the sea, as warm as currents have made it, carries it
along the wind and yields it as rain where it rises.
"""

from dataclasses import dataclass
from math import sqrt

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.fields import Door
from atlas.generation.copperhead.products.climate import Moisture, MoistureControls, Wind
from atlas.generation.copperhead.scale import Scale

from .exposure import Stations
from .planetary import PlanetaryGrid, smooth, unit

# Air reaching land from beyond any sea, against air off the warmest sea.
REMOTE_SUPPLY = 0.42
# Evaporation rises some five percent with each degree of the water.
SUPPLY_PER_C = 0.05
WARMEST_SEA_C = 28.0
# A column rises or sinks between these shares of the rain of still air.
ASCENT_LIMIT = 2.0
# The wind aloft keeps moving over ground where magic or shelter has stilled the surface.
ALOFT = 0.2
TRACE_STEPS = 48
# Air answers the ground it climbed within this distance.
LIFT_M = 80_000.0
LIFT_RELIEF_M = 650.0
LIFT_GAIN = 3.0
SHADOW_M = 1750.0
STRIPPED = 0.45
# A living canopy wets the air and a salt crust dries it over about this distance.
EXCHANGE_M = 400_000.0
FOG_REACH_M = 65_000.0
MIN_SUPPORT = 1e-6


@dataclass(frozen=True)
class Leg:
    """One step of the air on its way here, as it arrives at the near end."""

    length_m: Field
    height_m: Field
    distance_m: Field
    breath: Field
    thirst: Field


@dataclass(frozen=True)
class Journey:
    """What the air took up at its source and every leg since, the latest first."""

    supply: Field
    legs: list[Leg]
    overland_m: Field
    source_height_m: Field


@dataclass(frozen=True)
class Arrival:
    """The moisture air still holds at each station, and how far it has just climbed."""

    vapour: Field
    windward_m: Field


@dataclass(frozen=True)
class MoistureModel:
    """What rain reads from the world."""

    stations: Stations
    chart: Scale
    wind: Wind
    water_c: Field
    air_c: Field
    storms: Field
    upwelling: Field
    breath: Field
    thirst: Field
    doors: tuple[Door, ...]
    controls: MoistureControls

    def aloft(self) -> tuple[Field, Field]:
        """Direction of the moving column, which surface calm does not stop."""
        near, broad = self.wind.surface, self.wind.circulation.background
        return unit(near.east + ALOFT * broad.east, near.north + ALOFT * broad.north)

    def journey(self, parent: Moisture | None) -> Journey:
        """Walk every station's air back to the sea, or to the edge of the map."""
        s = self.stations
        grid, ground = s.grid, s.ground
        east, north = self.aloft()
        x, y = grid.points()
        start_x, start_y = x.copy(), y.copy()
        a, b, c, d = grid.centres
        half = grid.step / 2
        a, b, c, d = a - half, b - half, c + half, d + half

        def read(field: Field) -> Field:
            return grid.linear(field, x, y, wraps=s.wraps)

        supply = np.full_like(x, REMOTE_SUPPLY)
        active = np.ones_like(x, dtype=bool)
        travelled, height = np.zeros_like(x), ground
        legs: list[Leg] = []
        for n in range(TRACE_STEPS):
            length = grid.step * (1 + 0.11 * n)
            u, v = unit(read(east), read(north))
            px, py = x - length * u, y - length * v
            outside = (py < b) | (py > d)
            if not s.wraps:
                outside |= (px < a) | (px > c)
            leaving = active & outside
            if parent is not None and leaving.any():
                # Beyond the edge the parent already knows what the air holds.
                held = parent.grid.linear(parent.vapour, x, y, wraps=parent.wraps)
                supply = np.where(leaving, held, supply)
            active = active & ~outside
            if not active.any():
                break
            x, y = np.where(active, px, x), np.where(active, py, y)
            wet = read(s.coast) <= 0
            arrived = active & wet
            evaporated = np.exp(SUPPLY_PER_C * (read(self.water_c) - WARMEST_SEA_C))
            supply = np.where(arrived, evaporated, supply)
            legs.append(
                Leg(
                    np.where(active, length, 0.0),
                    height,
                    travelled,
                    np.where(active, read(self.breath), 0.0),
                    np.where(active, read(self.thirst), 0.0),
                )
            )
            travelled = travelled + np.where(active, length, 0.0)
            height = np.where(active, np.where(wet, 0.0, read(ground)), height)
            active = active & ~arrived
        dx = x - start_x
        if s.period is not None and s.wraps:
            dx -= s.period * np.rint(dx / s.period)
        # Air that circles mixes with the air beside it, so its loops add no drying.
        return Journey(supply, legs, np.minimum(travelled, np.hypot(dx, y - start_y)), height)

    def arrival(self, journey: Journey) -> Arrival:
        """Follow the air forward. Each new height strips it and every descent behind a ridge dries it."""
        c = self.controls
        site = self.stations.ground
        path = np.sum([leg.length_m for leg in journey.legs], axis=0)
        direct = np.divide(journey.overland_m, path, out=np.zeros_like(path), where=path > 0)
        vapour, top = journey.supply, journey.source_height_m
        last, windward = journey.source_height_m, np.zeros_like(site)
        for leg in reversed(journey.legs):
            near = np.exp(-leg.distance_m / LIFT_M)
            length = leg.length_m * direct
            climbed = np.maximum(0.0, leg.height_m - top) * (1 - near)
            windward += near * (leg.height_m - last)
            vapour = vapour * np.exp(
                -length / c.drying_reach_metres
                - STRIPPED * climbed * c.orographic_contrast / SHADOW_M
            )
            wetted = 1 - np.exp(-length * leg.breath / EXCHANGE_M)
            vapour = vapour + np.maximum(0.0, 1 - vapour) * wetted
            vapour = vapour * np.exp(-length * leg.thirst / EXCHANGE_M)
            top, last = np.maximum(top, leg.height_m), leg.height_m
        sunk = (1 - STRIPPED) * np.maximum(0.0, top - site)
        vapour = vapour * np.exp(-sunk * c.orographic_contrast / SHADOW_M)
        return Arrival(self.through_doors(vapour), np.maximum(0.0, windward))

    def through_doors(self, vapour: Field) -> Field:
        """Air leaving a door is as damp as the place it entered."""
        grid = self.stations.grid
        x, y = grid.points()
        result = vapour
        for door in self.doors:
            entry = np.array([door.entry[0]]), np.array([door.entry[1]])
            damp = grid.linear(vapour, *entry, wraps=self.stations.wraps).item()
            dx = x - door.exit[0]
            if self.stations.period is not None:
                dx -= self.stations.period * np.rint(dx / self.stations.period)
            share = np.exp(-(dx**2 + (y - door.exit[1]) ** 2) / (1.5 * grid.step) ** 2)
            result = result + share * (damp - result)
        return result

    def ascent(self, latitude: Field) -> Field:
        """Air rises into a low and as it moves poleward. Under a high it sinks and holds its water."""
        poleward = self.wind.surface.north * np.sign(latitude)
        rising = poleward - self.wind.circulation.deep_pressure
        return ASCENT_LIMIT / (1 + (ASCENT_LIMIT - 1) * np.exp(-rising))

    def fog(self, hollow: Field, rain_mm: Field) -> Field:
        """Cold water raised off a coast fogs it. Sheltered hollows trap their own damp."""
        s = self.stations
        sigma = max(1.0, FOG_REACH_M / s.grid.step)
        mode = ("nearest", "wrap" if s.wraps else "nearest")
        wet = (s.coast <= 0).astype(float)
        around = ndi.gaussian_filter(wet, sigma, mode=mode)
        cold = np.divide(
            ndi.gaussian_filter(self.upwelling * wet, sigma, mode=mode),
            around,
            out=np.zeros_like(wet),
            where=around > MIN_SUPPORT,
        )
        shelter = self.wind.shelter
        coastal = np.exp(-np.abs(s.coast) / (FOG_REACH_M * (1 + 0.65 * shelter))) * cold
        trapped = 0.52 * hollow * (0.4 + 0.6 * shelter) * smooth((rain_mm - 60) / 220)
        return np.clip(coastal + trapped, 0.0, 1.0)

    def solve(
        self, seed: int, parent: Moisture | None = None, exterior: Wind | None = None
    ) -> Moisture:
        s, c = self.stations, self.controls
        world = PlanetaryGrid(self.chart, s.grid, s.coast)
        arrival = self.arrival(self.journey(parent))
        monsoon = self.wind.circulation.seasonal_reversal
        climb = arrival.windward_m / (LIFT_RELIEF_M * LIFT_GAIN)
        lift = 1 + c.orographic_contrast * LIFT_GAIN * np.tanh(climb)
        yielded = arrival.vapour * self.ascent(world.latitudes()) * lift
        storms = 480 * self.storms * c.storm_contribution
        rain = c.wetness * (95 + 1500 * yielded + storms + 190 * monsoon)
        hollow = s.hollows(exterior)
        fog = self.fog(hollow, rain)
        rain += c.wetness * 140 * fog
        warmth = np.clip((self.air_c + 10) / 43, 0.0, 1.4)
        breeze = 1 + 0.2 * np.maximum(0.0, self.wind.surface.speed - 1)
        demand = (350 + 1050 * warmth) * (1 - 0.28 * hollow - 0.16 * fog) * breeze
        _, north = self.aloft()
        season = 0.18 + 0.58 * monsoon + 0.12 * self.storms + 0.09 * np.abs(north)
        season = np.clip(season, 0.0, 1.0)
        if parent is None:
            rain *= 1 + 0.07 * world.noise(
                seed, "climate.moisture.mixing", self.chart.span * 0.18, 2
            )
            return Moisture(
                s.grid, s.wraps, s.period, arrival.vapour, rain, demand, season, fog, c.anchors
            )
        return Moisture(
            s.grid,
            s.wraps,
            s.period,
            arrival.vapour,
            self.share(parent, parent.annual_mm, rain),
            self.share(parent, parent.demand_mm, demand),
            self.difference(parent, parent.seasonal_contrast, season),
            self.difference(parent, parent.fog, fog),
            c.anchors,
        )

    def broad(self, parent: Moisture, local: Field) -> Field:
        """What the parent's stations would hold of a field this map has worked out."""
        return ndi.gaussian_filter(local, parent.grid.step / self.stations.grid.step / sqrt(6))

    def inherit(self, parent: Moisture, field: Field) -> Field:
        return parent.grid.linear(field, *self.stations.grid.points(), wraps=parent.wraps)

    def share(self, parent: Moisture, old: Field, local: Field) -> Field:
        """Finer hills move the parent's water about within the country it fell on."""
        return self.inherit(parent, old) * local / self.broad(parent, local)

    def difference(self, parent: Moisture, old: Field, local: Field) -> Field:
        change = local - self.broad(parent, local)
        return np.clip(self.inherit(parent, old) + change, 0.0, 1.0)
