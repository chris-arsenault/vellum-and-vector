"""Geographic discoveries on the finished map and the population surveyed."""

from dataclasses import dataclass
from uuid import UUID

from atlas.generation.copperhead.subjects import Family


@dataclass(frozen=True)
class LakeIsland:
    lake: UUID
    peak_m: float
    rise_m: float


@dataclass(frozen=True)
class NaturalWonders:
    lakes: int
    rings: int
    perforated_lakes: int
    islands: Family[LakeIsland]
    island_lakes: int
    mirages: frozenset[UUID]

    @property
    def frequency(self) -> float:
        """Fraction of surveyed lakes with at least one independently mapped island."""
        return self.island_lakes / self.lakes if self.lakes else 0.0
