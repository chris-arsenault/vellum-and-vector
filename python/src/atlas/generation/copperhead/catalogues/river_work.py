"""Forms across and along a river. All lengths and available head are in metres."""

from dataclasses import dataclass
from math import pow as power
from math import sqrt, tanh

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.geography import CRUST_KEYS, ROCK_KEYS
from atlas.generation.copperhead.chance import Spectrum, draws, noise
from atlas.generation.copperhead.grid import smoothstep
from atlas.generation.materials.crust import CRUSTS
from atlas.generation.materials.rock import ROCKS, Rock, RockFacts

# Equilibrium grade and downstream extent of a disturbance per metre of head.
GRADE = 0.0035
GRADE_EPSILON_M = 1e-7
KNICKZONE = 240.0


def lowering(width: float, slope: float, incision: float) -> float:
    """Long-term valley lowering by channel-forming flows."""
    return power(width, 0.88) * (0.48 + 2.6 * tanh(slope / 0.012)) * power(5, incision - 0.5)


@dataclass(frozen=True)
class Contact:
    rock: RockFacts
    lower: RockFacts | None
    fire: float

    @property
    def hardness(self) -> float:
        return self.rock.hardness

    def bank_run(self, width: float) -> float:
        """Lateral extent of weathering beyond a plunge pool."""
        return width * (1.9 + self.rock.weathering)

    def widening(self, along: Field, energy: float) -> Field:
        """Width of the eroded basin in channel widths, measured from the toe."""
        spread = energy * (2.6 + 1.4 * tanh(self.rock.weathering))
        return spread * np.exp(-(((along - 0.38) / 1.12) ** 2))

    @property
    def undercut(self) -> float:
        return self.rock.caprock_undercutting(self.lower) if self.lower else 0.0

    @property
    def ledge(self) -> float:
        return tanh(2.8 * self.undercut + self.rock.massive_cliff_habit + 2 * self.fire)


@dataclass(frozen=True)
class Geology:
    rock: Indices | None
    crust: Indices | None
    hardening: Field | None

    def contact(self, cell: int, depth: float) -> Contact:
        index = int(self.rock.item(cell)) if self.rock is not None else -1
        top = ROCK_KEYS[index] if index >= 0 else Rock.STRATA
        province = int(self.crust.item(cell)) if self.crust is not None else -1
        lower = CRUSTS[CRUST_KEYS[province]].below(top, depth) if province >= 0 else None
        fire = self.hardening.item(cell) if self.hardening is not None else 0.0
        return Contact(ROCKS[top], ROCKS[lower] if lower else None, fire)


@dataclass(frozen=True)
class Descent:
    """Centres, half-lengths and shares of the vertical drop at each lip."""

    lips: Field
    runs: Field
    shares: Field
    toe: float

    def stations(self) -> Field:
        return np.concatenate((self.lips - self.runs, self.lips, self.lips + self.runs, [self.toe]))

    def progress(self, delta: Field) -> Field:
        result = np.zeros_like(delta)
        for i in range(len(self.lips)):
            at = self.lips.item(i)
            reach = self.runs.item(i)
            result += self.shares.item(i) * smoothstep(at - reach, at + reach, delta)
        return result


