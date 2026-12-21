"""The parts an ecosystem is made of, and the traits each part brings.

An ecosystem is one dominant growth, one way of coping and one companion.
Its traits are the dominant's own, changed by the other two. Shares run from
nought to one, lengths are metres and temperatures are degrees Celsius.

The catalogue favours the extremes of the world. Specialists stand tall on hard
ground, and growth that is content anywhere is modest.
"""

from collections.abc import Mapping
from dataclasses import dataclass, field
from types import MappingProxyType
from typing import NamedTuple


class Traits[V](NamedTuple):
    """One number for each trait, or a column of them with a row for each ecosystem."""

    # Standing in a contest for the same ground, against a closed tall forest at one.
    stature: V
    # Depth the living layer draws water from.
    root_m: V
    # Water a full year of growth takes, against open water.
    use: V
    # Light kept from the ground.
    shade: V
    # Dry matter that carries a fire.
    fuel: V
    # Dead matter returned to the ground, against a closed forest.
    litter: V
    # Water a mat holds at the surface that would otherwise drain.
    sponge: V
    # Whether the litter sweetens the ground or sours it.
    mellow: V
    # Warmest month in which growth starts, and coldest month survived.
    summer_c: V
    winter_c: V
    # The greatest share of dry season demand that can go unmet.
    drought: V
    # The share of the year water may stand, and must stand.
    flood: V
    marsh: V
    salt: V
    # The mildest coldest month it still takes for a winter.
    mild_c: V
    # Salt it depends on. Fresh ground hands it to quicker growth.
    brine: V
    depth_m: V
    # Mineral food, dead matter and deep water it cannot do without.
    food: V
    rot_m: V
    deep: V
    fire: V
    # Shade a seedling or spore can start in.
    dark: V
    # Share of the year's demand the sky must leave unmet, and loose sand it is made of.
    arid: V
    grit: V
    # Loose sand it gives to the wind.
    drift: V
    # How it answers herds and fire on open country, wherever they are and where they gather.
    grazed: V
    herds: V
    # How it answers lime, sour sand and damp ground beneath common country.
    lime: V
    sour: V
    damp: V


# What growth does unless its catalogue entry says otherwise.
USUAL: Mapping[str, float] = MappingProxyType(
    {
        "marsh": 0.0,
        "salt": 0.12,
        "mild_c": 60.0,
        "brine": 0.0,
        "depth_m": 0.25,
        "food": 0.0,
        "rot_m": 0.0,
        "deep": 0.0,
        "fire": 0.3,
        "dark": 0.5,
        "arid": 0.0,
        "grit": 0.0,
        "drift": 0.0,
        "grazed": 0.0,
        "herds": 0.0,
        "lime": 0.0,
        "sour": 0.0,
        "damp": 0.0,
    }
)


def traits(**known: float) -> Traits[float]:
    values = {**USUAL, **known}
    return Traits[float]._make(values[name] for name in Traits._fields)


type Change = Mapping[str, float]
NOTHING: Change = MappingProxyType({})


@dataclass(frozen=True)
class Part:
    """Changes in the order they apply: a factor, a step, then a least and a most value."""

    key: str
    about: str
    times: Change = field(default=NOTHING)
    plus: Change = field(default=NOTHING)
    floor: Change = field(default=NOTHING)
    cap: Change = field(default=NOTHING)

    def __post_init__(self) -> None:
        changed = {*self.times, *self.plus, *self.floor, *self.cap}
        if unknown := changed - set(Traits._fields):
            raise ValueError(f"{self.key} changes traits that do not exist: {sorted(unknown)}")

    def change(self, t: Traits[float]) -> Traits[float]:
        return Traits[float]._make(
            min(
                max(
                    value * self.times.get(name, 1.0) + self.plus.get(name, 0.0),
                    self.floor.get(name, float("-inf")),
                ),
                self.cap.get(name, float("inf")),
            )
            for name, value in zip(Traits._fields, t, strict=True)
        )


@dataclass(frozen=True)
class Dominant:
    key: str
    about: str
    traits: Traits[float]
    copes: tuple[str, ...]
    beside: tuple[str, ...]
    # The companion it sends out beneath its neighbours' own growth, if they take one.
    sends: str


