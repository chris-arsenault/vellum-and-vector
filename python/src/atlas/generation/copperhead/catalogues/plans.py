"""Continental assemblies. Ranges describe a block in units of its half-width."""

from dataclasses import dataclass

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.shapes import Curve

from .selection import Entry, ramp, unit


@dataclass(frozen=True)
class Ground:
    share: float
    fragmentation: float
    poleward: float


@dataclass(frozen=True)
class Assembly:
    blocks: XY
    secondary_share: XY
    apart: XY
    spine: XY
    arms: XY
    arm_length: XY
    arm_root: XY
    arm_tip_share: XY
    neck_share: XY
    bend_share: float
    form_wavelength_m: XY
    form_amplitude: float

    def to_packed(self) -> tuple[tuple[XY, ...], tuple[float, float, float], int]:
        # Compact assemblies need less compensation for arms cut short by occupied ground.
        held = 0.68 if self.apart[1] < 1 else 0.88
        return (
            (
                self.blocks,
                self.secondary_share,
                self.apart,
                self.spine,
                self.arms,
                self.arm_length,
                self.arm_root,
                self.arm_tip_share,
                self.neck_share,
                self.form_wavelength_m,
            ),
            (self.bend_share, self.form_amplitude, held),
            min(8, 2 * round(self.arms[1])),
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
            apart=(0.45, 0.85),
            arm_length=(0.6, 1.3),
            arm_root=(0.28, 0.45),
            arm_tip_share=(0.45, 0.75),
            arms=(0.0, 2.0),
            bend_share=0.18,
            blocks=(1.0, 2.0),
            form_amplitude=0.55,
            form_wavelength_m=(220000.0, 420000.0),
            neck_share=(0.12, 0.22),
            secondary_share=(0.35, 0.75),
            spine=(0.15, 0.65),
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
            apart=(0.7, 1.25),
            arm_length=(1.4, 3.2),
            arm_root=(0.18, 0.34),
            arm_tip_share=(0.18, 0.48),
            arms=(2.0, 5.0),
            bend_share=0.38,
            blocks=(2.0, 4.0),
            form_amplitude=0.82,
            form_wavelength_m=(130000.0, 260000.0),
            neck_share=(0.07, 0.16),
            secondary_share=(0.28, 0.85),
            spine=(0.45, 1.15),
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
            apart=(0.75, 1.15),
            arm_length=(0.8, 1.8),
            arm_root=(0.16, 0.3),
            arm_tip_share=(0.2, 0.5),
            arms=(0.0, 2.0),
            bend_share=0.42,
            blocks=(1.0, 2.0),
            form_amplitude=0.62,
            form_wavelength_m=(160000.0, 320000.0),
            neck_share=(0.08, 0.16),
            secondary_share=(0.25, 0.65),
            spine=(1.75, 3.1),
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
            apart=(1.3, 2.0),
            arm_length=(0.9, 2.2),
            arm_root=(0.18, 0.35),
            arm_tip_share=(0.25, 0.55),
            arms=(1.0, 3.0),
            bend_share=0.28,
            blocks=(2.0, 3.0),
            form_amplitude=0.68,
            form_wavelength_m=(150000.0, 300000.0),
            neck_share=(0.04, 0.11),
            secondary_share=(0.5, 0.95),
            spine=(0.35, 1.15),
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
            apart=(1.08, 1.85),
            arm_length=(1.2, 2.9),
            arm_root=(0.14, 0.28),
            arm_tip_share=(0.18, 0.45),
            arms=(2.0, 4.0),
            bend_share=0.4,
            blocks=(3.0, 5.0),
            form_amplitude=0.88,
            form_wavelength_m=(110000.0, 220000.0),
            neck_share=(0.04, 0.1),
            secondary_share=(0.22, 0.75),
            spine=(0.7, 1.7),
        ),
        area_share=((0.03, 1.4), (0.22, 1.05), (0.55, 0.45)),
        fragmentation=((0.0, 0.1), (0.35, 0.65), (0.75, 1.55), (1.0, 1.85)),
        poleward_share=((0.0, 1.0), (0.6, 1.0), (0.9, 0.85)),
    ),
)
BY_KEY = {item.key: item for item in PLANS}
