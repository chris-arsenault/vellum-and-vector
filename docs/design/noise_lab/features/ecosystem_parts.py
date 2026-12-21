"""The parts an ecosystem is made of, and the traits each part brings.

An ecosystem is one dominant growth, one way of coping and one companion.
Its traits are the dominant's own, changed by the other two. Shares run from
nought to one, lengths are metres and temperatures are degrees Celsius.

The catalogue favours the extremes of the world. Specialists stand tall on hard
ground, and growth that is content anywhere is modest.
"""

from dataclasses import dataclass, field, fields, replace
from functools import cached_property
from itertools import product

import numpy as np


@dataclass(frozen=True)
class Traits:
    # Standing in a contest for the same ground, against a closed tall forest at one.
    stature: float
    # Depth the living layer draws water from.
    root_m: float
    # Water a full year of growth takes, against open water.
    use: float
    # Light kept from the ground.
    shade: float
    # Dry matter that carries a fire.
    fuel: float
    # Dead matter returned to the ground, against a closed forest.
    litter: float
    # Water a mat holds at the surface that would otherwise drain.
    sponge: float
    # Whether the litter sweetens the ground or sours it.
    mellow: float
    # Warmest month in which growth starts, and coldest month survived.
    summer_c: float
    winter_c: float
    # The greatest share of dry season demand that can go unmet.
    drought: float
    # The share of the year water may stand, and must stand.
    flood: float
    marsh: float = 0.0
    salt: float = 0.12
    # The mildest coldest month it still takes for a winter.
    mild_c: float = 60.0
    # Salt it depends on. Fresh ground hands it to quicker growth.
    brine: float = 0.0
    depth_m: float = 0.25
    # Mineral food, dead matter and deep water it cannot do without.
    food: float = 0.0
    rot_m: float = 0.0
    deep: float = 0.0
    fire: float = 0.3
    # Shade a seedling or spore can start in.
    dark: float = 0.5
    # Share of the year's demand the sky must leave unmet, and loose sand it is made of.
    arid: float = 0.0
    grit: float = 0.0


@dataclass(frozen=True)
class Part:
    key: str
    about: str
    times: dict[str, float] = field(default_factory=dict)
    plus: dict[str, float] = field(default_factory=dict)
    floor: dict[str, float] = field(default_factory=dict)

    def change(self, t: Traits) -> Traits:
        values = {f.name: getattr(t, f.name) for f in fields(t)}
        for name, k in self.times.items():
            values[name] *= k
        for name, k in self.plus.items():
            values[name] += k
        for name, k in self.floor.items():
            values[name] = max(values[name], k)
        return replace(t, **values)


@dataclass(frozen=True)
class Dominant:
    key: str
    about: str
    traits: Traits
    copes: tuple[str, ...]
    beside: tuple[str, ...]


