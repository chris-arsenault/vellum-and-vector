"""What materials offer, where they belong and what a local occurrence contains."""

from abc import ABC, abstractmethod
from dataclasses import dataclass, field, replace
from math import radians
from typing import override

import numpy as np

from atlas.generation.copperhead.arrays import XY, Field, Indices
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS
from atlas.generation.copperhead.chance import draws
from atlas.generation.materials.rock import Rock

from .forms import (
    COAL,
    COPPER,
    HARDWOOD,
    HERBS,
    OIL,
    SHELLS,
    Body,
    Ground,
    Habitat,
    Living,
    Mineral,
    Window,
    unit,
)


@dataclass(frozen=True)
class Patch:
    ground: Ground
    habitat: Habitat
    rocks: Indices
    warmth: Field
    magic: Field
    exposure: Field
    wooded: Field


@dataclass(frozen=True)
class Contents:
    richness: Field
    companion: Field
    core: Field
    depth: Field
    thickness: Field
    heart: XY | None = None


@dataclass(frozen=True)
class Access:
    label: str
    colour: str


UNDERGROUND = Access("Depth below ground", "#da8945")
SURFACE = Access("Surface", "#7eaf43")
SUBMERGED = Access("Water depth", "#35bccb")


@dataclass(frozen=True)
class EarthCraftShares:
    """Urban craft material shares `(stone, clay, metal)` [0, 1] offered by a resource."""

    stone: float = 0.0
    clay: float = 0.0
    metal: float = 0.0


ZERO_EARTH_SHARES = EarthCraftShares()
METAL_EARTH_SHARES = EarthCraftShares(metal=1.0)
STONE_EARTH_SHARES = EarthCraftShares(stone=1.0)
CLAY_EARTH_SHARES = EarthCraftShares(clay=1.0)


@dataclass(frozen=True)
class Source(ABC):
    group: str
    use: str
    renewal: str
    frequency: float
    exceptional: str
    earth: EarthCraftShares = field(default=ZERO_EARTH_SHARES, kw_only=True)

    @property
    def samples(self) -> float:
        """Local samples across the occurrence before terrain refinement."""
        return 64.0

    @property
    @abstractmethod
    def name(self) -> str: ...

    @property
    @abstractmethod
    def associated(self) -> str: ...

    @property
    @abstractmethod
    def access(self) -> Access: ...

    @abstractmethod
    def weight(self, patch: Patch) -> Field: ...

    @abstractmethod
    def draw(self, w: Window, patch: Patch, emphasis: float, heart: XY | None) -> Contents: ...


@dataclass(frozen=True)
class Lode(Source):
    form: Mineral
    hosts: tuple[Rock, ...]
    cover_m: float = 310.0  # burial on undisturbed ground

    @property
    @override
    def name(self) -> str:
        return self.form.name

    @property
    @override
    def associated(self) -> str:
        return self.form.companion

    @property
    @override
    def access(self) -> Access:
        return UNDERGROUND

    @override
    def weight(self, patch: Patch) -> Field:
        fits = np.isin(patch.rocks, [ROCK_KEYS.index(rock) for rock in self.hosts])
        return (
            self.frequency
            * fits.astype(float)
            * np.isfinite(patch.habitat.elevation)
            * ~patch.habitat.water
        )

    @property
    @override
    def samples(self) -> float:
        # Thin strands need at least two samples across their typical diameter.
        return max(super().samples, 2.25 / self.form.body.radius)

    def local_body(self, seed: int, ground: Ground) -> tuple[Body, Ground]:
        """Keep the regional grain. Broken ground splays and interrupts the runs."""
        a, b, c, turn, depth, strands = draws(seed, "resources.fabric", 1, 6).ravel().tolist()
        f = ground.fracture
        base = self.form.body
        body = Body(
            arrangement=0.52 * base.arrangement + 0.35 * f + 0.13 * a,
            continuity=base.continuity * (1 - 0.38 * f) * (0.86 + 0.14 * b),
            breadth=base.breadth + (c - 0.2 - 0.25 * f) * base.breadth * (1 - base.breadth),
            strand_count=round(3 + 4 * strands + 2 * f),
        )
        bearing = ground.strike + radians(8 + 34 * f) * (2 * turn - 1)
        burial = self.cover_m * depth**2 * (1 - 0.72 * f)
        return body, replace(ground, height=ground.height + burial, strike=bearing)

    @override
    def draw(self, w: Window, patch: Patch, emphasis: float, heart: XY | None) -> Contents:
        body, g = self.local_body(w.seed, patch.ground)
        d = body.draw(w, g, emphasis)
        main, second = self.form.compose(w, g, d)
        # Adjacent rock can carry the vein beyond its preferred host.
        affinity = 0.35 + 0.65 * self.weight(patch) / self.frequency
        amount = (main + second) * affinity
        return Contents(
            amount,
            second * affinity,
            d.core * amount,
            np.maximum(g.height - d.roof, 0),
            d.remaining(g),
        )