@dataclass(frozen=True)
class Drop:
    key: str
    kind: str
    setback: float
    run: float
    shelves: tuple[float, ...]
    scour: float
    split: float

    def frontage(self, width: float, drop: float) -> float:
        """Lateral headward erosion opens the lip beyond the feeding channel."""
        return width + (0.62 + self.split * 0.23) * sqrt(width * drop) / (1 + self.run)

    def descent(self, width: float, drop: float, pattern: int, tail: float) -> Descent:
        """Distribute available head down a steep face and its broken lower benches."""
        rock = draws(pattern, "cascade bedding", 1, 5)
        if len(self.shelves) == 1:
            # A resistant face can have a single long plunge or a second
            # substantial drop. Compress the flight at a nearby confluence.
            span = (0.72 * width + 0.30 * drop) * (0.78 + 0.54 * rock.item(0))
            span *= (tail + self.run * width) / (tail + span + self.run * width)
            # Discontinuous bedding can leave either, both or neither
            # of the two weaker shelves below the main cap.
            bench = smoothstep(0.08, 0.52, rock.item(4))
            lower = bench * (0.51 - 0.29 * rock.item(1)) * (0.64 + 0.5 * self.split)
            middle = lower * smoothstep(0.25, 0.75, rock.item(2))
            shares = np.array([1 - lower, middle, lower - middle])
            lips = span * np.array([0.0, 0.34 + 0.22 * rock.item(3), 0.84])
            runs = span * np.array([0.32 - 0.15 * bench, 0.08 + 0.08 * rock.item(4), 0.11])
            active = shares > 0
            toe = float(np.max((lips + runs)[active]))
            return Descent(lips[active], runs[active], shares[active], toe)
        length = self.run * width
        at = length * np.array(self.shelves)
        weights: Field = np.exp(3.5 * draws(pattern, "shelf heights", 1, len(at)).ravel())
        slope = np.full_like(at, length / (len(at) * 2))
        weights /= weights.cumsum().item(-1)
        return Descent(at, slope, weights, min(tail, at.item(-1) + slope.item(-1)))

    def brink(self, cross: Field, width: float, pattern: int) -> Field:
        """A shared transverse survey for the GIS lip and the cut. Hold the centre."""
        x = cross / width
        samples = np.linspace(-1.0, 1.0, 97)
        trace = noise(
            pattern,
            "brink joints",
            np.column_stack((samples, np.zeros_like(samples))),
            Spectrum(0.38, hurst=0.52),
            samples.item(1) - samples.item(0),
        )
        broken = np.interp(x, samples, trace) - np.interp(0.0, samples, trace)
        arch = 1 - np.exp(-(np.abs(x / (0.43 + 0.07 * self.run)) ** 3.4))
        return width * (1.58 * self.setback * arch + 0.39 * broken)

    def dislocation(self, delta: Field, width: float, joints: Field) -> Field:
        """Break long shelf trains along joints without moving the surveyed brink."""
        across = smoothstep(0.0, 0.24 * width, np.abs(delta))
        return width * (0.24 + 0.82 * tanh(self.run)) * across * joints

    def outcrops(self, x: Field, along: Field, joints: Field, contact: Contact) -> Field:
        """Expose coherent ribs on jointed beds, keeping an open central thread."""
        spine = smoothstep(0.04, 0.20, x)
        strength = smoothstep(0.065, 0.24, joints + 0.1 * contact.rock.jointing)
        return self.split * spine * strength * np.exp(-((along / (0.65 + self.run)) ** 2))

    def weather(self, slope: Field, strata: Field, contact: Contact) -> Field:
        """Unequal caprock benches above the splash zone."""
        height = slope * (3.0 + 3.0 * contact.rock.bedding) + 0.65 * strata
        phase = height - np.floor(height)
        shelf = smoothstep(0.21, 0.74, phase) - phase
        return slope + (0.14 + 0.16 * contact.ledge) * shelf * (4 * slope * (1 - slope))


HORSESHOE = Drop("horseshoe", "waterfall", 0.38, 0.036, (0.0,), 0.29, 0.0)
CURTAIN = Drop("curtain", "waterfall", 0.06, 0.04, (0.0,), 0.23, 0.85)
CATARACT = Drop("stepped", "cataract", 0.15, 1.7, (-0.45, -0.16, 0.04, 0.35, 0.51), 0.14, 0.52)
RAPIDS = Drop(
    "ledge",
    "rapids",
    0.07,
    3.5,
    (-0.46, -0.35, -0.29, -0.14, 0.0, 0.12, 0.23, 0.36, 0.44),
    0.045,
    0.34,
)


