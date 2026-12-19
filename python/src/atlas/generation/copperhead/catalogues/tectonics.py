"""A setting describes one cause. Its connected traces can play different roles."""

from collections.abc import Callable
from dataclasses import dataclass
from enum import StrEnum
from math import inf

from atlas.generation.materials.crust import Crust

SEDIMENTARY_CHANCE = 0.62
SHIELD_CHANCE = 0.55
SHIELD_SHARE = 0.2
SEDIMENTARY_HISTORY = 0.55


class Margin(StrEnum):
    """What stands behind a shore."""

    CONTINENTAL = "continental"
    RIFTED = "rifted"
    SHELF = "shelf"
    OCEANIC = "oceanic"


class Role(StrEnum):
    FAULT = "fault"
    SUTURE = "suture"
    RIFT = "rift"
    OPENING = "continental rift"
    ARC = "volcanic arc"
    TRENCH = "trench"
    RIDGE = "spreading ridge"
    TRANSFORM = "transform"
    TRACK = "oceanic track"

    @property
    def submerged(self) -> bool:
        return self in (Role.OPENING, Role.TRENCH, Role.TRANSFORM, Role.RIDGE)

    @property
    def admits_splays(self) -> bool:
        return self in (Role.FAULT, Role.SUTURE, Role.RIFT, Role.ARC)


def sheared(host: Crust, activity: float, roll: float) -> Crust:
    if host == Crust.VOLCANIC:
        return Crust.SEDIMENTARY if roll < SEDIMENTARY_CHANCE else Crust.METAMORPHIC
    first, last, base, response = {
        Crust.SHIELD: (Crust.METAMORPHIC, Crust.SEDIMENTARY, 0.42, 0.38),
        Crust.SEDIMENTARY: (Crust.METAMORPHIC, Crust.SHIELD, 0.45, 0.35),
        Crust.METAMORPHIC: (Crust.SEDIMENTARY, Crust.SHIELD, 0.48, 0.34),
    }[host]
    if roll < base:
        return first
    return Crust.VOLCANIC if roll < base + response * activity else last


def folded(host: Crust, _activity: float, roll: float) -> Crust:
    if host == Crust.METAMORPHIC:
        return Crust.SHIELD if roll < SHIELD_CHANCE else Crust.SEDIMENTARY
    return Crust.METAMORPHIC


def extended(host: Crust, activity: float, roll: float) -> Crust:
    if host == Crust.SEDIMENTARY or (host != Crust.VOLCANIC and roll < max(activity, 0.25)):
        return Crust.VOLCANIC
    return Crust.SEDIMENTARY


@dataclass(frozen=True)
class Activation:
    gain: float = 1.15
    saturation: float = 0.75

    def __call__(self, activity: float, roll: float, attenuation: float = 0.0) -> bool:
        return roll < min(activity * (self.gain - attenuation), self.saturation)


@dataclass(frozen=True)
class Breadth:
    low: float = 0.50
    high: float = 1.65

    def __call__(self, reach: float, roll: float) -> float:
        return reach * (self.low + (self.high - self.low) * roll)


@dataclass(frozen=True)
class Setting:
    key: str
    crust: Crust
    primary: Role
    compression: float
    extension: float
    companion: Role | None = None
    companion_width: float = 1.0
    response: Callable[[Crust, float, float], Crust] = sheared
    active: Activation = Activation()
    strain: tuple[float, float] = (-inf, inf)
    width: Breadth = Breadth()
    steps: tuple[int, int] = (4, 9)

    @property
    def paired(self) -> Role:
        if self.companion is None:
            raise ValueError(f"{self.key} has no paired structure")
        return self.companion


FAULTING = Setting("faulting", Crust.SHIELD, Role.FAULT, 0.30, 0.78, strain=(-0.18, 0.03))
COLLISION = Setting(
    "collision",
    Crust.METAMORPHIC,
    Role.SUTURE,
    0.95,
    0.0,
    response=folded,
    active=Activation(1.6, 0.88),
    strain=(0.03, inf),
    width=Breadth(0.85, 3.6),
    steps=(9, 13),
)
RIFTING = Setting(
    "rifting",
    Crust.SEDIMENTARY,
    Role.RIFT,
    0.0,
    0.95,
    Role.OPENING,
    response=extended,
    strain=(-inf, -0.18),
    width=Breadth(0.65, 2.1),
)
SUBDUCTION = Setting(
    "subduction",
    Crust.VOLCANIC,
    Role.ARC,
    1.0,
    0.0,
    Role.TRENCH,
    1 / 1.45,
    active=Activation(saturation=1.0),
    width=Breadth(0.65, 1.55),
)
SPREADING = Setting(
    "spreading",
    Crust.OCEAN_BASALT,
    Role.RIDGE,
    0.0,
    1.0,
    Role.TRANSFORM,
    0.32,
    active=Activation(1.8, 1.0),
)
OCEANIC = Setting("oceanic volcanism", Crust.VOLCANIC, Role.TRACK, 0.0, 0.0)
INTERIOR = (FAULTING, COLLISION, RIFTING)


def deform(strain: float) -> Setting:
    return next(s for s in INTERIOR if s.strain[0] <= strain <= s.strain[1])


def block(share: float, diversity: float, select: float, history: float) -> Crust:
    if share > SHIELD_SHARE or select >= diversity:
        return Crust.SHIELD
    return Crust.SEDIMENTARY if history < SEDIMENTARY_HISTORY else Crust.METAMORPHIC
