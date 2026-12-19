"""How each body of land came to stand where it does."""

from abc import ABC
from collections.abc import Iterator
from dataclasses import dataclass, replace
from typing import ClassVar, Self, override
from uuid import UUID

from shapely import LineString

from atlas.generation.copperhead.catalogues.geography import PathSystem, Strand, Trace
from atlas.generation.copperhead.catalogues.tectonics import OCEANIC, RIFTING, Margin
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.materials.crust import Crust


@dataclass(frozen=True, kw_only=True)
class Origin(ABC):
    """The cause of one landmass. The form names its plan or its island habit."""

    margin: ClassVar[Margin]
    crust: ClassVar[Crust] = Crust.SHIELD
    form: str | None = None

    @property
    def guides(self) -> tuple[Geometry, ...]:
        """Lines which bend with the land they explain."""
        return ()

    def bent(self, guides: Iterator[Geometry]) -> Self:
        """The same cause, once its guides have moved."""
        del guides
        return self

    def seafloor(self, land: UUID, water: Geometry) -> Iterator[Trace]:
        """What making this land did to the sea floor around it."""
        del land, water
        yield from ()


@dataclass(frozen=True, kw_only=True)
class Mainland(Origin):
    """Continental crust, which carries its own shelf and structure."""

    margin: ClassVar[Margin] = Margin.CONTINENTAL


@dataclass(frozen=True, kw_only=True)
class Rifted(Mainland):
    """A continent whose blocks have drifted apart across new sea floor."""

    margin: ClassVar[Margin] = Margin.RIFTED
    axis: Geometry
    half_opening: float

    @property
    @override
    def guides(self) -> tuple[Geometry, ...]:
        return (self.axis,)

    @override
    def bent(self, guides: Iterator[Geometry]) -> Self:
        return replace(self, axis=next(guides))

    @override
    def seafloor(self, land: UUID, water: Geometry) -> Iterator[Trace]:
        rift = PathSystem(land, land, RIFTING)
        opening = Strand(rift, RIFTING.paired, self.half_opening, "opening")
        return opening.within(self.axis, water)


@dataclass(frozen=True, kw_only=True)
class Island(Origin):
    """Land apart from any continent, alone or as a member of a chain."""

    chain: UUID | None = None
    mainland: UUID | None = None


@dataclass(frozen=True, kw_only=True)
class ShelfIsland(Island):
    """Land standing on the shelf of a mainland."""

    margin: ClassVar[Margin] = Margin.SHELF


@dataclass(frozen=True, kw_only=True)
class OceanicIsland(Island):
    """A volcano on the deep sea floor, along the track its source has taken."""

    margin: ClassVar[Margin] = Margin.OCEANIC
    crust: ClassVar[Crust] = OCEANIC.crust
    track: LineString
    radius: float

    @property
    @override
    def guides(self) -> tuple[Geometry, ...]:
        return (self.track,)

    @override
    def bent(self, guides: Iterator[Geometry]) -> Self:
        return replace(self, track=next(guides))

    @override
    def seafloor(self, land: UUID, water: Geometry) -> Iterator[Trace]:
        """The floor bowed up beneath a line of volcanoes, which the whole chain shares."""
        system = PathSystem(self.chain or land, land, OCEANIC)
        yield Strand.primary(system, self.radius * 3.4, "track").along(self.track)