DOMINANTS: Mapping[str, Dominant] = MappingProxyType(
    {
        d.key: d
        for d in (
            Dominant(
                "trees",
                "Tall wood. Drinks deeply, shades the ground and needs root room.",
                traits(
                    stature=1.0,
                    root_m=2.0,
                    use=0.80,
                    shade=0.85,
                    fuel=0.25,
                    litter=1.0,
                    sponge=0.0,
                    mellow=0.2,
                    summer_c=13,
                    winter_c=-12,
                    drought=0.22,
                    flood=0.35,
                    depth_m=0.55,
                    food=0.10,
                    fire=0.22,
                    dark=0.9,
                    herds=-0.28,
                ),
                (
                    "evergreen",
                    "leaf-dropping",
                    "needled",
                    "deep-rooted",
                    "flood-rooted",
                    "salt-rooted",
                    "towering",
                ),
                ("grass", "moss", "fungi"),
                "trees",
            ),
            Dominant(
                "grass",
                "Regrows from the base, so fire and drought clear its rivals.",
                traits(
                    stature=0.46,
                    root_m=1.1,
                    use=0.55,
                    shade=0.35,
                    fuel=1.0,
                    litter=1.15,
                    sponge=0.0,
                    mellow=1.6,
                    summer_c=7,
                    winter_c=-40,
                    drought=0.40,
                    flood=0.40,
                    depth_m=0.15,
                    food=0.12,
                    fire=1.0,
                    dark=0.35,
                    grazed=0.33,
                    herds=0.55,
                    lime=0.7,
                ),
                ("sod", "deep-rooted", "cold-hardy", "towering"),
                ("grass", "shrubs"),
                "grass",
            ),
            Dominant(
                "shrubs",
                "Low wood that lives on less water and thinner ground than trees.",
                traits(
                    stature=0.42,
                    root_m=1.8,
                    use=0.36,
                    shade=0.40,
                    fuel=0.55,
                    litter=0.5,
                    sponge=0.0,
                    mellow=0.1,
                    summer_c=9,
                    winter_c=-24,
                    drought=0.50,
                    flood=0.35,
                    depth_m=0.12,
                    food=0.03,
                    fire=0.7,
                    dark=0.45,
                    herds=0.22,
                    sour=0.7,
                ),
                ("evergreen", "water-storing", "salt-rooted", "cold-hardy"),
                ("grass", "moss", "bare ground"),
                "shrubs",
            ),
            Dominant(
                "moss",
                "A living mat that keeps its own ground wet, cold and sour.",
                traits(
                    stature=0.27,
                    root_m=0.15,
                    use=0.45,
                    shade=0.25,
                    fuel=0.1,
                    litter=0.8,
                    sponge=0.45,
                    mellow=-1.0,
                    summer_c=2,
                    winter_c=-60,
                    drought=0.22,
                    flood=1.0,
                    mild_c=12,
                    depth_m=0.0,
                    food=-0.10,
                    fire=0.25,
                    dark=0.85,
                ),
                ("cold-hardy", "flood-rooted"),
                ("moss", "shrubs"),
                "moss",
            ),
            Dominant(
                "reeds",
                "Tall marsh growth rooted under standing, nourished water.",
                traits(
                    stature=0.60,
                    root_m=0.7,
                    use=0.75,
                    shade=0.6,
                    fuel=0.5,
                    litter=1.1,
                    sponge=0.15,
                    mellow=0.5,
                    summer_c=8,
                    winter_c=-30,
                    drought=0.15,
                    flood=1.0,
                    marsh=0.40,
                    depth_m=0.15,
                    food=0.22,
                    fire=0.8,
                    dark=0.4,
                    damp=0.7,
                ),
                ("flood-rooted", "salt-rooted"),
                ("grass",),
                "moss",
            ),
            Dominant(
                "fungi",
                "Giant caps that need no light. They feed on dead matter or a buried source.",
                traits(
                    stature=0.60,
                    root_m=0.5,
                    use=0.40,
                    shade=0.75,
                    fuel=0.12,
                    litter=0.9,
                    sponge=0.35,
                    mellow=0.2,
                    summer_c=12,
                    winter_c=-14,
                    drought=0.18,
                    flood=0.6,
                    depth_m=0.05,
                    food=-0.10,
                    rot_m=0.09,
                    fire=0.3,
                    dark=1.0,
                ),
                ("flood-rooted", "water-storing", "cold-hardy", "towering"),
                ("moss", "shrubs", "bare ground"),
                "fungi",
            ),
            Dominant(
                "desert",
                "Moving sand, stripped stone and salt. It bakes its own sky and buries its edges.",
                traits(
                    stature=0.42,
                    root_m=0.05,
                    use=0.70,
                    shade=0.0,
                    fuel=0.0,
                    litter=0.0,
                    sponge=0.0,
                    mellow=0.0,
                    summer_c=-90,
                    winter_c=-90,
                    drought=1.0,
                    flood=0.15,
                    salt=0.45,
                    depth_m=0.0,
                    fire=1.0,
                    dark=0.3,
                    arid=0.60,
                    drift=1.0,
                ),
                ("wind-driven", "stone-paved", "salt-bound", "frost-split"),
                ("desert",),
                "bare ground",
            ),
        )
    }
)

