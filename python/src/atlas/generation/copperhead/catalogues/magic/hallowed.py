"""Sanctity spreads along anchor links. A breach limits the whole enclosure."""

from collections.abc import Callable, Iterator
from dataclasses import dataclass
from functools import cached_property
from math import hypot, sqrt
from math import pow as power

import numpy as np
from scipy import ndimage as ndi
from scipy.sparse import coo_matrix
from scipy.sparse.linalg import spsolve
from shapely import box

from atlas.generation.copperhead.arrays import Field, Indices, Mask, identity, key
from atlas.generation.copperhead.catalogues.fields import Drift
from atlas.generation.copperhead.catalogues.geography import Structure
from atlas.generation.copperhead.catalogues.landforms.definition import Feature, Landforms
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import (
    Grid,
    accommodate,
    finer,
    gaussian,
    smoothstep,
)
from atlas.generation.copperhead.patches import Deformation, Window
from atlas.generation.copperhead.subjects import Distribution
from atlas.generation.materials.crust import CRUSTS
from atlas.generation.materials.rock import ROCKS, Rock

from .medium import Axis, Frame, Habitat, Model, Path, Pattern, Style, path

REFERENCE_M = 32_000.0
REFERENCE_SAMPLES = 192
FLANK_SAMPLES = 13
WALL_SAMPLES = 2
# A wake mixes away sideways at a steady angle, so its length follows the width of the sanctuary.
WAKE_SPREAD = 0.25
WAKE_CALM = 0.7
WAKE_PROBES = 12
# An enclosed sea has nowhere to send the last of the blocked flow.
SCREEN = 1e-4
TINY = 1e-12


def links(f: Frame, density: int, range_m: float) -> tuple[Field, tuple[Path, ...]]:
    scale = f.extent_m / REFERENCE_M
    rng = Stream(key(f.source, "sanctuaries"))
    n = (13, 26, 42)[density]
    # Inhibit sites in the immediate neighbourhood of an existing anchor.
    # The intercepted links below can form several nested circuits.
    sites = [f.origin]
    for _ in range(n * 3):
        x = rng.normal(f.origin[0], 6520 * scale)
        y = rng.normal(f.origin[1], 5220 * scale)
        if (
            abs(x - f.origin[0]) < 13200 * scale
            and abs(y - f.origin[1]) < 13200 * scale
            and all((x - a) ** 2 + (y - b) ** 2 > (9000 * scale) ** 2 / n for a, b in sites)
        ):
            sites.append((x, y))
        if len(sites) == n:
            break
    centres = np.array(sites)
    power = 0.5 + 0.5 * rng.units(len(centres))
    stock = np.zeros_like(f.x)
    routes: list[Path] = []
    for i, (x, y) in enumerate(sites):
        weight = power.item(i)
        stock = np.maximum(
            stock, weight * np.exp(-((f.x - x) ** 2 + (f.y - y) ** 2) / (weight * 940 * scale) ** 2)
        )
        for j in range(i):
            q = centres[j, :]
            vec = q - centres[i, :]
            length = float(np.linalg.norm(vec))
            if length > range_m * scale * (0.53 + 0.54 * min(weight, power.item(j))):
                continue
            midpoint = q - vec * 0.5
            # A closer compatible anchor intercepts the connection.
            if np.any(np.linalg.norm(centres - midpoint, axis=1) < 0.47 * length):
                continue
            t = np.linspace(0, 1, 29)
            offset = ndi.gaussian_filter1d(rng.units(len(t)) - 0.5, 2.8)
            normal = np.array([-vec.item(1), vec.item(0)])
            points = centres[i, :] + np.outer(t, vec) + np.outer(np.sin(np.pi * t) * offset, normal)
            routes.append(
                path(f.source, f"link/{i}/{j}", points, 480 * scale, weight * power.item(j))
            )
    return stock, tuple(routes)


def strands(f: Frame, old: tuple[Path, ...]) -> tuple[Path, ...]:
    """Follow the course past the window. Split around small local obstructions."""
    edges = box(*f.grid.centres).buffer(f.step * 14)
    children: list[Path] = []
    for route in old:
        if not edges.intersects(route.geometry):
            continue
        rng = Stream(key(route.id, f"strands/{f.step}"))
        line = route.geometry
        for i, d in enumerate(np.arange(0.0, line.length, 46 * f.step)):
            # A leg can enter the crop although its first station is outside.
            if edges.distance(line.interpolate(float(d))) > 46 * f.step:
                continue
            steps = np.linspace(d, min(d + 46 * f.step, line.length), 25)
            xy = np.array([(p.x, p.y) for p in (line.interpolate(float(s)) for s in steps)])
            tangent = np.gradient(xy, axis=0)
            normal = np.column_stack((-tangent[:, 1], tangent[:, 0]))
            bend = ndi.gaussian_filter1d(rng.units(len(steps)) - 0.5, 2)
            pts = xy + normal * (
                rng.uniform(-8, 8)
                * np.sin(np.linspace(0, np.pi, len(steps)))[:, None]
                * (0.78 + bend[:, None])
            )
            children.append(
                path(route.id, f"strand/{f.step}/{i}", pts, 2 * f.step, route.domain.force * 0.82)
            )
    return (*old, *children)