DOMINANTS = {
    d.key: d
    for d in (
        Dominant(
            "trees",
            "Tall wood. Drinks deeply, shades the ground and needs root room.",
            Traits(1.0, 2.0, 0.80, 0.85, 0.25, 1.0, 0.0, 0.2, 13, -12, 0.22, 0.35,
                   depth_m=0.55, food=0.10, fire=0.22, dark=0.9),
            ("evergreen", "leaf-dropping", "needled", "deep-rooted", "flood-rooted", "salt-rooted",
             "towering"),
            ("grass", "moss", "fungi"),
        ),
        Dominant(
            "grass",
            "Regrows from the base, so fire and drought clear its rivals.",
            Traits(0.46, 1.1, 0.55, 0.35, 1.0, 1.15, 0.0, 1.6, 7, -40, 0.40, 0.40,
                   depth_m=0.15, food=0.12, fire=1.0, dark=0.35),
            ("sod", "deep-rooted", "cold-hardy", "towering"),
            ("grass", "shrubs"),
        ),
        Dominant(
            "shrubs",
            "Low wood that lives on less water and thinner ground than trees.",
            Traits(0.42, 1.8, 0.36, 0.40, 0.55, 0.5, 0.0, 0.1, 9, -24, 0.50, 0.35,
                   depth_m=0.12, food=0.03, fire=0.7, dark=0.45),
            ("evergreen", "water-storing", "salt-rooted", "cold-hardy"),
            ("grass", "moss", "bare ground"),
        ),
        Dominant(
            "moss",
            "A living mat that keeps its own ground wet, cold and sour.",
            Traits(0.27, 0.15, 0.45, 0.25, 0.1, 0.8, 0.45, -1.0, 2, -60, 0.22, 1.0,
                   mild_c=12, depth_m=0.0, food=-0.10, fire=0.25, dark=0.85),
            ("cold-hardy", "flood-rooted"),
            ("moss", "shrubs"),
        ),
        Dominant(
            "reeds",
            "Tall marsh growth rooted under standing, nourished water.",
            Traits(0.60, 0.7, 0.75, 0.6, 0.5, 1.1, 0.15, 0.5, 8, -30, 0.15, 1.0,
                   marsh=0.40, depth_m=0.15, food=0.22, fire=0.8, dark=0.4),
            ("flood-rooted", "salt-rooted"),
            ("grass",),
        ),
        Dominant(
            "fungi",
            "Giant caps that need no light. They feed on dead matter or a buried source.",
            Traits(0.60, 0.5, 0.40, 0.75, 0.12, 0.9, 0.35, 0.2, 12, -14, 0.18, 0.6,
                   depth_m=0.05, food=-0.10, rot_m=0.09, fire=0.3, dark=1.0),
            ("flood-rooted", "water-storing", "cold-hardy", "towering"),
            ("moss", "shrubs", "bare ground"),
        ),
        Dominant(
            "desert",
            "Moving sand, stripped stone and salt. It bakes its own sky and buries its edges.",
            Traits(0.42, 0.05, 0.70, 0.0, 0.0, 0.0, 0.0, 0.0, -90, -90, 1.0, 0.15,
                   salt=0.45, depth_m=0.0, fire=1.0, dark=0.3, arid=0.60),
            ("wind-driven", "stone-paved", "salt-bound", "frost-split"),
            ("desert",),
        ),
    )
}

COPING = {
    p.key: p
    for p in (
        Part("sod", "A close turf on kind ground. It gives way to anything bolder.", times={"stature": 0.72}),
        Part("evergreen", "Keeps broad leaves all year. Cool winters and dry seasons kill it.",
             plus={"winter_c": 21, "summer_c": 6, "drought": -0.04, "flood": 0.22},
             times={"stature": 1.10, "use": 1.05}),
        Part("towering", "Puts everything into height. It needs deep moist ground and no hard frost.",
             plus={"depth_m": 0.35, "winter_c": 6, "drought": -0.02},
             times={"stature": 1.16, "shade": 1.25, "use": 1.15, "litter": 1.3}),
        Part("leaf-dropping", "Sheds its leaves for the hard season and feeds the ground.",
             plus={"summer_c": 2, "winter_c": -10, "mellow": 0.8, "drought": 0.02, "food": 0.06},
             times={"mild_c": 0.18, "stature": 0.92}),
        Part("needled", "Narrow leaves shed snow. The litter is sour and burns.",
             plus={"summer_c": -3, "winter_c": -36, "mellow": -0.9, "fuel": 0.15, "food": -0.07,
                   "mild_c": -50},
             times={"stature": 0.82, "use": 0.82}),
        Part("deep-rooted", "Roots follow water far down through the dry season.",
             plus={"drought": 0.16, "fire": 0.45, "winter_c": 6},
             times={"root_m": 2.0, "stature": 0.80, "use": 0.85}),
        Part("cold-hardy", "Low and slow, under snow for most of the year.",
             plus={"summer_c": -4, "winter_c": -26, "drought": 0.05},
             times={"mild_c": 0.05, "stature": 0.80, "use": 0.75, "litter": 0.75}),
        Part("water-storing", "Fills its tissue in rare rain and spends it slowly.",
             plus={"drought": 0.10, "winter_c": 12, "summer_c": 4, "flood": -0.4, "fire": 0.2},
             times={"stature": 1.05, "use": 0.45, "litter": 0.35, "sponge": 0.0, "root_m": 1.4,
                    "rot_m": 0.0}),
        Part("flood-rooted", "Breathes above water that would drown the rest.",
             plus={"winter_c": 5, "food": 0.10, "flood": 0.4}, floor={"marsh": 0.42},
             times={"stature": 0.92, "root_m": 0.6}),
        Part("salt-rooted", "Shuts salt out at the root, at a cost in growth.",
             plus={"salt": 0.75, "drought": 0.10, "winter_c": 9}, times={"stature": 0.62, "litter": 0.7},
             floor={"flood": 0.9, "brine": 0.22}),
        Part("wind-driven", "Dunes that bury what grows at their edge.",
             times={"stature": 1.18}, floor={"grit": 0.40}),
        Part("stone-paved", "Wind takes the fines and leaves a pavement of stone."),
        Part("salt-bound", "Brine dries to a crust nothing roots through.",
             times={"stature": 1.25}, plus={"salt": 0.6, "flood": 0.35, "arid": -0.35},
             floor={"brine": 0.45}),
        Part("frost-split", "Hard winters shatter the stone and dry the air.",
             times={"mild_c": -0.03, "stature": 1.12}, plus={"arid": -0.07}),
    )
}

