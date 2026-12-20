"""Calibrated V2 margin figures. Wavelengths and diameters are in metres."""

from dataclasses import dataclass, field, replace
from enum import StrEnum, auto
from math import exp
from typing import Annotated

from atlas.generation.copperhead.catalogues.preferences import (
    Age,
    Bedding,
    Cold,
    Diameter,
    Elongation,
    Preservation,
    Relief,
    Strain,
)
from atlas.generation.copperhead.catalogues.selection import BEHAVIOUR, Entry
from atlas.generation.copperhead.shapes import (
    ONE,
    ZERO,
    Bodies,
    BySize,
    Character,
    Facet,
    Motif,
    Roughness,
)

from .impacts import PEAK_RING, SIMPLE_BOWL, TERRACED, CraterForm
from .volcanics import FISSURE, INTACT, SECTOR_BREACH, Build, Collapse

# A margin that sheds no detached remnants.
WHOLE = Bodies(
    rate=ZERO,
    members=1.0,
    offset=ONE,
    spread=1.0,
    elongation=ONE,
)


class RangeSetting(StrEnum):
    """Where a range stands."""

    RANGE = auto()
    SPREADING_RIDGE = auto()
    SUBDUCTION_TRENCH = auto()


class PlatformSetting(StrEnum):
    """The ground whose edge a rim is."""

    PLATEAU = auto()
    LAVA_PLATEAU = auto()
    BASIN = auto()


class Vent(StrEnum):
    """What a volcano has built around its vent."""

    SHIELD = auto()
    STRATOCONE = auto()
    CALDERA = auto()
    SCORIA_CONE = auto()


class Target(StrEnum):
    """What an impact struck."""

    DRY = auto()
    WET = auto()


@dataclass(frozen=True, kw_only=True)
class Profile(Entry):
    """The outline of a landform's foot or rim, and the ground it was calibrated on."""

    shape: Character
    """The figures its outline is drawn from."""
    teachers: str
    """The ground its figures were measured from or written after."""

    def coarsest(self, width: float) -> float:
        """A motif length is its mouth width. Keep its expected depth within the flank."""
        half = 0.425 * width
        return half / max(
            1.0,
            *(
                m.aspect.value_at(half) * exp(m.spread)
                for m in (self.shape.capes, self.shape.inlets)
            ),
        )


@dataclass(frozen=True)
class Upland:
    """What raised a range, and the air about its summits."""

    relief_m: float
    """Height of the range above its foot."""
    compression: float
    """How hard the ground was squeezed, from 0 to 1."""
    extension: float
    """How hard the ground was stretched, from 0 to 1."""
    bedding: float
    """How strongly its rock is layered, from 0 to 1."""
    cold_c: float
    """Air at the summits in the world's last great cold."""
    setting: RangeSetting = RangeSetting.RANGE


TYPICAL_UPLAND = Upland(relief_m=1800.0, compression=0.7, extension=0.2, bedding=0.35, cold_c=-8.0)


@dataclass(frozen=True, kw_only=True)
class RangeFoot(Profile):
    """The foot of a mountain range, as its rock, its making and its climate have cut it."""

    settings: dict[RangeSetting, float]
    """How each setting favours it, by weight."""
    relief: Relief = field(default_factory=Relief)
    compression: Strain = field(default_factory=Strain)
    extension: Strain = field(default_factory=Strain)
    bedding: Bedding = field(default_factory=Bedding)
    cold: Cold = field(default_factory=Cold)

    def weight(self, at: Upland) -> float:
        return (
            self.settings[at.setting]
            * self.relief.value_at(at.relief_m)
            * self.compression.value_at(at.compression)
            * self.extension.value_at(at.extension)
            * self.bedding.value_at(at.bedding)
            * self.cold.value_at(at.cold_c)
        )


