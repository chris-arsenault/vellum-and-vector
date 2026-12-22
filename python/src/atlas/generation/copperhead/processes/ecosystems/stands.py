"""Work out the soil beneath what finally grows, and the age of every stand."""

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, Evidence, Traits
from atlas.generation.copperhead.country import Country

from .ages import Clearing, clearings, first, stand_years, young
from .contest import blocks
from .soil import Ground, Soil, settle


def under(g: Ground, member: Indices) -> Soil:
    """Every cell's soil beneath what finally grows there."""
    made: list[Soil] = []
    for b in blocks(member.size):
        t = Traits[Field]._make(column[member[b], 0] for column in EVERY.traits)
        made.append(settle(g.at(b), t))
    return Soil._make(np.concatenate(v) for v in zip(*made, strict=True))


def regrown(
    country: Country,
    ground: Ground,
    member: Indices,
    storms: Field,
    more: tuple[Clearing, ...] = (),
) -> tuple[Indices, Soil, Field]:
    """Ground cleared too lately to have closed again holds the growth that comes first.

    Also gives each stand's age, the years since its ground was last cleared.
    """
    soil = under(ground, member)
    stature = EVERY.traits.stature[member, 0]
    ways = (*clearings(country, ground, stature, soil.burn, storms), *more)
    years = stand_years(country, stature, ways)
    result = first(ground, member, young(years, stature))
    changed = np.flatnonzero(result != member)
    again = under(ground.at(changed), result[changed])
    for whole, part in zip(soil, again, strict=True):
        whole[changed] = part
    return result, soil, years


def named(g: Ground, soil: Soil, silt_m: Field, river_m: Field) -> Indices:
    """What people would call the ground on each cell, as a row of the catalogue of soils."""
    return Evidence(
        g.mantle_m + soil.organic_m,
        soil.organic_m,
        g.salt,
        soil.wet,
        soil.fertility,
        soil.leach,
        silt_m,
        river_m,
        g.mean_c,
    ).named()