@dataclass(frozen=True)
class Stand(Source):
    form: Living
    warmth: float
    magical: float = 0.0
    exposure: float | None = None
    woodland: float = 0.0

    @property
    @override
    def name(self) -> str:
        return self.form.name

    @property
    @override
    def associated(self) -> str:
        return ""

    @property
    @override
    def access(self) -> Access:
        return SUBMERGED if self.form.marine else SURFACE

    def climate(self, patch: Patch) -> Field:
        temperature = np.exp(-(((patch.warmth - self.warmth) / 16) ** 2))
        if self.exposure is not None:
            return temperature * np.exp(-(((patch.exposure - self.exposure) / 0.45) ** 2))
        # Mature woods favour timber, but isolated groves can also occupy open ground.
        cover = 1 - self.woodland * (1 - patch.wooded)
        return temperature * cover * (1 - self.magical + self.magical * unit(patch.magic))

    @override
    def weight(self, patch: Patch) -> Field:
        return self.frequency * self.form.affinity(patch.habitat) * self.climate(patch)

    @override
    def draw(self, w: Window, patch: Patch, emphasis: float, heart: XY | None) -> Contents:
        h = patch.habitat
        anchor = heart or self.form.heart(w, h)
        c = self.form.draw(w, h, emphasis, anchor)
        climate = self.climate(patch)
        zero = np.zeros_like(w.x)
        depth = np.maximum(0, -h.elevation) if self.form.marine else zero
        return Contents(c.yield_field * climate, zero, c.core * climate, depth, zero, anchor)


HARD = (Rock.GRANITE, Rock.SCHIST, Rock.GNEISS, Rock.BASALT, Rock.QUARTZITE)
BEDS = (Rock.SHALE, Rock.STRATA, Rock.SANDSTONE, Rock.LIMESTONE)
HOT = (Rock.BASALT, Rock.TUFF, Rock.GRANITE, Rock.VEINROCK)
THREAD = Body(0.62, 0.76, 0.09)
BAND = Body(0.14, 0.83, 0.48)
POCKET = Body(0.78, 0.28, 0.34)


MINERALS = (
    Lode(
        "Metals",
        "Wire, vessels and bronze",
        "Finite",
        1.5,
        "Mother lode",
        COPPER,
        (*HARD, Rock.VEINROCK),
        earth=METAL_EARTH_SHARES,
    ),
    Lode(
        "Metals",
        "Tools and construction",
        "Finite",
        2.0,
        "Mother lode",
        Mineral("Iron", BAND, "Ochre", 1.3),
        HARD + BEDS,
        earth=METAL_EARTH_SHARES,
    ),
    Lode(
        "Metals",
        "Bronze and coatings",
        "Finite",
        1.1,
        "Mother lode",
        Mineral("Tin", THREAD, "Copper", 1.2),
        (Rock.GRANITE, Rock.SCHIST),
        earth=METAL_EARTH_SHARES,
    ),
    Lode(
        "Metals",
        "Weights and roofing",
        "Finite",
        0.8,
        "Mother lode",
        Mineral("Lead", THREAD, "Zinc", 0.9),
        BEDS,
        earth=METAL_EARTH_SHARES,
    ),
    Lode(
        "Metals",
        "Ornament and coinage",
        "Finite",
        0.5,
        "Mother lode",
        Mineral("Gold", THREAD, "Silver", 1.6),
        HARD,
        earth=METAL_EARTH_SHARES,
    ),
    Lode(
        "Metals",
        "Mirrors and coinage",
        "Finite",
        0.65,
        "Mother lode",
        Mineral("Silver", THREAD, "Lead", 1.1),
        HARD + BEDS,
        earth=METAL_EARTH_SHARES,
    ),
    Lode(
        "Metals",
        "Pigments and refining",
        "Finite",
        0.4,
        "Mother lode",
        Mineral("Mercury", POCKET, "Sulphur", 0.8),
        HOT,
        earth=EarthCraftShares(metal=0.75),
    ),
    Lode(
        "Minerals",
        "Jewellery and abrasives",
        "Finite",
        0.6,
        "Gem pocket",
        Mineral("Gems", POCKET, "Quartz", 1.6),
        HARD,
        earth=EarthCraftShares(stone=0.45),
    ),
    Lode(
        "Minerals",
        "Dyes and alchemy",
        "Finite",
        0.8,
        "Mother lode",
        Mineral("Sulphur", POCKET, "Mercury", 1.4),
        HOT,
    ),
    Lode(
        "Minerals",
        "Preservation",
        "Finite",
        1.0,
        "Salt dome",
        Mineral("Salt", BAND, "Gypsum", 1.3),
        (*BEDS, Rock.SALT_BED),
    ),
    Lode(
        "Minerals",
        "Writing and crucibles",
        "Finite",
        0.7,
        "Mother lode",
        Mineral("Graphite", BAND, "Quartz", 1.2),
        (Rock.GNEISS, Rock.SCHIST, Rock.SLATE),
        earth=EarthCraftShares(clay=0.40),
    ),
    Lode(
        "Stone",
        "Facing and sculpture",
        "Finite",
        1.2,
        "Massive bed",
        Mineral("Marble", BAND, "Alabaster", 0.6),
        (Rock.MARBLE, Rock.LIMESTONE),
        earth=STONE_EARTH_SHARES,
    ),
    Lode(
        "Stone",
        "Cutting edges",
        "Finite",
        0.85,
        "Glass bed",
        Mineral("Obsidian", POCKET, "Pumice", 0.8),
        HOT,
        earth=EarthCraftShares(stone=0.85),
    ),
    Lode(
        "Earth",
        "Ceramics",
        "Finite",
        1.1,
        "Deep bed",
        Mineral("Fine clay", BAND, "Flint", 0.9),
        BEDS,
        earth=CLAY_EARTH_SHARES,
    ),
    Lode("Fuel", "Fuel", "Finite", 1.4, "Great seam", COAL, BEDS),
    Lode("Fuel", "Fuel and pitch", "Finite", 0.9, "Deep reservoir", OIL, BEDS, cover_m=940),
)

