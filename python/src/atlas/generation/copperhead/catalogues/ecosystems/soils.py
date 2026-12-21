"""Names for the ground living cover leaves, from its measured properties."""

from collections.abc import Mapping
from dataclasses import dataclass, field
from types import MappingProxyType
from typing import NamedTuple

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices, Mask


class Evidence(NamedTuple):
    """What a spade would find. Every array holds one value for each cell."""

    # Loose ground over the rock, with the dead matter in it, and that matter alone.
    depth_m: Field
    organic_m: Field
    salt: Field
    # Share of the year under water.
    wet: Field
    fertility: Field
    # Share of its minerals that rain washes out.
    leach: Field
    # Windblown silt, and what rivers laid down.
    silt_m: Field
    river_m: Field
    mean_c: Field

    def named(self) -> Indices:
        """The row in `SOILS` that each cell answers to."""
        tests = np.stack([soil.test(self) for soil in SOILS])
        return np.argmax(tests, axis=0).astype(np.int64)


type Bounds = Mapping[str, float]
ANY: Bounds = MappingProxyType({})


@dataclass(frozen=True)
class Soil:
    key: str
    above: Bounds = field(default=ANY)
    below: Bounds = field(default=ANY)
    # People remark on it, so a stretch of it is outlined on the map.
    rare: bool = False

    def test(self, evidence: Evidence) -> Mask:
        held = np.ones_like(evidence.wet, dtype=bool)
        for name, values in zip(Evidence._fields, evidence, strict=True):
            held &= values > self.above.get(name, -np.inf)
            held &= values < self.below.get(name, np.inf)
        return held


# The first test that holds names the ground.
SOILS = (
    Soil("bare rock", below={"depth_m": 0.08}),
    Soil("salt crust", above={"salt": 0.55}, rare=True),
    Soil("peat", above={"organic_m": 0.32, "wet": 0.45}, rare=True),
    Soil("thin stony soil", below={"depth_m": 0.33}),
    Soil("wet clay", above={"wet": 0.55}),
    Soil(
        "black earth",
        above={"fertility": 0.62, "organic_m": 0.09, "silt_m": 0.35},
        below={"leach": 0.25},
        rare=True,
    ),
    Soil("bottomland", above={"river_m": 0.5}, rare=True),
    Soil("desert ground", below={"organic_m": 0.022}),
    Soil("sour sand", below={"fertility": 0.20}),
    Soil("red earth", above={"mean_c": 19, "leach": 0.25}),
    Soil("brown earth"),
)