def enclosure(boundary: Field) -> Field:
    """Highest link strength at which each cell has no open route to the outside."""
    held = np.zeros_like(boundary)
    for level in np.linspace(0.06, 0.96, 16):
        regions, count = ndi.label(boundary < level)
        inside = np.ones(count + 1, dtype=bool)
        inside[0] = False
        inside[regions[[0, -1], :]] = False
        inside[regions[:, [0, -1]]] = False
        held[inside[regions]] = level
    return held


def openings(obstacle: Field, protected: Field) -> Field:
    """A sealed interior cannot receive its own diverted force."""
    return (1 - obstacle) ** 2 * (1 - smoothstep(0.05, 0.38, protected))


def divert(blocked: Field, capacity: Field, spread: Callable[[Field], Field]) -> Field:
    """Split each intercepted parcel between the flanks it can reach."""
    return capacity * spread(blocked / (spread(capacity) + 1e-6))


def flank_width(extent_m: float, step: float) -> float:
    # Integrate the physical spreading length over a terrain sample.
    return hypot(FLANK_SAMPLES * extent_m / REFERENCE_SAMPLES / step, 0.5)


def obstacle_strength(sanctity: Field, width: float, *, wraps: bool) -> Field:
    """Stress acts across a physical wall thickness even in a very fine crop."""
    sigma = width * WALL_SAMPLES / FLANK_SAMPLES
    if wraps:
        return ndi.gaussian_filter(sanctity, sigma, mode=("nearest", "wrap"))
    return gaussian(sanctity, sigma)


@dataclass(frozen=True)
class Diversion:
    """Intercept signed work and return it to permeable flanks on this grid."""

    protected: Field
    land: Field
    width: float
    wraps: bool

    def split(self, incident: Field, intercept: Field) -> tuple[Field, Field]:
        blocked = incident * intercept
        if not np.any(blocked):
            return blocked, blocked
        protected, land, width, wraps = self.protected, self.land, self.width, self.wraps

        def blur(field: Field, sigma: float) -> Field:
            return ndi.gaussian_filter(
                field, sigma, mode=("constant", "wrap" if wraps else "constant")
            )

        # The rim is permeable ground immediately beside protected ground.
        # An open flank has room to take strain. A pinhole surrounded by
        # strong links has very little, even when the hole itself is permeable.
        free = land * openings(protected, protected)
        rim = free * blur(protected, width / 2) * blur(free, width) ** 2
        return blocked, divert(blocked, rim, lambda field: blur(field, 2 * width))

    def __call__(self, incident: Field) -> Field:
        blocked, received = self.split(incident, self.protected)
        return incident - blocked + received


def barrier(sanctity: Field, *, wraps: bool) -> Diversion:
    """A sanctuary as warmth and cold meet it on the climate stations."""
    ward = smoothstep(0, 0.6, sanctity)
    return Diversion(ward, np.ones_like(ward), 1.0, wraps)


@dataclass(frozen=True)
class Wall:
    """One sanctuary on the terrain grid."""

    window: Window
    strength: Field
    width: float
    wraps: bool
    inherited: bool


def wall(window: Window, sanctity: Field, dry: Field, spread: tuple[float, bool, bool]) -> Wall:
    width, wraps, inherited = spread
    strength = obstacle_strength(sanctity, width, wraps=wraps) * window.read(dry)
    return Wall(window, strength, width, wraps, inherited)


