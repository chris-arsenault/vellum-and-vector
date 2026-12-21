"""Rain, the water the air could take, its season and fog.

Air takes up water over the sea, as warm as currents have made it, carries it
along the wind and yields it as rain where it rises.
"""

from dataclasses import dataclass

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.fields import Door
from atlas.generation.copperhead.products.climate import Bends, Moisture, MoistureControls, Wind

from .stations import Stations
from .vectors import smooth, unit

DEFAULT_MOISTURE = MoistureControls()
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
class Exchange:
    """Water the ground breathes into passing air, and water it drinks from it."""

    breath: Field
    thirst: Field

    def along(self, s: Stations, x: Field, y: Field, moving: Field) -> "Exchange":
        """What the air meets here, and nothing where it has already reached its source."""
        return Exchange(moving * s.read(self.breath, x, y), moving * s.read(self.thirst, x, y))

    def after(self, vapour: Field, length_m: Field) -> Field:
        wetted = 1 - np.exp(-length_m * self.breath / EXCHANGE_M)
        vapour = vapour + np.maximum(0.0, 1 - vapour) * wetted
        return vapour * np.exp(-length_m * self.thirst / EXCHANGE_M)


@dataclass(frozen=True)
class Leg:
    """One step of the air on its way here, as it arrives at the near end."""

    length_m: Field
    height_m: Field
    distance_m: Field
    exchange: Exchange


@dataclass(frozen=True)
class Journey:
    """What the air took up at its source and every leg since, the latest first."""

    supply: Field
    legs: tuple[Leg, ...]
    overland_m: Field
    source_height_m: Field

    @property
    def directness(self) -> Field:
        """The share of the path that carried air onward rather than round a loop."""
        path = np.sum([leg.length_m for leg in self.legs], axis=0)
        return np.divide(self.overland_m, path, out=np.zeros_like(path), where=path > 0)


@dataclass(frozen=True)
class Arrival:
    """The moisture air still holds at each station, and how far it has just climbed."""

    vapour: Field
    windward_m: Field

    def lift(self, contrast: float) -> Field:
        climb = self.windward_m / (LIFT_RELIEF_M * LIFT_GAIN)
        return 1 + contrast * LIFT_GAIN * np.tanh(climb)


