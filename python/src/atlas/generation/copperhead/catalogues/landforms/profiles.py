"""Calibrated V2 margin figures. Wavelengths and diameters are in metres."""

from dataclasses import dataclass, replace
from enum import StrEnum, auto
from math import exp, prod

from atlas.generation.copperhead.catalogues.selection import ramp
from atlas.generation.copperhead.shapes import ONE, ZERO, Bodies, Character, Curve, Motif, Roughness

from .impacts import PEAK_RING, SIMPLE_BOWL, TERRACED, CraterForm
from .volcanics import FISSURE, INTACT, SECTOR_BREACH, Build, Collapse

FIT_LENGTHS = (500.0, 2000.0, 8000.0, 16000.0, 32000.0, 128000.0, 256000.0)


def steady(value: float) -> Curve:
    """A figure that holds at every length."""
    return ((1.0, value),)


def fitted(*values: float) -> Curve:
    """A figure measured at each of the lengths the margins were fitted over."""
    return tuple(zip(FIT_LENGTHS, values, strict=True))


# A margin that sheds no detached remnants.
WHOLE = Bodies(
    rate=ZERO, members=ONE, offset=ONE, spread=ONE, elongation=ONE, parallel=ZERO, grain=ZERO
)


class Situation(StrEnum):
    """Ground a margin was calibrated on."""

    RANGE = auto()
    SPREADING_RIDGE = auto()
    SUBDUCTION_TRENCH = auto()
    PLATEAU = auto()
    LAVA_PLATEAU = auto()
    BASIN = auto()
    SHIELD = auto()
    STRATOCONE = auto()
    CALDERA = auto()
    SCORIA_CONE = auto()
    PIT = auto()
    DRY = auto()
    WET = auto()


@dataclass(frozen=True)
class Profile:
    key: str
    shape: Character
    settings: dict[Situation, float]
    causes: dict[str, Curve]
    teachers: str

    def coarsest(self, width: float) -> float:
        """A motif length is its mouth width. Keep its expected depth within the flank."""
        half = 0.425 * width
        return half / max(
            1.0,
            *(
                ramp(m.aspect, half) * exp(ramp(m.spread, half))
                for m in (self.shape.capes, self.shape.inlets)
            ),
        )

    def weight(self, situation: Situation, **values: float) -> float:
        return self.settings[situation] * prod(
            ramp(curve, values[name]) for name, curve in self.causes.items()
        )


