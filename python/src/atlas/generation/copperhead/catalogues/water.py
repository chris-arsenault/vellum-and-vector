"""Physical water balance and the forms of a channel and a flooded hollow."""

from dataclasses import dataclass
from math import sqrt
from typing import Literal
from uuid import UUID

import numpy as np
from pydantic import BaseModel, ConfigDict
from pydantic import Field as Parameter

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS
from atlas.generation.copperhead.chance import Spectrum, noise
from atlas.generation.materials.rock import ROCKS

YEAR = 365.25 * 86400
HARDNESS = np.array([ROCKS[k].hardness for k in ROCK_KEYS])
PERMEABILITY = np.array([ROCKS[k].permeability for k in ROCK_KEYS])
BED_SEEPAGE = 1e-5
CONFINEMENT = 0.004
STEEP_SHORE = 0.003
# Long-term sediment delivery across a low-gradient basin.
FAN_GRADE = 0.0035
# Transport distance of coarse debris and annual rain that mobilises the local drop.
WASH_DISTANCE_M = 6000.0
WASH_RAIN_M = 0.74
FLUSH_M_YEAR = 0.26
WET_SEASON_LOSS = 0.35
RIVER_FLOW_M3S = 100
MAJOR_FLOW_M3S = 500
TRUNK_FLOW_M3S = 2000


SOLUBLE = np.array([ROCKS[k].solubility * ROCKS[k].jointing for k in ROCK_KEYS])
FRACTURE_SPAN_M = 36000.0
CONDUCTING_BED = 0.32
STORM_RUNOFF = 0.62
DRY_FRACTION = 0.13
SEASONAL_FRACTION = 0.55
SPRING_SHARE = 0.6
# Where a river can end, and whether fish can come up it from there.
FISH_ENTER = {
    "ocean": True,
    "inland-sea": True,
    "marine": True,
    "lake": True,
    "river": False,
    "closed": False,
    "external": False,
}


class Course(BaseModel):
    model_config = ConfigDict(
        populate_by_name=True, frozen=True, extra="forbid", allow_inf_nan=False
    )
    id: UUID
    course: tuple[XY, ...] = Parameter(min_length=2)
    exact: bool = True
    joins: UUID | None = None
    tolerance_m: float = Parameter(default=0, ge=0, alias="toleranceM")


class RequiredFall(BaseModel):
    model_config = ConfigDict(
        frozen=True, extra="forbid", allow_inf_nan=False, populate_by_name=True
    )
    id: UUID
    kind: Literal["waterfall"]
    point: XY
    tolerance_m: float = Parameter(default=0, ge=0, alias="toleranceM")
    drop_m: float = Parameter(gt=0, alias="dropM")
    river: UUID | None = None


