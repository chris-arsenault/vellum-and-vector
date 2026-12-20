"""A setting describes one cause. Its connected traces can play different roles."""

from collections.abc import Callable
from dataclasses import dataclass
from enum import StrEnum
from typing import Annotated

from atlas.generation.materials.crust import Crust

from .selection import BEHAVIOUR, Entry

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
    """The part a line plays in the structure of the ground."""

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
    """How readily it breaks the ground as the world grows more active."""

    gain: float = 1.15
    """Chance of a break for each unit of the world's activity."""
    saturation: float = 0.75
    """The most that chance can be."""

    def __call__(self, activity: float, roll: float, attenuation: float = 0.0) -> bool:
        return roll < min(activity * (self.gain - attenuation), self.saturation)


@dataclass(frozen=True)
class Breadth:
    """Width of the ground it changes, as a multiple of the length of its steps."""

    low: float = 0.50
    high: float = 1.65

    def __call__(self, reach: float, roll: float) -> float:
        return reach * (self.low + (self.high - self.low) * roll)


@dataclass(frozen=True)
class Strain:
    """How hard the crust is drawn, from below 0 where it is pulled to above 0 where pushed."""

    least: float | None = None
    most: float | None = None

    def admits(self, strain: float) -> bool:
        return (self.least is None or self.least <= strain) and (
            self.most is None or strain <= self.most
        )


@dataclass(frozen=True)
class Steps:
    """How many steps a fracture takes."""

    least: int = 4
    most: int = 12

    @property
    def counts(self) -> tuple[int, int]:
        """The least, and how many counts there are to draw from."""
        return self.least, self.most - self.least + 1


@dataclass(frozen=True, kw_only=True)
class Setting(Entry):
    crust: Crust
    """The crust it makes."""
    primary: Role
    """What its main lines are."""
    compression: float
    """How hard it squeezes the ground, from 0 to 1."""
    extension: float
    """How hard it stretches the ground, from 0 to 1."""
    companion: Role | None = None
    """What the lines beside its main ones are."""
    companion_width: float = 1.0
    """Width of those lines as a multiple of the main ones."""
    response: Annotated[Callable[[Crust, float, float], Crust], BEHAVIOUR] = sheared
    active: Activation = Activation()
    strain: Strain | None = None
    """The strain inside a continent which brings it about."""
    width: Breadth = Breadth()
    steps: Steps = Steps()

    @property
    def paired(self) -> Role:
        if self.companion is None:
            raise ValueError(f"{self.key} has no paired structure")
        return self.companion


FAULTING = Setting(
    key="faulting",
    name="Strike-slip faulting",
    about="Blocks of crust grind past one another inside a continent, breaking the ground along faults and crushing what lies between them.",
    crust=Crust.SHIELD,
    primary=Role.FAULT,
    compression=0.30,
    extension=0.78,
    strain=Strain(-0.18, 0.03),
)
COLLISION = Setting(
    key="collision",
    name="Continental collision",
    about="Two continents are pushed together. Their margins fold and thicken into a broad belt of altered rock along the suture where they joined.",
    crust=Crust.METAMORPHIC,
    primary=Role.SUTURE,
    compression=0.95,
    extension=0.0,
    response=folded,
    active=Activation(1.6, 0.88),
    strain=Strain(least=0.03),
    width=Breadth(0.85, 3.6),
    steps=Steps(9, 21),
)
RIFTING = Setting(
    key="rifting",
    name="Continental rifting",
    about="A continent is pulled apart. A long trough sinks between its faults, fills with sediment and volcanic rock, and can open into a new sea.",
    crust=Crust.SEDIMENTARY,
    primary=Role.RIFT,
    compression=0.0,
    extension=0.95,
    companion=Role.OPENING,
    response=extended,
    strain=Strain(most=-0.18),
    width=Breadth(0.65, 2.1),
)
SUBDUCTION = Setting(
    key="subduction",
    name="Subduction",
    about="Sea floor sinks beneath the edge of a continent: a deep trench offshore, and a line of volcanoes inland where the sinking slab melts the rock above it.",
    crust=Crust.VOLCANIC,
    primary=Role.ARC,
    compression=1.0,
    extension=0.0,
    companion=Role.TRENCH,
    companion_width=1 / 1.45,
    active=Activation(saturation=1.0),
    width=Breadth(0.65, 1.55),
)
SPREADING = Setting(
    key="spreading",
    name="Sea-floor spreading",
    about="Two plates part beneath the ocean. New basalt wells up along a ridge, which transform faults cut into offset lengths.",
    crust=Crust.OCEAN_BASALT,
    primary=Role.RIDGE,
    compression=0.0,
    extension=1.0,
    companion=Role.TRANSFORM,
    companion_width=0.32,
    active=Activation(1.8, 1.0),
)
OCEANIC = Setting(
    key="oceanic volcanism",
    name="Oceanic volcanism",
    about="A hot spot beneath moving sea floor leaves a track of volcanoes, oldest where the plate has carried them furthest.",
    crust=Crust.VOLCANIC,
    primary=Role.TRACK,
    compression=0.0,
    extension=0.0,
)
SETTINGS = (FAULTING, COLLISION, RIFTING, SUBDUCTION, SPREADING, OCEANIC)


def deform(strain: float) -> Setting:
    """The setting this strain brings about inside a continent."""
    return next(s for s in SETTINGS if s.strain and s.strain.admits(strain))


def block(share: float, diversity: float, select: float, history: float) -> Crust:
    if share > SHIELD_SHARE or select >= diversity:
        return Crust.SHIELD
    return Crust.SEDIMENTARY if history < SEDIMENTARY_HISTORY else Crust.METAMORPHIC
