"""One physical definition per formation. Embedded parts share their host's relief."""

from dataclasses import dataclass
from uuid import UUID

from atlas.generation.copperhead.arrays import Indices
from atlas.generation.copperhead.catalogues.landforms.crests import Crests
from atlas.generation.copperhead.catalogues.landforms.definition import (
    Feature,
    Formation,
    Group,
    Section,
)
from atlas.generation.copperhead.controls import Landforms as Controls
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.scale import Scale

__all__ = ["Feature", "Formation", "Group", "Landforms", "Raised", "Section"]


@dataclass(frozen=True)
class Landforms:
    seed: int
    scale: Scale
    controls: Controls
    families: dict[Group, Family[Formation]]
    sections: tuple[Feature, ...] = ()

    @property
    def formations(self) -> tuple[Feature, ...]:
        return self.sections + tuple(
            s for family in self.families.values() for s in family.resolved if not s.domain.embedded
        )

    @property
    def parts(self) -> tuple[Feature, ...]:
        return tuple(
            s for family in self.families.values() for s in family.resolved if s.parent is not None
        )


@dataclass(frozen=True)
class Raised:
    """What raising each landform left behind: the cells it lifted, so a summit can be
    traced to its host, and the crests grown for it, which closer maps refine."""

    cells: dict[UUID, Indices]
    crests: dict[UUID, Crests]

    def including(self, later: "Raised") -> "Raised":
        return Raised(self.cells | later.cells, self.crests | later.crests)
