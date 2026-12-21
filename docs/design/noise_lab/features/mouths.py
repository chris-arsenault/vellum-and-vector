"""Constructed river mouths. Horizontal distances and bed elevations are metres."""

from dataclasses import dataclass

import numpy as np
from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.chance import Stream
from scipy import ndimage as ndi
from scipy.interpolate import CubicSpline
from scipy.spatial import cKDTree

from .river_work import Reach, ramp, sample

SPAN = 12000
COAST = -1650
BAR_SPACING = 275


@dataclass(frozen=True)
class Shelf:
    reach: Reach
    shore: Field
    rock: Field
    wash: Field
    grain: Field

    @classmethod
    def build(cls, reach: Reach):
        x = reach.x
        shore = COAST + 2450 * sample(reach.seed, "coast", x, 0, 4650, reach.pitch)
        rock = ramp(0.46 + 1.55 * reach.field("outcrops", 2900))
        wash = reach.field("channels", 1040, hurst=0.52)
        return cls(
            reach, shore, rock, wash, reach.field("sand", BAR_SPACING, hurst=0.56)
        )

    @property
    def offshore(self):
        return self.reach.s - self.shore

    def bed(self, slope: float):
        d = self.offshore + 240 * self.wash
        ridge = (self.rock**2 + 0.12 * self.wash) * ramp((-d - 240) / 3300)
        return (
            0.0027 * np.maximum(-d, 0)
            - slope * np.maximum(d, 0)
            + 128 * ridge
            + 0.65 * self.grain
        )

    def path(self, key, points, wander=1):
        """Fit a noisy thalweg while keeping every supplied junction on the line."""
        xy = np.asarray(points, dtype=float)
        along = np.r_[0, np.cumsum(np.linalg.norm(np.diff(xy, axis=0), axis=1))]
        s = np.linspace(0, along[-1], int(np.ceil(along[-1] / 6)) + 1)
        spline = CubicSpline(along, xy, bc_type="natural")
        tangent = spline(s, 1)
        cross = tangent[:, ::-1] * [-1, 1]
        q = np.interp(s, along, np.arange(len(along)))
        tether = ramp(np.minimum(q % 1, 1 - q % 1) * 3)
        reach = self.reach
        bend = sample(reach.seed, key, s, 0, 1700, 6, hurst=0.82)
        return (
            spline(s)
            + cross * (wander * min(680, along[-1] * 0.26) * bend * tether)[:, None]
        )

    def tributaries(self, lines):
        """Take the union of tapered valley sections, including at confluences."""
        x, y = self.reach.x[0], self.reach.s[:, 0]
        result = np.full((len(y), len(x)), np.inf)
        for line, share in lines:
            # Evaluate each valley only inside its support. Switching the width
            # at the nearest centreline would put a step across the watershed.
            span = 3200 * share**0.65
            a, b = line.min(axis=0) - span, line.max(axis=0) + span
            i = slice(*np.searchsorted(x, [a[0], b[0]]))
            j = slice(*np.searchsorted(y, [a[1], b[1]]))
            if not result[j, i].size:
                continue
            points = np.stack(np.meshgrid(x[i], y[j]), axis=-1)
            d, _ = cKDTree(line).query(points)
            t = np.linalg.norm(points - line[0], axis=-1) / np.linalg.norm(
                line[-1] - line[0]
            )
            width = share * (1 - 0.93 * ramp(t))
            relief = (d / width**0.66) ** 1.52 + 3400 * t**3
            result[j, i] = np.minimum(result[j, i], relief)
        return result

    def distance(self, lines):
        """Nearest channel station and its share of the flow on the sampled shelf."""
        points = np.concatenate([line for line, _ in lines])
        shares = np.concatenate([np.full(len(line), q) for line, q in lines])
        xy = np.stack(np.broadcast_arrays(self.reach.x, self.reach.s), axis=-1)
        distance, index = cKDTree(points).query(xy)
        return distance, shares[index]


@dataclass(frozen=True)
class Landform:
    site: Shelf
    original: Field
    ground: Field
    deposits: Field
    channel: Field
    level: float = 0.0

    @property
    def wet(self):
        return self.ground < self.level

    @property
    def marsh(self):
        above = self.ground - self.level
        return (
            (~self.wet)
            * (1 - ramp(above / 2.6))
            * (1 - 0.72 * self.site.rock)
            * ramp(0.81 + self.site.wash)
        )


