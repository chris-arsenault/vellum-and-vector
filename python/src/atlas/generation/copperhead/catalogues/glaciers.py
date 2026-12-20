"""Land ice has two forms. A tongue spreads as its valley walls fall away."""

from dataclasses import dataclass

import numpy as np
from pydantic import BaseModel, ConfigDict
from pydantic import Field as Parameter
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS
from atlas.generation.copperhead.grid import smoothstep
from atlas.generation.materials.rock import ROCKS

ERODIBILITY = np.array(
    [(1 - 0.6 * ROCKS[k].hardness) * (1 - 0.3 * ROCKS[k].permeability) for k in ROCK_KEYS]
)


class Controls(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    extent: float = Parameter(default=0.5, ge=0, le=1)
    persistence: float = Parameter(default=0.5, ge=0, le=1)
    marine: float = Parameter(default=0.5, ge=0, le=1)
    tongue_reach: float = Parameter(default=0.5, ge=0, le=1)
    density: float = Parameter(default=0.5, ge=0, le=1)

    @property
    def freezing_c(self) -> float:
        return -3 + 8 * self.extent

    def summer(self, mean: Field, swing: Field) -> Field:
        return mean + swing * (0.42 - 0.16 * self.persistence)

    def past_cooling(self, mean: Field, maximum: float) -> Field:
        """Snow-albedo feedback amplifies an ice age where snow already persists."""
        return maximum * (0.22 + 0.78 * smoothstep(15.0, -8.0, mean - self.freezing_c))

    def ablation(self, mean: Field) -> Field:
        return np.maximum(0, mean - self.freezing_c) * 0.09 / (0.3 + self.tongue_reach)

    def sea(self, summer: Field, winter: Field, exposure: Field) -> Field:
        perennial = summer < -0.8 + 1.4 * self.marine - 2 * exposure
        seasonal = winter < -4 + 4 * self.marine - 3 * exposure
        return np.where(perennial, 2.0, np.where(seasonal, 1.0, 0.0)) * float(self.marine > 0)


@dataclass(frozen=True)
class Form:
    key: str
    name: str
    about: str
    area_km2: float
    """Connected accumulation area needed to support this form."""
    stress_m: float
    """Thickness squared per metre of lateral support."""
    cut: float
    """Share of ice thickness that can deepen the bed."""

    def depth(self, width: Field, supply: Field) -> Field:
        return np.sqrt(width * self.stress_m) * np.tanh(np.sqrt(supply / 0.35))

    def spread(self, relief: Field, feed: Field) -> Field:
        """Tongues open into piedmont lobes where confining relief disappears."""
        return smoothstep(0.0, 1.0, feed) * (1 - smoothstep(0.0, 350.0, relief))


CAP = Form(
    "ice-cap",
    "Ice cap",
    "Connected perennial ice feeding outlets across a highland.",
    2500.0,
    12.0,
    0.055,
)
TONGUE = Form(
    "glacier", "Glacier", "A valley tongue that fans out onto open ground.", 0.0, 20.0, 0.24
)
FORMS = (CAP, TONGUE)


def free_surface(
    rock: Field, fill: Field, margin: Field, sigma: float, *, wraps: bool = False
) -> Field:
    """Ice bridges small irregularities. Crests can still pierce its surface."""
    top = ndi.gaussian_filter(rock + fill, sigma, mode=("reflect", "wrap" if wraps else "reflect"))
    return np.maximum(0, top - rock) * margin
