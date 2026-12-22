"""How far living things and water carry each magic from where it rises, and where two meet.

Sites of magic are small. Growth feels them much further off, because each has something
that takes it on: rivers for Fire, roots for Greenwood, dust for Salt and fog for Pressure.
"""

from dataclasses import dataclass
from functools import cached_property

import atlas_native
import numpy as np
from scipy import ndimage as ndi
from scipy.special import ndtr

from atlas.generation.copperhead.arrays import Field, Indices, Mask, buffer, unpack
from atlas.generation.copperhead.catalogues.ecosystems import ALL, EVERY, LANDSCAPES, TOUCHES, Magic
from atlas.generation.copperhead.country import Country, ramp
from atlas.generation.copperhead.products.ecosystems import Felt
from atlas.generation.materials.rock import MagicSystem

from .contest import Vigour
from .survey import Survey

# Distance over which each magic falls to a third in open ground.
WARMTH_M, ROOTS_M, BLOWN_M, FOG_M = 30_000.0, 55_000.0, 45_000.0, 60_000.0
# Distance over which river water loses two thirds of the warmth it picked up.
DOWNSTREAM_M = 140_000.0
# Share of a cell a river has to water before it carries warmth on.
RUNS = 0.12
# Aurora that growth can live on in full, and Pressure and sanctity felt in full.
BRIGHT, HEAVY, SACRED = 0.55, 0.25, 0.30
# Share of the light that rock with no lattice in it still passes on.
DULL = 0.6
# How much rough country bends what carries a magic, and over what distance.
ROUGH, ROUGH_M = 0.45, 70_000.0
# A site weaker than this keeps to its own ground.
CARRIES = 0.25
# Growth weaker than this does not hold ground.
LIVES = 0.12
# Strength below which nothing answers to a magic.
FAINT = 0.05
# Two magics meet where the weaker has at least this much of its full strength.
MEETS = 0.30
# Patches in which growth near a magic has taken it up or not.
OUTLIERS_M = 40_000.0
# How much a second magic takes from growth that has taken up only the first.
DISPUTED = 0.8
# Bare ground, wet air and rainy country slow what crosses them by up to this much.
HINDERED = 4.0


def slowed(ease: Field) -> Field:
    """Cost of crossing ground that carries a magic well at one and badly at nought."""
    return 1 + (HINDERED - 1) * (1 - np.clip(ease, 0.0, 1.0))