@dataclass(frozen=True)
class Shell:
    """Every sanctuary on a map, as moving ground meets them.

    The ground inside stays still. The same metres pile up along the open rim.
    """

    walls: tuple[Wall, ...]
    dry: Field

    @cached_property
    def whole(self) -> tuple[Field, Field]:
        return self.coverage(self.walls)

    @cached_property
    def established(self) -> tuple[Field, Field]:
        return self.coverage(tuple(w for w in self.walls if w.inherited))

    def coverage(self, walls: tuple[Wall, ...]) -> tuple[Field, Field]:
        """Overlapping circuits share a single load at the strongest local sanctity."""
        strength = np.zeros_like(self.dry)
        total = np.zeros_like(self.dry)
        for w in walls:
            local = w.window.read(strength)
            np.maximum(local, w.strength, out=local)
            w.window.read(total)[:] += w.strength
        np.divide(strength, total, out=total, where=total > 0)
        return strength, total

    def turn(self, heights: Field, step: float, arriving: Deformation) -> Field | None:
        """Metres to add to ground that has already moved. None where nothing was met."""
        blocked, received = np.zeros_like(heights), np.zeros_like(heights)
        carried: Field | None = None
        for w in self.walls:
            # An established sanctuary already turned the parent's broad change,
            # so it resolves a finer rim. A new one meets only what this map adds.
            broad = arriving.broad if w.inherited else None
            # New walls cannot close an outlet the parent's load already used.
            strength, share = self.whole if broad is None else self.established
            diversion = Diversion(
                w.window.read(strength), w.window.read(self.dry), w.width, w.wraps
            )
            incident = arriving.metres if broad is None else broad
            load, diverted = diversion.split(
                w.window.read(incident), w.strength * w.window.read(share)
            )
            if not np.any(load):
                continue
            if broad is None:
                w.window.read(blocked)[:] += load
                w.window.read(received)[:] += diverted
            else:
                if carried is None:
                    carried = np.zeros_like(heights)
                w.window.read(carried)[:] += diverted - load
        if carried is not None:
            # Filter after diversion so a broad ridge can resolve a fine rim.
            received += finer(carried, step, arriving.parent_step, self.dry)
        if not np.any(received) and not np.any(blocked):
            return None
        return accommodate(heights - blocked, received) - blocked


@dataclass(frozen=True)
class Side:
    """One of the four faces between every cell and its neighbour."""

    dx: int
    dy: int
    near: Indices
    edge: Mask
    # What the open face passes, and the flow that can no longer use it.
    ease: Field
    lost: Field


def equalize(sides: list[Side], backing: Field) -> Field:
    """The pressure at which every cell passes on what it receives. It is zero off the map."""
    cells = np.arange(backing.size)
    total = np.full(backing.shape, SCREEN)
    rows, cols, values = [cells], [cells], [np.zeros(0)]
    for side in sides:
        total += side.ease
        inside = ~side.edge.ravel()
        rows.append(cells[inside])
        cols.append(side.near.ravel()[inside])
        values.append(-side.ease.ravel()[inside])
    values[0] = total.ravel()
    matrix = coo_matrix(
        (np.concatenate(values), (np.concatenate(rows), np.concatenate(cols))),
        shape=(backing.size, backing.size),
    )
    return np.asarray(spsolve(matrix.tocsc(), backing.ravel()), dtype=np.float64)


@dataclass(frozen=True)
class Parting:
    """Wind and water meeting protected ground.

    The stream splits upwind, speeds past both flanks and leaves a calm lee.
    The ward also covers `margin` stations around the map, where a sanctuary
    next door still turns the flow.
    """

    ward: Field
    margin: int
    wraps: bool

    def __call__(self, flow: Drift, clear: Field) -> Drift:
        """Turn a flow over the ground it can cross: everywhere for wind, the sea for currents."""
        if not np.any(self.ward):
            return flow

        def widen(field: Field) -> Field:
            return np.pad(field, self.margin, mode="edge")

        wide = Drift(widen(flow.east), widen(flow.north))
        share = (1 - self.ward) * (1 - WAKE_CALM * self.lee(wide))
        turned = self.around(wide, share, widen(clear))
        edge = self.margin
        inner = np.s_[edge:-edge, edge:-edge] if edge else np.s_[:, :]
        return Drift(turned.east[inner], turned.north[inner])

    def lee(self, flow: Drift) -> Field:
        """The calm behind a sanctuary closes as the stream beside it mixes in."""
        rows = len(self.ward)
        cols = self.ward.size // rows
        grid = Grid.cover((0, 0, cols, rows), 1.0)
        x, y = grid.points()
        heading, calm = flow.heading, np.zeros_like(self.ward)
        for i in range(WAKE_PROBES):
            distance = power(max(rows, cols) / 2, i / (WAKE_PROBES - 1))
            mode = ("constant", "wrap" if self.wraps else "constant")
            mixed = ndi.gaussian_filter(self.ward, WAKE_SPREAD * distance, mode=mode)
            u, v = x - distance * heading.east, y - distance * heading.north
            np.maximum(calm, grid.linear(mixed, u, v, wraps=self.wraps), out=calm)
        return calm

    def around(self, flow: Drift, share: Field, clear: Field) -> Drift:
        """Pressure builds where the stream is blocked and drives it around the obstacle."""
        east, north = flow.east, flow.north
        height = len(share)
        width = share.size // height
        rows: Indices = np.arange(height)[:, None]
        cols: Indices = np.arange(width)
        sides: list[Side] = []
        backing = np.zeros_like(share)
        for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            i, j = np.broadcast_arrays(rows + dy, (cols + dx) % width if self.wraps else cols + dx)
            row = np.clip(i, 0, height - 1)
            col = np.clip(j, 0, width - 1)
            edge = np.not_equal(row, i) | np.not_equal(col, j)
            near = np.asarray(row * width + col, dtype=np.int64)
            beside = share.take(near)
            passage = np.minimum(clear, clear.take(near))
            ease = passage * 2 * share * beside / (share + beside + TINY)
            outward = 0.5 * (dx * (east + east.take(near)) + dy * (north + north.take(near)))
            backing += (share * passage - ease) * outward
            sides.append(Side(dx, dy, near, edge, ease, (ease - passage) * outward))
        pressure = equalize(sides, backing)
        here = pressure.reshape(share.shape)
        for side in sides:
            beyond = np.where(side.edge, 0.0, pressure.take(side.near))
            change = 0.5 * (side.lost + side.ease * (here - beyond))
            east, north = east + side.dx * change, north + side.dy * change
        return Drift(east, north)


