"""Settle the soil one growth would keep, and judge how well it could live on it.

Every trait holds a row for each ecosystem, or one value for each cell once
the ecosystem there is known. Ground holds one value for each exposed cell.
"""

from typing import NamedTuple

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.ecosystems import OPEN_SKY, Traits
from atlas.generation.copperhead.country import ramp

# Water stored by a metre of clay and by a metre of sand.
CLAY_STORE, SAND_STORE = 0.21, 0.07
# Yearly water that leaves level, sealed ground, in metres.
SEEP_AWAY = 0.10
# Metres of dead matter kept where rot takes a year's litter in a year.
LITTER_M = 0.10
# Rot that carries on without air.
DROWNED_ROT = 0.10
# How far closed growth raises its own rain, and bare ground loses it. Earth shows
# a third of this. The rest is exaggeration, and it tips middling country over.
OWN_WEATHER = 0.9
# Food lost from ground that rain alone keeps waterlogged.
STARVED = 0.5
# Keeps a share of nothing finite.
SOME = 1e-9


class Ground(NamedTuple):
    """What geology, water and weather leave before anything grows."""

    summer_c: Field
    winter_c: Field
    rain_m: Field
    demand_m: Field
    # Swing of the wet and dry halves about the mean, as a share of the rain.
    contrast: Field
    # River and spring water at the roots, and water only a buried source supplies.
    seep_m: Field
    deep: Field
    # Share of the year river, lake or spring water stands here.
    wet: Field
    mantle_m: Field
    sand: Field
    bases: Field
    salt: Field
    # Fall in metres per metre, and how freely the rock below takes water.
    slope: Field
    porous: Field
    # Dead matter already on the ground, washed in by rivers or grown by Greenwood.
    debris_m: Field

    @property
    def mean_c(self) -> Field:
        return 0.5 * (self.summer_c + self.winter_c)

    def at(self, cells: slice | Indices) -> "Ground":
        return Ground._make(v[cells] for v in self)


class Soil(NamedTuple):
    """Ground as one ecosystem leaves it. Rows are ecosystems, columns are cells."""

    unmet: Field
    wet: Field
    organic_m: Field
    fertility: Field
    burn: Field
    leach: Field
    # Share of the year's demand that rain and rivers leave unmet.
    dry: Field

    def row(self, i: int, cells: Indices) -> "Soil":
        return Soil._make(v[i, cells][None] for v in self)


def sky(shade: Field) -> Field:
    """Rain over a growth, against rain over open country. Shaded ground feeds its own clouds."""
    return 1 + OWN_WEATHER * (shade - OPEN_SKY)


def rot(g: Ground, wet: Field) -> Field:
    """Doubles with ten degrees and nearly stops under standing water."""
    warmth = np.exp2((g.mean_c - 10) / 10)
    return 0.09 + warmth * (1 - (1 - DROWNED_ROT) * wet)


def kept(g: Ground, t: Traits[Field]) -> Field:
    """Water held for the dry half of the year, counting the humus the growth would build."""
    humus = np.minimum(LITTER_M * t.litter / rot(g, np.zeros_like(g.wet)), 0.3)
    reach = np.minimum(g.mantle_m, t.root_m)
    return reach * (CLAY_STORE + (SAND_STORE - CLAY_STORE) * g.sand) + 0.5 * humus


def thirst(g: Ground, use: Field, store: Field, rain_m: Field) -> Field:
    """The share of the growth's dry season need that rain, rivers and stored water miss."""
    need = 0.5 * use * g.demand_m
    spare = np.maximum(0.0, 0.5 * rain_m * (1 + g.contrast) + 0.5 * g.seep_m - need)
    unmet = need - 0.5 * rain_m * (1 - g.contrast) - 0.5 * g.seep_m - np.minimum(store, spare)
    return np.maximum(0.0, unmet) / np.maximum(need, SOME)


def settle(g: Ground, t: Traits[Field]) -> Soil:
    """The soil each ecosystem keeps once it has held the ground."""
    need = 0.5 * t.use * g.demand_m
    rain = g.rain_m * sky(t.shade)
    unmet = thirst(g, t.use, kept(g, t), rain)
    # Rain the growth cannot use either runs off, sinks or stands.
    excess = np.maximum(0.0, rain - 2 * need)
    escape = SEEP_AWAY + 300 * g.slope + 1.5 * g.porous + 0.8 * g.sand
    standing = excess**2 / (excess**2 + escape**2)
    wet = 1 - (1 - g.wet) * (1 - standing)
    wet = wet + t.sponge * (1 - wet) * ramp((rain / g.demand_m - 0.7) / 0.6 + g.wet)
    organic = LITTER_M * t.litter / rot(g, wet)
    leach = excess / (excess + 0.8)
    gift = 1.5 * t.mellow * np.minimum(organic, 0.16)
    # Standing rain brings no food. River and spring water does.
    fed = 1 - STARVED * standing * (1 - g.wet)
    fertility = np.clip(g.bases * (1 - 0.65 * leach) * fed + gift, 0.0, 1.0)
    burn = t.fuel * ramp((unmet - 0.05) / 0.45) * (1 - wet) * ramp(rain / 0.35)
    dry = np.clip(1 - (rain + g.seep_m) / g.demand_m, 0.0, 1.0)
    return Soil(unmet, wet, organic, fertility, burn, leach, dry)


def below(value: Field, most: Field, span: float) -> Field:
    """One up to a limit, fading to nought over the span beyond it."""
    return 1 - ramp((value - most) / span)


def above(value: Field, least: Field, span: float) -> Field:
    """One from a need upward, fading to nought over the span short of it."""
    return np.where(least > 0, ramp((value - least) / span + 1), 1.0)


def filled(value: Field, need: Field) -> Field:
    """How much of a need is there, and one where there is no need."""
    return np.where(need > 0, ramp(value / np.maximum(need, SOME)), 1.0)


def limits(g: Ground, t: Traits[Field], soil: Soil, unmet: Field) -> dict[str, Field]:
    """Each limit stands alone. Plenty of one thing never makes up for another."""
    return {
        "summer too cold": ramp((g.summer_c - t.summer_c) / 5),
        "winter too cold": ramp((g.winter_c - t.winter_c) / 7),
        "winter too mild": below(g.winter_c, t.mild_c, 5),
        "too dry": below(unmet, t.drought, 0.25),
        "drowned": below(soil.wet, t.flood, 0.22),
        "not wet enough": above(soil.wet, t.marsh, 0.18),
        "too salt": below(g.salt, t.salt, 0.15),
        "not salt enough": above(g.salt, t.brine, 0.10),
        "too thin": filled(g.mantle_m + soil.organic_m, t.depth_m),
        "too poor": above(soil.fertility, t.food, 0.10),
        "nothing to feed on": filled(np.maximum(soil.organic_m, g.debris_m), t.rot_m),
        "no buried water": above(g.deep, t.deep, 0.10),
        "burned out": below(soil.burn, t.fire, 0.20),
        "not dry enough": above(soil.dry, t.arid, 0.12),
        "too little sand": above(g.sand, t.grit, 0.12),
    }


def growth(g: Ground, t: Traits[Field], soil: Soil, unmet: Field) -> Field:
    """The scarcest thing decides."""
    shape = np.broadcast_shapes(unmet.shape, soil.wet.shape)
    result = np.ones(shape)
    for value in limits(g, t, soil, unmet).values():
        np.minimum(result, value, out=result)
    return result