TIMBER = (
    Stand("Timber", "Joinery", "Generations", 1.45, "Heartwood", HARDWOOD, 14, woodland=0.36),
    Stand(
        "Timber",
        "Masts and beams",
        "Generations",
        1.1,
        "Tall stands",
        Living("Straight timber", 0.22, 0.48, 0.8),
        6,
        woodland=0.45,
    ),
    Stand(
        "Timber",
        "Carving and incense",
        "Generations",
        0.7,
        "Fragrant heartwood",
        Living("Sandalwood", 0.16, 0.22, 0.75),
        23,
        woodland=0.24,
    ),
    Stand(
        "Timber",
        "Bearings and tool heads",
        "Generations",
        0.6,
        "Iron heartwood",
        Living("Ironwood", 0.14, 0.43, 0.9),
        21,
        woodland=0.38,
    ),
)
GROWTH = (
    *TIMBER,
    Stand(
        "Botanicals",
        "Pitch and varnish",
        "Seasonal",
        1,
        "Resin grove",
        Living("Resin", 0.19, 0.17, 0.63),
        9,
        woodland=0.35,
    ),
    Stand("Botanicals", "Medicine", "Seasonal", 1, "Medicinal thicket", HERBS, 17),
    Stand(
        "Botanicals",
        "Cloth dye",
        "Seasonal",
        0.8,
        "Dye meadow",
        Living("Dye plants", 0.19, 0.35, 0.08),
        14,
    ),
    Stand(
        "Botanicals",
        "Seasoning and oils",
        "Seasonal",
        0.8,
        "Spice thicket",
        Living("Spices", 0.14, 0.52, 0.35),
        26,
    ),
    Stand(
        "Botanicals",
        "Rope and cloth",
        "Seasonal",
        1.2,
        "Fibre brake",
        Living("Fibres", 0.24, 0.68, 0.15),
        18,
    ),
    Stand(
        "Fungi",
        "Food",
        "Seasonal",
        0.85,
        "Fruiting ground",
        Living("Edible fungi", 0.17, 0.55, 0.45),
        9,
        woodland=0.25,
    ),
    Stand(
        "Fungi",
        "Medicine",
        "Seasonal",
        0.55,
        "Spore bed",
        Living("Healing fungi", 0.12, 0.71, 0.65),
        17,
        woodland=0.18,
    ),
    Stand("Fuel", "Fuel", "Centuries", 1, "Deep bog", Living("Peat", 0.32, 0.94, 0.62), 7),
    Stand(
        "Magical",
        "Enchanted joinery",
        "Generations",
        1.8,
        "Living heartwood",
        Living("Greenwood timber", 0.16, 0.46, 0.8),
        15,
        1,
        woodland=0.3,
    ),
)
SEA = (
    Stand("Marine", "Pearls and inlay", "Years", 1, "Pearl bank", SHELLS, 22, exposure=0.18),
    Stand(
        "Marine",
        "Cloth dye",
        "Years",
        1,
        "Dye bank",
        Living("Dye shell", 0.19, 0, 0, marine=True, depth_m=32, depth_range_m=23),
        15,
        exposure=0.72,
    ),
    Stand(
        "Marine",
        "Carving and ornament",
        "Generations",
        0.9,
        "Coral garden",
        Living("Coral", 0.26, 0, 0, marine=True, depth_m=7, depth_range_m=10),
        26,
        exposure=0.51,
    ),
)
SOURCES: dict[str, Source] = {
    item.name: item for entries in (MINERALS, GROWTH, SEA) for item in entries
}