ALPINE = Profile(
    "alpine-glaciated",
    Character(
        roughness=Roughness(
            amplitude=((200.0, 0.13), (2000.0, 0.16), (20000.0, 0.08), (64000.0, 0.04)),
            cusp=steady(0.85),
            patchiness=steady(0.42),
            grain=steady(1.15),
        ),
        inlets=Motif(
            rate=((200.0, 0.14), (2000.0, 0.21), (16000.0, 0.08), (64000.0, 0.02)),
            aspect=((300.0, 1.1), (4000.0, 1.48), (20000.0, 0.95)),
            spread=steady(0.36),
            taper=steady(0.88),
            wander=steady(0.12),
            lean=steady(0.12),
            grain=steady(0.18),
        ),
        capes=Motif(
            rate=((200.0, 0.11), (2000.0, 0.15), (20000.0, 0.05), (64000.0, 0.02)),
            aspect=((300.0, 1.25), (5000.0, 1.62), (24000.0, 0.9)),
            spread=steady(0.3),
            taper=steady(0.14),
            wander=steady(0.1),
            lean=steady(0.12),
            grain=steady(0.2),
        ),
        bodies=Bodies(
            rate=((400.0, 0.045), (4000.0, 0.025), (24000.0, 0.0)),
            members=steady(1.8),
            offset=steady(0.72),
            spread=steady(0.85),
            elongation=steady(1.45),
            parallel=steady(0.25),
            grain=steady(0.3),
        ),
        spread=0.3,
        coupling=0.6,
    ),
    {Situation.RANGE: 1.0, Situation.SPREADING_RIDGE: 0.0, Situation.SUBDUCTION_TRENCH: 0.0},
    {
        "relief": ((400.0, 0.05), (1400.0, 0.65), (2600.0, 1.3)),
        "compression": ((0.0, 0.3), (0.6, 1.0), (1.0, 1.3)),
        "extension": ONE,
        "bedding": ((0.0, 1.2), (0.7, 0.5)),
        "cold": ((-28.0, 1.4), (-16.0, 0.8), (-8.0, 0.15), (0.0, 0.0)),
    },
    teachers="Synthetic: nested cirque bowls at short lengths and U-shaped glacial troughs with sharp horn spurs at regional lengths (shape_forms teach); written after the Mont Blanc massif, Southern Alps, and Coast Mountains; fitted with shape_forms fit",
)
# The same high range cut by rivers where the other was cut by ice.
CORDILLERAN = Profile(
    "cordilleran-dissected",
    replace(
        ALPINE.shape,
        roughness=replace(
            ALPINE.shape.roughness,
            amplitude=((200.0, 0.08), (2000.0, 0.11), (20000.0, 0.07), (64000.0, 0.04)),
            cusp=steady(0.42),
            patchiness=steady(0.55),
            grain=steady(1.25),
        ),
        inlets=replace(
            ALPINE.shape.inlets,
            rate=((200.0, 0.1), (2000.0, 0.19), (16000.0, 0.08), (64000.0, 0.02)),
            aspect=((300.0, 1.55), (3500.0, 2.35), (24000.0, 1.05)),
            spread=steady(0.45),
            taper=steady(0.18),
            wander=steady(0.36),
            lean=steady(0.28),
        ),
        capes=replace(
            ALPINE.shape.capes,
            rate=((200.0, 0.06), (2000.0, 0.07), (20000.0, 0.04), (64000.0, 0.01)),
            aspect=((300.0, 1.05), (5000.0, 1.35), (24000.0, 0.85)),
            spread=steady(0.38),
            taper=steady(0.35),
            wander=steady(0.26),
            lean=steady(0.24),
        ),
        bodies=replace(
            ALPINE.shape.bodies,
            rate=((500.0, 0.025), (4000.0, 0.015), (24000.0, 0.0)),
            members=steady(1.6),
            offset=steady(0.8),
            spread=steady(1.0),
            elongation=steady(1.8),
            parallel=steady(0.4),
        ),
    ),
    {Situation.RANGE: 1.0, Situation.SPREADING_RIDGE: 0.0, Situation.SUBDUCTION_TRENCH: 0.0},
    {
        "relief": ((300.0, 0.3), (1200.0, 1.0), (2800.0, 1.1)),
        "compression": ((0.0, 0.25), (0.5, 1.0), (1.0, 1.35)),
        "extension": ((0.0, 1.0), (0.8, 0.45)),
        "bedding": ((0.0, 1.15), (0.65, 0.55)),
        "cold": ((-25.0, 0.15), (-12.0, 0.85), (5.0, 1.2)),
    },
    teachers="Synthetic: branching tapering V-canyons cutting headward between dendritic ridge spurs (shape_forms teach); written after the Andes eastern front, San Gabriel Mountains, and Taiwan Central Range; fitted with shape_forms fit",
)
FAULT_BLOCK = Profile(
    "fault-block-front",
    Character(
        roughness=Roughness(
            amplitude=((200.0, 0.035), (2000.0, 0.045), (20000.0, 0.035)),
            cusp=steady(0.62),
            patchiness=steady(0.28),
            grain=steady(2.4),
            facet=((400.0, 0.78), (16000.0, 0.88)),
            facets=(0.0, 0.55, -0.55),
        ),
        inlets=Motif(
            rate=((200.0, 0.18), (1800.0, 0.22), (16000.0, 0.03)),
            aspect=((300.0, 1.5), (2500.0, 1.85), (20000.0, 0.95)),
            spread=steady(0.24),
            taper=steady(0.22),
            wander=steady(0.04),
        ),
        capes=Motif(
            rate=((200.0, 0.02), (2000.0, 0.025), (20000.0, 0.02)),
            aspect=steady(0.55),
            spread=steady(0.22),
            taper=steady(0.55),
            wander=steady(0.04),
            grain=steady(0.8),
        ),
        bodies=Bodies(
            rate=((500.0, 0.03), (4000.0, 0.025), (32000.0, 0.01)),
            members=steady(1.4),
            offset=steady(0.65),
            spread=steady(0.8),
            elongation=steady(2.6),
            parallel=steady(0.85),
            grain=steady(0.85),
        ),
        spread=0.25,
        coupling=0.55,
    ),
    {Situation.RANGE: 1.0, Situation.SPREADING_RIDGE: 0.0, Situation.SUBDUCTION_TRENCH: 0.0},
    {
        "relief": ((300.0, 0.4), (1200.0, 1.1)),
        "compression": ((0.0, 1.1), (0.7, 0.35)),
        "extension": ((0.0, 0.08), (0.35, 0.75), (0.8, 1.5)),
        "bedding": ONE,
        "cold": ONE,
    },
    teachers="Synthetic: fault-faceted segments stepped en echelon and notched by short wineglass canyons (shape_forms teach); written after the Wasatch Front, Tetons, and Basin-and-Range horsts; fitted with shape_forms fit",
)
FOLD_THRUST = Profile(
    "fold-thrust-belt",
    Character(
        roughness=Roughness(
            amplitude=((200.0, 0.05), (2000.0, 0.08), (20000.0, 0.07), (64000.0, 0.04)),
            cusp=steady(0.2),
            patchiness=steady(0.42),
            grain=steady(2.8),
        ),
        inlets=Motif(
            rate=((300.0, 0.05), (3000.0, 0.08), (16000.0, 0.05), (64000.0, 0.02)),
            aspect=((500.0, 0.95), (6000.0, 1.35), (30000.0, 0.85)),
            spread=steady(0.32),
            taper=steady(0.48),
            wander=steady(0.08),
            lean=steady(0.38),
            grain=steady(0.72),
        ),
        capes=Motif(
            rate=((300.0, 0.11), (3500.0, 0.18), (20000.0, 0.1), (64000.0, 0.03)),
            aspect=((500.0, 1.35), (6000.0, 2.1), (30000.0, 1.1)),
            spread=steady(0.34),
            taper=steady(0.36),
            wander=steady(0.08),
            lean=steady(0.44),
            grain=steady(0.8),
        ),
        bodies=Bodies(
            rate=((500.0, 0.045), (5000.0, 0.05), (24000.0, 0.012), (64000.0, 0.0)),
            members=steady(2.3),
            offset=steady(0.9),
            spread=steady(1.15),
            elongation=steady(3.5),
            parallel=steady(0.9),
            grain=steady(0.82),
        ),
        spread=0.28,
        coupling=0.6,
    ),
    {Situation.RANGE: 1.0, Situation.SPREADING_RIDGE: 0.0, Situation.SUBDUCTION_TRENCH: 0.0},
    {
        "relief": ((250.0, 0.5), (1100.0, 1.1), (2600.0, 0.8)),
        "compression": ((0.0, 0.15), (0.45, 0.95), (1.0, 1.4)),
        "extension": ((0.0, 1.0), (0.7, 0.3)),
        "bedding": ((0.0, 0.05), (0.35, 0.6), (0.75, 1.5)),
        "cold": ONE,
    },
    teachers="Synthetic: plunging strike-aligned anticlinal noses, synclinal coves, water-gap breaches, and detached hogback bars (shape_forms teach); written after the Valley-and-Ridge Appalachians, Jura, and Zagros; fitted with shape_forms fit",
)
WORN = Profile(
    "worn-massif",
    Character(
        roughness=Roughness(
            amplitude=((200.0, 0.035), (2000.0, 0.055), (20000.0, 0.065)),
            cusp=steady(0.08),
            patchiness=steady(0.55),
            grain=ONE,
        ),
        inlets=Motif(
            rate=((200.0, 0.035), (2000.0, 0.05), (20000.0, 0.045)),
            aspect=steady(0.72),
            spread=steady(0.35),
            taper=steady(0.82),
            wander=steady(0.22),
        ),
        capes=Motif(
            rate=((200.0, 0.045), (2000.0, 0.06), (20000.0, 0.055)),
            aspect=steady(0.78),
            spread=steady(0.35),
            taper=steady(0.85),
            wander=steady(0.18),
        ),
        bodies=Bodies(
            rate=((500.0, 0.065), (4000.0, 0.038), (32000.0, 0.008)),
            members=steady(2.4),
            offset=steady(1.05),
            spread=steady(1.45),
            elongation=steady(1.18),
            parallel=steady(0.12),
            grain=ZERO,
        ),
        spread=0.25,
        coupling=0.5,
    ),
    {Situation.RANGE: 1.0, Situation.SPREADING_RIDGE: 0.0, Situation.SUBDUCTION_TRENCH: 0.0},
    {
        "relief": ((150.0, 1.2), (800.0, 0.9), (1800.0, 0.25)),
        "compression": ((0.0, 1.3), (0.5, 0.45), (1.0, 0.1)),
        "extension": ((0.0, 1.2), (0.5, 0.45), (1.0, 0.1)),
        "bedding": ((0.0, 1.2), (0.7, 0.4)),
        "cold": ONE,
    },
    teachers="Synthetic: broad shallow drainage bights, rounded swells, and scattered monadnock outliers (shape_forms teach); written after the Massif Central, Black Forest, and Adirondacks; fitted with shape_forms fit",
)
SPREADING_RIDGE = Profile(
    "spreading-ridge",
    Character(
        roughness=Roughness(
            amplitude=((200.0, 0.05), (2000.0, 0.08), (20000.0, 0.09)),
            cusp=steady(0.35),
            patchiness=steady(0.4),
            grain=steady(2.4),
            facet=((1000.0, 0.7), (32000.0, 0.85)),
            facets=(0.0, 1.5707963267948966),
        ),
        inlets=Motif(
            rate=((500.0, 0.06), (4000.0, 0.1), (20000.0, 0.07), (64000.0, 0.025)),
            aspect=steady(1.05),
            spread=steady(0.35),
            taper=steady(0.7),
            wander=steady(0.05),
            grain=steady(0.2),
        ),
        capes=Motif(
            rate=((500.0, 0.06), (4000.0, 0.09), (20000.0, 0.06), (64000.0, 0.025)),
            aspect=steady(0.95),
            spread=steady(0.35),
            taper=steady(0.8),
            wander=steady(0.05),
            grain=steady(0.45),
        ),
        bodies=Bodies(
            rate=((1000.0, 0.025), (8000.0, 0.02), (32000.0, 0.0)),
            members=steady(2.2),
            offset=steady(0.75),
            spread=steady(1.0),
            elongation=steady(3.4),
            parallel=steady(0.9),
            grain=steady(0.9),
        ),
        spread=0.25,
        coupling=0.55,
    ),
    {Situation.RANGE: 0.0, Situation.SPREADING_RIDGE: 1.5, Situation.SUBDUCTION_TRENCH: 0.0},
    {"relief": ONE, "compression": ONE, "extension": ONE, "bedding": ONE, "cold": ONE},
    teachers="Synthetic: ridge-parallel blocks stepped across orthogonal transform notches with abyssal fault slivers (shape_forms teach); written after the Mid-Atlantic and Reykjanes Ridges; fitted with shape_forms fit",
)
SUBDUCTION_TRENCH = Profile(
    "subduction-trench",
    Character(
        roughness=Roughness(
            amplitude=((200.0, 0.03), (2000.0, 0.04), (20000.0, 0.03)),
            cusp=steady(0.55),
            patchiness=steady(0.35),
            grain=steady(1.6),
        ),
        inlets=Motif(
            rate=((300.0, 0.1), (3000.0, 0.14), (16000.0, 0.08), (48000.0, 0.01)),
            aspect=steady(0.45),
            spread=steady(0.3),
            taper=steady(0.9),
            wander=steady(0.06),
        ),
        capes=Motif(
            rate=((500.0, 0.04), (4000.0, 0.05), (24000.0, 0.02), (48000.0, 0.0)),
            aspect=steady(0.45),
            spread=steady(0.3),
            taper=steady(0.7),
            wander=steady(0.05),
            grain=steady(0.35),
        ),
        bodies=Bodies(
            rate=ZERO,
            members=steady(1.3),
            offset=steady(0.6),
            spread=steady(0.6),
            elongation=steady(3.2),
            parallel=steady(0.9),
            grain=steady(0.9),
        ),
        spread=0.2,
        coupling=0.5,
    ),
    {Situation.RANGE: 0.0, Situation.SPREADING_RIDGE: 0.0, Situation.SUBDUCTION_TRENCH: 1.5},
    {"relief": ONE, "compression": ONE, "extension": ONE, "bedding": ONE, "cold": ONE},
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
RIMS = (
    Profile(
        "canyon-cut",
        Character(
            roughness=Roughness(
                amplitude=((200.0, 0.06), (20000.0, 0.05)),
                cusp=steady(0.4),
                patchiness=steady(0.5),
                grain=ONE,
            ),
            inlets=Motif(
                rate=((300.0, 0.12), (3000.0, 0.18), (30000.0, 0.1)),
                aspect=((300.0, 2.5), (5000.0, 4.0)),
                spread=steady(0.45),
                taper=steady(0.5),
                wander=steady(0.25),
                lean=steady(0.2),
                grain=steady(0.3),
            ),
            capes=Motif(
                rate=((300.0, 0.06), (30000.0, 0.03)),
                aspect=steady(1.8),
                spread=steady(0.4),
                taper=steady(0.3),
                wander=steady(0.2),
                lean=steady(0.2),
                grain=steady(0.2),
            ),
            bodies=Bodies(
                rate=((300.0, 0.03), (5000.0, 0.02), (30000.0, 0.0)),
                members=steady(1.3),
                offset=steady(0.6),
                spread=steady(0.8),
                elongation=steady(1.6),
                parallel=steady(0.2),
                grain=steady(0.3),
            ),
            spread=0.3,
            coupling=0.6,
        ),
        {Situation.PLATEAU: 1.0, Situation.LAVA_PLATEAU: 0.4, Situation.BASIN: 0.2},
        {"relief": ((200.0, 0.2), (800.0, 0.7), (1500.0, 1.0))},
        teachers="Synthetic: canyons cut headward from a straight scarp, branching as they go (shape_forms teach); written after the Colorado Plateau's rims",
    ),
    Profile(
        "mesa-and-butte",
        Character(
            roughness=Roughness(
                amplitude=fitted(0.4199, 0.2314, 0.1263, 0.0929, 0.05, 0.05, 0.05),
                cusp=steady(0.5),
                patchiness=steady(0.6),
                grain=steady(0.5),
            ),
            inlets=Motif(
                rate=fitted(0.1227, 0.065, 0.0338, 0.0241, 0.027, 0.027, 0.027),
                aspect=steady(1.3),
                spread=steady(0.4),
                taper=steady(0.8),
                wander=steady(0.15),
                lean=steady(0.1),
                grain=steady(0.2),
            ),
            capes=Motif(
                rate=fitted(0.0429, 0.0375, 0.0321, 0.0294, 0.06, 0.06, 0.06),
                aspect=steady(1.4),
                spread=steady(0.4),
                taper=steady(0.7),
                wander=steady(0.15),
                lean=steady(0.1),
                grain=steady(0.2),
            ),
            bodies=Bodies(
                rate=fitted(0.2429, 0.0729, 0.0161, 0.0059, 0.0066, 0.0489, 0.1328),
                members=steady(2.0),
                offset=steady(1.2),
                spread=steady(1.5),
                elongation=steady(1.3),
                parallel=steady(0.3),
                grain=steady(0.2),
            ),
            spread=0.35,
            coupling=0.5,
        ),
        {Situation.PLATEAU: 0.8, Situation.LAVA_PLATEAU: 0.3, Situation.BASIN: 0.0},
        {"relief": ((200.0, 0.5), (800.0, 1.0), (2000.0, 0.6))},
        teachers="Synthetic: a scarp retreated by unequal amounts, leaving the remnants it passed (shape_forms teach); written after Monument Valley and the Tuwaiq escarpment",
    ),
    Profile(
        "lobate-flow-front",
        Character(
            roughness=Roughness(
                amplitude=fitted(0.052, 0.0857, 0.1413, 0.1815, 0.0668, 0.0668, 0.0668),
                patchiness=steady(0.4),
                grain=ONE,
            ),
            inlets=Motif(
                rate=fitted(0.0764, 0.0905, 0.1064, 0.1151, 0.03, 0.03, 0.03),
                aspect=steady(1.2),
                spread=steady(0.3),
                taper=steady(0.4),
                wander=steady(0.1),
            ),
            capes=Motif(
                rate=fitted(0.0948, 0.1084, 0.0932, 0.0797, 0.15, 0.15, 0.15),
                aspect=steady(0.9),
                spread=steady(0.35),
                taper=steady(1.4),
                wander=steady(0.3),
                lean=steady(0.2),
            ),
            bodies=Bodies(
                rate=fitted(0.003, 0.0011, 0.0004, 0.0002, 0.02, 0.02, 0.02),
                members=ONE,
                offset=steady(0.5),
                spread=steady(0.5),
                elongation=steady(1.2),
                parallel=ZERO,
                grain=ZERO,
            ),
            spread=0.25,
            coupling=0.6,
        ),
        {Situation.PLATEAU: 0.0, Situation.LAVA_PLATEAU: 1.5, Situation.BASIN: 0.0},
        {"relief": ONE},
        teachers="Synthetic: a front of flow lobes, each a run of overlapping discs swelling to its tip (shape_forms teach); written after the edges of the Columbia River and Deccan basalts",
    ),
    Profile(
        "sag-rim",
        Character(
            roughness=Roughness(
                amplitude=((200.0, 0.04), (20000.0, 0.04)),
                cusp=steady(0.2),
                patchiness=steady(0.5),
                grain=steady(0.5),
            ),
            inlets=Motif(
                rate=((300.0, 0.03), (30000.0, 0.04)),
                aspect=steady(0.7),
                spread=steady(0.4),
                taper=steady(0.6),
                wander=steady(0.1),
            ),
            capes=Motif(
                rate=((300.0, 0.08), (3000.0, 0.1), (30000.0, 0.05)),
                aspect=steady(2.5),
                spread=steady(0.5),
                taper=steady(0.4),
                wander=steady(0.35),
                lean=steady(0.2),
            ),
            bodies=WHOLE,
            spread=0.25,
            coupling=0.5,
        ),
        {Situation.PLATEAU: 0.3, Situation.LAVA_PLATEAU: 0.2, Situation.BASIN: 1.0},
        {"relief": ONE},
        teachers="Synthetic: a smooth rim crossed by valleys reaching out from the basin (shape_forms teach); written after the Paris and Michigan basins",
    ),
)


@dataclass(frozen=True)
class Skirt(Profile):
    """The foot of a volcano. Its outline can show how the volcano erupted or failed."""

    build: Build | None = None
    collapse: Collapse | None = None

    def explain(self, build: Build, collapse: Collapse) -> tuple[Build, Collapse]:
        """What stands above this foot. A summit which has already failed keeps its failure."""
        failed = self.collapse if self.collapse and collapse == INTACT else collapse
        return self.build or build, failed


EDIFICES = (
    Skirt(
        "lobate-shield",
        Character(
            roughness=Roughness(
                amplitude=(
                    (125.0, 0.1486),
                    *fitted(0.1486, 0.1486, 0.1486, 0.1486, 0.0323, 0.0415, 0.047),
                ),
                patchiness=steady(0.4),
                grain=ONE,
            ),
            inlets=Motif(
                rate=(
                    (125.0, 0.8879),
                    *fitted(0.3176, 0.1078, 0.0363, 0.021, 0.0971, 0.0459, 0.0315),
                ),
                aspect=steady(1.2),
                spread=steady(0.3),
                taper=steady(0.3),
                wander=steady(0.2),
            ),
            capes=Motif(
                rate=(
                    (125.0, 0.1902),
                    *fitted(0.1218, 0.0844, 0.044, 0.0293, 0.1111, 0.0409, 0.0248),
                ),
                aspect=((300.0, 1.6), (5000.0, 2.4)),
                spread=steady(0.5),
                taper=steady(0.9),
                wander=steady(0.4),
                lean=steady(0.15),
            ),
            bodies=WHOLE,
            spread=0.3,
            coupling=0.6,
        ),
        {
            Situation.SHIELD: 1.5,
            Situation.STRATOCONE: 0.3,
            Situation.CALDERA: 0.4,
            Situation.SCORIA_CONE: 0.3,
            Situation.PIT: 0.0,
        },
        {"elongation": ((1.0, 1.0), (2.5, 0.6)), "age": ((10000.0, 1.0), (1000000.0, 0.4))},
        teachers="Synthetic: flows spilling from the margin as runs of discs that wander and fork near their tips, broad fields at the broadest lengths and single lobes at the finest (shape_forms teach); written after the flow fields of Mauna Loa, Kilauea and Piton de la Fournaise and the Icelandic lava shields; rates and roughness fitted to it",
    ),
    Skirt(
        "gullied-cone",
        Character(
            roughness=Roughness(
                amplitude=((200.0, 0.12), (20000.0, 0.08)),
                cusp=steady(0.2),
                patchiness=steady(0.4),
                grain=ONE,
            ),
            inlets=Motif(
                rate=((200.0, 0.04), (2000.0, 0.15), (20000.0, 0.05)),
                aspect=((200.0, 1.5), (2000.0, 2.5), (10000.0, 1.0)),
                spread=steady(0.4),
                taper=steady(0.25),
                wander=steady(0.25),
            ),
            capes=Motif(
                rate=((300.0, 0.08), (30000.0, 0.06)),
                aspect=steady(0.6),
                spread=steady(0.3),
                taper=steady(1.0),
                wander=steady(0.1),
            ),
            bodies=Bodies(
                rate=((300.0, 0.03), (3000.0, 0.02), (30000.0, 0.0)),
                members=steady(3.0),
                offset=steady(1.0),
                spread=steady(1.5),
                elongation=steady(1.4),
                parallel=steady(0.2),
                grain=ZERO,
            ),
            spread=0.3,
            coupling=0.5,
        ),
        {
            Situation.SHIELD: 0.4,
            Situation.STRATOCONE: 1.2,
            Situation.CALDERA: 0.8,
            Situation.SCORIA_CONE: 0.3,
            Situation.PIT: 0.0,
        },
        {
            "elongation": ((1.0, 1.0), (2.5, 0.5)),
            "age": ((1000.0, 0.6), (100000.0, 1.0), (1000000.0, 1.6)),
        },
        teachers="Synthetic: straight narrowing gullies cut back into the cone at every length, a lahar fan spread from the mouth of some, and one sector collapse with a hummock field beyond it at the broadest length (shape_forms teach); written after Taranaki's ring plain, Mayon, Fuji and Mount St Helens; figures written, as a fit to it spread its hummocks into a halo of islets",
    ),
    Skirt(
        "collapse-scalloped",
        Character(
            roughness=Roughness(
                amplitude=((200.0, 0.02), (20000.0, 0.02)),
                cusp=steady(0.6),
                patchiness=steady(0.3),
                grain=ONE,
            ),
            inlets=Motif(
                rate=((300.0, 0.25), (3000.0, 0.3), (30000.0, 0.2)),
                aspect=steady(0.5),
                spread=steady(0.3),
                taper=steady(1.0),
                wander=steady(0.05),
            ),
            capes=Motif(
                rate=((300.0, 0.02), (30000.0, 0.02)),
                aspect=steady(0.8),
                spread=steady(0.3),
                taper=steady(0.8),
                wander=steady(0.1),
            ),
            bodies=Bodies(
                rate=((300.0, 0.05), (3000.0, 0.04), (30000.0, 0.01)),
                members=steady(1.5),
                offset=steady(0.6),
                spread=steady(0.6),
                elongation=steady(2.5),
                parallel=steady(0.9),
                grain=ZERO,
            ),
            spread=0.25,
            coupling=0.5,
        ),
        {
            Situation.SHIELD: 0.15,
            Situation.STRATOCONE: 0.15,
            Situation.CALDERA: 0.4,
            Situation.SCORIA_CONE: 0.0,
            Situation.PIT: 1.5,
        },
        {"elongation": ONE, "age": ONE},
        teachers="Synthetic: arcs bitten from the wall, contiguous at the broadest lengths and fewer at the finest, with slump blocks set down inside some (shape_forms teach); written after Kilauea's caldera and pit craters, Crater Lake, Aso and the giant landslide embayments of El Hierro; figures written, as its shallow arcs do not read as inlets",
        collapse=SECTOR_BREACH,
    ),
    Skirt(
        "fissure-row",
        Character(
            roughness=Roughness(
                amplitude=((200.0, 0.03), (20000.0, 0.03)),
                cusp=steady(0.3),
                patchiness=steady(0.5),
                grain=steady(3.0),
            ),
            inlets=Motif(
                rate=((300.0, 0.06), (30000.0, 0.04)),
                aspect=steady(0.8),
                spread=steady(0.3),
                taper=steady(0.5),
                wander=steady(0.1),
            ),
            capes=Motif(
                rate=((300.0, 0.15), (3000.0, 0.2), (30000.0, 0.1)),
                aspect=steady(0.7),
                spread=steady(0.4),
                taper=steady(1.0),
                wander=steady(0.2),
            ),
            bodies=Bodies(
                rate=((300.0, 0.08), (3000.0, 0.06), (30000.0, 0.02)),
                members=steady(3.0),
                offset=steady(0.8),
                spread=steady(1.5),
                elongation=steady(2.5),
                parallel=steady(0.9),
                grain=steady(0.9),
            ),
            spread=0.3,
            coupling=0.5,
        ),
        {
            Situation.SHIELD: 0.5,
            Situation.STRATOCONE: 0.3,
            Situation.CALDERA: 0.2,
            Situation.SCORIA_CONE: 0.6,
            Situation.PIT: 0.2,
        },
        {"elongation": ((1.0, 0.0), (1.25, 0.5), (2.0, 2.0), (3.0, 3.0)), "age": ONE},
        teachers="Synthetic: a margin along the fissure beaded by overlapping rampart discs, short flows spilled across it, and en-echelon segments set beside it along the trend (shape_forms teach); written after Laki, Eldgjá and the Krafla fissure swarm; figures written, as a fit to it ran the finest roughness away",
        build=FISSURE,
    ),
    Skirt(
        "scoria-cone",
        Character(
            roughness=Roughness(
                amplitude=((200.0, 0.015), (20000.0, 0.015)),
                patchiness=steady(0.3),
                grain=ONE,
            ),
            inlets=Motif(
                rate=steady(0.01),
                aspect=steady(0.6),
                spread=steady(0.3),
                taper=steady(0.6),
                wander=steady(0.1),
            ),
            capes=Motif(
                rate=((200.0, 0.02), (2000.0, 0.08), (20000.0, 0.1)),
                aspect=steady(3.5),
                spread=steady(0.5),
                taper=steady(0.9),
                wander=steady(0.4),
                lean=steady(0.2),
            ),
            bodies=WHOLE,
            spread=0.3,
            coupling=0.5,
        ),
        {
            Situation.SHIELD: 0.0,
            Situation.STRATOCONE: 0.1,
            Situation.CALDERA: 0.0,
            Situation.SCORIA_CONE: 1.5,
            Situation.PIT: 0.0,
        },
        {"elongation": ((1.0, 1.0), (2.0, 0.4)), "age": ((10000.0, 1.0), (1000000.0, 0.5))},
        teachers="Synthetic: a smooth margin with a long flow tongue at the broadest lengths and a few lobes on its front at the finer (shape_forms teach); written after Parícutin, Sunset Crater and the cones of the Chaîne des Puys; figures written, as a fit to it notched the foot more than a gullied cone's",
    ),
)
COMPLEX_DIAMETER_M = 4800


@dataclass(frozen=True)
class Crater(Profile):
    depth_scale: float
    mature_form: CraterForm | None

    def cavity(self, diameter: float) -> CraterForm:
        if self.mature_form is None or diameter < COMPLEX_DIAMETER_M:
            return SIMPLE_BOWL
        return self.mature_form


CRATERS = (
    Crater(
        "fresh-ejecta",
        Character(
            roughness=Roughness(
                amplitude=((125.0, 0.07), (2000.0, 0.08), (24000.0, 0.04)),
                cusp=steady(0.35),
                patchiness=steady(0.35),
                grain=ONE,
            ),
            inlets=Motif(
                rate=((125.0, 0.03), (1500.0, 0.04), (12000.0, 0.02), (32000.0, 0.0)),
                aspect=steady(0.55),
                spread=steady(0.28),
                taper=steady(0.5),
                wander=steady(0.12),
            ),
            capes=Motif(
                rate=((125.0, 0.16), (1500.0, 0.22), (12000.0, 0.08), (32000.0, 0.02)),
                aspect=((200.0, 1.15), (3000.0, 1.45), (20000.0, 0.75)),
                spread=steady(0.44),
                taper=steady(0.9),
                wander=steady(0.26),
                lean=steady(0.16),
            ),
            bodies=Bodies(
                rate=((200.0, 0.07), (2000.0, 0.045), (16000.0, 0.008), (32000.0, 0.0)),
                members=steady(2.8),
                offset=steady(1.05),
                spread=steady(1.55),
                elongation=steady(1.12),
                parallel=ZERO,
                grain=ZERO,
            ),
            spread=0.25,
            coupling=0.55,
        ),
        {Situation.DRY: 1.0, Situation.WET: 0.7},
        {
            "diameter": ((500.0, 1.3), (8000.0, 1.0), (40000.0, 0.65)),
            "preservation": ((0.0, 0.0), (0.45, 0.15), (0.75, 1.1), (1.0, 1.6)),
        },
        teachers="Synthetic: radial ejecta-flow tongueslobed at their fronts and small secondary-impact discs beyond the apron (shape_forms teach); written after Barringer (Meteor Crater), Lonar, and fresh simple-to-transitional craters; fitted with shape_forms fit",
        depth_scale=1.05,
        mature_form=None,
    ),
    Crater(
        "terraced-complex",
        Character(
            roughness=Roughness(
                amplitude=((125.0, 0.04), (2000.0, 0.05), (24000.0, 0.03)),
                cusp=steady(0.78),
                patchiness=steady(0.35),
                grain=ONE,
            ),
            inlets=Motif(
                rate=((150.0, 0.22), (2000.0, 0.24), (8000.0, 0.06), (14000.0, 0.0)),
                aspect=steady(0.36),
                spread=steady(0.26),
                taper=steady(0.92),
                wander=steady(0.05),
            ),
            capes=Motif(
                rate=((200.0, 0.025), (2500.0, 0.03), (20000.0, 0.01), (32000.0, 0.0)),
                aspect=steady(0.4),
                spread=steady(0.25),
                taper=steady(0.75),
                wander=steady(0.06),
            ),
            bodies=Bodies(
                rate=((250.0, 0.03), (3000.0, 0.02), (20000.0, 0.0)),
                members=steady(1.6),
                offset=steady(0.65),
                spread=steady(0.8),
                elongation=steady(2.2),
                parallel=steady(0.85),
                grain=ZERO,
            ),
            spread=0.25,
            coupling=0.5,
        ),
        {Situation.DRY: 1.0, Situation.WET: 1.0},
        {
            "diameter": ((2500.0, 0.0), (6500.0, 0.55), (18000.0, 1.3), (80000.0, 1.5)),
            "preservation": ((0.0, 0.02), (0.25, 0.2), (0.55, 1.05), (0.8, 1.3), (1.0, 0.85)),
        },
        teachers="Synthetic: arcuate listric slump scallops, radial rim gullies, and concentric terrace blocks (shape_forms teach); written after Bosumtwi, Ries, and Clearwater Lakes; fitted with shape_forms fit",
        depth_scale=0.92,
        mature_form=TERRACED,
    ),
    Crater(
        "peak-ring-basin",
        Character(
            roughness=Roughness(
                amplitude=((125.0, 0.05), (2000.0, 0.06), (24000.0, 0.04)),
                cusp=steady(0.72),
                patchiness=steady(0.42),
                grain=ONE,
            ),
            inlets=Motif(
                rate=((200.0, 0.18), (2500.0, 0.22), (12000.0, 0.08), (32000.0, 0.01)),
                aspect=steady(0.42),
                spread=steady(0.3),
                taper=steady(0.88),
                wander=steady(0.08),
            ),
            capes=Motif(
                rate=((200.0, 0.03), (2500.0, 0.04), (20000.0, 0.015), (36000.0, 0.0)),
                aspect=steady(0.48),
                spread=steady(0.28),
                taper=steady(0.72),
                wander=steady(0.08),
            ),
            bodies=Bodies(
                rate=((300.0, 0.04), (4000.0, 0.025), (28000.0, 0.006), (48000.0, 0.0)),
                members=steady(2.0),
                offset=steady(0.75),
                spread=steady(1.05),
                elongation=steady(2.3),
                parallel=steady(0.88),
                grain=ZERO,
            ),
            spread=0.28,
            coupling=0.52,
        ),
        {Situation.DRY: 1.0, Situation.WET: 1.0},
        {
            "diameter": ((16000.0, 0.0), (26000.0, 0.75), (48000.0, 1.65), (120000.0, 1.9)),
            "preservation": ((0.0, 0.08), (0.28, 0.45), (0.6, 1.25), (0.88, 1.2), (1.0, 0.9)),
        },
        teachers="Synthetic: terraced outer basin rim enclosing an inner broken peak-ring collar (Chicxulub, Schrödinger, Manicouagan)",
        depth_scale=0.86,
        mature_form=PEAK_RING,
    ),
    Crater(
        "eroded-astrobleme",
        Character(
            roughness=Roughness(
                amplitude=((125.0, 0.09), (2000.0, 0.11), (24000.0, 0.07)),
                cusp=steady(0.42),
                patchiness=steady(0.65),
                grain=ONE,
            ),
            inlets=Motif(
                rate=((200.0, 0.08), (2500.0, 0.14), (12000.0, 0.1), (32000.0, 0.03)),
                aspect=((300.0, 1.1), (4000.0, 1.45), (24000.0, 0.85)),
                spread=steady(0.45),
                taper=steady(0.65),
                wander=steady(0.28),
                lean=steady(0.2),
            ),
            capes=Motif(
                rate=((200.0, 0.06), (2500.0, 0.08), (20000.0, 0.03)),
                aspect=steady(0.85),
                spread=steady(0.4),
                taper=steady(0.5),
                wander=steady(0.2),
            ),
            bodies=Bodies(
                rate=((300.0, 0.07), (4000.0, 0.045), (24000.0, 0.015), (48000.0, 0.0)),
                members=steady(2.4),
                offset=steady(0.85),
                spread=steady(1.3),
                elongation=steady(2.4),
                parallel=steady(0.75),
                grain=ZERO,
            ),
            spread=0.35,
            coupling=0.55,
        ),
        {Situation.DRY: 1.0, Situation.WET: 0.85},
        {
            "diameter": ((1000.0, 0.4), (8000.0, 1.0), (60000.0, 1.4)),
            "preservation": ((0.0, 1.6), (0.35, 1.15), (0.65, 0.15), (0.85, 0.0)),
        },
        teachers="Synthetic: drainage breaches cutting deep across the margin and leaving arcuate ring-remnant hills standing apart (shape_forms teach); written after Manicouagan, Vredefort, and Gosses Bluff; fitted with shape_forms fit",
        depth_scale=0.56,
        mature_form=TERRACED,
    ),
)

GROUPS = {"mountain": MOUNTAINS, "rim": RIMS, "edifice": EDIFICES, "crater": CRATERS}
BY_KEY = {f"{group}/{item.key}": item for group, items in GROUPS.items() for item in items}
