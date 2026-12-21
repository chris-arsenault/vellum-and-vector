"""Settle living cover and the soil beneath it in one decision, and give the land its places."""

from dataclasses import dataclass

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.ecosystems import ALL, Evidence, Traits, named
from atlas.generation.copperhead.families.places import Border, inherit
from atlas.generation.copperhead.products.ecosystems import Earth, Ecosystems, Place
from atlas.generation.copperhead.subjects import Family

from .contest import Vigour, blocks
from .land import Country
from .lands import Lands
from .margins import Between, Presence
from .placing import Ledger, places
from .signs import Signs
from .soil import Ground, Soil, settle, sky
from .survey import Air, Inputs, Spells, Survey

__all__ = ["Air", "Inputs", "Spells", "develop"]


def under(g: Ground, member: Indices) -> Soil:
    """Every cell's soil beneath what finally grows there."""
    made: list[Soil] = []
    for b in blocks(member.size):
        t = Traits[Field]._make(column[member[b], 0] for column in ALL.traits)
        made.append(settle(g.at(b), t))
    return Soil._make(np.concatenate(v) for v in zip(*made, strict=True))


@dataclass(frozen=True)
class Settling:
    """One map's exposed land, on its way from bare ground to finished country."""

    survey: Survey
    country: Country
    ground: Ground
    vigour: Vigour

    @classmethod
    def opened(cls, survey: Survey) -> "Settling":
        country = survey.country()
        ground = Ground._make(country.at(v) for v in survey.ground)
        return cls(survey, country, ground, Vigour.judge(ground, ALL))

    def places(self) -> Family[Place]:
        """A world chooses its places. A finer map draws the ones it was given more closely."""
        inputs, parent = self.survey.inputs, self.survey.parent
        if parent is not None:
            border = Border(inputs.view, self.country.step, parent.grid.step)
            return inherit(parent.places, border)
        if not self.country.cells.size:
            return Family[Place]()
        signs = {k: self.country.at(v) for k, v in Signs(self.survey).all().items()}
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
        member = between.common(ground, c.at(Signs(survey).lime()), river)
        held = presence.held(c, self.vigour)
        for i, s in enumerate(presence.places):
            here = held == i
            member[here] = self.vigour.version(s.domain.kind)[here]
        soil = under(ground, member)
        silt = c.at(survey.silt_m)
        kinds = named(
            Evidence(
                ground.mantle_m + soil.organic_m,
                soil.organic_m,
                ground.salt,
                soil.wet,
                soil.fertility,
                soil.leach,
                silt,
                river,
                ground.mean_c,
            )
        )
        rain = ground.rain_m * sky(ALL.traits.shade[member, 0])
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
            wind,
            c.raster(presence.most),
            family,
            Lands(inputs.view, c, kinds, parent).found(),
        )


def develop(inputs: Inputs, parent: Ecosystems | None = None) -> Ecosystems:
    return Settling.opened(Survey(inputs, parent)).finished()