ALPINE = RangeFoot(
    key="alpine-glaciated",
    name="Glaciated alpine massif",
    about="A high or cold collision massif carved by valley and cirque glaciers: deep amphitheatre cirques and trough valleys bitten into the range between sharp cusped arête spurs, with glaciated bastion knolls beyond the mouths.",
    shape=Character(
        roughness=Roughness(
            amplitude=BySize.across(fine=0.13, middling=0.16, broad=0.08, grand=0.04),
            cusp=0.85,
            patchiness=0.42,
            grain=1.15,
        ),
        inlets=Motif(
            rate=BySize.across(fine=0.14, middling=0.21, broad=0.08, grand=0.02),
            aspect=BySize.across(fine=1.1, middling=1.48, broad=0.95),
            spread=0.36,
            taper=0.88,
            wander=0.12,
            lean=0.12,
            grain=0.18,
        ),
        capes=Motif(
            rate=BySize.across(fine=0.11, middling=0.15, broad=0.05, grand=0.02),
            aspect=BySize.across(fine=1.25, middling=1.62, broad=0.9),
            spread=0.3,
            taper=0.14,
            wander=0.1,
            lean=0.12,
            grain=0.2,
        ),
        bodies=Bodies(
            rate=BySize.across(fine=0.045, middling=0.025, broad=0.0),
            members=1.8,
            offset=BySize.steady(0.72),
            spread=0.85,
            elongation=BySize.steady(1.45),
            parallel=0.25,
            grain=0.3,
        ),
        spread=0.3,
        coupling=0.6,
    ),
    settings={
        RangeSetting.RANGE: 1.0,
        RangeSetting.SPREADING_RIDGE: 0.0,
        RangeSetting.SUBDUCTION_TRENCH: 0.0,
    },
    teachers="Synthetic: nested cirque bowls at short lengths and U-shaped glacial troughs with sharp horn spurs at regional lengths (shape_forms teach); written after the Mont Blanc massif, Southern Alps, and Coast Mountains; fitted with shape_forms fit",
    relief=Relief(hilly=0.05, high=0.41, alpine=1.25),
    compression=Strain(slack=0.3, moderate=0.88, strong=1.3),
    bedding=Bedding(massive=1.2, bedded=0.8, laminated=0.5),
    cold=Cold(frozen=1.25, icy=0.95, cool=0.48, mild=0.0),
)
# The same high range cut by rivers where the other was cut by ice.
CORDILLERAN = RangeFoot(
    key="cordilleran-dissected",
    name="Canyon-dissected cordillera",
    about="An unglaciated compressional mountain belt deeply incised by headward river canyons: long branching V-valleys separated by dendritic tapering ridge spurs and piedmont foothill outliers.",
    shape=replace(
        ALPINE.shape,
        roughness=replace(
            ALPINE.shape.roughness,
            amplitude=BySize.across(fine=0.08, middling=0.11, broad=0.07, grand=0.04),
            cusp=0.42,
            patchiness=0.55,
            grain=1.25,
        ),
        inlets=replace(
            ALPINE.shape.inlets,
            rate=BySize.across(fine=0.1, middling=0.19, broad=0.08, grand=0.02),
            aspect=BySize.across(fine=1.55, middling=2.35, broad=1.05),
            spread=0.45,
            taper=0.18,
            wander=0.36,
            lean=0.28,
        ),
        capes=replace(
            ALPINE.shape.capes,
            rate=BySize.across(fine=0.06, middling=0.07, broad=0.04, grand=0.01),
            aspect=BySize.across(fine=1.05, middling=1.35, broad=0.85),
            spread=0.38,
            taper=0.35,
            wander=0.26,
            lean=0.24,
        ),
        bodies=replace(
            ALPINE.shape.bodies,
            rate=BySize.across(fine=0.025, middling=0.015, broad=0.0),
            members=1.6,
            offset=BySize.steady(0.8),
            spread=1.0,
            elongation=BySize.steady(1.8),
            parallel=0.4,
        ),
    ),
    settings={
        RangeSetting.RANGE: 1.0,
        RangeSetting.SPREADING_RIDGE: 0.0,
        RangeSetting.SUBDUCTION_TRENCH: 0.0,
    },
    teachers="Synthetic: branching tapering V-canyons cutting headward between dendritic ridge spurs (shape_forms teach); written after the Andes eastern front, San Gabriel Mountains, and Taiwan Central Range; fitted with shape_forms fit",
    relief=Relief(low=0.3, hilly=0.38, high=0.84, alpine=1.08),
    compression=Strain(slack=0.25, moderate=1.0, strong=1.35),
    extension=Strain(slack=1.0, moderate=0.66, strong=0.45),
    bedding=Bedding(massive=1.15, bedded=0.78, laminated=0.55),
    cold=Cold(frozen=0.15, cool=0.85, mild=1.14, warm=1.2),
)
FAULT_BLOCK = RangeFoot(
    key="fault-block-front",
    name="Faceted fault-block front",
    about="A horst block raised along range-bounding normal faults: a straight faceted escarpment front notched at regular intervals by short steep wineglass canyons, with small fault-sliver blocks stepped along strike.",
    shape=Character(
        roughness=Roughness(
            amplitude=BySize.across(fine=0.035, middling=0.045, broad=0.035),
            cusp=0.62,
            patchiness=0.28,
            grain=2.4,
            facet=BySize.across(fine=0.78, broad=0.88),
            facets=(
                Facet(0.0),
                Facet(0.55),
                Facet(-0.55),
            ),
        ),
        inlets=Motif(
            rate=BySize.across(fine=0.18, middling=0.22, broad=0.03),
            aspect=BySize.across(fine=1.5, middling=1.85, broad=0.95),
            spread=0.24,
            taper=0.22,
            wander=0.04,
        ),
        capes=Motif(
            rate=BySize.across(fine=0.02, middling=0.025, broad=0.02),
            aspect=BySize.steady(0.55),
            spread=0.22,
            taper=0.55,
            wander=0.04,
            grain=0.8,
        ),
        bodies=Bodies(
            rate=BySize.across(fine=0.03, middling=0.025, broad=0.01),
            members=1.4,
            offset=BySize.steady(0.65),
            spread=0.8,
            elongation=BySize.steady(2.6),
            parallel=0.85,
            grain=0.85,
        ),
        spread=0.25,
        coupling=0.55,
    ),
    settings={
        RangeSetting.RANGE: 1.0,
        RangeSetting.SPREADING_RIDGE: 0.0,
        RangeSetting.SUBDUCTION_TRENCH: 0.0,
    },
    teachers="Synthetic: fault-faceted segments stepped en echelon and notched by short wineglass canyons (shape_forms teach); written after the Wasatch Front, Tetons, and Basin-and-Range horsts; fitted with shape_forms fit",
    relief=Relief(low=0.4, hilly=0.48, high=0.94, alpine=1.1),
    compression=Strain(slack=1.1, moderate=0.56, strong=0.35),
    extension=Strain(slack=0.08, moderate=1.0, strong=1.5),
)
FOLD_THRUST = RangeFoot(
    key="fold-thrust-belt",
    name="Fold-and-thrust belt",
    about="Compressed sedimentary strata buckled into en-echelon anticlinal ridges and synclinal valleys: plunging fold noses, narrow cross-strike water gaps, and long parallel hogback ridges standing apart before the thrust front.",
    shape=Character(
        roughness=Roughness(
            amplitude=BySize.across(fine=0.05, middling=0.08, broad=0.07, grand=0.04),
            cusp=0.2,
            patchiness=0.42,
            grain=2.8,
        ),
        inlets=Motif(
            rate=BySize.across(fine=0.05, middling=0.08, broad=0.05, grand=0.02),
            aspect=BySize.across(fine=0.95, middling=1.35, broad=0.85),
            spread=0.32,
            taper=0.48,
            wander=0.08,
            lean=0.38,
            grain=0.72,
        ),
        capes=Motif(
            rate=BySize.across(fine=0.11, middling=0.18, broad=0.1, grand=0.03),
            aspect=BySize.across(fine=1.35, middling=2.1, broad=1.1),
            spread=0.34,
            taper=0.36,
            wander=0.08,
            lean=0.44,
            grain=0.8,
        ),
        bodies=Bodies(
            rate=BySize.across(fine=0.045, middling=0.05, broad=0.012, grand=0.0),
            members=2.3,
            offset=BySize.steady(0.9),
            spread=1.15,
            elongation=BySize.steady(3.5),
            parallel=0.9,
            grain=0.82,
        ),
        spread=0.28,
        coupling=0.6,
    ),
    settings={
        RangeSetting.RANGE: 1.0,
        RangeSetting.SPREADING_RIDGE: 0.0,
        RangeSetting.SUBDUCTION_TRENCH: 0.0,
    },
    teachers="Synthetic: plunging strike-aligned anticlinal noses, synclinal coves, water-gap breaches, and detached hogback bars (shape_forms teach); written after the Valley-and-Ridge Appalachians, Jura, and Zagros; fitted with shape_forms fit",
    relief=Relief(low=0.5, hilly=0.61, high=1.03, alpine=0.82),
    compression=Strain(slack=0.15, moderate=0.99, strong=1.4),
    extension=Strain(slack=1.0, moderate=0.5, strong=0.3),
    bedding=Bedding(massive=0.05, bedded=0.71, laminated=1.5),
)
WORN = RangeFoot(
    key="worn-massif",
    name="Worn upland massif",
    about="An ancient shield or crystalline dome softened by long erosion: broad, gently curving embayments and low rounded lobes, with residual tors and monadnock hills standing off the piedmont.",
    shape=Character(
        roughness=Roughness(
            amplitude=BySize.across(fine=0.035, middling=0.055, broad=0.065),
            cusp=0.08,
            patchiness=0.55,
            grain=1.0,
        ),
        inlets=Motif(
            rate=BySize.across(fine=0.035, middling=0.05, broad=0.045),
            aspect=BySize.steady(0.72),
            spread=0.35,
            taper=0.82,
            wander=0.22,
        ),
        capes=Motif(
            rate=BySize.across(fine=0.045, middling=0.06, broad=0.055),
            aspect=BySize.steady(0.78),
            spread=0.35,
            taper=0.85,
            wander=0.18,
        ),
        bodies=Bodies(
            rate=BySize.across(fine=0.065, middling=0.038, broad=0.008),
            members=2.4,
            offset=BySize.steady(1.05),
            spread=1.45,
            elongation=BySize.steady(1.18),
            parallel=0.12,
        ),
        spread=0.25,
        coupling=0.5,
    ),
    settings={
        RangeSetting.RANGE: 1.0,
        RangeSetting.SPREADING_RIDGE: 0.0,
        RangeSetting.SUBDUCTION_TRENCH: 0.0,
    },
    teachers="Synthetic: broad shallow drainage bights, rounded swells, and scattered monadnock outliers (shape_forms teach); written after the Massif Central, Black Forest, and Adirondacks; fitted with shape_forms fit",
    relief=Relief(low=1.2, hilly=1.08, high=0.77, alpine=0.25),
    compression=Strain(slack=1.3, moderate=0.45, strong=0.1),
    extension=Strain(slack=1.2, moderate=0.45, strong=0.1),
    bedding=Bedding(massive=1.2, bedded=0.74, laminated=0.4),
)
SPREADING_RIDGE = RangeFoot(
    key="spreading-ridge",
    name="Submarine spreading ridge",
    about="A divergent mid-ocean ridge axis segmented at right angles by transform fracture zones and flanked by strike-parallel abyssal-hill fault blocks.",
    shape=Character(
        roughness=Roughness(
            amplitude=BySize.across(fine=0.05, middling=0.08, broad=0.09),
            cusp=0.35,
            patchiness=0.4,
            grain=2.4,
            facet=BySize.across(middling=0.7, broad=0.85),
            facets=(
                Facet(0.0),
                Facet(1.5707963267948966),
            ),
        ),
        inlets=Motif(
            rate=BySize.across(fine=0.06, middling=0.1, broad=0.07, grand=0.025),
            aspect=BySize.steady(1.05),
            spread=0.35,
            taper=0.7,
            wander=0.05,
            grain=0.2,
        ),
        capes=Motif(
            rate=BySize.across(fine=0.06, middling=0.09, broad=0.06, grand=0.025),
            aspect=BySize.steady(0.95),
            spread=0.35,
            taper=0.8,
            wander=0.05,
            grain=0.45,
        ),
        bodies=Bodies(
            rate=BySize.across(middling=0.025, broad=0.0068),
            members=2.2,
            offset=BySize.steady(0.75),
            spread=1.0,
            elongation=BySize.steady(3.4),
            parallel=0.9,
            grain=0.9,
        ),
        spread=0.25,
        coupling=0.55,
    ),
    settings={
        RangeSetting.RANGE: 0.0,
        RangeSetting.SPREADING_RIDGE: 1.5,
        RangeSetting.SUBDUCTION_TRENCH: 0.0,
    },
    teachers="Synthetic: ridge-parallel blocks stepped across orthogonal transform notches with abyssal fault slivers (shape_forms teach); written after the Mid-Atlantic and Reykjanes Ridges; fitted with shape_forms fit",
)
SUBDUCTION_TRENCH = RangeFoot(
    key="subduction-trench",
    name="Subduction trench",
    about="A deep arcuate oceanic trench where a bending slab sinks: a sweeping margin bitten by occasional seamount-collision scars and flanked by narrow outer-rise normal-fault slivers.",
    shape=Character(
        roughness=Roughness(
            amplitude=BySize.across(fine=0.03, middling=0.04, broad=0.03),
            cusp=0.55,
            patchiness=0.35,
            grain=1.6,
        ),
        inlets=Motif(
            rate=BySize.across(fine=0.1, middling=0.14, broad=0.08, grand=0.01),
            aspect=BySize.steady(0.45),
            spread=0.3,
            taper=0.9,
            wander=0.06,
        ),
        capes=Motif(
            rate=BySize.across(fine=0.04, middling=0.05, broad=0.02, grand=0.0),
            aspect=BySize.steady(0.45),
            spread=0.3,
            taper=0.7,
            wander=0.05,
            grain=0.35,
        ),
        bodies=Bodies(
            rate=ZERO,
            members=1.3,
            offset=BySize.steady(0.6),
            spread=0.6,
            elongation=BySize.steady(3.2),
            parallel=0.9,
            grain=0.9,
        ),
        spread=0.2,
        coupling=0.5,
    ),
    settings={
        RangeSetting.RANGE: 0.0,
        RangeSetting.SPREADING_RIDGE: 0.0,
        RangeSetting.SUBDUCTION_TRENCH: 1.5,
    },
    teachers="Synthetic: smooth arcuate trench wall indented by seamount-subduction embayments and narrow outer-rise horst slivers (shape_forms teach); written after the Mariana, Peru-Chile, and Japan Trenches; fitted with shape_forms fit",
)
MOUNTAINS = (
    ALPINE,
    CORDILLERAN,
    FAULT_BLOCK,
    FOLD_THRUST,
    WORN,
    SPREADING_RIDGE,
    SUBDUCTION_TRENCH,
)


