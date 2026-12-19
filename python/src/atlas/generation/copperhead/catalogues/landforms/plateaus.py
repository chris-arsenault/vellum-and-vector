"""Plateaus: beds lifted at some dip, cut back from their rims by canyons and joints.

1. The attitude of the beds raises a block: a tableland cliffed on every side, a cuesta whose
   dip slope grades to the back plain, or a belt of hogback ridges
2. Canyons sap headward from the rims along conjugate joints and leave mesas, fins and buttes
3. The bedding turns what still stands into cliffs, benches or badland, with its own hardness
4. Joints guide weathering, streams cut badlands and cliffs shed talus
"""

from __future__ import annotations

import math
from dataclasses import dataclass, replace
from typing import override

import numpy as np
from scipy import ndimage as ndi
from shapely import LineString, Polygon, contains_xy

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import Incision, Repose, Spectrum, lerp, norm01, smoothstep
from atlas.generation.copperhead.skeletons import (
    CrossSection,
    Segment,
    rasterize_segments,
    sample_grid,
)
from atlas.generation.copperhead.spatial import coords, polygons

from . import terrain
from .sampling import Frame, Model, Strength, coordinates, rotate
from .solver import REFERENCE, Decay, Exposure, Lattice, Slopes

EARLY_RETREAT = 0.25
LATE_RETREAT = 0.75
CANYON_START = 22.0
CANYON_FLOOR = 0.04
BRANCH_LIMIT = 0.88
BRANCH_SPACING = (28.0, 19.0, 13.0, 9.0)
ALTERNATE_SIDE = 0.85
RIM_OUTER = 0.12
RIM_INNER = 0.72
PLATEAU_FLOOR = 0.22
STEEP_CANYON_DIP = 0.6
SURVIVAL_FLOOR = 0.15
TH = float(math.radians(20.0))
WEATHERING = Decay(21, warp=5.0, offset=(2.9, 6.1), grain=7.5, bend=0.5, selectivity=1.4)


def scarp_v(u: Field) -> Field:
    """The front wanders across strike."""
    return 0.065 * np.sin(2.0 * np.pi * 0.85 * u + 0.6) + 0.030 * np.cos(
        2.0 * np.pi * 2.1 * u + 1.4
    )


@dataclass(frozen=True)
class Strike:
    """Warped distance along and across the strike, and true distance from the front."""

    along: Field
    across: Field
    front: Field


@dataclass(frozen=True)
class Joints:
    """Conjugate fractures and the angular blocks between them."""

    fabric: Field
    borders: Field

    def pull(self, cell: Field, heading: float, reach: float) -> float:
        """Which side of a canyon head is the more broken."""
        side = heading + 0.5 * np.pi
        dx, dy = reach * math.cos(side), reach * math.sin(side)
        x, y = cell.item(0), cell.item(1)
        return sample_grid(self.fabric, x + dx, y + dy) - sample_grid(self.fabric, x - dx, y - dy)