@dataclass(frozen=True)
class Reach:
    """Each magic at its sources, and then as the country round them feels it."""

    survey: Survey
    country: Country

    def carried(self, source: Field, reach_m: float, ease: Field, came: Field | None) -> Field:
        """Spread from strong sources and from beyond the map's edge, over ground that helps."""
        c = self.country
        strong = np.where(source >= CARRIES, source, 0.0)
        if came is not None:
            strong = np.maximum(strong, np.where(self.rim, came, 0.0))
        seeds = strong >= FAINT
        if not seeds.any():
            return source
        cost = np.where(seeds, -np.log(np.clip(strong, FAINT, 1.0)), 0.0)
        sites = np.column_stack((np.where(seeds, 0.0, -1.0), cost))
        pace = slowed(ease) * self.rough * c.step / reach_m
        run = unpack(atlas_native.front_contest(buffer(sites), c.graph, buffer(pace)), 2)
        return np.maximum(source, np.where(run[:, 0] >= 0, np.exp(-run[:, 1]), 0.0))

    @cached_property
    def rough(self) -> Field:
        return np.exp(ROUGH * self.country.pattern("magic paths", ROUGH_M))

    @cached_property
    def rim(self) -> Mask:
        """Cells along the open edges of the map."""
        edge = np.ones(self.country.shape, dtype=bool)
        edge[1:-1, slice(None) if self.country.wraps else slice(1, -1)] = False
        return edge.ravel()[self.country.cells]

    def downstream(self, warmth: Field) -> Field:
        """Rivers take warmth on until they have lost it."""
        step = self.country.step
        runs = self.survey.watered.ravel() > RUNS
        result = warmth.ravel().copy()
        cells = np.flatnonzero((result >= CARRIES) & runs)
        kept = float(np.exp(-1.2 * step / DOWNSTREAM_M))
        while cells.size:
            below = self.survey.below(cells)
            arriving = result[cells] * kept
            better = runs[below] & (arriving > result[below]) & (arriving >= FAINT)
            np.maximum.at(result, below[better], arriving[better])
            cells = np.unique(below[better])
        return result.reshape(warmth.shape)

    def ashore(self, weight: Field) -> Field:
        """Pressure on the sea beside each cell, brought in with the fog it makes."""
        away = 1 + int(np.ceil(FOG_M / 4 / self.country.step))
        return ndi.maximum_filter(weight, 2 * away + 1, mode=self.country.edges)

    def felt(self) -> Felt:
        s, c = self.survey, self.country
        spells, air, ground = s.inputs.spells, s.inputs.air, s.ground
        came = s.arriving
        rooted = ramp(ground.mantle_m / 0.5) * (1 - ground.salt)
        # Growth takes up the light the ground holds, and ground holds it unevenly.
        light = (DULL + (1 - DULL) * np.tanh(3 * spells.crystal)) / c.raster(self.rough).clip(0.2)
        sources = Felt(
            fire=self.downstream(np.clip(spells.fire, 0.0, 1.0)),
            aurora=ramp(spells.aurora * light / BRIGHT),
            pressure=np.clip(self.ashore(spells.pressure) / HEAVY, 0.0, 1.0) * ramp(air.fog / 0.2),
            salt=np.clip(1.5 * spells.salt, 0.0, 1.0),
            greenwood=np.clip(spells.greenwood, 0.0, 1.0),
            hallowed=ramp(spells.hallowed / SACRED),
        )
        reaches = {
            "fire": (WARMTH_M, np.ones_like(air.fog)),
            "pressure": (FOG_M, ramp(air.fog / 0.3)),
            "salt": (BLOWN_M, air.dry),
            "greenwood": (ROOTS_M, np.maximum(rooted, ground.deep)),
        }
        made = sources._asdict()
        for name, (reach_m, ease) in reaches.items():
            beyond = None if came is None else c.at(getattr(came, name))
            made[name] = c.raster(self.carried(c.at(made[name]), reach_m, c.at(ease), beyond))
        # A sanctuary turns every other magic aside.
        open_ = 1 - sources.hallowed
        return Felt._make(
            v * s.exposed * (1.0 if name == "hallowed" else open_) for name, v in made.items()
        )


def strengths(felt: Felt, country: Country) -> dict[Magic, Field]:
    """How strongly each magic, alone or meeting another, is there for growth to take up."""
    values = {MagicSystem(name): country.at(v) for name, v in felt._asdict().items()}
    ranked = np.sort(np.stack(list(values.values())), axis=0)
    first, second = ranked[-1], ranked[-2]
    result: dict[Magic, Field] = {}
    for magic in TOUCHES:
        weakest = np.min([values[s] for s in magic], axis=0)
        if len(magic) > 1:
            result[magic] = np.where(weakest >= np.maximum(MEETS, second), weakest, 0.0)
        else:
            result[magic] = np.where(weakest >= first, weakest - DISPUTED * second, 0.0)
        result[magic] = np.where(result[magic] >= FAINT, result[magic], 0.0)
    return result


def taken_up(
    member: Indices, vigour: Vigour, strengths: dict[Magic, Field], country: Country
) -> Indices:
    """Plain growth changes where a magic is strong, in patches that thin out as it fades."""
    result = member.copy()
    odds = ndtr(country.pattern("magic outliers", OUTLIERS_M))
    plain = np.where(member < ALL.size, EVERY.plain[member], "")
    for name, landscape in LANDSCAPES.items():
        found = vigour.found.get(name)
        if found is None or not landscape.magic:
            continue
        here = plain[found.cells] == landscape.plain
        lives = np.minimum(found.fit, strengths[landscape.magic][found.cells])
        changed = here & (lives > np.maximum(odds[found.cells], LIVES))
        result[found.cells[changed]] = found.member[changed]
    return result
