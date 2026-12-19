"""Volcanoes: the edifice a build raises, how its roof failed, and how long it has weathered.

1. The build lays out vents and raises an edifice over the surrounding plain
2. Lava cools into overlapping lobes on the apron; dikes and a conduit plug feed the vents
   and small scoria cones grow on the flanks
3. The collapse drops the summit: a pit, a sector breach with its debris fan, or a ring-fault
   caldera with a resurgent cone
4. Crystalline rock resists while ash weathers, streams cut barrancos and walls shed talus
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import TYPE_CHECKING, override

import numpy as np
from scipy import ndimage as ndi
from shapely.affinity import rotate as turn

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import (
    Grid,
    Incision,
    Repose,
    Spectrum,
    lerp,
    norm01,
    smoothstep,
)
from atlas.generation.copperhead.skeletons import (
    CrossSection,
    Segment,
    rasterize_segments,
    sample_grid,
)
from atlas.generation.copperhead.spatial import Geometry

from . import terrain
from .sampling import Frame, Model, Strength, rotate
from .solver import REFERENCE, Decay, Exposure, Footprint, Lattice, Slopes

GRADIENT_EPSILON = 1e-6
EDIFICE_FLOOR = 0.04
PIT_FLOOR = 0.02
TH = float(math.radians(26.0))
ALONG = math.cos(TH), math.sin(TH)
WEATHERING = Decay(61, warp=4.5, offset=(3.1, 5.7), grain=8.5, bend=0.55, selectivity=1.3)

if TYPE_CHECKING:
    from .definition import Formation


@dataclass(frozen=True)
class Vent:
    x: float
    y: float
    strength: float
    main: bool

    @classmethod
    def on_rift(cls, along: float, across: float, strength: float, *, main: bool) -> Vent:
        """Place a vent by its distance along and across the rift."""
        c, s = ALONG
        return cls(along * c - across * s, along * s + across * c, strength, main)


@dataclass(frozen=True)
class Pit:
    """The crater at a vent that kept its roof, with a spatter rim."""

    radius: float
    depth: float
    rim: float


@dataclass(frozen=True)
class Ring:
    """One arcuate fault of a collapsing roof."""

    x: float
    y: float
    radius: float

    def floor(self, warp: Warp) -> Field:
        return 1.0 - smoothstep(0.80, 1.00, warp.distance(self.x, self.y) / self.radius)


@dataclass(frozen=True)
class Warp:
    """Wandering coordinates that keep every outline on the edifice from being a circle."""

    x: Field
    y: Field

    @classmethod
    def of(cls, x: Field, y: Field, seed: int) -> Warp:
        broad = Spectrum(wavelength=1.0, octaves=4, hurst=0.9)
        wx = native.fractal2d(x * 3.2, y * 3.2, seed + 1, broad)
        wy = native.fractal2d(x * 3.2 + 4.1, y * 3.2 - 2.7, seed + 2, broad)
        return cls(x + 0.030 * wx, y + 0.030 * wy)

    def distance(self, x: float, y: float) -> Field:
        return np.hypot(self.x - x, self.y - y)

    def frame(self, bearing: float, centre: XY = (0.0, 0.0)) -> tuple[Field, Field]:
        """Distance along and across a bearing from a centre."""
        c, s = math.cos(bearing), math.sin(bearing)
        dx, dy = self.x - centre[0], self.y - centre[1]
        return dx * c + dy * s, -dx * s + dy * c


@dataclass(frozen=True)
class LavaHabit:
    """How many flows an edifice sheds, how broad they spread and how far they run."""

    count: int
    width: float
    relief: float
    steps: int
    toe: float
    wander: float


@dataclass(frozen=True)
class RingFaults:
    """Arcuate faults stepping around a central conduit."""

    count: int

    def ring(self, k: int, main: Vent, rng: Stream) -> Ring:
        angle = 2.0 * np.pi * k / self.count + rng.uniform(-0.25, 0.25)
        offset = rng.uniform(0.024, 0.048)
        x, y = main.x + offset * math.cos(angle), main.y + offset * math.sin(angle)
        return Ring(x, y, rng.uniform(0.088, 0.122))

    def subside(self, warp: Warp, main: Vent, rng: Stream) -> Field:
        """The roof between the faults, 1 where all of it went down."""
        mask = np.zeros_like(warp.x)
        for k in range(self.count):
            mask = np.maximum(mask, self.ring(k, main, rng).floor(warp))
        return mask


@dataclass(frozen=True)
class RiftFaults(RingFaults):
    """Faults strung along a rift."""

    @override
    def ring(self, k: int, main: Vent, rng: Stream) -> Ring:
        offset = lerp(-0.15, 0.15, k / max(self.count - 1, 1))
        x = main.x + offset * ALONG[0] + rng.uniform(-0.015, 0.015)
        y = main.y + offset * ALONG[1] + rng.uniform(-0.015, 0.015)
        return Ring(x, y, rng.uniform(0.072, 0.098))


@dataclass(frozen=True)
class Build:
    """What the magma raises: its relief, its plumbing and its lava."""

    relief: float
    radius: float
    lava: LavaHabit
    dikes: int
    gullying: float = 0.85
    cones: int = 4
    faults: RingFaults = RingFaults(4)
    pit_radius: float = 0.032

    def vents(self, seed: int) -> tuple[Vent, ...]:
        raise NotImplementedError

    def raise_over(self, warp: Warp, vents: tuple[Vent, ...], seed: int) -> Field:
        """Height of the edifice over the plain, 0 to 1."""
        raise NotImplementedError

    def pit(self, vent: Vent) -> Pit:
        w = vent.strength
        return Pit(self.pit_radius * (0.65 + 0.35 * w), 0.16 * w, 0.026 * w)

    def dike(self, k: int, count: int, rng: Stream) -> float:
        """Bearing of one feeder dike. They radiate from a central conduit."""
        return 2.0 * np.pi * k / count + rng.uniform(-0.24, 0.24)


@dataclass(frozen=True)
class Stratocone(Build):
    """A steep concave cone over one conduit."""

    @override
    def vents(self, seed: int) -> tuple[Vent, ...]:
        return (Vent(0.0, 0.0, 1.0, main=True),)

    @override
    def raise_over(self, warp: Warp, vents: tuple[Vent, ...], seed: int) -> Field:
        r = np.hypot(warp.x, warp.y * 1.05) / self.radius
        cone = np.clip(1.0 - r, 0.0, 1.0) ** 1.85
        apron = 0.22 * (np.clip(1.0 - r * 0.78, 0.0, 1.0) ** 2.5)
        ribs = Spectrum(wavelength=1.0, octaves=5, hurst=0.85, mode="ridged")
        texture = 0.07 * norm01(native.fractal2d(warp.x * 6.0, warp.y * 6.0, seed + 3, ribs))
        return np.clip((cone + apron) * (0.91 + texture), 0.0, 1.0)


@dataclass(frozen=True)
class Shield(Build):
    """A broad convex dome of fluid lava with a vent on either rift shoulder."""

    shoulder: Pit = Pit(0.016, 0.08, 0.012)

    @override
    def vents(self, seed: int) -> tuple[Vent, ...]:
        return (
            Vent(0.0, 0.0, 1.0, main=True),
            Vent.on_rift(-0.12, 0.0, 0.55, main=False),
            Vent.on_rift(0.13, 0.0, 0.55, main=False),
        )

    @override
    def raise_over(self, warp: Warp, vents: tuple[Vent, ...], seed: int) -> Field:
        r = np.hypot(warp.x * 0.86, warp.y) / self.radius
        along, across = warp.frame(TH)
        dome = (np.clip(1.0 - (r**1.65), 0.0, 1.0)) ** 0.82
        rift = np.exp(-((along / 0.30) ** 2)) * np.exp(-((across / 0.11) ** 2))
        flows = Spectrum(wavelength=1.0, octaves=5, hurst=0.9)
        texture = 0.06 * norm01(native.fractal2d(warp.x * 5.0, warp.y * 5.0, seed + 3, flows))
        return norm01((0.78 * dome + 0.26 * rift) * (0.93 + texture)) * smoothstep(1.08, 0.22, r)

    @override
    def pit(self, vent: Vent) -> Pit:
        return super().pit(vent) if vent.main else self.shoulder


@dataclass(frozen=True)
class Fissure(Build):
    """A row of cones joined by a rampart along the rift. Its dikes and faults follow the row."""

    row: int = 7

    @override
    def vents(self, seed: int) -> tuple[Vent, ...]:
        rng = Stream(seed)
        middle = self.row // 2
        vents: list[Vent] = []
        for i, at in enumerate(np.linspace(-0.28, 0.28, self.row).tolist()):
            along = at + rng.uniform(-0.020, 0.020)
            across = (
                0.020 * math.sin(2.5 * np.pi * at)
                + (0.015 if i >= middle else -0.010)
                + rng.uniform(-0.01, 0.01)
            )
            swell = 0.68 + 0.32 * math.sin(np.pi * (i + 0.8) / (self.row + 0.6))
            vents.append(
                Vent.on_rift(along, across, swell * rng.uniform(0.86, 1.10), main=i == middle)
            )
        return tuple(vents)

    @override
    def raise_over(self, warp: Warp, vents: tuple[Vent, ...], seed: int) -> Field:
        cones = np.zeros_like(warp.x)
        for vent in vents:
            r = warp.distance(vent.x, vent.y) / (0.13 + 0.05 * vent.strength)
            cones = np.maximum(cones, vent.strength * (np.clip(1.0 - r, 0.0, 1.0) ** 1.45))
        along, across = warp.frame(TH)
        rampart = (
            0.34
            * np.exp(-((across / 0.21) ** 2))
            * smoothstep(-0.40, -0.20, along)
            * (1.0 - smoothstep(0.20, 0.40, along))
        )
        return np.clip(np.maximum(cones, rampart) + 0.10 * rampart, 0.0, 1.0)

    @override
    def dike(self, k: int, count: int, rng: Stream) -> float:
        return TH + (k % 2) * np.pi + rng.normal(0.0, 0.24)


STRATOCONE = Stratocone(
    relief=1.0,
    radius=0.34,
    lava=LavaHabit(28, width=16.0, relief=0.065, steps=52, toe=0.08, wander=0.08),
    dikes=8,
    gullying=1.18,
)
SHIELD = Shield(
    relief=0.60,
    radius=0.44,
    lava=LavaHabit(52, width=28.0, relief=0.11, steps=82, toe=0.035, wander=0.13),
    dikes=5,
)
FISSURE = Fissure(
    relief=0.52,
    radius=0.24,
    lava=LavaHabit(44, width=22.0, relief=0.10, steps=68, toe=0.04, wander=0.13),
    dikes=6,
    cones=3,
    faults=RiftFaults(5),
    pit_radius=0.026,
)


@dataclass(frozen=True)
class Plumbing:
    """The vents one seed gives a build, shared by its construction and its named parts."""

    build: Build
    seed: int
    vents: tuple[Vent, ...]

    @classmethod
    def lay_out(cls, build: Build, seed: int) -> Plumbing:
        return cls(build, seed, build.vents(seed))

    @property
    def main(self) -> Vent:
        return next(v for v in self.vents if v.main)

    def pits(self) -> tuple[tuple[Vent, Pit], ...]:
        build = self.build
        return tuple((v, build.pit(v)) for v in self.vents)

    def subsidence(self, warp: Warp) -> Field:
        build = self.build
        return build.faults.subside(warp, self.main, Stream(self.seed + 43))


@dataclass(frozen=True)
class Edifice:
    """The constructed cone on its plain, before lava, collapse and weather."""

    plumbing: Plumbing
    warp: Warp
    body: Field
    plain: Field
    heights: Field
    downhill: Slopes

    @classmethod
    def raised(cls, build: Build, seed: int, n: int) -> Edifice:
        x, y = native.unit_grid(n)
        plumbing, warp = Plumbing.lay_out(build, seed), Warp.of(x, y, seed)
        body = build.raise_over(warp, plumbing.vents, seed)
        plain = 0.025 * (0.5 - y)
        heights = np.clip(plain + 0.97 * body, 0.0, 1.0)
        return cls(plumbing, warp, body, plain, heights, Slopes.up(-heights))

    @property
    def lattice(self) -> Lattice:
        return Lattice(len(self.body))

    def holds(self, cell: Field, margin: int, floor: float) -> bool:
        """Whether a walk is still on the edifice."""
        return (
            self.lattice.holds(cell, margin)
            and sample_grid(self.body, cell.item(0), cell.item(1)) >= floor
        )


@dataclass(frozen=True)
class Lava:
    """Flows running down the edifice until they cool on its apron."""

    edifice: Edifice
    habit: LavaHabit
    slope: tuple[Field, Field]

    @classmethod
    def on(cls, edifice: Edifice, habit: LavaHabit) -> Lava:
        gy, gx = native.gradient(edifice.body)
        return cls(edifice, habit, (gx, gy))

    def descend(self, cell: Field, heading: float) -> float:
        """Turn part of the way towards the steepest descent."""
        dx, dy = (-sample_grid(g, cell.item(0), cell.item(1)) for g in self.slope)
        if math.hypot(dx, dy) <= GRADIENT_EPSILON:
            return heading
        bend = ((math.atan2(dy, dx) - heading + np.pi) % (2.0 * np.pi)) - np.pi
        return heading + 0.32 * bend

    def flow(self, vent: Vent, rng: Stream) -> tuple[Segment, ...]:
        lattice, habit = self.edifice.lattice, self.habit
        heading = rng.uniform(0.0, 2.0 * np.pi)
        start = rng.uniform(0.018, 0.05)
        p = lattice.cell(vent.x + start * math.cos(heading), vent.y + start * math.sin(heading))
        if not lattice.holds(p, 26):
            return ()
        steps = int(habit.steps * rng.uniform(0.45, 1.0))
        source = vent.strength * rng.uniform(0.45, 0.95)
        before = source * 0.55
        course: list[Segment] = []
        for k in range(steps):
            heading = self.descend(p, heading) + rng.normal(0.0, habit.wander)
            q = p + 2.0 * lattice.scale * np.array([math.cos(heading), math.sin(heading)])
            if not self.edifice.holds(q, 24, habit.toe):
                break
            run = (k + 1) / steps
            after = (
                source
                * (0.55 + 0.48 * math.sin(np.pi * math.pow(run, 0.8)))
                * (1.0 - 0.55 * math.pow(run, 3))
            )
            course.append((p.item(0), p.item(1), q.item(0), q.item(1), before, after))
            p, before = q, after
        return tuple(course)

    def emplace(self, plumbing: Plumbing, rng: Stream) -> Lobes:
        vents, edifice = plumbing.vents, self.edifice
        courses: list[Segment] = []
        for _ in range(self.habit.count):
            courses.extend(self.flow(vents[rng.integers(0, len(vents))], rng))
        lattice = edifice.lattice
        channels = rasterize_segments(courses, lattice.n)
        sheets = edifice.downhill.spread(
            channels,
            CrossSection(self.habit.width * lattice.scale, base=0.35, shoulder=0.15, power=0.85),
            buckets=8,
        )
        # Flow fronts pile into low steps.
        x, y = native.unit_grid(lattice.n)
        front, _ = native.worley2d(x * 16.0, y * 16.0, plumbing.seed + 37, spacing=1.0)
        benches = 0.75 + 0.25 * (1.0 - np.clip(front / 0.65, 0.0, 1.0))
        apron = smoothstep(0.01, 0.12, edifice.body)
        return Lobes(channels, ndi.gaussian_filter(sheets * benches * apron, 1.4))


@dataclass(frozen=True)
class Lobes:
    channels: Field
    sheets: Field


@dataclass(frozen=True)
class Intrusions:
    """Feeder dikes and conduit plugs, harder than the cone they froze in."""

    dikes: Field
    dike_rock: Field
    plugs: Field
    plug_rock: Field

    @classmethod
    def freeze(cls, edifice: Edifice, plumbing: Plumbing, rng: Stream) -> Intrusions:
        lattice, build = edifice.lattice, plumbing.build
        segments: list[Segment] = []
        plugs = np.zeros_like(edifice.body)
        for vent in plumbing.vents:
            conduit = lattice.cell(vent.x, vent.y)
            if not lattice.holds(conduit, 16):
                continue
            at = round(conduit.item(1)), round(conduit.item(0))
            plugs[at] = max(plugs.item(at), vent.strength if vent.main else 0.65 * vent.strength)
            count = build.dikes if vent.main else 2
            for k in range(count):
                bearing = build.dike(k, count, rng)
                segments.extend(inject(edifice, conduit, bearing, vent.strength, rng))
        dikes = rasterize_segments(segments, lattice.n)
        wall = CrossSection(scale=3.6 * lattice.scale, base=0.4, exponential=True)
        neck = CrossSection(scale=13.0 * lattice.scale, base=0.0, shoulder=0.25)
        return cls(
            dikes,
            edifice.downhill.spread(dikes, wall, buckets=8),
            plugs,
            edifice.downhill.spread(plugs, neck, buckets=4),
        )

    def spared(self, lost: Field) -> tuple[Field, Field]:
        """Dike and plug rock outside the ground that collapsed."""
        return self.dike_rock * (1.0 - 0.70 * lost), self.plug_rock * (1.0 - 0.90 * lost)


def inject(
    edifice: Edifice, conduit: Field, bearing: float, strength: float, rng: Stream
) -> tuple[Segment, ...]:
    """One dike thinning as it leaves the conduit."""
    stride = 2.5 * edifice.lattice.scale
    steps = rng.uniform(50.0, 110.0) * strength / 2.5
    course: list[Segment] = []
    p, before = conduit, strength
    for i in range(int(steps)):
        bearing += rng.normal(0.0, 0.05)
        q = p + stride * np.array([math.cos(bearing), math.sin(bearing)])
        if not edifice.holds(q, 16, EDIFICE_FLOOR):
            break
        after = strength * (1.0 - 0.78 * ((i + 1) / max(steps, 1.0)))
        course.append((p.item(0), p.item(1), q.item(0), q.item(1), before, after))
        p, before = q, after
    return tuple(course)


@dataclass(frozen=True)
class FlankCones:
    """Small scoria cones off the main vents, and where each stands."""

    heights: Field
    sites: Field

    @classmethod
    def scatter(cls, edifice: Edifice, count: int, age: float, rng: Stream) -> FlankCones:
        lattice, warp = edifice.lattice, edifice.warp
        heights, sites = np.zeros_like(edifice.body), np.zeros_like(edifice.body)
        for _ in range(count):
            bearing = rng.uniform(0.0, 2.0 * np.pi)
            offset = rng.uniform(0.13, 0.25)
            x, y = offset * math.cos(bearing), offset * math.sin(bearing)
            r = warp.distance(x, y) / rng.uniform(0.028, 0.046)
            cone = (np.clip(1.0 - r, 0.0, 1.0) ** 1.35) - 0.34 * (1.0 - smoothstep(0.0, 0.34, r))
            heights = np.maximum(heights, 0.13 * np.maximum(0.0, cone) * (1.0 - 0.60 * age))
            cell = lattice.cell(x, y)
            if lattice.holds(cell, 12):
                sites[round(cell.item(1)), round(cell.item(0))] = 0.65
        return cls(heights, sites)


@dataclass(frozen=True)
class Failure:
    """Ground after the roof went: its heights, the welded rim, and what was lost."""

    heights: Field
    rim: Field
    lost: Field


@dataclass(frozen=True)
class Collapse:
    """How the summit failed. `bearing` is the line the failure runs along."""

    part: str
    bearing: float = TH

    def outline(self, grid: Grid, plumbing: Plumbing, warp: Warp) -> Geometry:
        """The ground the failure leaves around the main vent."""
        raise NotImplementedError

    def fail(self, heights: Field, edifice: Edifice, plumbing: Plumbing, age: float) -> Failure:
        raise NotImplementedError


@dataclass(frozen=True)
class Intact(Collapse):
    """A crisp summit pit, with spatter pits on the other vents, softening with age."""

    @override
    def outline(self, grid: Grid, plumbing: Plumbing, warp: Warp) -> Geometry:
        return opening(grid, warp, plumbing.main, plumbing.build)

    @override
    def fail(self, heights: Field, edifice: Edifice, plumbing: Plumbing, age: float) -> Failure:
        hard, warp = np.zeros_like(heights), edifice.warp
        kept = 1.0 - 0.85 * smoothstep(0.55, 1.0, age)
        if kept > PIT_FLOOR:
            for vent, pit in plumbing.pits():
                r = warp.distance(vent.x, vent.y) / pit.radius
                rim = np.exp(-(((r - 1.08) / 0.26) ** 2)) * kept
                inside = (1.0 - smoothstep(0.30, 1.0, r)) * kept
                heights = heights - pit.depth * inside + pit.rim * rim
                hard = np.maximum(hard, 0.55 * rim)
        return Failure(np.maximum(0.0, heights), hard, np.zeros_like(heights))


@dataclass(frozen=True)
class Chute:
    """A horseshoe amphitheatre widening from its headwall to the mouth."""

    along: Field
    across: Field
    half_width: Field
    head: Field
    walls: Field

    @classmethod
    def open(cls, warp: Warp, main: Vent, bearing: float) -> Chute:
        along, across = warp.frame(bearing, (main.x, main.y))
        half = 0.064 + 0.24 * np.clip(along + 0.055, 0.0, 0.45)
        head = smoothstep(-0.072, -0.028, along) * (1.0 - smoothstep(0.20, 0.34, along))
        return cls(along, across, half, head, 1.0 - smoothstep(0.74, 1.02, np.abs(across) / half))

    @property
    def inside(self) -> Field:
        return self.head * self.walls

    def scarp(self) -> Field:
        sides = self.head * np.exp(-(((np.abs(self.across) / self.half_width - 0.90) / 0.14) ** 2))
        back = self.walls * np.exp(-(((self.along + 0.05) / 0.022) ** 2))
        return np.maximum(sides, back)

    def sole(self, plain: Field, age: float) -> Field:
        """The inclined failure plane with a later lava dome on it."""
        r = np.hypot(self.along - 0.015, self.across) / 0.036
        dome = 0.11 * (np.clip(1.0 - r, 0.0, 1.0) ** 1.3) * (1.0 - 0.5 * age)
        return plain + np.clip(0.34 - 0.85 * (self.along + 0.04), 0.06, 0.38) + dome

    def fan(self, seed: int, age: float) -> Field:
        """Hummocky avalanche debris beyond the mouth."""
        reach = smoothstep(0.05, 0.16, self.along) * (1.0 - smoothstep(0.30, 0.44, self.along))
        spread = np.exp(-((self.across / (0.09 + 0.38 * np.maximum(0.0, self.along))) ** 2))
        x, y = native.unit_grid(len(self.along))
        nearest, _ = native.worley2d(x * 26.0, y * 26.0, seed, spacing=1.0)
        hummocks = (1.0 - np.clip(nearest / 0.55, 0.0, 1.0)) ** 1.6
        return reach * spread * (0.045 + 0.11 * hummocks) * (1.0 - 0.45 * age)


@dataclass(frozen=True)
class SectorBreach(Collapse):
    """One flank slides away, as at Mount St. Helens, Bezymianny or Bandai."""

    @override
    def outline(self, grid: Grid, plumbing: Plumbing, warp: Warp) -> Geometry:
        return grid.above(Chute.open(warp, plumbing.main, self.bearing).inside, 0.5)

    @override
    def fail(self, heights: Field, edifice: Edifice, plumbing: Plumbing, age: float) -> Failure:
        chute = Chute.open(edifice.warp, plumbing.main, self.bearing)
        lost = chute.inside
        sole = chute.sole(edifice.plain, age)
        slid = (1.0 - lost) * heights + lost * np.minimum(heights, sole)
        left = slid + chute.fan(plumbing.seed + 44, age)
        return Failure(np.maximum(0.0, left), 0.85 * chute.scarp(), lost)


@dataclass(frozen=True)
class RingFault(Collapse):
    """The whole roof goes down behind scalloped walls, as at Crater Lake, Aso or Kilauea."""

    @staticmethod
    def interior(mask: Field) -> Field:
        return smoothstep(0.18, 0.78, mask)

    @override
    def outline(self, grid: Grid, plumbing: Plumbing, warp: Warp) -> Geometry:
        return grid.above(self.interior(plumbing.subsidence(warp)), 0.5)

    @override
    def fail(self, heights: Field, edifice: Edifice, plumbing: Plumbing, age: float) -> Failure:
        warp, main = edifice.warp, plumbing.main
        mask = plumbing.subsidence(warp)
        collar = smoothstep(0.01, 0.18, mask) * (1.0 - smoothstep(0.22, 0.58, mask))
        lost = self.interior(mask)
        x, y = native.unit_grid(len(heights))
        texture = 0.018 * native.fractal2d(
            x * 9.0,
            y * 9.0,
            plumbing.seed + 47,
            Spectrum(wavelength=1.0, octaves=3, hurst=0.9),
        )
        floor = edifice.plain + 0.20 * float(np.max(edifice.body)) + texture
        # A resurgent scoria cone off the centre, like Wizard Island.
        r = warp.distance(main.x + 0.042, main.y - 0.026) / 0.036
        island = np.maximum(
            0.0,
            0.15 * (np.clip(1.0 - r, 0.0, 1.0) ** 1.35) - 0.04 * (1.0 - smoothstep(0.0, 0.30, r)),
        )
        surface = floor + island * smoothstep(0.55, 0.90, mask)
        rimmed = heights + 0.038 * collar
        sunk = (1.0 - lost) * rimmed + lost * np.minimum(rimmed, surface)
        return Failure(np.maximum(0.0, sunk), 0.90 * collar, lost)


INTACT = Intact("summit pit")
SECTOR_BREACH = SectorBreach("sector breach", bearing=TH + math.radians(55.0))
CALDERA = RingFault("caldera floor")


def opening(grid: Grid, warp: Warp, vent: Vent, build: Build) -> Geometry:
    return grid.above(build.pit(vent).radius - warp.distance(vent.x, vent.y))


@dataclass(frozen=True)
class Volcano:
    """One finished volcano: the edifice, the lava, rock and cones added to it."""

    edifice: Edifice
    lobes: Lobes
    intrusions: Intrusions
    cones: FlankCones
    exposure: Exposure


@dataclass(frozen=True)
class VolcanicStyle(Model):
    treatment = terrain.ERUPTION
    collapse: Collapse
    age: float
    build: Build

    @property
    def relief(self) -> float:
        return self.build.relief * lerp(1.0, 0.74, self.age)

    @staticmethod
    @override
    def effects(f: Formation) -> tuple[tuple[str, float], ...]:
        return (("heat", f.heat_reach),)

    @staticmethod
    @override
    def thermal(frame: Frame) -> Field:
        f = frame.subject.domain
        return f.heat * smoothstep(
            f.heat_reach, 0.0, np.hypot(frame.u * f.length, frame.v * f.width / 0.6)
        )

    def sample(self, frame: Frame) -> tuple[Field, Field]:
        a, b = rotate(frame.u, frame.v, TH)
        volcano = self.erupt(
            frame.seed, frame.cells(REFERENCE), Strength.project(frame.hardening, a, b)
        )
        exposure, edifice = volcano.exposure, volcano.edifice
        return frame.weather(
            a, b, exposure.heights / self.relief - edifice.plain, exposure.hardness
        )

    @override
    def footprints(self, seed: int, spacing: float) -> tuple[Footprint, ...]:
        """Contour the same warped roof and vents the construction uses."""
        plumbing = Plumbing.lay_out(self.build, seed)
        # Resolve the smallest vent even at first decomposition.
        smallest = min(pit.radius for _, pit in plumbing.pits())
        step = 1 / min(REFERENCE, math.ceil(1 / min(spacing, smallest / 2)))
        grid = Grid.cover((-0.5, -0.5, 0.5, 0.5), step)
        warp = Warp.of(*grid.points(), seed)

        def part(slot: int, vent: Vent) -> Footprint:
            if vent.main:
                kind, body = self.collapse.part, self.collapse.outline(grid, plumbing, warp)
            else:
                kind, body = "flank vent", opening(grid, warp, vent, self.build)
            return Footprint(kind, slot, turn(body, -TH, origin=(0, 0), use_radians=True))

        return tuple(part(i, vent) for i, vent in enumerate(plumbing.vents))

    def erupt(self, seed: int, n: int, strength: Strength | None = None) -> Volcano:
        build, age = self.build, self.age
        edifice = Edifice.raised(build, seed, n)
        plumbing = edifice.plumbing
        rng = Stream(seed + 31)
        lobes = Lava.on(edifice, build.lava).emplace(plumbing, rng)
        intrusions = Intrusions.freeze(edifice, plumbing, rng)
        cones = FlankCones.scatter(edifice, build.cones, age, rng)

        mantle = build.lava.relief * lerp(1.0, 0.30, age) * lobes.sheets
        failure = self.collapse.fail(
            edifice.heights + mantle + cones.heights, edifice, plumbing, age
        )
        # Age exhumes the intrusions that collapse spared.
        dikes, plugs = intrusions.spared(failure.lost)
        built = failure.heights + age * (0.22 * plugs + 0.12 * dikes)

        x, y = native.unit_grid(n)
        ash = 0.5 + 0.5 * native.fractal2d(
            (x + 0.5) * 10.0,
            (y + 0.5) * 10.0,
            seed + 51,
            Spectrum(wavelength=1.0, octaves=4, hurst=0.9),
        )
        hardness = np.clip(
            0.13
            + 0.44 * lobes.sheets * (1.0 - 0.45 * age)
            + 0.84 * dikes
            + 0.95 * plugs
            + 0.85 * failure.rim
            + 0.13 * ash,
            0.06,
            0.98,
        )
        if strength is not None:
            hardness = strength.apply(hardness, x, y)
        exposure = self.weather(edifice.plain, built, hardness, seed)
        return Volcano(edifice, lobes, intrusions, cones, exposure)

    def weather(self, plain: Field, built: Field, hardness: Field, seed: int) -> Exposure:
        age, relief = self.age, self.relief
        loss = WEATHERING.loss(seed, hardness, lerp(0.14, 0.76, age))
        shaped = relief * (plain + np.maximum(0.0, built - plain) * (1.0 - loss))
        return Exposure.weather(
            shaped,
            hardness,
            Incision(
                lerp(0.014, 0.064, age) * self.build.gullying * relief,
                lerp(0.02, 0.12, age),
                steps=8,
            ),
            Repose(0.013 * relief * REFERENCE / len(shaped), hard_boost=3.8, rate=0.35, steps=8),
        )