@dataclass(frozen=True)
class Country:
    """One patch of layered rock before it is lifted, with the wander of its beds."""

    seed: int
    x: Field
    y: Field
    wander_x: Field
    wander_y: Field

    @classmethod
    def survey(cls, seed: int, n: int) -> Country:
        x, y = native.unit_grid(n)
        broad = Spectrum(wavelength=1.0, octaves=4, hurst=0.88)
        wx = native.fractal2d(x * 2.8, y * 2.8, seed + 1, broad)
        wy = native.fractal2d(x * 2.8 + 4.7, y * 2.8 - 2.3, seed + 2, broad)
        return cls(seed, x, y, wx, wy)

    def strike(self) -> Strike:
        along, across = turned(self.x, self.y, TH)
        front = across - scarp_v(along)
        wx, wy = self.wander_x, self.wander_y
        return Strike(
            along + 0.085 * wy - 0.03 * wx,
            front + 0.085 * wx + 0.04 * wy,
            front,
        )

    def joints(self) -> Joints:
        x, y, wx, wy = self.x, self.y, self.wander_x, self.wander_y
        ridged = Spectrum(wavelength=1.0, octaves=4, hurst=0.82, mode="ridged")
        a, b = turned(x, y, TH + math.radians(28.0))
        c, d = turned(x, y, TH - math.radians(62.0))
        first = native.fractal2d(a * 15.0 + 0.3 * wx, b * 5.0 + 0.3 * wy, self.seed + 3, ridged)
        second = native.fractal2d(c * 14.0 + 0.3 * wy, d * 5.0 + 0.3 * wx, self.seed + 4, ridged)
        near, far = native.worley2d(
            x * 7.5 + 0.32 * wx, y * 7.5 + 0.32 * wy, self.seed + 5, spacing=1.0
        )
        borders = 1.0 - np.clip((far - near) / 0.24, 0.0, 1.0)
        fabric = norm01(0.40 * norm01(first) + 0.32 * norm01(second) + 0.28 * borders)
        return Joints(fabric, borders)

    def swell(self) -> Field:
        gentle = Spectrum(wavelength=1.0, octaves=4, hurst=0.95)
        return native.fractal2d(self.x * 2.0, self.y * 2.0, self.seed + 6, gentle)

    def lobes(self) -> Field:
        broad = Spectrum(wavelength=1.0, octaves=3, hurst=0.9)
        return native.fractal2d(self.x * 1.6 + 1.9, self.y * 1.6 - 3.1, self.seed + 7, broad)

    def margin(self, inward: Field) -> Field:
        """The accepted outline, its scarp wandering with the rock."""
        return smoothstep(0.0, 0.035, inward * (1.0 + 0.16 * self.wander_x))

    def attack(self, joints: Joints) -> Field:
        """High along fractures and block edges, low inside intact cores."""
        billow = Spectrum(wavelength=1.0, octaves=4, hurst=0.85, mode="billow")
        rot = native.fractal2d(self.x * 6.5, self.y * 6.5, self.seed + 19, billow)
        return 0.52 * joints.fabric + 0.30 * joints.borders + 0.22 * norm01(rot)


def turned(x: Field, y: Field, bearing: float) -> tuple[Field, Field]:
    return rotate(x, y, -bearing)


@dataclass(frozen=True)
class Uplift:
    """A raised block and the caprock surface it would have had uneroded."""

    body: Field
    cap: Field


@dataclass(frozen=True)
class Attitude:
    """How the beds lie. The dip tilts the benches as well as the block."""

    dip: float

    def lift(self, strike: Strike, lobes: Field, swell: Field, ridges: float) -> Uplift:
        raise NotImplementedError

    def within(self, uplift: Uplift, margin: Field) -> Uplift:
        """Fit the block to an accepted outline."""
        return Uplift(margin * uplift.body, uplift.cap)

    @property
    def canyon_share(self) -> float:
        return 1.0

    def bed(self, above: Field, strike: Strike, swell: Field) -> Field:
        """Position in the stack of beds."""
        return above + 0.42 * self.dip * (strike.across + 0.22) + 0.025 * swell


@dataclass(frozen=True)
class Tableland(Attitude):
    """Level beds: an irregular many-lobed highland with a cliff on every side."""

    @override
    def lift(self, strike: Strike, lobes: Field, swell: Field, ridges: float) -> Uplift:
        r = np.hypot(strike.along / 0.36, (strike.across - 0.05) / 0.29) - 0.24 * lobes
        cap = np.clip(0.86 + 0.07 * swell, 0.0, 1.0)
        return Uplift((1.0 - smoothstep(0.76, 0.94, r)) * cap, cap)

    @override
    def within(self, uplift: Uplift, margin: Field) -> Uplift:
        # The outline is the cliff. The cap runs level to it.
        return Uplift(margin * uplift.cap, uplift.cap)


