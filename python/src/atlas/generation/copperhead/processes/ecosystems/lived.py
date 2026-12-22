"""Settle living cover again where animals have changed the ground, the air or the magic.

Growth never learns which animal did it. The changed ground goes back through the same contest
that settled the map, and only where that gives another answer does anything change.
"""

from collections.abc import Mapping
from dataclasses import dataclass, replace
from functools import cached_property
from types import MappingProxyType

import numpy as np
from numpy.typing import NDArray
from scipy.special import ndtr

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.catalogues.ecosystems import EVERY
from atlas.generation.copperhead.country import Country
from atlas.generation.copperhead.products.ecosystems import (
    Brought,
    Earth,
    Ecosystems,
    Felt,
    LivedIn,
    SoilLand,
    Worn,
)
from atlas.generation.copperhead.subjects import Family

from .ages import Clearing
from .contest import Vigour
from .doors import Doors
from .lands import Lands
from .margins import Between, Presence
from .reach import LIVES, strengths, taken_up
from .signs import Signs
from .soil import Ground, Soil, growth, settle, sky
from .stands import named, regrown, under
from .survey import Survey

# Change weaker than this leaves the ground as it was.
FAINT: Mapping[str, float] = MappingProxyType(
    {
        **dict.fromkeys(Worn._fields, 0.05),
        "winter_c": 0.5,
        "summer_c": 0.5,
        "height_m": 2.0,
        "cleared": 0.002,
    }
)
# River water a full spring brings to the roots, against what the air could take.
SPRING = 0.9
# Dead matter on ground that dung and bodies have fed in full, in metres.
DUNG_M = 0.12
# Degrees a kilometre of height takes from the air, and degrees that double its thirst.
COOLING_C, THIRST_C = 6.5, 22.0
# Breadth of the ground a herd clears at one time, and of the patches of what it plants.
TRAMPLED_M, PLANTED_M = 9_000.0, 30_000.0
# Share of the light a woven roof has to keep out before only fungi grow beneath it.
DARK = 0.5
FUNGI, TREES = "fungi", "trees"


def pulled(value: Field, up: Field | float, down: Field | float) -> Field:
    """A share drawn towards one and towards nought at once, whichever came first."""
    both = np.asarray(up + down, dtype=np.float64)
    target = up / np.maximum(both, 1e-9)
    return value + (target - value) * -np.expm1(-both)


def trampled(g: Ground, w: Worn, steeper: Field) -> Ground:
    """Ground after every push on it. Living cover meets the result as it would any ground."""
    cooler = COOLING_C * w.height_m / 1000
    summer, winter = g.summer_c + w.summer_c - cooler, g.winter_c + w.winter_c - cooler
    demand = g.demand_m * np.exp2((summer + winter - 2 * g.mean_c) / 2 / THIRST_C)
    seep = g.seep_m * np.exp(-w.parched)
    seep += np.maximum(SPRING * demand - seep, 0.0) * -np.expm1(-w.springs)
    return g._replace(
        summer_c=summer,
        winter_c=winter,
        rain_m=g.rain_m * np.exp(w.rain),
        demand_m=demand,
        seep_m=seep,
        deep=pulled(g.deep, w.springs, w.parched),
        wet=pulled(g.wet, w.flooded, w.drained + w.parched),
        mantle_m=g.mantle_m * np.exp(-w.stripped),
        bases=pulled(g.bases, w.fed, w.starved),
        salt=pulled(g.salt, w.salted, 0.0),
        slope=g.slope + steeper,
        debris_m=np.maximum(g.debris_m, DUNG_M * -np.expm1(-w.fed)),
    )


def roofs() -> Indices:
    """For each growth, the same trees with only fungi beneath them, or itself."""
    index = {(m.dominant, m.coping, m.companion, m.magic): i for i, m in enumerate(EVERY.members)}
    return np.array(
        [
            index.get((m.dominant, m.coping, FUNGI, m.magic), i) if m.dominant == TREES else i
            for i, m in enumerate(EVERY.members)
        ],
        dtype=np.int64,
    )


ROOFED = roofs()


@dataclass(frozen=True)
class Stand:
    """What grows on some cells, the soil beneath it and the years since it was cleared."""

    ground: Ground
    member: Indices
    soil: Soil
    years: Field
    strange: Mask


