"""Layouts of continents. Lengths and distances are in half-widths of a block."""

from dataclasses import dataclass

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.shapes import Span

from .preferences import Breakup, LandSize, Latitude
from .selection import Entry


@dataclass(frozen=True)
class Ground:
    """What is known of a continent before it has a shape."""

    share: float
    """Share of the world's land which the continent holds."""
    fragmentation: float
    """How far the world's land has come apart, from 0 to 1."""
    poleward: float
    """Distance of its core from the equator, as a share of the way to the pole."""


TYPICAL = Ground(share=0.25, fragmentation=0.36, poleward=0.35)


LESSER = Span(0.28, 0.75)


@dataclass(frozen=True, kw_only=True)
class Blocks:
    """The masses of a continent, set along a spine and joined by necks of land."""

    count: Span
    apart: Span
    """Distance between the centres of neighbouring blocks."""
    spine: Span
    """Length of the axis along which each block is drawn out."""
    secondary_share: Span = LESSER
    """Size of every block after the first, as a share of it."""

    @property
    def neck_share(self) -> Span:
        """Breadth of the land between blocks, which thins as they are drawn apart."""
        return Span(0.1 / self.apart.most, 0.1 / self.apart.least)

    @property
    def held(self) -> float:
        """Share of arm length kept. Compact blocks leave less ground to cut arms short."""
        return 0.68 if self.apart.most < 1 else 0.88


@dataclass(frozen=True, kw_only=True)
class Reaching:
    """A kind of land which reaches out to sea: its breadth at the root, how much of that is
    left at the tip, and how far it hooks."""

    root: Span
    tip_share: Span
    bend_share: float
    """How far it bends, as a share of the first block's half-width."""


LOBE = Reaching(root=Span(0.28, 0.45), tip_share=Span(0.45, 0.75), bend_share=0.18)
PENINSULA = Reaching(root=Span(0.16, 0.32), tip_share=Span(0.2, 0.5), bend_share=0.37)


@dataclass(frozen=True)
class Arms:
    """How many of one kind of land reach out from each block, and how far."""

    kind: Reaching
    count: Span
    length: Span

    @property
    def most(self) -> int:
        return min(8, 2 * round(self.count.most))


@dataclass(frozen=True)
class Assembly:
    """The shape of a continent: its blocks, the land reaching out from them and its bights."""

    blocks: Blocks
    arms: Arms
    bight_m: float
    """Breadth of the narrowest bights along the coast. The widest are twice this."""

    @property
    def indentation(self) -> float:
        """How deeply bights cut the coast. Narrow bights cut deeper for their breadth."""
        return 100000.0 / self.bight_m

    def to_packed(self) -> tuple[tuple[XY, ...], tuple[float, float, float], int]:
        blocks, arms, kind = self.blocks, self.arms, self.arms.kind
        return (
            (
                blocks.count.ends,
                blocks.secondary_share.ends,
                blocks.apart.ends,
                blocks.spine.ends,
                arms.count.ends,
                arms.length.ends,
                kind.root.ends,
                kind.tip_share.ends,
                blocks.neck_share.ends,
                (self.bight_m, 2.0 * self.bight_m),
            ),
            (kind.bend_share, self.indentation, blocks.held),
            arms.most,
        )


@dataclass(frozen=True)
class Plan(Entry):
    shape: Assembly
    """How the continent is put together."""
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
            Blocks(count=Span(1, 2), apart=Span(0.45, 0.85), spine=Span(0.15, 0.65)),
            Arms(LOBE, count=Span(0, 2), length=Span(0.6, 1.3)),
            bight_m=215000.0,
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
            Blocks(count=Span(2, 4), apart=Span(0.7, 1.25), spine=Span(0.45, 1.15)),
            Arms(PENINSULA, count=Span(2, 5), length=Span(1.4, 3.2)),
            bight_m=130000.0,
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
            Blocks(count=Span(1, 2), apart=Span(0.75, 1.15), spine=Span(1.75, 3.1)),
            Arms(PENINSULA, count=Span(0, 2), length=Span(0.8, 1.8)),
            bight_m=160000.0,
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
                count=Span(2, 3),
                apart=Span(1.3, 2.0),
                spine=Span(0.35, 1.15),
                secondary_share=Span(0.5, 0.95),
            ),
            Arms(PENINSULA, count=Span(1, 3), length=Span(0.9, 2.2)),
            bight_m=150000.0,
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
            Blocks(count=Span(3, 5), apart=Span(1.08, 1.85), spine=Span(0.7, 1.7)),
            Arms(PENINSULA, count=Span(2, 4), length=Span(1.2, 2.9)),
            bight_m=110000.0,
        ),
        size=LandSize(small=1.4, middling=1.05, large=0.45),
        breakup=Breakup(whole=0.1, broken=0.76, shattered=1.67),
        latitude=Latitude(tropical=1.0, temperate=1.0, polar=0.85),
    ),
)