@dataclass(frozen=True)
class Cuesta(Attitude):
    """A sharp front scarp, with a dip slope grading down to the back plain."""

    @override
    def lift(self, strike: Strike, lobes: Field, swell: Field, ridges: float) -> Uplift:
        ends = 1.0 - smoothstep(0.32, 0.48, np.abs(strike.along) - 0.10 * lobes)
        scarp = smoothstep(-0.19, -0.12, strike.across + 0.05 * lobes)
        back = np.clip(1.0 - (strike.across + 0.13) / 0.54, 0.0, 1.0) ** 1.15
        cap = np.clip((0.92 + 0.06 * swell) * back, 0.0, 1.0)
        return Uplift(ends * scarp * cap, cap)


@dataclass(frozen=True)
class Hogback(Attitude):
    """Steep beds cropping out as parallel sawtooth ridges, breached by water gaps."""

    @property
    @override
    def canyon_share(self) -> float:
        return 0.55 if self.dip > STEEP_CANYON_DIP else 1.0

    @override
    def lift(self, strike: Strike, lobes: Field, swell: Field, ridges: float) -> Uplift:
        ends = 1.0 - smoothstep(0.30, 0.47, np.abs(strike.along) - 0.08 * lobes)
        bed = (strike.across + 0.24) * ridges / 0.56
        belt = smoothstep(-0.12, 0.10, bed) * (1.0 - smoothstep(ridges - 0.15, ridges + 0.25, bed))
        within = bed - np.floor(bed)
        # A steep scarp face, then a planar flatiron back slope.
        saw = smoothstep(0.0, 0.17, within) * (1.0 - 0.88 * smoothstep(0.17, 0.98, within))
        arch = 0.65 + 0.35 * np.sin(np.pi * np.clip(bed / ridges, 0.0, 1.0))
        cap = np.clip((0.88 + 0.10 * swell) * arch, 0.0, 1.0)
        return Uplift(ends * belt * saw * cap, cap)


@dataclass(frozen=True)
class Column:
    """What still stands, measured against its caprock and through its beds."""

    above: Field
    cap: Field
    bed: Field


@dataclass(frozen=True)
class Bedding:
    """Which beds hold a cliff, and how the rest of the stack wears."""

    shale: float
    kappa: float
    diffusion: float
    loss: float
    decay: Decay = WEATHERING
    relief: float = 1.0
    ridges: float = 3.8

    def strata(self, column: Column) -> tuple[Field, Field]:
        """Height above the foreland and hardness of the exposed beds."""
        raise NotImplementedError

    def spared(self, kept: Field, _body: Field, _attack: Field, /) -> Field:
        """Share of the block that retreat leaves. Capped rock stands or falls as a whole."""
        return smoothstep(0.20, 0.58, kept)


@dataclass(frozen=True)
class Massive(Bedding):
    """One thick cap over a concave pedestal."""

    cap: float = 0.96

    @override
    def strata(self, column: Column) -> tuple[Field, Field]:
        above = column.above
        base = 0.54 * np.maximum(column.cap, 0.28)
        capped = smoothstep(base - 0.05, base + 0.03, above)
        pedestal = base * ((np.clip(above / (base + 1e-9), 0.0, 1.0)) ** 1.65)
        top = base + (above - base) * 0.25
        shaped = (1.0 - capped) * pedestal + capped * np.maximum(pedestal, top)
        return shaped, self.shale + (self.cap - self.shale) * capped


@dataclass(frozen=True)
class Stepped(Bedding):
    """Alternating strong and weak beds: cliffs and benches under a hard cap."""

    cap: float = 0.90
    beds: float = 4.5
    sharpness: float = 0.76

    @override
    def strata(self, column: Column) -> tuple[Field, Field]:
        above, bed = column.above, column.bed
        phase = np.maximum(0.0, bed * self.beds)
        tier = np.floor(phase)
        within = phase - tier
        riser = 0.84 * smoothstep(0.0, 0.34, within) + 0.16 * smoothstep(0.34, 1.0, within)
        ratio = (tier + riser) / self.beds / (bed + 1e-9)
        share = self.sharpness * smoothstep(0.03, 0.14, above)
        shaped = above * ((1.0 - share) + share * np.clip(ratio, 0.45, 1.30))
        strong = np.exp(-(((within - 0.34) / 0.19) ** 2))
        top = smoothstep(0.70, 0.84, above / (np.maximum(column.cap, 0.28) + 1e-9))
        return shaped, self.shale + (self.cap - self.shale) * np.maximum(0.86 * strong, top)