@dataclass(frozen=True)
class Supply:
    """Available sediment in cubic metres, incident wave action and signed drift."""

    volume: float
    exposure: float = 0
    drift: float = 0
    slope: float = 0.0027
    width: float = 272

    @property
    def retained(self):
        return self.volume / (1 + 0.48 * self.exposure + 0.20 * abs(self.drift))

    @property
    def reach(self):
        # A widening fan over a dipping bed has roughly cubic storage.
        return (self.retained / self.slope) ** (1 / 3)

    @property
    def branching(self):
        # How many channel widths of shallow shelf can the retained load fill?
        room = self.reach / np.hypot(self.width, BAR_SPACING)
        # A narrow stream cannot keep multiple cuts open through the bars.
        strength = ramp(self.width / BAR_SPACING)
        return ramp((room - 5) / 4.85) * strength * (1 - self.exposure) ** 2

    def arms(self, site: Shelf):
        """Split the trunk into two substantial passes before any smaller breakouts."""
        rng = Stream(key(site.reach.seed, "river mouth junctions"))
        power = self.branching
        run = self.reach
        length = run * (1.04 + 0.36 * power)
        heading = rng.uniform(-0.49, 0.49)
        axis = site.path(
            "outlet",
            [
                (0, -2260),
                (70, COAST),
                (
                    length * (0.36 * heading + 0.13 * self.drift) - 80,
                    COAST + 370 + length * 0.46,
                ),
                (length * (heading + 0.53 * self.drift), COAST + 810 + length),
            ],
            0.69,
        )
        upstream = site.path(
            "trunk", [(420, -7600), (-400, -4740), (160, -3310), (0, -2260)]
        )
        main = np.vstack((upstream[:-1], axis))
        share = np.ones(len(main))
        lines = [(main, share)]
        side = np.sign(rng.uniform(-1, 1))
        # Each successive breach needs more room. Long branches leave early.
        for i, (threshold, station) in enumerate(
            [(0.18, 0.23), (0.54, 0.51), (0.86, 0.83)]
        ):
            if power < threshold:
                break
            start = COAST + (station + rng.uniform(-0.12, 0.12)) * run
            index = np.argmin(abs(main[:, 1] - start))
            a = main[index]
            # Resistant banks can confine a marginal breakout.
            row = np.argmin(abs(site.reach.s[:, 0] - a[1]))
            col = np.argmin(abs(site.reach.x[0] - a[0]))
            if power < threshold * (1 + 0.35 * site.rock[row, col]):
                break
            if i == 0:
                # A mature fork carries two substantial streams. Both swing
                # away from the bar separating them.
                maturity = ramp((power - threshold) / 0.55)
                part = rng.uniform(0.35, 0.395) * (0.61 + 0.39 * maturity)
                along = (main[index:, 1] - a[1]) / run
                main[index:, 0] -= side * part * run * 0.61 * ramp(along / 0.74)
            else:
                part = share[index] * rng.uniform(0.10, 0.14)
            share[index:] -= part
            dx = run * side * rng.uniform(0.57, 0.98) * (1 - station) ** 0.64
            dy = run * rng.uniform(1.12, 1.57) * (1 - station) ** 0.86
            mid = a + [dx * rng.uniform(0.34, 0.68), dy * 0.52]
            end = a + [dx + dy * heading, dy]
            lines.append((site.path(f"pass {i}", [a, mid, end], 1.06), part))
            side *= -1
        return lines


def spread(available, bed, ceiling, weight, area):
    """Advance through preferred shallow sites until the incoming load runs out."""
    room = np.maximum(ceiling - bed, 0)
    order = np.argsort(-weight.ravel())
    cost = np.cumsum(room.ravel()[order]) * area
    threshold = np.interp(available, cost, weight.ravel()[order])
    fill = room * ramp((weight - threshold + 0.09) / 0.18)
    return fill * min(1.0, available / max(area * fill.sum(), 1.0))