COMPANIONS = {
    p.key: p
    for p in (
        Part("grass", "Open stands with light on the ground between them.",
             times={"stature": 0.80, "use": 0.72, "shade": 0.45},
             plus={"fuel": 0.45, "mellow": 0.4, "drought": 0.05, "fire": 0.18}),
        Part("moss", "A soaked mat beneath the stand.",
             plus={"sponge": 0.22, "mellow": -0.3, "drought": -0.05}, times={"fuel": 0.7}),
        Part("shrubs", "Low wood between the taller growth.",
             times={"stature": 0.94, "use": 0.85, "shade": 1.1}, plus={"drought": 0.06}),
        Part("fungi", "Quick rot returns the litter to the roots.",
             plus={"mellow": 0.35, "drought": -0.04}, times={"litter": 0.85, "stature": 1.02}),
        Part("bare ground", "Wide gaps. Each plant drains the ground around it.",
             times={"stature": 0.62, "use": 0.70, "shade": 0.3, "litter": 0.5, "fuel": 0.3},
             plus={"drought": 0.08}),
    )
}

# Shade under which growth neither feeds the sky above it nor dries it.
OPEN_SKY = 0.35

# A stand of one growth beside itself is closed. Nothing changes.
ALONE = Part("alone", "A single continuous growth.")

# Bare ground still gives water back to the air, faster while water stands on it.
BARREN = Traits(0.03, 0.05, 0.70, 0.0, 0.0, 0.0, 0.0, 0.0, -90, -90, 1.0, 1.0,
                salt=1.0, depth_m=0.0, fire=1.0, dark=1.0)

# What a pair of parts can do together that neither does alone, and what it costs.
BONDS = {
    ("fungi", "water-storing"): Part(
        "buried source",
        "Threads reach deep groundwater or Greenwood roots, which feed far more than rain could.",
        plus={"stature": 0.12, "drought": 0.25}, floor={"deep": 0.24},
    ),
    ("fungi", "towering"): Part(
        "fallen giants", "Each cap feeds on the last and breathes out water all year. Dry air shrivels it.",
        times={"stature": 1.45, "litter": 1.4, "use": 1.9}, plus={"drought": -0.08},
    ),
    ("deep-rooted", "grass"): Part(
        "great herds", "In hot country herds and fire keep the wood open, and the grass feeds the herds.",
        times={"stature": 1.50}, plus={"fire": 0.2, "drought": -0.08, "summer_c": 7, "winter_c": 14},
    ),
    ("shrubs", "cold-hardy"): Part(
        "damp air", "Heath is slow and shallow. It lives on mist and drizzle, and dry wind browns it.",
        plus={"drought": -0.30},
    ),
    ("trees", "towering"): Part(
        "sea fog", "The tallest wood needs cool, even years and deep, fed ground.",
        times={"mild_c": 0.2}, plus={"winter_c": 5}, floor={"food": 0.30, "depth_m": 1.0},
    ),
    ("grass", "towering"): Part(
        "river silt", "Grass taller than a rider needs hot summers and ground that floods or silts afresh.",
        times={"stature": 1.35}, plus={"summer_c": 10, "drought": -0.14}, floor={"food": 0.55, "depth_m": 1.2},
    ),
}

