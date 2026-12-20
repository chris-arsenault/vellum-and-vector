from dataclasses import dataclass, field

from shapely import Point

from atlas.generation.copperhead.catalogues.coasts import Wonders
from atlas.generation.copperhead.controls import Coasts as Controls

__all__ = ["Conditions", "Controls"]


@dataclass(frozen=True)
class Conditions:
    point: Point
    relief: float | None = None
    grain: float | None = None
    wonders: Wonders = field(default_factory=Wonders)