@dataclass(frozen=True)
class Platform:
    """The high or sunken ground which a rim bounds."""

    setting: PlatformSetting
    relief_m: float
    """How far it stands above or sinks below the ground around it."""


TYPICAL_PLATFORM = Platform(PlatformSetting.PLATEAU, relief_m=800.0)


@dataclass(frozen=True, kw_only=True)
class Rim(Profile):
    """The edge of a plateau or basin."""

    settings: dict[PlatformSetting, float]
    """How each kind of ground favours it, by weight."""
    relief: Relief = field(default_factory=Relief)

    def weight(self, at: Platform) -> float:
        return self.settings[at.setting] * self.relief.value_at(at.relief_m)


RIMS = (
    Rim(
        key="canyon-cut",
        name="Canyon-cut escarpment",
        about="Streams falling off a high plateau cut back into it headward: long, narrowing, branching canyons with sharp spurs between them, and here and there a butte cut off where two canyons met.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.across(fine=0.06, broad=0.05),
                cusp=0.4,
                patchiness=0.5,
                grain=1.0,
            ),
            inlets=Motif(
                rate=BySize.across(fine=0.12, middling=0.18, broad=0.1),
                aspect=BySize.across(fine=2.5, middling=4.0),
                spread=0.45,
                taper=0.5,
                wander=0.25,
                lean=0.2,
                grain=0.3,
            ),
            capes=Motif(
                rate=BySize.across(fine=0.06, broad=0.03),
                aspect=BySize.steady(1.8),
                spread=0.4,
                taper=0.3,
                wander=0.2,
                lean=0.2,
                grain=0.2,
            ),
            bodies=Bodies(
                rate=BySize.across(fine=0.03, middling=0.02, broad=0.0),
                members=1.3,
                offset=BySize.steady(0.6),
                spread=0.8,
                elongation=BySize.steady(1.6),
                parallel=0.2,
                grain=0.3,
            ),
            spread=0.3,
            coupling=0.6,
        ),
        settings={
            PlatformSetting.PLATEAU: 1.0,
            PlatformSetting.LAVA_PLATEAU: 0.4,
            PlatformSetting.BASIN: 0.2,
        },
        teachers="Synthetic: canyons cut headward from a straight scarp, branching as they go (shape_forms teach); written after the Colorado Plateau's rims",
        relief=Relief(low=0.2, hilly=0.37, high=0.79, alpine=1.0),
    ),
    Rim(
        key="mesa-and-butte",
        name="Mesa-and-butte breakaway",
        about="A cap-rock scarp retreating unevenly: broad amphitheatres and blunt promontories, with mesas and buttes left standing apart before it.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.surveyed(
                    near=(0.4199, 0.2314, 0.1263, 0.0929), far=(0.05, 0.05, 0.05)
                ),
                cusp=0.5,
                patchiness=0.6,
                grain=0.5,
            ),
            inlets=Motif(
                rate=BySize.surveyed(
                    near=(0.1227, 0.065, 0.0338, 0.0241), far=(0.027, 0.027, 0.027)
                ),
                aspect=BySize.steady(1.3),
                spread=0.4,
                taper=0.8,
                wander=0.15,
                lean=0.1,
                grain=0.2,
            ),
            capes=Motif(
                rate=BySize.surveyed(near=(0.0429, 0.0375, 0.0321, 0.0294), far=(0.06, 0.06, 0.06)),
                aspect=BySize.steady(1.4),
                spread=0.4,
                taper=0.7,
                wander=0.15,
                lean=0.1,
                grain=0.2,
            ),
            bodies=Bodies(
                rate=BySize.surveyed(
                    near=(0.2429, 0.0729, 0.0161, 0.0059), far=(0.0066, 0.0489, 0.1328)
                ),
                members=2.0,
                offset=BySize.steady(1.2),
                spread=1.5,
                elongation=BySize.steady(1.3),
                parallel=0.3,
                grain=0.2,
            ),
            spread=0.35,
            coupling=0.5,
        ),
        settings={
            PlatformSetting.PLATEAU: 0.8,
            PlatformSetting.LAVA_PLATEAU: 0.3,
            PlatformSetting.BASIN: 0.0,
        },
        teachers="Synthetic: a scarp retreated by unequal amounts, leaving the remnants it passed (shape_forms teach); written after Monument Valley and the Tuwaiq escarpment",
        relief=Relief(low=0.5, hilly=0.67, high=0.93, alpine=0.6),
    ),
    Rim(
        key="lobate-flow-front",
        name="Lobate flow front",
        about="A lava plateau ends where its last flows stopped: a chain of broad rounded lobes, swollen at their tips, with narrow re-entrants between them.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.surveyed(
                    near=(0.052, 0.0857, 0.1413, 0.1815), far=(0.0668, 0.0668, 0.0668)
                ),
                patchiness=0.4,
                grain=1.0,
            ),
            inlets=Motif(
                rate=BySize.surveyed(near=(0.0764, 0.0905, 0.1064, 0.1151), far=(0.03, 0.03, 0.03)),
                aspect=BySize.steady(1.2),
                spread=0.3,
                taper=0.4,
                wander=0.1,
            ),
            capes=Motif(
                rate=BySize.surveyed(near=(0.0948, 0.1084, 0.0932, 0.0797), far=(0.15, 0.15, 0.15)),
                aspect=BySize.steady(0.9),
                spread=0.35,
                taper=1.4,
                wander=0.3,
                lean=0.2,
            ),
            bodies=Bodies(
                rate=BySize.surveyed(near=(0.003, 0.0011, 0.0004, 0.0002), far=(0.02, 0.02, 0.02)),
                members=1.0,
                offset=BySize.steady(0.5),
                spread=0.5,
                elongation=BySize.steady(1.2),
            ),
            spread=0.25,
            coupling=0.6,
        ),
        settings={
            PlatformSetting.PLATEAU: 0.0,
            PlatformSetting.LAVA_PLATEAU: 1.5,
            PlatformSetting.BASIN: 0.0,
        },
        teachers="Synthetic: a front of flow lobes, each a run of overlapping discs swelling to its tip (shape_forms teach); written after the edges of the Columbia River and Deccan basalts",
    ),
    Rim(
        key="sag-rim",
        name="Sag-basin rim",
        about="A basin sunk under its own load: a broad, gently curving rim, crossed by the valleys of the streams that drain into it.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.across(fine=0.04, broad=0.04),
                cusp=0.2,
                patchiness=0.5,
                grain=0.5,
            ),
            inlets=Motif(
                rate=BySize.across(fine=0.03, broad=0.04),
                aspect=BySize.steady(0.7),
                spread=0.4,
                taper=0.6,
                wander=0.1,
            ),
            capes=Motif(
                rate=BySize.across(fine=0.08, middling=0.1, broad=0.05),
                aspect=BySize.steady(2.5),
                spread=0.5,
                taper=0.4,
                wander=0.35,
                lean=0.2,
            ),
            bodies=WHOLE,
            spread=0.25,
            coupling=0.5,
        ),
        settings={
            PlatformSetting.PLATEAU: 0.3,
            PlatformSetting.LAVA_PLATEAU: 0.2,
            PlatformSetting.BASIN: 1.0,
        },
        teachers="Synthetic: a smooth rim crossed by valleys reaching out from the basin (shape_forms teach); written after the Paris and Michigan basins",
    ),
)