def drop_form(site: Contact, width: float, height: float, draw: Field) -> Drop:
    strength = site.ledge
    pitch = height / (height + 0.18 * width)
    weights: Field = np.array(
        [
            (0.04 + site.undercut) * pitch,
            (0.08 + strength) * pitch * (0.35 + site.rock.jointing),
            (0.22 + site.rock.bedding) * (0.4 + 0.6 * pitch),
            (0.28 + site.rock.fracture_slot_habit) * (1.3 - pitch) * (1 - 0.75 * strength),
        ]
    )
    i = int(np.count_nonzero(np.cumsum(weights) < draw.item(0) * weights.sum()))
    return (HORSESHOE, CURTAIN, CATARACT, RAPIDS)[i]


@dataclass(frozen=True)
class Valley:
    name: str
    floor: float
    side: float
    cliff: float
    bench: float
    retreat: float = 0.0

    def migration(self, contact: Contact, incision: Field, length: float) -> Field:
        """Half the former flood belt left by lateral erosion of exposed beds."""
        wear = contact.rock.weathering * (1 + 0.55 * contact.undercut) / (1 + contact.hardness)
        span = self.retreat * wear * incision
        # A short contact cannot sustain a sweeping bend of unlimited radius.
        return span / np.hypot(1.0, span / length)

    def tailwater(self, width: float, front: float) -> float:
        """Below the pool, a river on a wide floor contracts to its active bed."""
        return front / (1 + 2 * self.retreat * (front / width - 1))

    def benches(self, fraction: Field, contact: Contact) -> Field:
        """Resistant layers preserve level treads between the risers."""
        if not self.bench:
            return fraction
        phase = (fraction / self.bench) % 1
        step = smoothstep(0.17, 0.83, phase) - phase
        return np.clip(fraction + self.bench * contact.rock.bedding * step, 0, 1)

    def shoulder(
        self, clearance: Field, cut: Field, bank: Field, grain: Field, contact: Contact
    ) -> Field:
        """Leave a supporting wall between the cut and a held lake or ridge."""
        depth = np.maximum(-cut, 0.0)
        if not self.retreat:
            return 1 - smoothstep(0.0, 2.2 * depth, clearance)
        # A bedded cliff can stand close to the river. Let its upper shelves
        # extend toward neighbouring ridges instead of cutting around each one.
        run = depth * (0.24 + 0.62 * (1 - contact.rock.bedding))
        run += np.maximum(bank, 0.0) * contact.rock.bedding
        return self.benches(1 - smoothstep(0.0, run * np.exp(1.65 * grain), clearance), contact)

    def rise(self, distance: Field, floor: Field, width: Field, contact: Contact) -> Field:
        t = np.clip((distance - floor) / width, 0, 1)
        slope = (1 - self.cliff) * smoothstep(0.0, 1.0, t) + self.cliff * np.sqrt(t)
        return self.benches(slope, contact)


GORGE = Valley("gorge", 0.87, 4.2, 0.85, 0.0)
CANYON = Valley("canyon", 1.08, 4.2, 0.46, 0.20, retreat=0.56)
VALLEY = Valley("river-valley", 2.4, 19, 0.12, 0.08)
PLAIN = Valley("alluvial-plain", 9, 20, 0.0, 0.0)


PLAIN_ENERGY = 0.0045


INCISION_ENERGY = 0.019


BEDDED = 0.6


RESISTANT = 0.12


SLOT = 0.43


def valley(site: Contact, slope: float, flow: float) -> Valley:
    energy = slope * sqrt(1 + sqrt(flow))
    if energy < PLAIN_ENERGY:
        return PLAIN
    if energy > INCISION_ENERGY:
        if site.rock.bedding > BEDDED and site.rock.hardness > RESISTANT:
            return CANYON
        if site.ledge + site.rock.fracture_slot_habit > SLOT:
            return GORGE
    return VALLEY