NAMES = {
    ("trees", "evergreen"): "rainforest",
    ("trees", "towering"): "giant forest",
    ("trees", "leaf-dropping"): "broadleaf forest",
    ("trees", "needled"): "conifer forest",
    ("trees", "deep-rooted"): "dry forest",
    ("trees", "flood-rooted"): "swamp forest",
    ("trees", "salt-rooted"): "mangrove",
    ("grass", "sod"): "meadow",
    ("grass", "deep-rooted"): "steppe",
    ("grass", "cold-hardy"): "cold steppe",
    ("grass", "towering"): "giant grassland",
    ("shrubs", "evergreen"): "scrub",
    ("shrubs", "water-storing"): "cactus country",
    ("shrubs", "salt-rooted"): "saltbush",
    ("shrubs", "cold-hardy"): "heath",
    ("moss", "cold-hardy"): "tundra",
    ("moss", "flood-rooted"): "peat bog",
    ("reeds", "flood-rooted"): "reed marsh",
    ("reeds", "salt-rooted"): "salt marsh",
    ("fungi", "flood-rooted"): "mushroom mire",
    ("fungi", "water-storing"): "dry mushroom country",
    ("fungi", "cold-hardy"): "frostcap ground",
    ("fungi", "towering"): "mushroom forest",
    ("desert", "wind-driven"): "sand sea",
    ("desert", "stone-paved"): "stone desert",
    ("desert", "salt-bound"): "salt desert",
    ("desert", "frost-split"): "cold desert",
}
OPEN = {"rainforest": "jungle clearings", "giant forest": "giant parkland", "broadleaf forest": "broadleaf parkland",
        "conifer forest": "conifer parkland", "dry forest": "savanna",
        "swamp forest": "wet parkland", "mangrove": "open mangrove"}
# Country a traveller would find nothing to say about. A few are welcome.
ORDINARY = frozenset({
    "meadow", "scrub", "heath", "broadleaf forest", "broadleaf parkland", "conifer parkland",
    "jungle clearings", "wet parkland", "dry forest",
})


@dataclass(frozen=True)
class Ecosystem:
    dominant: str
    coping: str
    companion: str
    traits: Traits

    @property
    def name(self) -> str:
        if self.dominant == "bare ground":
            return "barren"
        name = NAMES[self.dominant, self.coping]
        if self.dominant == "trees" and self.companion == "grass":
            return OPEN[name]
        return name

    @property
    def parts(self) -> tuple[str, str, str]:
        return self.dominant, self.coping, self.companion

    def __str__(self) -> str:
        if self.dominant == "bare ground":
            return "barren"
        beside = "" if self.companion == self.dominant else f" with {self.companion}"
        return f"{self.name}{beside}"


def composed(dominant: Dominant, coping: str, companion: str) -> Ecosystem:
    t = COPING[coping].change(dominant.traits)
    t = (ALONE if companion == dominant.key else COMPANIONS[companion]).change(t)
    for pair in ((dominant.key, coping), (coping, companion)):
        if companion != dominant.key or pair[0] == dominant.key:
            t = BONDS.get(pair, ALONE).change(t)
    return Ecosystem(dominant.key, coping, companion, t)


@dataclass(frozen=True)
class Assembly:
    """Every combination whose parts go together, with traits in matching columns."""

    members: tuple[Ecosystem, ...]

    @classmethod
    def all(cls, *without: str) -> "Assembly":
        built = [
            composed(d, a, b)
            for d in DOMINANTS.values()
            for a, b in product(d.copes, d.beside)
        ]
        bare = Ecosystem("bare ground", "none", "bare ground", BARREN)
        return cls((*(m for m in built if not set(m.parts) & set(without)), bare))

    def inert(self) -> "Assembly":
        """The same growth leaving no mark on the ground, for comparison."""
        still = {"litter": 0.0, "sponge": 0.0, "mellow": 0.0, "fuel": 0.0, "shade": OPEN_SKY}
        return Assembly(tuple(replace(m, traits=replace(m.traits, **still)) for m in self.members))

    @cached_property
    def columns(self) -> dict[str, np.ndarray]:
        return {
            f.name: np.array([getattr(m.traits, f.name) for m in self.members])
            for f in fields(Traits)
        }

    def __getattr__(self, name: str) -> np.ndarray:
        if name.startswith("_") or name in ("members", "columns"):
            raise AttributeError(name)
        return self.columns[name][:, None]

    def __len__(self) -> int:
        return len(self.members)

    @property
    def ordinary(self) -> np.ndarray:
        return np.array([m.name in ORDINARY for m in self.members])

    def led_by(self, part: str) -> np.ndarray:
        """Members the part dominates or shapes. Fungi beneath a forest do not make it fungal."""
        return np.array([part in (m.dominant, m.coping) for m in self.members])
