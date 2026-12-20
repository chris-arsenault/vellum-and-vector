"""Controlled river sections for Noise Lab. Distances and heights are metres."""

from dataclasses import dataclass

import numpy as np
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import Spectrum, noise
from atlas.generation.materials.rock import ROCKS, Rock
from scipy.interpolate import CubicSpline


def ramp(t):
    t = np.clip(t, 0, 1)
    return t * t * (3 - 2 * t)


def sample(seed, name, x, y, wavelength, pitch, octaves=6, hurst=0.68):
    points = np.stack(np.broadcast_arrays(x, y), axis=-1)
    spectrum = Spectrum(wavelength, octaves, hurst=hurst)
    return noise(seed, name, points, spectrum, pitch).reshape(points.shape[:-1])


@dataclass(frozen=True)
class Reach:
    """Rows go downstream. Sample the same physical site for every crop."""

    seed: int
    x: Field
    s: Field
    pitch: float

    @classmethod
    def window(cls, seed, width, pixels, length=1.4):
        pitch = width / pixels
        x = np.arange(-pixels // 2, pixels // 2 + 1) * pitch
        count = round(length * pixels / 2)
        return cls(
            seed, x[None, :], (np.arange(-count, count + 1) * pitch)[:, None], pitch
        )

    def field(self, name, wavelength, **kwargs):
        return sample(self.seed, name, self.x, self.s, wavelength, self.pitch, **kwargs)

    def trace(self, name, wavelength, octaves=4):
        return sample(self.seed, name, 0.0, self.s, wavelength, self.pitch, octaves)


@dataclass(frozen=True)
class Surface:
    ground: Field
    water: Field
    foam: Field
    grain: Field

    @property
    def wet(self):
        return self.ground < self.water


@dataclass(frozen=True)
class Valley:
    name: str
    setting: str
    rock: Rock
    cut: float
    floor: float
    wall: float
    terraces: float = 0
    deposit: float = 0


VALLEYS = (
    Valley("Gorge", "Massive gneiss", Rock.GNEISS, 310, 15, 290),
    Valley("Canyon", "Bedded sandstone", Rock.SANDSTONE, 460, 85, 940, 78),
    Valley("River valley", "Weathered schist", Rock.SCHIST, 225, 135, 1250, 18),
    Valley("Alluvial plain", "Deep valley fill", Rock.SHALE, 112, 720, 750, deposit=1),
)


@dataclass(frozen=True)
class ValleySite:
    s: Field
    cross: Field
    width: Field
    upland: Field
    folds: Field
    rock: Field
    bank: Field

    @classmethod
    def build(cls, reach):
        s = reach.s
        route = CubicSpline(
            np.arange(-4, 5) * 720, [-270, 280, 120, -370, 110, 350, -260, -90, 200]
        )
        axis = route(s) + 380 * reach.trace("axis", 1150, 3)
        across = (reach.x - axis) / np.hypot(
            1, np.gradient(axis[:, 0], reach.pitch)[:, None] * 0.72
        )
        width = 53 * np.exp(1.1 * reach.trace("shoals", 450))
        rock = reach.field("joints", 215, hurst=0.56)
        hills = reach.field("hills", 1670, octaves=8)
        folds = reach.field("gullies", 880, octaves=4, hurst=0.92)
        bank = np.where(
            across < 0, reach.trace("west", 1250), reach.trace("east", 1250)
        )
        return cls(s, across, width, hills, folds, rock, bank)

    def section(self, form):
        """Use separate bank envelopes and break strata at the same elevations."""
        rock = ROCKS[form.rock]
        water = -0.008 * self.s
        shore = np.abs(self.cross) - self.width - 30 * self.rock
        d = np.maximum(0, shore)
        cuts = np.exp(-np.square(self.folds / 0.07))
        base = form.floor * np.exp(1.8 * self.bank)
        width = form.wall * np.exp(1.15 * self.bank + self.folds + 0.27 * cuts)
        rise = np.clip((d - base) / width, 0, 1)
        cliff = rock.massive_cliff_habit
        slope = (1 - cliff) * ramp(rise) + cliff * rise**0.46
        high = form.cut * np.exp(0.94 * self.upland)
        walls = slope * high
        if form.terraces:
            # The contact dips gently through the otherwise level benches.
            period = form.terraces
            layer = (walls + water + 36 * self.folds) / period
            phase = layer - np.floor(layer)
            step = ramp((phase - 0.32) / 0.36) - phase
            walls += (
                rock.bedding
                * period
                * step
                * ramp(rise * 8)
                * (1 - ramp((rise - 0.75) * 4))
            )
        floor = 4 + 0.024 * d + 21 * self.rock + 29 * self.folds
        if form.deposit:
            levees = 8 * np.exp(-d / 85)
            swales = 5 * np.exp(-(((self.folds + 0.08) / 0.04) ** 2))
            floor = 6 + 0.008 * d + 21 * self.folds + 7 * self.rock + levees - swales
        # Sand bars and abandoned bends follow the broad curvature of the floor.
        bar = np.exp(
            -(
                (
                    (self.cross - 0.82 * self.width * np.tanh(12 * self.bank))
                    / (0.35 * self.width)
                )
                ** 2
            )
        )
        if form.deposit:
            track = d - 320 - 620 * self.folds - 430 * self.bank
            floor += 3 * np.exp(-(((track + 65) / 65) ** 2)) - 7 * np.exp(
                -((track / 34) ** 2)
            )
        bed = 0.13 * shore + form.deposit * bar * (3 + 11 * self.folds)
        bank = np.maximum(0.8, floor) + walls + 23 * self.rock * ramp(rise * 9)
        land = bed + ramp(d / 32) * (bank - bed)
        return Surface(water + land, water, np.zeros_like(land), self.rock)


@dataclass(frozen=True)
class Cascade:
    name: str
    setting: str
    radius: float
    recess: float
    ledges: tuple[float, ...]
    run: float
    split: float
    roughness: float


FALLS = (
    Cascade("Horseshoe falls", "Recessed brink", 46, 36, (0,), 2.2, 0, 0.5),
    Cascade("Curtain falls", "Split by rock ribs", 67, 5, (0,), 2.5, 1, 0.7),
    Cascade(
        "Stepped cataract",
        "Staggered shelves",
        47,
        12,
        (-62, -21, 0, 31, 51),
        4,
        0.34,
        1.1,
    ),
    Cascade(
        "Ledge rapids",
        "Broken bedrock",
        39,
        7,
        (-155, -112, -67, -49, -9, 0, 21, 49, 76, 122, 161),
        14,
        0.16,
        1.55,
    ),
)

LENGTH = 480
DESCENT = 36


def concentration(upper, lower):
    contact = ROCKS[upper].caprock_undercutting(ROCKS[lower])
    return contact / (contact + 0.11)


def cascade(reach, form, upper=Rock.SANDSTONE, lower=Rock.SHALE):
    """Place ordered beds explicitly. Only the supplied head can feed the drops."""
    x, s = reach.x, reach.s
    axis = 27 * reach.trace("race", 175, 3) + 0.045 * s
    axis += 540 * reach.trace("meanders", 740, 3) * ramp((np.abs(s) - LENGTH / 2) / 450)
    across = x - axis
    rock = reach.field("outcrop", 31, hurst=0.56)
    grain = reach.field("gravel", 8, hurst=0.48)
    joints = reach.field("seams", 84)
    run = form.run
    # Each shelf steps back into the bank. Keep the centre crest at station zero.
    notch = form.recess * (1 - np.exp(-((x / (form.radius * 0.77)) ** 2)))
    share = concentration(upper, lower)
    weights = np.exp(
        3 * sample(reach.seed, "bedding", np.array(form.ledges), 0.0, 70, 1)
    )
    drops = DESCENT * share * weights / weights.sum()
    water = DESCENT * (1 - share) * (0.5 - s / LENGTH)
    pool = np.zeros_like(rock)
    froth = np.zeros_like(rock)
    for i, (station, drop) in enumerate(zip(form.ledges, drops, strict=True)):
        edge = sample(reach.seed, f"brink-{i}", x, 0, 38, reach.pitch, 4)
        anchor = sample(reach.seed, f"brink-{i}", 0.0, 0.0, 38, reach.pitch, 4)
        offset = s - station - notch - 19 * (edge - anchor)
        water = water + drop * (1 - ramp(0.5 + offset / run))
        pool += (
            drop
            * 0.28
            * ramp(offset / run)
            * np.exp(-(((offset - run * 1.2) / (5 + drop * 0.45)) ** 2))
        )
        froth += (
            np.sqrt(drop / 10)
            * ramp(1 + offset / run)
            * np.exp(-np.maximum(0, offset - run * 0.6) / (4 + drop * 0.45))
        )
    fan = np.exp(-(((s - 12) / 65) ** 2))
    width = (30 + (form.radius - 30) * fan) * np.exp(1.05 * reach.trace("bank", 125))
    shore = np.abs(across) - width - 15 * joints - 6 * rock
    ribs = np.exp(-(((s - 3) / 24) ** 2)) * (
        np.exp(-(((x + 22 + 16 * joints) / 10) ** 2))
        + np.exp(-(((x - 59 + 16 * joints) / 21) ** 2))
    )
    stones = form.roughness * (8 * rock + 4 * grain + 5 * joints)
    depth = np.minimum(-0.34 * shore, 3.4) + pool
    channel = stones - depth - 0.7 + form.split * 18 * ribs
    wall = ramp(np.maximum(shore, 0) / (45 * np.exp(2 * joints)))
    rim = 49 - 0.015 * s + 39 * joints + 10 * rock + 2 * grain
    rim += (108 + 240 * reach.field("valley", 730)) * ramp(shore / 470)
    # Leave a continuous thread of deep flow down the centre of the fixture.
    slot = ramp(1 - np.abs(x) / 9) * ramp((LENGTH * 0.65 - np.abs(s)) / 60)
    channel -= slot * np.maximum(0, channel + 1.4)
    ground = water + channel + wall * (rim - water - channel)
    foam = froth * (1 + grain * 2 + rock) + 0.8 * form.roughness * ramp(
        1 + channel / 2.6
    )
    return Surface(ground, water, np.clip(foam, 0, 1), rock + grain)