class RiverWork(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    falls: tuple[RequiredFall, ...] = ()
    incision: float = Parameter(default=0.5, ge=0, le=1)
    floodplains: float = Parameter(default=0.6, ge=0, le=1)
    deltas: float = Parameter(default=0.5, ge=0, le=1)


class Controls(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    density: float = Parameter(default=0.48, ge=0, le=1)
    closure: float = Parameter(default=0.35, ge=0, le=1)
    lakes: float = Parameter(default=0.55, ge=0, le=1)

    permanence: float = Parameter(default=0.6, ge=0, le=1)
    courses: tuple[Course, ...] = ()

    def regime(self, flow: Field, forming: Field) -> Indices:
        fraction = np.divide(flow, forming, out=np.zeros_like(flow), where=forming > 0)
        # Shift the odds of sustained flow, keeping fully wet and dry ends fixed.
        odds = 6 ** (self.permanence - 0.6)
        wet = odds * fraction / (1 + (odds - 1) * fraction)
        return np.searchsorted([DRY_FRACTION, SEASONAL_FRACTION], wet)

    def initiation(self, grade: Field, pores: Field) -> Field:
        """A steep, sealed slope concentrates more runoff into a visible channel."""
        return (0.95 + 0.35 * np.tanh(grade / CONFINEMENT)) * (1 - 0.55 * pores)

    def trunks(self, span: float, area: Field, discharge: Field) -> Mask:
        """Rank catchments by yield and contributing area. High melt supply can
        sustain a trunk even when the exposed catchment is small."""
        reach = span * 2.2 * 4 ** (0.48 - self.density)
        # Smaller maps reveal progressively narrower catchments along the same
        # drainage hierarchy. A reference trunk drains 60 km across at 300 mm/year.
        support = 60000 * reach * sqrt(reach / 60000)
        normalized = area * 0.3 / YEAR
        return np.sqrt(discharge * (0.65 * discharge + 0.35 * normalized)) >= support * 0.3 / YEAR

    def cuts_through(self, flow: Field, resistance: Field, relief: Field, area: Field) -> Mask:
        """Wet-season overflow wears the sill. Delivered sediment fills broad,
        shallow floors more readily than a steep, overdeepened rock basin.
        """
        water = np.maximum(0, flow)
        incision = 64.0 * (water / 100) ** 0.45
        renewal = np.divide(water * YEAR, area, out=np.zeros_like(flow), where=area > 0)
        infill = FAN_GRADE * np.sqrt(area) * np.tanh(renewal / FLUSH_M_YEAR)
        capacity = (incision**4 + infill**4) ** 0.25
        return capacity * 3 ** (0.55 - self.lakes) > relief * resistance

    def filled(self, delivery: Field, storage: Field) -> Mask:
        """A hollow full of hillside debris carries a stream across its floor."""
        return delivery * 3 ** (0.55 - self.lakes) > storage

    def lake_demand(self, air: Field, permeability: Field) -> Field:
        """Open water evaporation and infiltration, metres per year."""
        evaporation = 0.04 * np.maximum(1, air + 8)
        return evaporation * 2 ** (self.closure - 0.35) + permeability * 0.22 * 4 ** (
            0.55 - self.lakes
        )


def conductivity(seed: int, positions: Field, step: float, rock: Indices, roots: Field) -> Field:
    grain = noise(seed, "water/fractures", positions, Spectrum(FRACTURE_SPAN_M), step)
    fissures = 1 + 0.85 * np.tanh(5 * grain.reshape(rock.shape))
    return SOLUBLE[rock] * fissures + roots


def storm(rain: Field, aridity: Field, pores: Field) -> Field:
    """Storm excess in equivalent metres. Porous slopes absorb part of the pulse."""
    return rain * STORM_RUNOFF * aridity**1.5 * (1 - pores * 0.65)


def swallow(strength: Field, distance: Field) -> Field:
    """Capacity per kilometre increases rapidly where fractures connect."""
    return distance / 1000 * 0.85 * strength**3


def spring_span(flow: Field) -> Field:
    """Width of the recharge district feeding an equivalent spring."""
    return np.sqrt(flow * YEAR / 0.3)


def runoff(rain: Field, air: Field, pores: Field) -> Field:
    """Turc-Pike annual excess delivered to streams, in metres."""
    pet = 0.028 * np.maximum(1, air + 6)
    return (rain - rain / np.hypot(1, rain / pet)) * (1 - 0.68 * pores)


def seepage(rain: Field, pores: Field, distance: Field) -> Field:
    return BED_SEEPAGE * pores * np.maximum(0, 1 - rain / 0.6) * 4.7 * distance


@dataclass(frozen=True)
class RiverForm:
    key: str
    name: str
    about: str
    bend: float
    wavelength: float
    roughness: float
    breadth: float

    def dimensions(self, discharge: float) -> tuple[float, float]:
        return self.breadth * discharge**0.5, 0.45 * discharge**0.34

    def bends(self, seed: int, samples: Field, span: float) -> Field:
        spectrum = Spectrum(self.wavelength * span * sqrt(self.breadth / 4.7), hurst=self.roughness)
        grain = noise(seed, "river/" + self.key, samples, spectrum, span / 10)
        return self.bend * span * np.tanh(5.0 * grain)


CONFINED = RiverForm(
    "confined", "Confined", "Short irregular bends between steep banks.", 0.16, 2.6, 0.48, 3.6
)
MEANDERING = RiverForm(
    "meandering", "Meandering", "Long sweeping loops on gentle ground.", 0.96, 3.9, 1.05, 5.7
)
RIVERS = (CONFINED, MEANDERING)


def hierarchy(discharge: float) -> str:
    """Cartographic flow classes shared by published maps and the editor."""
    if discharge >= TRUNK_FLOW_M3S:
        return "trunk"
    if discharge >= MAJOR_FLOW_M3S:
        return "major"
    return "river" if discharge >= RIVER_FLOW_M3S else "stream"


def channel(grade: float, discharge: float) -> RiverForm:
    return CONFINED if grade * (1 + discharge) ** 0.12 > CONFINEMENT else MEANDERING


# A coarse chart can gather neighbouring arms across a much wider area.
SHORE_TRANSITION_M = 12000.0


@dataclass(frozen=True)
class Shore:
    resolution: float
    mobility: Field

    @classmethod
    def local(
        cls, resolution: float, resistance: Field, permeability: Field, air: Field, surplus: Field
    ) -> "Shore":
        """Cold, scoured rock retains islands. Saturated tight ground retains pools."""
        rock = 0.5 + 0.5 * np.tanh((resistance - 1.85) / 0.45)
        cold = 0.5 - 0.5 * np.tanh((air - 4) / 4)
        tight = 0.5 - 0.5 * np.tanh((permeability - 0.18) / 0.09)
        wet = 0.5 + 0.5 * np.tanh((surplus - 0.20) / 0.3)
        return cls(
            resolution, (1 - 0.12 * rock) * (1 - cold * (0.46 + 0.48 * rock)) * (1 - tight * wet)
        )

    def wash(
        self, rain: Field, drop: Field, distance: Field, resistance: Field
    ) -> tuple[Field, Field]:
        """Sediment available from each exposed slope, in equivalent bed metres."""
        load = drop * (rain * self.mobility / resistance).ravel() / WASH_RAIN_M
        return load, np.exp(-distance / WASH_DISTANCE_M)

    def radius(self, cells: Indices, step: float) -> float:
        """Length over which the bank relaxes, in solver cells."""
        coarse = self.resolution / (self.resolution + SHORE_TRANSITION_M)
        mobility = float(self.mobility.ravel()[cells].mean())
        # Sweep along the bank of a large body over a fraction of its own span.
        span = sqrt(cells.size)
        reach = (0.095 + 0.24 * coarse) * span
        return reach * (0.15 + 0.85 * mobility) / sqrt(1 + (reach * step / self.resolution) ** 2)

    def reach(self, step: float) -> float:
        """Search further across the low ground left unresolved on a coarse chart."""
        coarse = self.resolution / (self.resolution + SHORE_TRANSITION_M)
        return self.resolution * (1.2 + 1.6 * coarse) / step

    def clearance(self, resistance: Field) -> Field:
        """Vertical give of a low divide relative to the map's resolving distance."""
        return self.resolution * 0.006 * self.mobility**2 / (0.35 + resistance)


@dataclass(frozen=True)
class LakeForm:
    key: str
    name: str
    about: str
    relief: float
    wavelength: float
    roughness: float

    def shore(self, seed: int, samples: Field, span: float) -> Field:
        spectrum = Spectrum(self.wavelength * span, hurst=self.roughness)
        grain = noise(seed, "lake/" + self.key, samples, spectrum, span / 10)
        return self.relief * span * np.tanh(6.0 * grain)


VALLEY = LakeForm(
    "valley", "Valley", "A steep, indented shore following drowned spurs.", 0.44, 1.8, 0.35
)
BASIN = LakeForm(
    "basin", "Basin", "Shelving shores with broad bays and low points.", 0.42, 4.5, 0.88
)
LAKES = (VALLEY, BASIN)


def hollow(depth: float, span: float) -> LakeForm:
    return VALLEY if depth / span > STEEP_SHORE else BASIN