@dataclass(frozen=True)
class Edifice:
    """What an eruption left standing."""

    vent: Vent
    years: float
    """Years since the last eruption."""
    elongation: float
    """Length of its foot as a multiple of the breadth."""


TYPICAL_EDIFICE = Edifice(Vent.STRATOCONE, years=5000.0, elongation=1.1)


@dataclass(frozen=True, kw_only=True)
class Skirt(Profile):
    """The foot of a volcano. Its outline can show how the volcano erupted or failed."""

    settings: dict[Vent, float]
    """How each kind of volcano favours it, by weight."""
    elongation: Elongation = field(default_factory=Elongation)
    age: Age = field(default_factory=Age)
    build: Annotated[Build | None, BEHAVIOUR] = None
    collapse: Annotated[Collapse | None, BEHAVIOUR] = None

    def weight(self, at: Edifice) -> float:
        return (
            self.settings[at.vent]
            * self.age.value_at(at.years)
            * self.elongation.value_at(at.elongation)
        )

    def explain(self, build: Build, collapse: Collapse) -> tuple[Build, Collapse]:
        """What stands above this foot. A summit which has already failed keeps its failure."""
        failed = self.collapse if self.collapse and collapse == INTACT else collapse
        return self.build or build, failed


EDIFICES = (
    Skirt(
        key="lobate-shield",
        name="Lobate flow-fed shield",
        about="A shield grows by fluid basalt flows that spill from its rifts and summit and run out over the plain: its foot is a fringe of long sinuous flow tongues, each ending in rounded lobes, with narrow re-entrants of older ground between them.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.surveyed(
                    near=(0.1486, 0.1486, 0.1486, 0.1486),
                    far=(0.0323, 0.0415, 0.047),
                    closest=0.1486,
                ),
                patchiness=0.4,
                grain=1.0,
            ),
            inlets=Motif(
                rate=BySize.surveyed(
                    near=(0.3176, 0.1078, 0.0363, 0.021),
                    far=(0.0971, 0.0459, 0.0315),
                    closest=0.8879,
                ),
                aspect=BySize.steady(1.2),
                spread=0.3,
                taper=0.3,
                wander=0.2,
            ),
            capes=Motif(
                rate=BySize.surveyed(
                    near=(0.1218, 0.0844, 0.044, 0.0293),
                    far=(0.1111, 0.0409, 0.0248),
                    closest=0.1902,
                ),
                aspect=BySize.across(fine=1.6, middling=2.4),
                spread=0.5,
                taper=0.9,
                wander=0.4,
                lean=0.15,
            ),
            bodies=WHOLE,
            spread=0.3,
            coupling=0.6,
        ),
        settings={
            Vent.SHIELD: 1.5,
            Vent.STRATOCONE: 0.3,
            Vent.CALDERA: 0.4,
            Vent.SCORIA_CONE: 0.3,
        },
        teachers="Synthetic: flows spilling from the margin as runs of discs that wander and fork near their tips, broad fields at the broadest lengths and single lobes at the finest (shape_forms teach); written after the flow fields of Mauna Loa, Kilauea and Piton de la Fournaise and the Icelandic lava shields; rates and roughness fitted to it",
        elongation=Elongation(round=1.0, oval=0.73, drawn_out=0.6),
        age=Age(fresh=1.0, mature=0.95, old=0.4),
    ),
    Skirt(
        key="gullied-cone",
        name="Radially gullied cone",
        about="A steep cone of lava, ash and lahar deposits, near round, cut by narrowing gullies that run down its flanks; lahars spread low fans from their mouths, and a debris avalanche left hummocks beyond the foot.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.across(fine=0.12, broad=0.08),
                cusp=0.2,
                patchiness=0.4,
                grain=1.0,
            ),
            inlets=Motif(
                rate=BySize.across(fine=0.04, middling=0.15, broad=0.05),
                aspect=BySize.across(fine=1.5, middling=2.5, broad=1.0),
                spread=0.4,
                taper=0.25,
                wander=0.25,
            ),
            capes=Motif(
                rate=BySize.across(fine=0.08, broad=0.06),
                aspect=BySize.steady(0.6),
                spread=0.3,
                wander=0.1,
            ),
            bodies=Bodies(
                rate=BySize.across(fine=0.03, middling=0.02, broad=0.0),
                members=3.0,
                offset=BySize.steady(1.0),
                spread=1.5,
                elongation=BySize.steady(1.4),
                parallel=0.2,
            ),
            spread=0.3,
            coupling=0.5,
        ),
        settings={
            Vent.SHIELD: 0.4,
            Vent.STRATOCONE: 1.2,
            Vent.CALDERA: 0.8,
            Vent.SCORIA_CONE: 0.3,
        },
        teachers="Synthetic: straight narrowing gullies cut back into the cone at every length, a lahar fan spread from the mouth of some, and one sector collapse with a hummock field beyond it at the broadest length (shape_forms teach); written after Taranaki's ring plain, Mayon, Fuji and Mount St Helens; figures written, as a fit to it spread its hummocks into a halo of islets",
        elongation=Elongation(round=1.0, oval=0.67, drawn_out=0.5),
        age=Age(fresh=0.6, mature=1.0, old=1.6),
    ),
    Skirt(
        key="collapse-scalloped",
        name="Collapse-scalloped rim",
        about="Ground that collapsed into a hollow: the rim of a caldera or pit crater, or the flank of an old edifice that slid away, bitten by arcuate scallops meeting at sharp spurs, with slump blocks left standing below the wall.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.across(fine=0.02, broad=0.02),
                cusp=0.6,
                patchiness=0.3,
                grain=1.0,
            ),
            inlets=Motif(
                rate=BySize.across(fine=0.25, middling=0.3, broad=0.2),
                aspect=BySize.steady(0.5),
                spread=0.3,
                wander=0.05,
            ),
            capes=Motif(
                rate=BySize.across(fine=0.02, broad=0.02),
                aspect=BySize.steady(0.8),
                spread=0.3,
                taper=0.8,
                wander=0.1,
            ),
            bodies=Bodies(
                rate=BySize.across(fine=0.05, middling=0.04, broad=0.01),
                members=1.5,
                offset=BySize.steady(0.6),
                spread=0.6,
                elongation=BySize.steady(2.5),
                parallel=0.9,
            ),
            spread=0.25,
            coupling=0.5,
        ),
        settings={
            Vent.SHIELD: 0.15,
            Vent.STRATOCONE: 0.15,
            Vent.CALDERA: 0.4,
            Vent.SCORIA_CONE: 0.0,
        },
        teachers="Synthetic: arcs bitten from the wall, contiguous at the broadest lengths and fewer at the finest, with slump blocks set down inside some (shape_forms teach); written after Kilauea's caldera and pit craters, Crater Lake, Aso and the giant landslide embayments of El Hierro; figures written, as its shallow arcs do not read as inlets",
        collapse=SECTOR_BREACH,
    ),
    Skirt(
        key="fissure-row",
        name="Fissure row",
        about="An edifice fed along a fissure: long, its sides beaded by the spatter ramparts and cones of the row and spilled by short flows, with en-echelon segments of the fissure standing apart along its trend.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.across(fine=0.03, broad=0.03),
                cusp=0.3,
                patchiness=0.5,
                grain=3.0,
            ),
            inlets=Motif(
                rate=BySize.across(fine=0.06, broad=0.04),
                aspect=BySize.steady(0.8),
                spread=0.3,
                taper=0.5,
                wander=0.1,
            ),
            capes=Motif(
                rate=BySize.across(fine=0.15, middling=0.2, broad=0.1),
                aspect=BySize.steady(0.7),
                spread=0.4,
                wander=0.2,
            ),
            bodies=Bodies(
                rate=BySize.across(fine=0.08, middling=0.06, broad=0.02),
                members=3.0,
                offset=BySize.steady(0.8),
                spread=1.5,
                elongation=BySize.steady(2.5),
                parallel=0.9,
                grain=0.9,
            ),
            spread=0.3,
            coupling=0.5,
        ),
        settings={
            Vent.SHIELD: 0.5,
            Vent.STRATOCONE: 0.3,
            Vent.CALDERA: 0.2,
            Vent.SCORIA_CONE: 0.6,
        },
        teachers="Synthetic: a margin along the fissure beaded by overlapping rampart discs, short flows spilled across it, and en-echelon segments set beside it along the trend (shape_forms teach); written after Laki, Eldgjá and the Krafla fissure swarm; figures written, as a fit to it ran the finest roughness away",
        elongation=Elongation(round=0.0, oval=2.0, drawn_out=3.0),
        build=FISSURE,
    ),
    Skirt(
        key="scoria-cone",
        name="Breached scoria cone",
        about="A small cone of loose scoria standing at its angle of repose: a smooth, near-round foot, broken where a lava flow breached the cone and ran out as a long tongue lobed at its front.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.across(fine=0.015, broad=0.015),
                patchiness=0.3,
                grain=1.0,
            ),
            inlets=Motif(
                rate=BySize.steady(0.01),
                aspect=BySize.steady(0.6),
                spread=0.3,
                taper=0.6,
                wander=0.1,
            ),
            capes=Motif(
                rate=BySize.across(fine=0.02, middling=0.08, broad=0.1),
                aspect=BySize.steady(3.5),
                spread=0.5,
                taper=0.9,
                wander=0.4,
                lean=0.2,
            ),
            bodies=WHOLE,
            spread=0.3,
            coupling=0.5,
        ),
        settings={
            Vent.SHIELD: 0.0,
            Vent.STRATOCONE: 0.1,
            Vent.CALDERA: 0.0,
            Vent.SCORIA_CONE: 1.5,
        },
        teachers="Synthetic: a smooth margin with a long flow tongue at the broadest lengths and a few lobes on its front at the finer (shape_forms teach); written after Parícutin, Sunset Crater and the cones of the Chaîne des Puys; figures written, as a fit to it notched the foot more than a gullied cone's",
        elongation=Elongation(round=1.0, oval=0.4),
        age=Age(fresh=1.0, old=0.5),
    ),
)
COMPLEX_DIAMETER_M = 4800


