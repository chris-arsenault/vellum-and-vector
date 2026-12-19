"""Continental assemblies. Ranges describe a block in units of its half-width."""

from dataclasses import dataclass

from atlas.generation.copperhead.arrays import XY

from .preferences import Breakup, LandSize, Latitude
from .selection import Entry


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
    size: LandSize
    breakup: Breakup
    latitude: Latitude

    def weight(self, g: Ground) -> float:
        return (
            self.size.value_at(g.share)
            * self.breakup.value_at(g.fragmentation)
            * self.latitude.value_at(g.poleward)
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
        size=LandSize(small=0.6, middling=1.1, large=0.9),
        breakup=Breakup(whole=1.6, broken=0.9, shattered=0.25),
        latitude=Latitude(tropical=0.85, temperate=1.1, polar=1.35),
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
        size=LandSize(small=0.35, middling=1.15, large=1.45),
        breakup=Breakup(whole=0.5, broken=1.2, shattered=1.1),
        latitude=Latitude(tropical=1.0, temperate=1.05, polar=0.7),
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
        size=LandSize(small=1.25, middling=1.05, large=0.5),
        breakup=Breakup(whole=0.8, broken=1.1, shattered=0.85),
        latitude=Latitude(tropical=1.05, temperate=1.0, polar=0.75),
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
        size=LandSize(small=0.2, middling=0.95, large=1.4),
        breakup=Breakup(whole=0.45, broken=1.15, shattered=0.8),
        latitude=Latitude(tropical=1.1, temperate=0.95, polar=0.55),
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
        size=LandSize(small=1.4, middling=1.05, large=0.45),
        breakup=Breakup(whole=0.1, broken=0.76, shattered=1.67),
        latitude=Latitude(tropical=1.0, temperate=1.0, polar=0.85),
    ),
)