@dataclass(frozen=True)
class Lived:
    """The cells that animals have changed, before and after they did."""

    survey: Survey
    made: Ecosystems
    # The whole map's exposed land, and the part of it that animals changed.
    whole: Country
    country: Country
    worn: Worn
    brought: Brought

    @classmethod
    def opened(cls, survey: Survey, made: Ecosystems, worn: Worn, brought: Brought) -> "Lived":
        whole = survey.country()
        touched = np.zeros(made.cover.size, dtype=bool)
        for name, change in worn._asdict().items():
            touched |= np.abs(change) > FAINT[name]
        near = np.flatnonzero(touched[whole.cells])
        some = replace(whole, cells=whole.cells[near], toll=whole.toll[near])
        at = some.cells
        return cls(
            survey,
            made,
            whole,
            some,
            Worn._make(v[at] for v in worn),
            Brought(
                tuple((row, v[at]) for row, v in brought.seeds),
                tuple((magic, v[at]) for magic, v in brought.spells),
            ),
        )

    @cached_property
    def presence(self) -> Presence:
        return Presence.felt(self.country, self.made.places)

    @cached_property
    def between(self) -> Between:
        return Between(self.country, self.presence, self.survey.parent)

    @cached_property
    def ground(self) -> Ground:
        """The ground as places and wind left it."""
        found = Ground._make(self.country.at(v) for v in self.survey.ground)
        return self.between.changed(found, self.made.downwind)

    @cached_property
    def trodden(self) -> Ground:
        """The same ground once animals have lived on it."""
        return trampled(self.ground, self.worn, self.steeper)

    @cached_property
    def steeper(self) -> Field:
        moved = self.country.raster(self.worn.height_m)
        rise = np.asarray(np.gradient(moved, self.country.step), dtype=np.float64)
        return self.country.at(np.linalg.norm(rise, axis=0))

    @cached_property
    def felt(self) -> Felt:
        """Magic on the whole map, put out where it is eaten and lit where it is carried."""
        values = {k: self.country.at(v) for k, v in self.made.felt._asdict().items()}
        for magic, push in self.brought.spells:
            for system in magic:
                values[system.value] = pulled(values[system.value], push, 0.0)
        result = {k: v.copy() for k, v in self.made.felt._asdict().items()}
        for name, value in values.items():
            result[name].ravel()[self.country.cells] = value * np.exp(-self.worn.dispelled)
        return Felt(**result)

    def planted(self, g: Ground, member: Indices) -> Indices:
        """Growth of another country stands wherever its seeds fall and it can live."""
        result = member.copy()
        odds = ndtr(self.country.pattern("planted", PLANTED_M))
        for row, push in self.brought.seeds:
            cells = np.flatnonzero(-np.expm1(-push) > odds)
            t = EVERY.some(np.array([row])).traits
            here = g.at(cells)
            soil = settle(here, t)
            lives = growth(here, t, soil, soil.unmet)[0] > LIVES
            result[cells[lives]] = row
        return result

    def stand(self, g: Ground, felt: Felt, worn: Worn | None) -> Stand:
        """What the ground carries, by the rules that settled the map in the first place."""
        c, survey = self.country, self.survey
        taken = strengths(felt, c)
        vigour = Vigour.judge(g, taken)
        lime = c.at(Signs(survey, self.made.felt).lime())
        member = self.between.common(g, lime, c.at(survey.river_m))
        held = self.presence.held(c, vigour)
        for i, s in enumerate(self.presence.places):
            here = held == i
            member[here] = vigour.version(s.domain.kind)[here]
        member = taken_up(member, vigour, taken, c)
        ways: tuple[Clearing, ...] = ()
        if worn is not None:
            member = self.planted(g, member)
            roofed = -np.expm1(-worn.roofed) > DARK
            member = np.where(roofed, ROOFED[member], member)
            ways = (Clearing("animals", TRAMPLED_M, worn.cleared),)
        through = Doors(c, g, member, (), self.made.strangers).through(self.made.strangers)
        blown, came, strange = through
        if worn is not None:
            # What came through a tear lives on the magic of the tear.
            strange &= worn.dispelled < 1
        g = Ground._make(np.where(strange, a, b) for a, b in zip(blown, g, strict=True))
        member = np.where(strange, came, member)
        member, soil, years = regrown(c, g, member, c.at(survey.storms), ways)
        return Stand(g, member, soil, years, strange)

    def settled(self, parent: LivedIn | None) -> LivedIn:
        c, made = self.country, self.made
        changed = np.zeros(made.cover.shape, dtype=bool)
        if not c.cells.size:
            return LivedIn(made, changed)
        before = self.stand(self.ground, made.felt, None)
        after = self.stand(self.trodden, self.felt, self.worn)
        # Both were settled on part of the map, so only the difference between them is real.
        other = after.member != before.member
        member = np.where(other, after.member, made.cover.ravel()[c.cells])
        soil = under(after.ground, member)
        silt, river = c.at(self.survey.silt_m), c.at(self.survey.river_m)
        rain = after.ground.rain_m * sky(EVERY.traits.shade[member, 0])
        earth = Earth(soil.fertility, soil.wet, soil.organic_m, silt, rain)
        kinds = self.over(made.soil, named(after.ground, soil, silt, river))
        changed.ravel()[c.cells] = other
        cover = self.over(made.cover, member)
        ecosystems = replace(
            made,
            cover=cover,
            soil=kinds,
            earth=Earth._make(self.over(a, b) for a, b in zip(made.earth, earth, strict=True)),
            stand_years=self.over(made.stand_years, after.years),
            felt=self.felt,
            lands=self.remarked(kinds, parent.ecosystems.lands if parent else Family()),
            strange=self.over(made.strange, after.strange),
        )
        return LivedIn(ecosystems, changed)

    def over[D: np.generic](self, values: NDArray[D], here: NDArray[D]) -> NDArray[D]:
        result = values.copy()
        result.ravel()[self.country.cells] = here
        return result

    def remarked(self, kinds: Indices, parent: Family[SoilLand]) -> Family[SoilLand]:
        """Stretches of rare ground keep the names they had before animals reshaped them."""
        known = self.made.lands
        had = {s.id for s in known.subjects}
        more = (s for s in parent.resolved if s.id not in had)
        known = replace(known, subjects=(*known.subjects, *more))
        found = Lands(self.survey.inputs.view, self.whole, kinds.ravel()[self.whole.cells], known)
        return found.found()
