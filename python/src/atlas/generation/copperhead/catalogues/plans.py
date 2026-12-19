"""Continental assemblies. Ranges describe a block in units of its half-width."""

from dataclasses import dataclass

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.shapes import Curve

from .selection import Entry, ramp, unit


@dataclass(frozen=True)
class Ground:
    key: int
    share: float
    fragmentation: float
    poleward: float


@dataclass(frozen=True)
class Blocks:
    """The masses of a continent, and the necks which suture them along a spine."""

    count: XY
    secondary_share: XY
    apart: XY
    spine: XY
    neck_share: XY

    @property
    def held(self) -> float:
        """Share of arm length kept. Compact blocks leave less ground to cut arms short."""
        return 0.68 if self.apart[1] < 1 else 0.88


@dataclass(frozen=True)
class Arms:
    """Peninsulas, which taper from their root to their tip."""

    count: XY
    length: XY
    root: XY
    tip_share: XY
    bend_share: float

    @property
    def most(self) -> int:
        return min(8, 2 * round(self.count[1]))


@dataclass(frozen=True)
class Outline:
    wavelength_m: XY
    amplitude: float


@dataclass(frozen=True)
class Assembly:
    blocks: Blocks
    arms: Arms
    outline: Outline

    def to_packed(self) -> tuple[tuple[XY, ...], tuple[float, float, float], int]:
        blocks, arms, outline = self.blocks, self.arms, self.outline
        return (
            (
                blocks.count,
                blocks.secondary_share,
                blocks.apart,
                blocks.spine,
                arms.count,
                arms.length,
                arms.root,
                arms.tip_share,
                blocks.neck_share,
                outline.wavelength_m,
            ),
            (arms.bend_share, outline.amplitude, blocks.held),
            arms.most,
        )


@dataclass(frozen=True)
class Plan(Entry):
    shape: Assembly
    area_share: Curve
    fragmentation: Curve
    poleward_share: Curve

    def weight(self, g: Ground) -> float:
        return (
            ramp(self.area_share, unit(g.share))
            * ramp(self.fragmentation, unit(g.fragmentation))
            * ramp(self.poleward_share, unit(g.poleward))
        )


PLANS: tuple[Plan, ...] = (
    Plan(
        key="compact-craton",
        name="Compact craton",
        about="A broad, cohesive shield mass of one or two tightly sutured blocks with broad lobes and gentle regional bights rather than long peninsulas.",
        shape=Assembly(
            Blocks(
                count=(1.0, 2.0),
                secondary_share=(0.35, 0.75),
                apart=(0.45, 0.85),
                spine=(0.15, 0.65),
                neck_share=(0.12, 0.22),
            ),
            Arms(
                count=(0.0, 2.0),
                length=(0.6, 1.3),
                root=(0.28, 0.45),
                tip_share=(0.45, 0.75),
                bend_share=0.18,
            ),
            Outline((220000.0, 420000.0), 0.55),
        ),
        area_share=((0.05, 0.6), (0.25, 1.1), (0.65, 0.9)),
        fragmentation=((0.0, 1.6), (0.4, 0.9), (0.85, 0.25)),
        poleward_share=((0.0, 0.85), (0.55, 1.1), (0.85, 1.35)),
    ),
    Plan(
        key="peninsular-sea",
        name="Peninsular and inland-sea mass",
        about="Several sutured blocks enclosing marginal gulfs and radiating long, tapering peninsulas that hook around coastal seas.",
        shape=Assembly(
            Blocks(
                count=(2.0, 4.0),
                secondary_share=(0.28, 0.85),
                apart=(0.7, 1.25),
                spine=(0.45, 1.15),
                neck_share=(0.07, 0.16),
            ),
            Arms(
                count=(2.0, 5.0),
                length=(1.4, 3.2),
                root=(0.18, 0.34),
                tip_share=(0.18, 0.48),
                bend_share=0.38,
            ),
            Outline((130000.0, 260000.0), 0.82),
        ),
        area_share=((0.08, 0.35), (0.28, 1.15), (0.65, 1.45)),
        fragmentation=((0.0, 0.5), (0.4, 1.2), (0.85, 1.1)),
        poleward_share=((0.0, 1.0), (0.6, 1.05), (0.9, 0.7)),
    ),
    Plan(
        key="cordilleran-ribbon",
        name="Cordilleran ribbon",
        about="An elongated landmass built along a sweeping axial spine, curving gently with only modest side promontories.",
        shape=Assembly(
            Blocks(
                count=(1.0, 2.0),
                secondary_share=(0.25, 0.65),
                apart=(0.75, 1.15),
                spine=(1.75, 3.1),
                neck_share=(0.08, 0.16),
            ),
            Arms(
                count=(0.0, 2.0),
                length=(0.8, 1.8),
                root=(0.16, 0.3),
                tip_share=(0.2, 0.5),
                bend_share=0.42,
            ),
            Outline((160000.0, 320000.0), 0.62),
        ),
        area_share=((0.04, 1.25), (0.22, 1.05), (0.55, 0.5)),
        fragmentation=((0.0, 0.8), (0.45, 1.1), (0.9, 0.85)),
        poleward_share=((0.0, 1.05), (0.5, 1.0), (0.9, 0.75)),
    ),
    Plan(
        key="isthmus-linked",
        name="Isthmus-linked twin blocks",
        about="Two or three substantial continental masses held apart across an ocean bight and joined by a narrow wandering land bridge.",
        shape=Assembly(
            Blocks(
                count=(2.0, 3.0),
                secondary_share=(0.5, 0.95),
                apart=(1.3, 2.0),
                spine=(0.35, 1.15),
                neck_share=(0.04, 0.11),
            ),
            Arms(
                count=(1.0, 3.0),
                length=(0.9, 2.2),
                root=(0.18, 0.35),
                tip_share=(0.25, 0.55),
                bend_share=0.28,
            ),
            Outline((150000.0, 300000.0), 0.68),
        ),
        area_share=((0.06, 0.2), (0.25, 0.95), (0.55, 1.4)),
        fragmentation=((0.0, 0.45), (0.38, 1.15), (0.85, 0.8)),
        poleward_share=((0.0, 1.1), (0.55, 0.95), (0.9, 0.55)),
    ),
    Plan(
        key="rifted-archipelago",
        name="Rifted subcontinental cluster",
        about="A broken assembly of several smaller blocks, thin necks and branching ribbons predisposed to rifting and marginal-sea breakup.",
        shape=Assembly(
            Blocks(
                count=(3.0, 5.0),
                secondary_share=(0.22, 0.75),
                apart=(1.08, 1.85),
                spine=(0.7, 1.7),
                neck_share=(0.04, 0.1),
            ),
            Arms(
                count=(2.0, 4.0),
                length=(1.2, 2.9),
                root=(0.14, 0.28),
                tip_share=(0.18, 0.45),
                bend_share=0.4,
            ),
            Outline((110000.0, 220000.0), 0.88),
        ),
        area_share=((0.03, 1.4), (0.22, 1.05), (0.55, 0.45)),
        fragmentation=((0.0, 0.1), (0.35, 0.65), (0.75, 1.55), (1.0, 1.85)),
        poleward_share=((0.0, 1.0), (0.6, 1.0), (0.9, 0.85)),
    ),
)