@dataclass(frozen=True)
class Friable(Bedding):
    """Thin weak beds with no cap. They wear to badland mounds and hoodoos."""

    beds: float = 9.0

    @override
    def strata(self, column: Column) -> tuple[Field, Field]:
        phase = np.maximum(0.0, column.bed * self.beds)
        within = 2.0 * np.pi * (phase - np.floor(phase))
        ribs = 0.012 * np.sin(within) * smoothstep(0.04, 0.18, column.above)
        return column.above + ribs, self.shale + 0.17 * (0.5 + 0.5 * np.cos(within))

    @override
    def spared(self, kept: Field, body: Field, attack: Field) -> Field:
        return 0.22 * (body > SURVIVAL_FLOOR) * (1.0 - 0.65 * attack) + 0.78 * kept


MASSIVE = Massive(shale=0.16, kappa=0.032, diffusion=0.03, loss=0.40)
STEPPED = Stepped(shale=0.22, kappa=0.036, diffusion=0.05, loss=0.44)
FRIABLE = Friable(
    shale=0.13,
    kappa=0.075,
    diffusion=0.13,
    loss=0.62,
    decay=replace(WEATHERING, grain=11.5),
    relief=0.80,
    ridges=5.2,
)


@dataclass(frozen=True)
class Block:
    """The uplifted block standing on its foreland."""

    uplift: Uplift
    foreland: Field
    heights: Field
    uphill: Slopes

    @classmethod
    def stand(cls, uplift: Uplift, strike: Strike, swell: Field) -> Block:
        foreland = 0.06 * smoothstep(0.45, -0.45, strike.front) + 0.025 * norm01(swell)
        heights = np.clip(foreland + 0.92 * uplift.body, 0.0, 1.0)
        return cls(uplift, foreland, heights, Slopes.up(heights))


@dataclass(frozen=True)
class Head:
    """A canyon head, the way it is cutting and how much further it can go."""

    cell: Field
    heading: float
    length: float
    width: float = 1.0
    order: int = 0

    def tributary(self, cell: Field, heading: float, width: float, length: float) -> Head:
        return Head(cell, heading, length, width * 0.76, self.order + 1)


