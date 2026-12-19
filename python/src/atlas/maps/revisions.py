"""What one revision of a map covers, and the job which may replace it."""

from dataclasses import dataclass
from enum import StrEnum, auto
from typing import Annotated, NamedTuple

from pydantic import Field

from atlas.contracts import Contract, Identity, MapRef
from atlas.maps.geometry import Bounds, MultiPolygon, Polygon


class Profile(StrEnum):
    """The kind of ground a map shows."""

    WORLD = auto()
    REGION = auto()
    LOCAL = auto()
    SITE = auto()
    INTERIOR = auto()

    @property
    def continental(self) -> bool:
        """Whether its coasts are those of whole landmasses."""
        return self is Profile.WORLD or self is Profile.REGION


class Frame(NamedTuple):
    """The ground a revision covers, in the order native drafts read it."""

    space: bytes
    precision: float
    periodic_width: float | None
    bounds: Bounds
    domain: Bounds
    shape: bytes
    level: int
    profile: Profile


@dataclass(frozen=True)
class Ground:
    frame: Frame
    authored: bool
    edits: int

    @property
    def adoptable(self) -> bool:
        """Whether an author drew coasts here that can start a generated map."""
        return self.authored and self.frame.profile.continental


class Region(Contract):
    id: str
    name: str
    space_id: Identity
    parent_id: str | None
    geometry: Annotated[Polygon | MultiPolygon, Field(discriminator="type")]
    child: MapRef | None


class JobGuard(Contract):
    job_id: Identity
    subject: str
    attempt: int
    stage_through: int
    target_through: int
    done: bool
