"""One physical definition per formation. Embedded parts share their host's relief."""

from dataclasses import dataclass

from atlas.generation.copperhead.catalogues.landforms.definition import Formation, Group, Section
from atlas.generation.copperhead.controls import Landforms as Controls
from atlas.generation.copperhead.families.resolution import Family, Subject
from atlas.generation.copperhead.scale import Scale

__all__ = ["Feature", "Formation", "Group", "Landforms", "Section"]

type Feature = Subject[Formation]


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
