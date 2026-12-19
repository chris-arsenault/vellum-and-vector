from dataclasses import dataclass

from shapely import Point

from atlas.generation.copperhead.controls import Coasts as Controls

__all__ = ["Conditions", "Controls"]


@dataclass(frozen=True)
class Conditions:
    point: Point
    relief: float | None = None
    grain: float | None = None
    wonders: tuple[float, float, float] = (0.0, 0.0, 0.0)