def spit(site: Shelf, supply: Supply):
    """Sand carried along the front accumulates on the lee side of the lobe."""
    rng = Stream(key(site.reach.seed, "spit drift"))
    run = supply.reach * rng.uniform(0.86, 1.04)
    sign = np.sign(supply.drift)
    points = [
        (sign * x * run, COAST + y * run)
        for x, y in (
            (0.32, 0.78),
            (0.64, 0.73),
            (0.85, 0.66),
            (1.1, 0.57),
            (1.49, 0.54),
            (1.68, rng.uniform(0.36, 0.47)),
            (rng.uniform(1.52, 1.64), rng.uniform(0.21, 0.29)),
        )
    ]
    line = site.path("beach ridge", points, 0.33)
    distance, _ = site.distance([(line, 1.0)])
    return ramp(1 - distance / (run * 0.135)) * abs(supply.drift)


def outlets(site, lines, ground):
    """Continue each terminal tangent across any bar ahead of the tip."""
    extensions = []
    reach = site.reach
    source = np.zeros_like(ground, dtype=bool)
    source[-1, :] = ground[-1, :] < 0
    sea = ndi.binary_propagation(source, mask=ground < 0)
    for line, share in lines:
        a, b = line[-1], line[len(line) * 2 // 3]
        direction = (a - b) / np.linalg.norm(a - b)
        ray = a + np.arange(0, SPAN, reach.pitch * 0.45)[:, None] * direction
        i, j = (
            np.rint((ray - [reach.x.min(), reach.s.min()]) / reach.pitch).astype(int).T
        )
        valid = (i >= 0) & (j >= 0) & (i < ground.shape[1]) & (j < ground.shape[0])
        contact = np.flatnonzero(sea[j[valid], i[valid]])
        if contact.size and contact[0] > 0:
            end = ray[contact[0]] + direction * reach.pitch
            extensions.append(
                (
                    site.path(f"exit {len(extensions)}", [a, end], 0.4),
                    np.asarray(share).flat[-1],
                )
            )
    return extensions


def channel(site, lines, supply):
    """Keep the deepest cut at junctions even where the nearest line is a side pass."""
    d, q = site.distance(lines)
    width = 0.5 * supply.width * q**0.45 * (1 + 0.41 * site.wash + 0.17 * site.grain)
    flow = ramp((1.35 - d / width) / 0.68)
    depth = 6.8 * q**0.34 - 0.9 * site.wash
    return d, q, flow, depth


def delta(site: Shelf, supply: Supply, receiving_bed: Field | None = None):
    bed = site.bed(supply.slope) if receiving_bed is None else receiving_bed
    lines = supply.arms(site)
    d, q, flow, depth = channel(site, lines[:1], supply)
    if len(lines) > 1:
        ds, qs, branch, cut = channel(site, lines[1:], supply)
        q = np.where(ds < d, qs, q)
        d = np.minimum(ds, d)
        depth = np.where(branch * cut > flow * depth, cut, depth)
        flow = np.maximum(flow, branch)

    bar = deposit_banks(site, supply, bed, lines, d, q, flow, depth)
    extensions = outlets(site, lines, bar)
    if extensions:
        _, _, branch, cut = channel(site, extensions, supply)
        depth = np.where(branch * cut > flow * depth, cut, depth)
        flow = np.maximum(flow, branch)
    z = bar + flow * np.minimum(-depth - bar, 0)
    return Landform(site, bed, z, np.maximum(0, z - bed), flow)


def deposit_banks(site, supply, bed, lines, d, q, flow, depth):
    # Build a broad apron against the old coast. Wave action rounds its front.
    run = max(supply.width, supply.reach)
    t = np.maximum(0, site.offshore) / run
    cross = np.abs(site.reach.x / run - 0.55 * supply.drift * t)
    surf = supply.exposure
    wedge = 0.87 * cross + 0.84 * t
    rounded = np.hypot(0.87 * cross, 0.89 * t)
    rank = -(1 - surf) * wedge - surf * rounded
    # Flooding builds higher banks beside the active passes. Their lateral
    # reach runs out downstream, leaving low backwaters between the levees.
    taper = 1 - ramp(t / 1.4)
    belt = (0.106 + 0.19 * taper) * run * q**0.25
    near = np.exp(-d / belt)
    rank += near * supply.branching * (0.88 + 0.46 * t)
    # Deposits thin as the flow escapes into open water.
    for line, _ in lines:
        x, y = line[-1]
        radius = np.hypot(site.reach.x - x, site.reach.s - y)
        rank -= 0.94 * supply.branching * (1 - ramp(radius / (0.21 * run)))
    rank += (0.83 * site.wash + 0.24 * site.grain - 0.12 * site.rock) * (
        1 - 0.81 * surf
    )
    if supply.drift and supply.volume:
        rank += spit(site, supply) * 1.15
    bank = (
        0.22
        + 0.71 * surf
        + 1.72 * near**1.4
        + 0.35 * (1 - supply.branching)
        + (1 - surf * 0.65) * (5.2 * site.wash + 1.38 * site.grain - 0.63 * site.rock)
    )
    # A former course on the quieter side of the lobe survives in fragments
    # where newer levees have yet to bury it.
    if len(lines) > 1:
        start = lines[1][0][0]
        side = np.sign(start[0] - lines[1][0][-1, 0])
        old = site.path(
            "former pass",
            [
                start,
                start + [side * run * 0.24, run * 0.12],
                start + [side * run * 0.34, run * 0.34],
                start + [side * run * 0.7, run * 0.58],
            ],
            1.3,
        )
        gap, _ = site.distance([(old, 1.0)])
        bank -= 2.6 * supply.branching * ramp(1 - gap / (0.08 * run)) * (1 - near)
    ceiling = bank * ramp((site.offshore + 1250) / 1550)
    # On a deep shelf the smaller passes can still accumulate sediment
    # below their beds. Reserve the water column above each channel floor.
    floor = np.maximum(bed, -depth)
    room = np.maximum(0, ceiling - bed) - flow * np.maximum(0, ceiling - floor)
    return bed + spread(supply.retained, bed, bed + room, rank, site.reach.pitch**2)


def inlet(site: Shelf, drowning: float, resistance: float):
    """A tributary network carved into jointed upland before marine inundation."""
    y = site.reach.s
    rng = Stream(key(site.reach.seed, "drowned tributaries"))
    trunk = site.path(
        "trunk",
        [
            (520, -7200),
            (-540, -4400),
            (120, -2600),
            (-310, -1000),
            (360, 1300),
            (1200, 3200),
            (660, 6600),
        ],
        0.89,
    )
    lines = [(trunk, 1.0)]
    for i in range(9):
        sign = (-1) ** i
        h = rng.uniform(-600, 5200) - i * 500
        start = trunk[np.argmin(abs(trunk[:, 1] - h))]
        dx = sign * rng.uniform(1400, 4600)
        end = start + [dx, -rng.uniform(1450, 3850)]
        joint = start + [dx * 0.49, -rng.uniform(280, 1450)]
        lines.append(
            (site.path(f"creek {i}", [start, joint, end]), rng.uniform(0.17, 0.43))
        )
        side = joint + [dx * 0.44, rng.uniform(-400, 470)]
        lines.append((site.path(f"cove {i}", [joint, side]), 0.12))
    sides = site.tributaries(lines[1:])
    main, _ = site.distance(lines[:1])
    rock = site.rock
    depth = np.maximum(-site.offshore - 4100, 0) * 0.012
    bed = depth + 15 + 125 * rock**1.7 + 17 * site.wash + 2 * site.grain
    widening = 110 + 920 * ramp((y + 4900) / 6900)
    width = widening * (1.18 - resistance * rock * 0.93 + 0.26 * site.wash)
    # Combine the axial trough with narrower, steeper flooded side valleys.
    low = np.minimum((main / width) ** 1.52, sides / width**1.52)
    floor = 1.2 + 0.003 * (-y - 3200) + 19 * low + 9 * site.wash + 0.8 * site.grain
    valley = np.minimum(bed, floor) + 1.2 * site.grain + 3 * site.wash
    sea = (3300 - y + 1160 * site.wash + 2050 * (rock - 0.43)) * 0.023
    before = np.minimum(sea, valley)
    level = drowning
    flow = ramp((164 - main) / 95)
    z = before + flow * np.minimum(-7 - before, 0)
    return Landform(site, before, z, np.zeros_like(z), flow, level)
