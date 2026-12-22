"""Settle living cover and the soil beneath it in one decision, and give the land its places."""

from dataclasses import dataclass

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, Magic
from atlas.generation.copperhead.country import Country
from atlas.generation.copperhead.families.places import Border, inherit
from atlas.generation.copperhead.products.ecosystems import (
    Brought,
    Earth,
    Ecosystems,
    Felt,
    LivedIn,
    Place,
    Worn,
)
from atlas.generation.copperhead.subjects import Family

from .contest import Vigour
from .doors import Doors
from .lands import Lands
from .lived import Lived
from .margins import Between, Presence
from .placing import Ledger, places
from .reach import Reach, strengths, taken_up
from .signs import Signs
from .soil import Ground, sky
from .stands import named, regrown
from .survey import Air, Inputs, Spells, Survey

__all__ = ["Air", "Inputs", "Spells", "develop", "lived_in"]


@dataclass(frozen=True)
class Settling:
    """One map's exposed land, on its way from bare ground to finished country."""

    survey: Survey
    country: Country
    ground: Ground
    felt: Felt
    strengths: dict[Magic, Field]
    vigour: Vigour

    @classmethod
    def opened(cls, survey: Survey) -> "Settling":
        country = survey.country()
        ground = Ground._make(country.at(v) for v in survey.ground)
        felt = Reach(survey, country).felt()
        taken = strengths(felt, country)
        return cls(survey, country, ground, felt, taken, Vigour.judge(ground, taken))

    def places(self) -> Family[Place]:
        """A world chooses its places. A finer map draws the ones it was given more closely."""
        inputs, parent = self.survey.inputs, self.survey.parent
        if parent is not None:
            border = Border(inputs.view, self.country.step, parent.grid.step)
            return inherit(parent.places, border)
        if not self.country.cells.size:
            return Family[Place]()
        signs = {k: self.country.at(v) for k, v in Signs(self.survey, self.felt).all().items()}
        ledger = Ledger.opened(self.country, self.vigour, signs)
        return places(ledger, self.ground, inputs.controls)

    def finished(self) -> Ecosystems:
        survey, c = self.survey, self.country
        inputs = survey.inputs
        family = self.places()
        presence = Presence.felt(c, family)
        between = Between(c, presence, survey.parent)
        wind = between.carried(inputs.air.wind)
        ground = between.changed(self.ground, wind)
        river = c.at(survey.river_m)
        member = between.common(ground, c.at(Signs(survey, self.felt).lime()), river)
        held = presence.held(c, self.vigour)
        for i, s in enumerate(presence.places):
            here = held == i
            member[here] = self.vigour.version(s.domain.kind)[here]
        member = taken_up(member, self.vigour, self.strengths, c)
        known = survey.parent.strangers if survey.parent else ()
        doors = Doors(c, ground, member, inputs.openings, known)
        strangers = tuple(doors.strangers(presence))
        ground, member, strange = doors.through(strangers)
        member, soil, years = regrown(c, ground, member, c.at(survey.storms))
        silt = c.at(survey.silt_m)
        kinds = named(ground, soil, silt, river)
        rain = ground.rain_m * sky(EVERY.traits.shade[member, 0])
        earth = Earth(
            c.raster(soil.fertility),
            c.raster(soil.wet),
            c.raster(soil.organic_m),
            survey.silt_m,
            c.raster(rain),
        )
        parent = survey.parent.lands if survey.parent else Family()
        return Ecosystems(
            c.grid,
            c.wraps,
            c.labels(member),
            c.labels(kinds),
            earth,
            c.raster(years),
            wind,
            self.felt,
            c.raster(presence.most),
            family,
            Lands(inputs.view, c, kinds, parent).found(),
            strangers,
            c.mask(strange),
        )


def develop(inputs: Inputs, parent: Ecosystems | None = None) -> Ecosystems:
    return Settling.opened(Survey(inputs, parent)).finished()


def lived_in(
    inputs: Inputs,
    made: Ecosystems,
    trodden: tuple[Worn, Brought],
    parent: Ecosystems | None = None,
    known: LivedIn | None = None,
) -> LivedIn:
    """The same country once animals have lived in it."""
    return Lived.opened(Survey(inputs, parent), made, *trodden).settled(known)