COPING: Mapping[str, Part] = MappingProxyType(
    {
        p.key: p
        for p in (
            Part(
                "sod",
                "A close turf on kind ground. It gives way to anything bolder.",
                times={"stature": 0.72},
                plus={"grazed": 0.45},
            ),
            Part(
                "evergreen",
                "Keeps broad leaves all year. Cool winters and dry seasons kill it.",
                plus={"winter_c": 21, "summer_c": 6, "drought": -0.04, "flood": 0.22},
                times={"stature": 1.10, "use": 1.05},
            ),
            Part(
                "towering",
                "Puts everything into height. It needs deep moist ground and no hard frost.",
                plus={"depth_m": 0.35, "winter_c": 6, "drought": -0.02},
                times={"stature": 1.16, "shade": 1.25, "use": 1.15, "litter": 1.3},
            ),
            Part(
                "leaf-dropping",
                "Sheds its leaves for the hard season and feeds the ground.",
                plus={"summer_c": 2, "winter_c": -10, "mellow": 0.8, "drought": 0.02, "food": 0.06},
                times={"mild_c": 0.18, "stature": 0.92},
            ),
            Part(
                "needled",
                "Narrow leaves shed snow. The litter is sour and burns.",
                plus={
                    "summer_c": -3,
                    "winter_c": -36,
                    "mellow": -0.9,
                    "fuel": 0.15,
                    "food": -0.07,
                    "sour": 0.7,
                    "mild_c": -50,
                },
                times={"stature": 0.82, "use": 0.82},
            ),
            Part(
                "deep-rooted",
                "Roots follow water far down through the dry season.",
                plus={"drought": 0.16, "fire": 0.45, "winter_c": 6},
                times={"root_m": 2.0, "stature": 0.80, "use": 0.85},
            ),
            Part(
                "cold-hardy",
                "Low and slow, under snow for most of the year.",
                plus={"summer_c": -4, "winter_c": -26, "drought": 0.05},
                times={"mild_c": 0.05, "stature": 0.80, "use": 0.75, "litter": 0.75},
            ),
            Part(
                "water-storing",
                "Fills its tissue in rare rain and spends it slowly.",
                plus={"drought": 0.10, "winter_c": 12, "summer_c": 4, "flood": -0.4, "fire": 0.2},
                times={
                    "stature": 1.05,
                    "use": 0.45,
                    "litter": 0.35,
                    "sponge": 0.0,
                    "root_m": 1.4,
                    "rot_m": 0.0,
                },
            ),
            Part(
                "flood-rooted",
                "Breathes above water that would drown the rest.",
                plus={"winter_c": 5, "food": 0.10, "flood": 0.4},
                floor={"marsh": 0.42},
                times={"stature": 0.92, "root_m": 0.6},
            ),
            Part(
                "salt-rooted",
                "Shuts salt out at the root, at a cost in growth.",
                plus={"salt": 0.75, "drought": 0.10, "winter_c": 9},
                times={"stature": 0.62, "litter": 0.7},
                floor={"flood": 0.9, "brine": 0.22},
            ),
            Part(
                "wind-driven",
                "Dunes that bury what grows at their edge.",
                times={"stature": 1.18},
                floor={"grit": 0.40},
            ),
            Part("stone-paved", "Wind takes the fines and leaves a pavement of stone."),
            Part(
                "salt-bound",
                "Brine dries to a crust nothing roots through.",
                times={"stature": 1.25},
                plus={"salt": 0.6, "flood": 0.35, "arid": -0.35},
                floor={"brine": 0.45},
            ),
            Part(
                "frost-split",
                "Hard winters shatter the stone and dry the air.",
                times={"mild_c": -0.03, "stature": 1.12},
                plus={"arid": -0.07},
            ),
        )
    }
)