@dataclass(frozen=True)
class Sapping:
    """Headward growth from the rims along whichever joints are weakest."""

    body: Field
    joints: Joints
    orders: int

    @property
    def lattice(self) -> Lattice:
        return Lattice(len(self.body))

    def grow(self, head: Head, rng: Stream) -> tuple[Segment, ...]:
        """The canyon cut from one head, with all its tributaries."""
        lattice = self.lattice
        spacing = BRANCH_SPACING[min(head.order, len(BRANCH_SPACING) - 1)]
        branch_at = spacing * rng.uniform(0.55, 1.25)
        side = rng.choice([-1, 1])
        step = max(2.0, 1.0 / lattice.scale)
        cell, heading, before, gone = head.cell, head.heading, head.width, 0.0
        cut: list[Segment] = []
        for _ in range(int(head.length / step)):
            pull = self.joints.pull(cell, heading, 6.0 * lattice.scale)
            heading += 0.95 * pull + 0.08 * (head.heading - heading) + rng.normal(0.0, 0.07)
            ahead = cell + step * lattice.scale * np.array([math.cos(heading), math.sin(heading)])
            if not lattice.holds(ahead, 8) or self.spent(ahead, gone):
                break
            gone += step
            share = gone / max(head.length, 1e-6)
            width = head.width * (1.0 - 0.65 * math.pow(share, 1.5))
            cut.append((cell.item(0), cell.item(1), ahead.item(0), ahead.item(1), before, width))
            cell, before = ahead, width
            if head.order < self.orders and gone >= branch_at and share < BRANCH_LIMIT:
                bearing = heading + side * math.radians(rng.uniform(54.0, 86.0))
                length = head.length * rng.uniform(0.38, 0.60) * (1.0 - 0.30 * share)
                cut.extend(self.grow(head.tributary(cell, bearing, width, length), rng))
                side = -side if rng.unit() < ALTERNATE_SIDE else side
                branch_at = gone + spacing * rng.uniform(0.6, 1.35)
        return tuple(cut)

    def spent(self, ahead: Field, gone: float) -> bool:
        """A long canyon ends where it cuts out of the far side."""
        return (
            gone > CANYON_START
            and sample_grid(self.body, ahead.item(0), ahead.item(1)) < CANYON_FLOOR
        )

    def starts(self, steepness: Field, retreat: float, rng: Stream) -> list[Field]:
        """Spaced cells on the steep rim around the whole block."""
        rim = (
            (steepness > float(np.percentile(steepness, 91.0)))
            & (self.body > RIM_OUTER)
            & (self.body < RIM_INNER)
        )
        rows, columns = np.nonzero(rim)
        separation = lerp(42.0, 24.0, retreat) * self.lattice.scale
        budget = round(lerp(12, 22, retreat))
        chosen: list[Field] = []
        for i in rng.permutation(len(rows)):
            if len(chosen) >= budget:
                break
            cell = np.array([float(columns.item(i)), float(rows.item(i))])
            if self.lattice.holds(cell, 18) and all(
                math.dist((cell.item(0), cell.item(1)), (other.item(0), other.item(1)))
                >= separation
                for other in chosen
            ):
                chosen.append(cell)
        return chosen

    def network(self, retreat: float, rng: Stream) -> Field:
        """Every canyon, each head starting into the block from its rim."""
        gy, gx = native.gradient(self.body)
        cuts: list[Segment] = []
        for cell in self.starts(np.hypot(gx, gy), retreat, rng):
            column, row = int(cell.item(0)), int(cell.item(1))
            length = lerp(90.0, 210.0, retreat) * rng.uniform(0.75, 1.25)
            inward = math.atan2(gy.item(row, column), gx.item(row, column))
            cuts.extend(self.grow(Head(cell, inward + rng.uniform(-0.20, 0.20), length), rng))
        return rasterize_segments(cuts, self.lattice.n)


def worn_margin(body: Field, retreat: float) -> Field:
    """How far the rim has worn back into a block, 1 at its original margin."""
    inside = body > PLATEAU_FLOOR
    depth = ndi.distance_transform_edt(inside) / float(len(body))
    # Scale to the block's own half width, so narrow ridges break into towers
    # and broad plateaus into mesas.
    half = float(np.percentile(depth[inside], 98.0)) if np.any(inside) else 0.08
    reach = max(half, 0.025) * lerp(0.14, 0.88, retreat)
    return np.clip(1.0 - depth / max(reach, 1e-4), 0.0, 1.0)


@dataclass(frozen=True)
class Plateau:
    """One finished plateau: the block, its canyons and what stands between them."""

    block: Block
    canyons: Field
    worn: Field
    standing: Field
    exposure: Exposure


