"""Every ecosystem the parts can make, and the names people give them."""

from collections.abc import Mapping
from dataclasses import dataclass
from functools import cached_property
from itertools import product
from types import MappingProxyType

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices

from .parts import ALONE, BARREN, BONDS, COMPANIONS, COPING, DOMINANTS, Dominant, Traits

BARE = "bare ground"

# What people call a dominant growth and its way of coping.
NAMES: Mapping[tuple[str, str], str] = MappingProxyType(
    {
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
)
# The same wood with grass between the trees.
OPEN: Mapping[str, str] = MappingProxyType(
    {
        "rainforest": "jungle clearings",
        "giant forest": "giant parkland",
        "broadleaf forest": "broadleaf parkland",
        "conifer forest": "conifer parkland",
        "dry forest": "savanna",
        "swamp forest": "wet parkland",
        "mangrove": "open mangrove",
    }
)
# Country a traveller would find nothing to say about.
ORDINARY = frozenset(
    {
        "meadow",
        "scrub",
        "heath",
        "broadleaf forest",
        "broadleaf parkland",
        "conifer parkland",
        "jungle clearings",
        "wet parkland",
        "dry forest",
    }
)

# What covers unremarkable ground, and the plain words for it.
COMMON: Mapping[str, str] = MappingProxyType(
    {
        "meadow": "grass",
        "steppe": "dry grass",
        "cold steppe": "cold grass",
        "scrub": "scrub",
        "heath": "heath",
        "tundra": "moss and lichen",
        "broadleaf forest": "woods",
        "broadleaf parkland": "open woods",
        "conifer forest": "pine woods",
        "conifer parkland": "open pines",
        "dry forest": "dry woods",
        "jungle clearings": "green woods",
        "wet parkland": "wet woods",
        "savanna": "thorn country",
        "reed marsh": "reeds",
        "saltbush": "saltbush",
        "stone desert": "bare waste",
        "cold desert": "frozen waste",
        "open mangrove": "tidal scrub",
    }
)


@dataclass(frozen=True)
class Ecosystem:
    dominant: str
    coping: str
    companion: str
    traits: Traits[float]
    # The landscape this is one version of.
    name: str
    # The companion it sends out beneath its neighbours' own growth.
    sends: str

    def led_by(self, part: str) -> bool:
        """Whether the part dominates or shapes it. Fungi beneath a forest do not make it fungal."""
        return part in (self.dominant, self.coping)

    @property
    def title(self) -> str:
        plain = self.companion in (self.dominant, BARE)
        return self.name if plain else f"{self.name} with {self.companion}"


BARREN_GROUND = Ecosystem(BARE, "none", BARE, BARREN, "barren", BARE)


def composed(dominant: Dominant, coping: str, companion: str) -> Ecosystem:
    own, bond = COPING[coping], BONDS.get((dominant.key, coping), ALONE)
    if companion == dominant.key:
        changes = (own, bond)
    else:
        pairs = ((coping, companion), (dominant.key, companion))
        changes = (own, COMPANIONS[companion], bond, *(BONDS.get(p, ALONE) for p in pairs))
    traits = dominant.traits
    for part in changes:
        traits = part.change(traits)
    name = NAMES[dominant.key, coping]
    if companion == "grass":
        name = OPEN.get(name, name)
    return Ecosystem(dominant.key, coping, companion, traits, name, dominant.sends)


@dataclass(frozen=True)
class Assembly:
    """Ecosystems in a fixed order, with their traits in matching columns. Bare ground is last."""

    members: tuple[Ecosystem, ...]

    @cached_property
    def traits(self) -> Traits[Field]:
        columns = zip(*(m.traits for m in self.members), strict=True)
        return Traits[Field]._make(
            np.array(column, dtype=np.float64)[:, None] for column in columns
        )

    @property
    def size(self) -> int:
        return len(self.members)

    @cached_property
    def names(self) -> tuple[str, ...]:
        """Each landscape once, however many versions of it there are."""
        return tuple(dict.fromkeys(m.name for m in self.members))

    @cached_property
    def rows(self) -> tuple[Indices, ...]:
        """The versions of each landscape in `names`."""
        return tuple(
            np.array([i for i, m in enumerate(self.members) if m.name == name], dtype=np.int64)
            for name in self.names
        )

    def some(self, rows: Indices) -> "Assembly":
        return Assembly(tuple(self.members[i] for i in map(int, rows)))

    def led_by(self, part: str) -> Indices:
        return np.array([i for i, m in enumerate(self.members) if m.led_by(part)], dtype=np.int64)


ALL = Assembly(
    (
        *(
            composed(d, coping, companion)
            for d in DOMINANTS.values()
            for coping, companion in product(d.copes, d.beside)
        ),
        BARREN_GROUND,
    )
)
# Rare growth belongs to particular places. The land between them keeps to common kinds.
SHARED = Assembly(tuple(m for m in ALL.members if m.name in COMMON or m is BARREN_GROUND))
# Where each member of the common country stands among them all.
SHARED_ROWS = np.array([ALL.members.index(m) for m in SHARED.members], dtype=np.int64)
