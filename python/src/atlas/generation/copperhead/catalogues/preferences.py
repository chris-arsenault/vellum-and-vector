"""How strongly each kind of ground favours a choice: one leaves it as likely as it was."""

from collections.abc import Mapping
from dataclasses import dataclass, field, fields
from itertools import pairwise

from pydantic import GetJsonSchemaHandler, JsonValue, TypeAdapter
from pydantic.json_schema import JsonSchemaValue
from pydantic_core import CoreSchema

from atlas.generation.copperhead.arrays import XY

NAMED = TypeAdapter(dict[str, dict[str, JsonValue]])


@dataclass(frozen=True)
class Spline:
    """Weights at a few measures of a cause, straight between them and level beyond."""

    points: tuple[XY, ...]

    def __post_init__(self) -> None:
        if not self.points or any(a >= b for (a, _), (b, _) in pairwise(self.points)):
            raise ValueError("A spline needs points at increasing measures")

    def value_at(self, measure: float) -> float:
        first, last = self.points[0], self.points[-1]
        if measure <= first[0]:
            return first[1]
        for (a, low), (b, high) in pairwise(self.points):
            if measure <= b:
                return low + (high - low) * (measure - a) / (b - a)
        return last[1]


def at(measure: float) -> dict[str, float]:
    """Where a named ground lies on the measure of its cause."""
    return {"at": measure}


@dataclass(frozen=True, kw_only=True)
class Preference:
    """Weights for one cause, each named for the ground it describes.

    Ground left unnamed takes its weight from the named ground either side. A preference which
    names none is indifferent."""

    @property
    def points(self) -> tuple[XY, ...]:
        weights: dict[str, float | None] = vars(self)
        marks: dict[str, Mapping[str, float]] = {f.name: f.metadata for f in fields(self)}
        return tuple(
            (marks[name]["at"], weight) for name, weight in weights.items() if weight is not None
        )

    @property
    def stated(self) -> bool:
        return bool(self.points)

    @classmethod
    def __get_pydantic_json_schema__(
        cls, core: CoreSchema, handler: GetJsonSchemaHandler
    ) -> JsonSchemaValue:
        """Say where each named ground lies, so a reader can place the weights."""
        shown = handler(core)
        record = handler.resolve_ref_schema(shown)
        named = NAMED.validate_python(record["properties"])
        record["properties"] = {
            name: {**weight, "description": f"Weight at {ground.metadata['at']:,g}."}
            for ground, (name, weight) in zip(fields(cls), named.items(), strict=True)
        }
        return shown

    def value_at(self, measure: float | None) -> float:
        """The weight at any measure. A cause nobody has measured changes nothing."""
        if measure is None or not self.stated:
            return 1.0
        return Spline(self.points).value_at(measure)


@dataclass(frozen=True, kw_only=True)
class LandSize(Preference):
    """By the share of the world's land which one continent holds."""

    small: float | None = field(default=None, metadata=at(0.05))
    middling: float | None = field(default=None, metadata=at(0.25))
    large: float | None = field(default=None, metadata=at(0.6))


@dataclass(frozen=True, kw_only=True)
class Breakup(Preference):
    """By how far the world's land has come apart, from one mass to many."""

    whole: float | None = field(default=None, metadata=at(0.0))
    broken: float | None = field(default=None, metadata=at(0.4))
    shattered: float | None = field(default=None, metadata=at(0.85))


@dataclass(frozen=True, kw_only=True)
class Latitude(Preference):
    """By distance from the equator, as a share of the way to the pole."""

    tropical: float | None = field(default=None, metadata=at(0.0))
    temperate: float | None = field(default=None, metadata=at(0.55))
    polar: float | None = field(default=None, metadata=at(0.9))


@dataclass(frozen=True, kw_only=True)
class Cold(Preference):
    """By the temperature of the air in degrees Celsius. Glaciers last no warmer than cool."""

    frozen: float | None = field(default=None, metadata=at(-25.0))
    icy: float | None = field(default=None, metadata=at(-19.0))
    cool: float | None = field(default=None, metadata=at(-12.0))
    mild: float | None = field(default=None, metadata=at(2.0))
    warm: float | None = field(default=None, metadata=at(13.0))


@dataclass(frozen=True, kw_only=True)
class Relief(Preference):
    """By the height of the land in metres."""

    flat: float | None = field(default=None, metadata=at(20.0))
    low: float | None = field(default=None, metadata=at(100.0))
    hilly: float | None = field(default=None, metadata=at(400.0))
    high: float | None = field(default=None, metadata=at(1000.0))
    alpine: float | None = field(default=None, metadata=at(2500.0))


@dataclass(frozen=True, kw_only=True)
class Concordance(Preference):
    """By how closely the grain of the land runs along the shore."""

    across: float | None = field(default=None, metadata=at(0.4))
    oblique: float | None = field(default=None, metadata=at(0.6))
    along: float | None = field(default=None, metadata=at(0.85))


@dataclass(frozen=True, kw_only=True)
class Strain(Preference):
    """By how hard the crust is squeezed or stretched, as a share of the most it bears."""

    slack: float | None = field(default=None, metadata=at(0.0))
    moderate: float | None = field(default=None, metadata=at(0.5))
    strong: float | None = field(default=None, metadata=at(1.0))


@dataclass(frozen=True, kw_only=True)
class Bedding(Preference):
    """By how strongly the rock is layered."""

    massive: float | None = field(default=None, metadata=at(0.0))
    bedded: float | None = field(default=None, metadata=at(0.4))
    laminated: float | None = field(default=None, metadata=at(0.75))


@dataclass(frozen=True, kw_only=True)
class Elongation(Preference):
    """By length as a multiple of breadth."""

    round: float | None = field(default=None, metadata=at(1.0))
    oval: float | None = field(default=None, metadata=at(2.0))
    drawn_out: float | None = field(default=None, metadata=at(3.0))


@dataclass(frozen=True, kw_only=True)
class Age(Preference):
    """By years since the last eruption."""

    fresh: float | None = field(default=None, metadata=at(1000.0))
    mature: float | None = field(default=None, metadata=at(100000.0))
    old: float | None = field(default=None, metadata=at(1000000.0))


@dataclass(frozen=True, kw_only=True)
class Diameter(Preference):
    """By the breadth of a crater in metres."""

    small: float | None = field(default=None, metadata=at(1000.0))
    medium: float | None = field(default=None, metadata=at(7000.0))
    broad: float | None = field(default=None, metadata=at(17000.0))
    large: float | None = field(default=None, metadata=at(30000.0))
    giant: float | None = field(default=None, metadata=at(80000.0))


@dataclass(frozen=True, kw_only=True)
class Preservation(Preference):
    """By how much of a crater has survived."""

    ruined: float | None = field(default=None, metadata=at(0.0))
    worn: float | None = field(default=None, metadata=at(0.3))
    weathered: float | None = field(default=None, metadata=at(0.6))
    crisp: float | None = field(default=None, metadata=at(0.85))
    pristine: float | None = field(default=None, metadata=at(1.0))


@dataclass(frozen=True, kw_only=True)
class ChainLength(Preference):
    """By the room a chain of islands has, in metres."""

    short: float | None = field(default=None, metadata=at(50000.0))
    long: float | None = field(default=None, metadata=at(160000.0))
    vast: float | None = field(default=None, metadata=at(280000.0))