COMPANIONS: Mapping[str, Part] = MappingProxyType(
    {
        p.key: p
        for p in (
            Part(
                "grass",
                "Open stands with light on the ground between them.",
                times={"stature": 0.80, "use": 0.72, "shade": 0.45},
                plus={"fuel": 0.45, "mellow": 0.4, "drought": 0.05, "fire": 0.18},
            ),
            Part(
                "moss",
                "A soaked mat beneath the stand.",
                plus={"sponge": 0.22, "mellow": -0.3, "drought": -0.05},
                times={"fuel": 0.7},
            ),
            Part(
                "shrubs",
                "Low wood between the taller growth.",
                times={"stature": 0.94, "use": 0.85, "shade": 1.1},
                plus={"drought": 0.06},
            ),
            Part(
                "fungi",
                "Quick rot returns the litter to the roots.",
                plus={"mellow": 0.35, "drought": -0.04},
                times={"litter": 0.85, "stature": 1.02},
            ),
            Part(
                "bare ground",
                "Wide gaps. Each plant drains the ground around it.",
                times={"stature": 0.62, "use": 0.70, "shade": 0.3, "litter": 0.5, "fuel": 0.3},
                plus={"drought": 0.08},
            ),
        )
    }
)

# Shade under which growth neither feeds the sky above it nor dries it.
OPEN_SKY = 0.35

# A stand of one growth beside itself is closed. Nothing changes.
ALONE = Part("alone", "A single continuous growth.")

# Bare ground still gives water back to the air, faster while water stands on it.
BARREN = traits(
    stature=0.03,
    root_m=0.05,
    use=0.70,
    shade=0.0,
    fuel=0.0,
    litter=0.0,
    sponge=0.0,
    mellow=0.0,
    summer_c=-90,
    winter_c=-90,
    drought=1.0,
    flood=1.0,
    salt=1.0,
    depth_m=0.0,
    fire=1.0,
    dark=1.0,
)

# What a pair of parts can do together that neither does alone, and what it costs.
BONDS: Mapping[tuple[str, str], Part] = MappingProxyType(
    {
        ("fungi", "water-storing"): Part(
            "buried source",
            "Threads reach deep groundwater or Greenwood roots, which feed far more than rain could.",
            plus={"stature": 0.12, "drought": 0.25},
            floor={"deep": 0.24},
        ),
        ("fungi", "towering"): Part(
            "fallen giants",
            "Each cap feeds on the last and breathes out water all year. Dry air shrivels it.",
            times={"stature": 1.45, "litter": 1.4, "use": 1.9},
            plus={"drought": -0.08},
        ),
        ("deep-rooted", "grass"): Part(
            "great herds",
            "In hot country herds and fire keep the wood open, and the grass feeds the herds.",
            times={"stature": 1.50},
            plus={"fire": 0.2, "drought": -0.08, "summer_c": 7, "winter_c": 14},
        ),
        ("shrubs", "cold-hardy"): Part(
            "damp air",
            "Heath is slow and shallow. It lives on mist and drizzle, and dry wind browns it.",
            plus={"drought": -0.30},
        ),
        ("trees", "flood-rooted"): Part(
            "wet woods",
            "Swamp trees follow the rivers through common country.",
            plus={"damp": 0.7},
        ),
        ("trees", "grass"): Part(
            "light between",
            "Herds that thin a closed wood keep an open one as it is.",
            plus={"herds": 0.44},
        ),
        ("trees", "towering"): Part(
            "sea fog",
            "The tallest wood needs cool, even years and deep, fed ground.",
            times={"mild_c": 0.2},
            plus={"winter_c": 5},
            floor={"food": 0.30, "depth_m": 1.0},
        ),
        ("grass", "towering"): Part(
            "river silt",
            "Grass taller than a rider needs hot summers and ground that floods or silts afresh.",
            times={"stature": 1.35},
            plus={"summer_c": 10, "drought": -0.14},
            floor={"food": 0.55, "depth_m": 1.2},
        ),
    }
)