@dataclass(frozen=True)
class MoistureInputs:
    """What rain reads from the world."""

    stations: Stations
    wind: Wind
    water_c: Field
    air_c: Field
    storms: Field
    upwelling: Field
    exchange: Exchange
    doors: tuple[Door, ...]
    # The parent map's wind and ground, on a regional map.
    exterior: Wind | None = None

    def aloft(self) -> tuple[Field, Field]:
        """Direction of the moving column, which surface calm does not stop."""
        near, broad = self.wind.surface, self.wind.circulation.background
        return unit(near.east + ALOFT * broad.east, near.north + ALOFT * broad.north)

    def monsoon(self) -> Field:
        """Rain from winds that turn round with the season, before the planet's wetness."""
        return 190 * self.wind.circulation.seasonal_reversal

    def journey(self, parent: Moisture | None) -> Journey:
        """Walk every station's air back to the sea, or to the edge of the map."""
        s = self.stations
        grid, ground = s.grid, s.ground
        east, north = self.aloft()
        x, y = s.points()
        start_x, start_y = x.copy(), y.copy()
        a, b, c, d = grid.centres
        half = grid.step / 2
        a, b, c, d = a - half, b - half, c + half, d + half
        supply = np.full_like(x, REMOTE_SUPPLY)
        active = np.ones_like(x, dtype=bool)
        travelled, height = np.zeros_like(x), ground
        legs: list[Leg] = []
        for n in range(TRACE_STEPS):
            length = grid.step * (1 + 0.11 * n)
            u, v = unit(s.read(east, x, y), s.read(north, x, y))
            px, py = x - length * u, y - length * v
            outside = (py < b) | (py > d)
            if not s.wraps:
                outside |= (px < a) | (px > c)
            leaving = active & outside
            if parent is not None and leaving.any():
                # Beyond the edge the parent already knows what the air holds.
                supply = np.where(leaving, parent.read(parent.vapour, x, y), supply)
            active = active & ~outside
            if not active.any():
                break
            x, y = np.where(active, px, x), np.where(active, py, y)
            wet = s.read(s.coast, x, y) <= 0
            arrived = active & wet
            taken = np.exp(SUPPLY_PER_C * (s.read(self.water_c, x, y) - WARMEST_SEA_C))
            supply = np.where(arrived, taken, supply)
            moving = active.astype(float)
            legs.append(
                Leg(moving * length, height, travelled, self.exchange.along(s, x, y, moving))
            )
            travelled = travelled + moving * length
            height = np.where(active, np.where(wet, 0.0, s.read(ground, x, y)), height)
            active = active & ~arrived
        dx = x - start_x
        if s.period is not None and s.wraps:
            dx -= s.period * np.rint(dx / s.period)
        # Air that circles mixes with the air beside it, so its loops add no drying.
        direct = np.hypot(dx, y - start_y)
        return Journey(supply, tuple(legs), np.minimum(travelled, direct), height)

    def arrival(self, journey: Journey, controls: MoistureControls) -> Arrival:
        """Follow the air forward. Each new height strips it and every descent behind a ridge dries it."""
        site = self.stations.ground
        contrast = controls.orographic_contrast
        directness = journey.directness
        vapour, top = journey.supply, journey.source_height_m
        last, windward = journey.source_height_m, np.zeros_like(site)
        for leg in reversed(journey.legs):
            near = np.exp(-leg.distance_m / LIFT_M)
            length = leg.length_m * directness
            climbed = np.maximum(0.0, leg.height_m - top) * (1 - near)
            windward += near * (leg.height_m - last)
            vapour = vapour * np.exp(
                -length / controls.drying_reach_metres - STRIPPED * climbed * contrast / SHADOW_M
            )
            vapour = leg.exchange.after(vapour, length)
            top, last = np.maximum(top, leg.height_m), leg.height_m
        sunk = (1 - STRIPPED) * np.maximum(0.0, top - site)
        vapour = vapour * np.exp(-sunk * contrast / SHADOW_M)
        return Arrival(self.through_doors(vapour), np.maximum(0.0, windward))

    def through_doors(self, vapour: Field) -> Field:
        """Air leaving a door is as damp as the place it entered."""
        s = self.stations
        x, y = s.points()
        result = vapour
        for door in self.doors:
            entry = np.array([door.entry[0]]), np.array([door.entry[1]])
            damp = s.read(vapour, *entry).item()
            dx = x - door.exit[0]
            if s.period is not None:
                dx -= s.period * np.rint(dx / s.period)
            share = np.exp(-(dx**2 + (y - door.exit[1]) ** 2) / (1.5 * s.grid.step) ** 2)
            result = result + share * (damp - result)
        return result

    def ascent(self) -> Field:
        """Air rises into a low and as it moves poleward. Under a high it sinks and holds its water."""
        poleward = self.wind.surface.north * np.sign(self.stations.latitudes())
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

    def demand(self, hollow: Field, fog: Field) -> Field:
        """Water the air would take from wet ground over a year. Warm open country asks most."""
        warmth = np.clip((self.air_c + 10) / 43, 0.0, 1.4)
        breeze = 1 + 0.2 * np.maximum(0.0, self.wind.surface.speed - 1)
        return (350 + 1050 * warmth) * (1 - 0.28 * hollow - 0.16 * fog) * breeze

    def season(self) -> Field:
        """How much of the year's rain comes in one season."""
        monsoon = self.wind.circulation.seasonal_reversal
        _, north = self.aloft()
        contrast = 0.18 + 0.58 * monsoon + 0.12 * self.storms + 0.09 * np.abs(north)
        return np.clip(contrast, 0.0, 1.0)


@dataclass(frozen=True)
class Inheritance:
    """How a finer map keeps its parent's climate while its own ground redistributes it."""

    parent: Moisture
    stations: Stations

    def broad(self, local: Field) -> Field:
        """What the parent's stations would hold of a field this map has worked out."""
        step = self.parent.grid.step / self.stations.grid.step
        # The spread of the quadratic spline the parent is read through.
        return ndi.gaussian_filter(local, step / 2)

    def held(self, field: Field) -> Field:
        return self.parent.read(field, *self.stations.points())

    def share(self, old: Field, local: Field) -> Field:
        """Finer hills move the parent's water about within the country it fell on."""
        return self.held(old) * local / self.broad(local)

    def difference(self, old: Field, local: Field) -> Field:
        return np.clip(self.held(old) + local - self.broad(local), 0.0, 1.0)


def moisture(
    air: MoistureInputs,
    seed: int,
    controls: MoistureControls = DEFAULT_MOISTURE,
    parent: Moisture | None = None,
) -> Moisture:
    s = air.stations
    arrival = air.arrival(air.journey(parent), controls)
    yielded = arrival.vapour * air.ascent() * arrival.lift(controls.orographic_contrast)
    storms = 480 * air.storms * controls.storm_contribution
    rain = controls.wetness * (95 + 1500 * yielded + storms + air.monsoon())
    hollow = s.hollows(air.exterior)
    fog = air.fog(hollow, rain)
    rain += controls.wetness * 140 * fog
    demand, season = air.demand(hollow, fog), air.season()
    if parent is None:
        rain *= 1 + 0.07 * s.noise(seed, "climate.moisture.mixing", s.chart.span * 0.18, 2)
    else:
        prior = Inheritance(parent, s)
        rain = prior.share(parent.annual_mm, rain)
        demand = prior.share(parent.demand_mm, demand)
        season = prior.difference(parent.seasonal_contrast, season)
        fog = prior.difference(parent.fog, fog)
    bends = Bends(seed, s.chart, s.grid.step)
    return Moisture(
        s.grid,
        s.wraps,
        s.period,
        arrival.vapour,
        rain,
        demand,
        season,
        fog,
        controls.anchors,
        bends,
    )