def hallowed(f: Frame) -> Pattern:
    population, reach, damage = f.style
    if f.prior:
        anchors = f.carried("anchors")
        network = strands(f, f.paths())
    else:
        anchors, network = links(f, population, (5100, 7850, 12500)[reach])
    wear = f.noise("breaks", 2350 * f.extent_m / REFERENCE_M) + 0.35 * f.noise(
        "local flaws", f.step * 12
    )
    land = None
    if f.bedrock is not None:
        bed = f.bedrock
        land = bed.land if bed.grade_m is None else bed.land * (bed.grade_m >= 0)
        anchors *= land
        wear += 0.24 * bed.faults + 0.12 * (bed.jointing - bed.hardness)
    integrity = 1 - smoothstep(0.63, 0.94, wear + (0.0, 0.18, 0.45)[damage])
    line = gaussian(f.lines(network), 1.12)
    edge = (1 - np.exp(-5 * line)) * integrity
    if land is not None:
        edge *= land
    closed = enclosure(edge)
    # Closed paths strengthen the edges supporting them. Open arms still conduct.
    binding = ndi.maximum_filter(closed, 7)
    wall = edge * (0.86 + 0.68 * binding * (1 - edge))
    interior = enclosure(wall)
    if f.prior:
        # A partial loop in this crop can belong to a whole enclosing circuit.
        interior = np.maximum(interior, f.carried("interior"))
        wall = np.maximum(wall, 0.57 * f.carried("boundary") * integrity)
    if land is not None:
        interior *= land
        wall *= land
    sanctuary = np.maximum(np.maximum(interior, wall), anchors)
    return Pattern(
        {
            "sanctity": sanctuary,
            "anchors": anchors,
            "boundary": wall,
            "interior": interior,
            "permeability": 1 - sanctuary,
        },
        wall * (0.35 + binding),
        network,
    )


HALLOWED = Model(
    "Hallowed",
    "sanctity",
    (
        Axis("Anchors", ("Scattered anchors", "Clustered anchors", "Crowded anchors")),
        Axis("Reach", ("Local links", "Long links", "Far links")),
        Axis("Condition", ("Intact", "Weak links", "Breached")),
    ),
    hallowed,
    0.18,
    0.025,
)


def supports(st: Structure, _forms: Landforms) -> Iterator[Distribution]:
    """Persistent anchors favour competent ground, with no settlement prerequisite."""
    for block in st.blocks:
        crust = CRUSTS[block.domain.crust]
        area = block.geometry.area
        if crust.marine or not area:
            continue
        stability = sum(part.share * ROCKS[part.key].competence for part in crust.suite)
        span = sqrt(area)
        yield Distribution(
            identity(block.id, f"hallowed/{st.seed}"),
            block.id,
            block.geometry,
            area * 0.055 * stability,
            spacing_m=span * 0.65,
            uncertainty_m=span * 0.15,
            concentration=0.55,
            clustering=0.4,
        )


def suitability(rock: Rock, fracture: float, height: float | None) -> float:
    if height is None or height < 0:
        return 0.0
    return ROCKS[rock].competence / (1 + fracture)


def style(seed: int, _host: Feature | None, rock: Rock, fracture: float) -> Style:
    rng = Stream(seed)
    bed = ROCKS[rock]
    density = int(rng.unit() < bed.competence) + int(rng.unit() < 1 - bed.jointing)
    reach = int(rng.unit() < bed.bedding) + int(rng.unit() < bed.competence)
    damage = int(rng.unit() < fracture) + int(rng.unit() < bed.jointing)
    return density, reach, damage


SANCTUARIES = Habitat(
    HALLOWED,
    supports,
    suitability,
    style,
    "anchor",
    apron=12,
    growth=14,
    samples_per_cell=1,
    samples_per_source=REFERENCE_SAMPLES,
)


ICE_BARRIER = 0.5


def ice_barrier(sanctity: Field) -> Mask:
    """A grounded flow has to find a descending path outside the ward."""
    return sanctity >= ICE_BARRIER
