"""Kinds of country a world offers, as people who must live there would judge them."""

from dataclasses import dataclass
from enum import StrEnum
from functools import cached_property
from math import acos, cos, exp, hypot, pi, tanh


class Craft(StrEnum):
    """The seven magics, as something people can practise."""

    FIRE = "Fire"
    AURORA = "Aurora"
    PRESSURE = "Pressure"
    GREENWOOD = "Greenwood"
    SALT = "Salt"
    VEIL = "Veil"
    HALLOWED = "Hallowed"


# Crops grow while the air is warmer than this.
GROWING_C = 5.0
# Warmth at which the plants and shells of hot countries are half as common as they get.
HOT_C = 20.0
# Warmth and rain at which the flies and fevers that kill stock are half as bad as they get.
SICKLY_C, SICKLY_M = 22.0, 1.3
# Relief that makes ground as broken as people find it, and rain that waters it fully.
BROKEN_M, WATERED_M = 500.0, 0.6
MONTHS = 12


def spread(values: tuple[float, ...]) -> tuple[float, ...]:
    """The same shape through the year, made to sum to one."""
    total = sum(values)
    return tuple(v / total for v in values) if total > 0 else (1 / len(values),) * len(values)


@dataclass(frozen=True)
class Year:
    """How far each month lets things grow, from midwinter round to midwinter."""

    growth: tuple[float, ...]

    @cached_property
    def green(self) -> tuple[float, ...]:
        return spread(self.growth)

    def turning(self, way: int) -> tuple[float, ...]:
        """The months when growth starts, or ends. Where it never stops they are spread out."""
        g = self.growth
        change = (way * (g[(m + 1) % MONTHS] - g[m - 1]) for m in range(MONTHS))
        return spread(tuple(max(0.0, c) + 0.05 * v for c, v in zip(change, g, strict=True)))

    @cached_property
    def spring(self) -> tuple[float, ...]:
        return self.turning(1)

    @cached_property
    def thaw(self) -> tuple[float, ...]:
        """Spring for work that can be done a month early or late."""
        s = self.spring
        return tuple((s[m - 1] + s[m] + s[(m + 1) % MONTHS]) / 3 for m in range(MONTHS))

    @cached_property
    def harvest(self) -> tuple[float, ...]:
        return self.turning(-1)

    def like(self, other: "Year") -> float:
        """One where the same months serve both, nought where work never falls together."""
        apart = sum(abs(a - b) for a, b in zip(self.growth, other.growth, strict=True))
        return 1 - apart / MONTHS


@dataclass(frozen=True)
class Weather:
    warmth_c: float
    # Between the warmest month and the coldest.
    season_c: float
    rain_m: float
    # Nought where rain meets the thirst of the air, one where it meets none of it.
    aridity: float


@dataclass(frozen=True)
class Ground:
    fertility: float
    height_m: float
    # Metres of relief within a day's walk.
    relief_m: float
    wooded: float
    stone: float
    metal: float
    clay: float


@dataclass(frozen=True)
class Access:
    """Water people can travel, fish or lead onto fields, and animals they must live beside."""

    coast: float
    river: float
    beasts: float


@dataclass(frozen=True)
class Land:
    weather: Weather
    ground: Ground
    access: Access
    magic: tuple[tuple[Craft, float], ...] = ()

    @property
    def shore(self) -> float:
        return self.access.coast

    @property
    def river(self) -> float:
        return self.access.river

    @property
    def aridity(self) -> float:
        return self.weather.aridity

    @property
    def wooded(self) -> float:
        return self.ground.wooded

    @property
    def stone(self) -> float:
        return self.ground.stone

    @property
    def metal(self) -> float:
        return self.ground.metal

    @property
    def clay(self) -> float:
        return self.ground.clay

    @cached_property
    def growing(self) -> float:
        """Share of the year warm enough for crops."""
        w = self.weather
        swing = max(w.season_c / 2, 0.5)
        return acos(max(-1.0, min(1.0, (GROWING_C - w.warmth_c) / swing))) / pi

    @cached_property
    def year(self) -> Year:
        """Dry country gets most of its rain in the warm half of the year. That is judgment."""
        w = self.weather
        months: list[float] = []
        for m in range(MONTHS):
            summer = -cos(2 * pi * m / MONTHS)
            warm = (w.warmth_c + summer * w.season_c / 2 - GROWING_C) / GROWING_C
            wet = (1 - w.aridity) * (1 + min(1.0, 2 * w.aridity) * summer)
            months.append(max(0.0, min(1.0, warm)) * max(0.0, min(1.0, wet)))
        return Year(tuple(months))

    @cached_property
    def lean_months(self) -> float:
        """Months of the year when the land gives little, for cold or for thirst."""
        return MONTHS * (1 - self.growing * (1 - 0.5 * self.weather.aridity))

    @cached_property
    def watered(self) -> float:
        return tanh(self.weather.rain_m / WATERED_M)

    @cached_property
    def broken(self) -> float:
        """How far relief keeps one valley from the next, and the plow off the slope."""
        return tanh(self.ground.relief_m / BROKEN_M)

    @cached_property
    def pasture(self) -> float:
        return self.watered * (1 - 0.75 * self.ground.wooded) * min(1.0, 0.35 + self.growing)

    @cached_property
    def tropics(self) -> float:
        """How far it bears what grows only in hot countries."""
        return 1 / (1 + exp((HOT_C - self.weather.warmth_c) / 2))

    @cached_property
    def reefs(self) -> float:
        return self.tropics * self.shore

    @property
    def herds(self) -> float:
        """How near great wild beasts range."""
        return self.access.beasts

    @cached_property
    def sickness(self) -> float:
        """How surely stock dies of the country itself."""
        w = self.weather
        warm = 1 / (1 + exp((SICKLY_C - w.warmth_c) / 1.5))
        return warm / (1 + exp((SICKLY_M - w.rain_m) / 0.25))

    @cached_property
    def drought(self) -> float:
        """How often the rain fails. Dry country is also the least certain."""
        return self.weather.aridity * (1 - 0.6 * self.access.river)

    def holds(self, craft: Craft) -> float:
        return dict(self.magic).get(craft, 0.0)

    @cached_property
    def character(self) -> tuple[float, ...]:
        """Everything about it on scales that can be compared, from about nought to one."""
        w, g, a = self.weather, self.ground, self.access
        return (
            tanh(w.warmth_c / 20),
            w.season_c / 40,
            self.watered,
            w.aridity,
            g.fertility,
            tanh(g.height_m / 1500),
            self.broken,
            g.wooded,
            g.metal,
            a.coast,
            a.river,
            a.beasts,
            *(self.holds(c) for c in Craft),
        )

    def unlike(self, other: "Land") -> float:
        return hypot(*(a - b for a, b in zip(self.character, other.character, strict=True)))
