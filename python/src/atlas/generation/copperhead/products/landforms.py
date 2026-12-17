"""One physical definition per formation. Embedded parts share their host's relief."""

from dataclasses import dataclass

from atlas.generation.copperhead.catalogues.landforms.definition import Formation as Formation
from atlas.generation.copperhead.catalogues.landforms.definition import Group as Group
from atlas.generation.copperhead.catalogues.landforms.definition import Section as Section
from atlas.generation.copperhead.families.resolution import Family, Subject
from atlas.generation.copperhead.scale import Scale
from atlas.generation.requests import Landforms as Controls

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