@dataclass(frozen=True)
class PlateauStyle(Model):
    treatment = terrain.PLATFORM
    attitude: Attitude
    retreat: float
    bedding: Bedding

    @property
    def relief(self) -> float:
        return lerp(1.0, 0.82, self.retreat) * self.bedding.relief

    @property
    def canyon_orders(self) -> int:
        """Tributaries of tributaries, gained as retreat goes on."""
        return 2 + (self.retreat >= EARLY_RETREAT) + (self.retreat >= LATE_RETREAT)

    def sample(self, frame: Frame) -> tuple[Field, Field]:

        # Map the accepted margin into the same frame as the stratigraphic beds.
        def project(ring: LineString) -> Field:
            xy = coords(ring)
            u, v = coordinates(frame.subject, xy[:, 0], xy[:, 1])
            return np.column_stack(rotate(u, v, TH))

        shapes = [
            Polygon(project(poly.exterior), [project(h) for h in poly.interiors])
            for poly in polygons(frame.subject.geometry)
        ]
        span = max(1.0, *(2.1 * abs(x) for shape in shapes for x in shape.bounds))
        n = frame.cells(REFERENCE, minimum=32)
        x, y = native.unit_grid(n)
        mask = np.zeros_like(x, dtype=bool)
        for shape in shapes:
            mask |= contains_xy(shape, x * span, y * span)
        inward = np.asarray(ndi.distance_transform_edt(mask), dtype=np.float64) / n
        a, b = rotate(frame.u, frame.v, TH)
        a, b = a / span, b / span
        plateau = self.develop(frame.seed, inward, Strength.project(frame.hardening, a, b))
        exposure, block = plateau.exposure, plateau.block
        heights = exposure.heights / self.relief - block.foreland
        return frame.weather(a, b, heights, exposure.hardness, span)

    def develop(
        self, seed: int, inward: Field | None = None, strength: Strength | None = None
    ) -> Plateau:
        """Build the whole form, or fit it to the distance inward from an accepted outline."""
        country = Country.survey(seed, REFERENCE if inward is None else len(inward))
        strike, joints, swell = country.strike(), country.joints(), country.swell()
        uplift = self.attitude.lift(strike, country.lobes(), swell, self.bedding.ridges)
        if inward is not None:
            uplift = self.attitude.within(uplift, country.margin(inward))
        block = Block.stand(uplift, strike, swell)
        canyons = Sapping(uplift.body, joints, self.canyon_orders).network(
            self.retreat, Stream(seed + 17)
        )
        worn, attack = worn_margin(uplift.body, self.retreat), country.attack(joints)
        kept = self.kept(self.valleys(block, canyons), attack, worn)
        standing = uplift.body * self.bedding.spared(kept, uplift.body, attack)

        above = 0.92 * np.maximum(0.0, standing)
        shaped, hardness = self.bedding.strata(
            Column(above, uplift.cap, self.attitude.bed(above, strike, swell))
        )
        hardness = np.clip(
            hardness * (1.0 - 0.28 * joints.fabric * (1.0 - 0.55 * hardness)), 0.05, 0.98
        )
        if strength is not None:
            hardness = strength.apply(hardness, country.x, country.y)
        built = np.clip(block.foreland + shaped, 0.0, 1.2)
        exposure = self.weather(block.foreland, built, hardness, seed)
        return Plateau(block, canyons, worn, standing, exposure)

    def valleys(self, block: Block, canyons: Field) -> Field:
        width = lerp(13.0, 27.0, self.retreat) * Lattice(len(canyons)).scale
        cut = block.uphill.spread(
            canyons, CrossSection(width, base=0.28, shoulder=0.18), buckets=10
        )
        return cut * self.attitude.canyon_share * lerp(0.85, 1.0, self.retreat)

    def kept(self, valleys: Field, attack: Field, worn: Field) -> Field:
        """Rock between the canyons and the joints that retreat has opened."""
        opened = smoothstep(
            lerp(0.95, 0.56, self.retreat), lerp(1.15, 0.80, self.retreat), attack + 0.44 * worn
        )
        return np.clip(1.0 - np.maximum(valleys, opened), 0.0, 1.0)

    def weather(self, foreland: Field, built: Field, hardness: Field, seed: int) -> Exposure:
        relief, bedding = self.relief, self.bedding
        loss = bedding.decay.loss(seed, hardness, bedding.loss)
        shaped = relief * (foreland + np.maximum(0.0, built - foreland) * (1.0 - loss))
        return Exposure.weather(
            shaped,
            hardness,
            Incision(
                bedding.kappa * lerp(0.85, 1.25, self.retreat) * relief, bedding.diffusion, steps=8
            ),
            Repose(0.011 * relief * REFERENCE / len(shaped), hard_boost=4.5, rate=0.38, steps=10),
        )
