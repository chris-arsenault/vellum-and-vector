"""How strongly each cell shows something a traveller would remark on, from nought to one."""

from dataclasses import dataclass
from functools import cached_property

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, Mask
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS
from atlas.generation.materials.rock import Rock

from .land import ramp
from .survey import Survey

# The country someone compares a place's weather with.
AROUND_M = 280_000.0
# Magic sites are small. The country within a day or two of one still shows it.
LIT_M = 40_000.0
FELT = 0.05
# How much of the ground beside it has to be a dead river's.
CHANNELLED = 0.12
# Reach over which hills wall a lowland in, and over which lakes gather.
WALLS_M, LAKES_M = 110_000.0, 35_000.0
# Cells over which a marsh or a dead river marks the ground beside it.
BESIDE = 1.5


@dataclass(frozen=True)
class Signs:
    survey: Survey

    def lit(self, magic: Field) -> Field:
        felt = magic >= FELT
        if not felt.any():
            return np.zeros_like(magic)
        away = np.asarray(ndi.distance_transform_edt(~felt), dtype=np.float64)
        return ramp(1.6 - away * self.survey.step / LIT_M)

    def rock(self, *kinds: Rock) -> Field:
        rows = [ROCK_KEYS.index(k) for k in kinds]
        return np.isin(self.survey.inputs.rock, rows).astype(np.float64)

    def beside(self, values: Field) -> Field:
        return self.survey.blur(values, BESIDE * self.survey.step)

    @cached_property
    def wetness(self) -> Field:
        """Rain against thirst, compared with the country around."""
        s = self.survey
        exposed: Mask = s.exposed
        ratio = s.ground.rain_m / s.ground.demand_m
        weight = np.maximum(s.blur(exposed.astype(np.float64), AROUND_M), 1e-3)
        around = s.blur(np.where(exposed, ratio, 0.0), AROUND_M) / weight
        return ratio / np.maximum(around, 0.05)

    def soils(self) -> dict[str, Field]:
        s, g = self.survey, self.survey.ground
        return {
            "black earth": ramp((s.silt_m - 0.5) / 0.6) * ramp((g.bases - 0.45) / 0.2),
            "white lime": self.lime(),
            "black basalt": self.rock(Rock.BASALT),
            "old ash": self.rock(Rock.TUFF),
            "salt ground": ramp((g.salt - 0.12) / 0.2),
            "ice-scoured": ramp((s.relict - 500) / 500),
        }

    def lime(self) -> Field:
        thin = ramp((1.6 - self.survey.ground.mantle_m) / 0.8)
        return self.rock(Rock.LIMESTONE, Rock.MARBLE) * thin

    def waters(self) -> dict[str, Field]:
        s, g = self.survey, self.survey.ground
        lakes = s.blur(s.lakes.astype(np.float64), LAKES_M)
        return {
            "dead rivers": (self.beside(s.old_rivers) > CHANNELLED).astype(np.float64),
            "buried water": ramp((g.deep - 0.35) / 0.25),
            "great river": ramp((s.river_m - 1.6) / 1.2),
            "drowned": ramp((self.beside(g.wet) - 0.12) / 0.2),
            "many lakes": ramp((lakes - 0.06) / 0.12),
        }

    def weather(self) -> dict[str, Field]:
        air, winter = self.survey.inputs.air, self.survey.ground.winter_c
        return {
            "sea fog": ramp((air.fog - 0.16) / 0.18),
            "storm-beaten": ramp((air.storms - 0.2) / 0.35),
            "rain shadow": ramp((0.55 - self.wetness) / 0.3),
            "rain island": ramp((self.wetness - 1.35) / 0.5),
            "deep frost": ramp((-9 - winter) / 8),
        }

    def relief(self) -> dict[str, Field]:
        s = self.survey
        # Ground lying well below the country around it, with that country close by.
        walled = ramp((s.blur(s.height, WALLS_M) - s.height - 120) / 300)
        level = ramp((0.016 - s.slope) / 0.008)
        return {
            "high plateau": ramp((s.height - 700) / 500) * level,
            "mountain-walled": walled,
        }

    def magic(self) -> dict[str, Field]:
        spells = self.survey.inputs.spells
        return {
            "aurora-lit": ramp((spells.aurora - 0.25) / 0.35),
            "Greenwood roots": self.lit(spells.greenwood),
            "Salt crystal": self.lit(spells.salt),
            "captured Fire": self.lit(spells.fire),
            "Hallowed": self.lit(spells.hallowed),
        }

    def all(self) -> dict[str, Field]:
        """One field for each difference in the catalogue."""
        return {
            **self.soils(),
            **self.waters(),
            **self.weather(),
            **self.relief(),
            **self.magic(),
        }