@dataclass(frozen=True)
class Scar:
    """What is left of an impact."""

    target: Target
    diameter_m: float
    preservation: float
    """Share of the crater which time has left standing."""


TYPICAL_SCAR = Scar(Target.DRY, diameter_m=14000.0, preservation=0.6)


@dataclass(frozen=True, kw_only=True)
class Crater(Profile):
    """The rim of an impact crater, which time wears and fills."""

    settings: dict[Target, float]
    """How the ground that was struck favours it, by weight."""
    depth_scale: float
    """Depth as a multiple of what its diameter alone would give."""
    mature_form: Annotated[CraterForm | None, BEHAVIOUR]
    diameter: Diameter
    preservation: Preservation

    def weight(self, at: Scar) -> float:
        return (
            self.settings[at.target]
            * self.diameter.value_at(at.diameter_m)
            * self.preservation.value_at(at.preservation)
        )

    def cavity(self, diameter: float) -> CraterForm:
        if self.mature_form is None or diameter < COMPLEX_DIAMETER_M:
            return SIMPLE_BOWL
        return self.mature_form


CRATERS = (
    Crater(
        key="fresh-ejecta",
        name="Fresh ejecta-blanket crater",
        about="A young impact structure whose raised rim and continuous ejecta apron remain intact: radial fluidized ejecta lobes reaching out over the plain and small secondary-impact and boulder clusters beyond the blanket edge.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.across(fine=0.07, middling=0.08, broad=0.04),
                cusp=0.35,
                patchiness=0.35,
                grain=1.0,
            ),
            inlets=Motif(
                rate=BySize.across(fine=0.03, middling=0.04, broad=0.0096),
                aspect=BySize.steady(0.55),
                spread=0.28,
                taper=0.5,
                wander=0.12,
            ),
            capes=Motif(
                rate=BySize.across(fine=0.16, middling=0.22, broad=0.0488),
                aspect=BySize.across(fine=1.15, middling=1.45, broad=0.75),
                spread=0.44,
                taper=0.9,
                wander=0.26,
                lean=0.16,
            ),
            bodies=Bodies(
                rate=BySize.across(fine=0.07, middling=0.045, broad=0.0054),
                members=2.8,
                offset=BySize.steady(1.05),
                spread=1.55,
                elongation=BySize.steady(1.12),
            ),
            spread=0.25,
            coupling=0.55,
        ),
        settings={Target.DRY: 1.0, Target.WET: 0.7},
        teachers="Synthetic: radial ejecta-flow tongues lobed at their fronts and small secondary-impact discs beyond the apron (shape_forms teach); written after Barringer (Meteor Crater), Lonar, and fresh simple-to-transitional craters; fitted with shape_forms fit",
        diameter=Diameter(small=1.28, medium=1.04, broad=0.9, large=0.76, giant=0.65),
        preservation=Preservation(ruined=0.0, worn=0.1, weathered=0.62, crisp=1.3, pristine=1.6),
        depth_scale=1.05,
        mature_form=None,
    ),
    Crater(
        key="terraced-complex",
        name="Terraced complex crater",
        about="A large impact cavity whose steep rim collapsed inward along arcuate listric faults and radial gullies: scalloped rim cusps, stepped terrace blocks, and worn ejecta remnants.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.across(fine=0.04, middling=0.05, broad=0.03),
                cusp=0.78,
                patchiness=0.35,
                grain=1.0,
            ),
            inlets=Motif(
                rate=BySize.across(fine=0.22, middling=0.24, broad=0.0),
                aspect=BySize.steady(0.36),
                spread=0.26,
                taper=0.92,
                wander=0.05,
            ),
            capes=Motif(
                rate=BySize.across(fine=0.025, middling=0.03, broad=0.01),
                aspect=BySize.steady(0.4),
                spread=0.25,
                taper=0.75,
                wander=0.06,
            ),
            bodies=Bodies(
                rate=BySize.across(fine=0.03, middling=0.02, broad=0.0),
                members=1.6,
                offset=BySize.steady(0.65),
                spread=0.8,
                elongation=BySize.steady(2.2),
                parallel=0.85,
            ),
            spread=0.25,
            coupling=0.5,
        ),
        settings={Target.DRY: 1.0, Target.WET: 1.0},
        teachers="Synthetic: arcuate listric slump scallops, radial rim gullies, and concentric terrace blocks (shape_forms teach); written after Bosumtwi, Ries, and Clearwater Lakes; fitted with shape_forms fit",
        diameter=Diameter(small=0.0, medium=0.58, broad=1.23, large=1.34, giant=1.5),
        preservation=Preservation(ruined=0.02, worn=0.34, weathered=1.1, crisp=1.19, pristine=0.85),
        depth_scale=0.92,
        mature_form=TERRACED,
    ),
    Crater(
        key="peak-ring-basin",
        name="Peak-ring impact basin",
        about="A great multi-ring or peak-ring impact basin whose central uplift collapsed outward into a ragged inner ring of craggy massifs within a slump-terraced outer wall.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.across(fine=0.05, middling=0.06, broad=0.04),
                cusp=0.72,
                patchiness=0.42,
                grain=1.0,
            ),
            inlets=Motif(
                rate=BySize.across(fine=0.18, middling=0.22, broad=0.0435),
                aspect=BySize.steady(0.42),
                spread=0.3,
                taper=0.88,
                wander=0.08,
            ),
            capes=Motif(
                rate=BySize.across(fine=0.03, middling=0.04, broad=0.015, grand=0.0),
                aspect=BySize.steady(0.48),
                spread=0.28,
                taper=0.72,
                wander=0.08,
            ),
            bodies=Bodies(
                rate=BySize.across(fine=0.04, middling=0.025, broad=0.006, grand=0.0),
                members=2.0,
                offset=BySize.steady(0.75),
                spread=1.05,
                elongation=BySize.steady(2.3),
                parallel=0.88,
            ),
            spread=0.28,
            coupling=0.52,
        ),
        settings={Target.DRY: 1.0, Target.WET: 1.0},
        teachers="Synthetic: terraced outer basin rim enclosing an inner broken peak-ring collar (Chicxulub, Schrödinger, Manicouagan)",
        diameter=Diameter(medium=0.0, broad=0.07, large=0.91, giant=1.76),
        preservation=Preservation(ruined=0.08, worn=0.5, weathered=1.25, crisp=1.21, pristine=0.9),
        depth_scale=0.86,
        mature_form=PEAK_RING,
    ),
    Crater(
        key="eroded-astrobleme",
        name="Eroded astrobleme ring",
        about="An ancient impact scar stripped of its ejecta and breached by drainage, surviving as a broken ring of shock-hardened ridges and arcuate outlier hills.",
        shape=Character(
            roughness=Roughness(
                amplitude=BySize.across(fine=0.09, middling=0.11, broad=0.07),
                cusp=0.42,
                patchiness=0.65,
                grain=1.0,
            ),
            inlets=Motif(
                rate=BySize.across(fine=0.08, middling=0.14, broad=0.0635),
                aspect=BySize.across(fine=1.1, middling=1.45, broad=0.85),
                spread=0.45,
                taper=0.65,
                wander=0.28,
                lean=0.2,
            ),
            capes=Motif(
                rate=BySize.across(fine=0.06, middling=0.08, broad=0.03),
                aspect=BySize.steady(0.85),
                spread=0.4,
                taper=0.5,
                wander=0.2,
            ),
            bodies=Bodies(
                rate=BySize.across(fine=0.07, middling=0.045, broad=0.015, grand=0.0),
                members=2.4,
                offset=BySize.steady(0.85),
                spread=1.3,
                elongation=BySize.steady(2.4),
                parallel=0.75,
            ),
            spread=0.35,
            coupling=0.55,
        ),
        settings={Target.DRY: 1.0, Target.WET: 0.85},
        teachers="Synthetic: drainage breaches cutting deep across the margin and leaving arcuate ring-remnant hills standing apart (shape_forms teach); written after Manicouagan, Vredefort, and Gosses Bluff; fitted with shape_forms fit",
        diameter=Diameter(small=0.4, medium=0.91, broad=1.07, large=1.17, giant=1.4),
        preservation=Preservation(ruined=1.6, worn=1.21, weathered=0.32, crisp=0.0),
        depth_scale=0.56,
        mature_form=TERRACED,
    ),
)

GROUPS = {"mountain": MOUNTAINS, "rim": RIMS, "edifice": EDIFICES, "crater": CRATERS}
BY_KEY = {f"{group}/{item.key}": item for group, items in GROUPS.items() for item in items}
