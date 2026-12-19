"""Marine sources and directional force carried through shelves, coasts and rock."""

from collections.abc import Callable, Iterator
from dataclasses import dataclass
from math import ceil, cos, hypot, sin, tau

import contourpy
import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, Indices, identity, key
from atlas.generation.copperhead.catalogues.fields import MarineForce
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS, Continents, Surface
from atlas.generation.copperhead.catalogues.magic.fields import Locus, Pressure
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import Grid, gradient, smoothstep
from atlas.generation.copperhead.spatial import segments
from atlas.generation.copperhead.subjects import Distribution, Member
from atlas.generation.copperhead.transport import Arrivals, Medium
from atlas.generation.materials.rock import ROCKS

SLOPE_EPSILON = 1e-12

# V2's beam falls exponentially along its course and as a Gaussian across it.
FADE_M = 900_000.0
WIDTH_M = 50_000.0
SHELF_M = 350.0
LANES_PER_CELL = 6
HARDNESS = np.array([ROCKS[k].hardness for k in ROCK_KEYS])


@dataclass(frozen=True)
class Seabed:
    """The ground, rock and shores a beam meets on one map."""

    land: Continents
    surface: Surface
    rock: Indices
    shore: Field

    @property
    def wraps(self) -> bool:
        return self.land.scale.cylindrical

    def steering(self) -> tuple[Field, Field]:
        """Turn toward shallower water by the component of the depth gradient across a ray."""
        z = self.surface.heights
        # Smooth over the front to avoid steering by individual roughness samples.
        mode = ("nearest", "wrap" if self.wraps else "nearest")
        bed = ndi.gaussian_filter(np.minimum(z, 0), 1.5, mode=mode)
        gy, gx = gradient(bed)
        if self.wraps:
            gx[:, 0] = (bed[:, 1] - bed[:, -1]) * 0.5
            gx[:, -1] = (bed[:, 0] - bed[:, -2]) * 0.5
        # V2 evaluated the turn over a section of the beam. Integrate the
        # same response per metre, even when that section spans many cells.
        stride = WIDTH_M / self.surface.grid.step
        turn = np.where(z < 0, 0.3 / np.maximum(400, stride * np.hypot(gx, gy)), 0)
        return gx * turn, gy * turn

    def losses(self) -> Field:
        """The share of a beam lost in crossing one cell."""
        z = self.surface.heights
        shelf = smoothstep(900.0, 0.0, -z)
        rate = np.where(z > 0, 4 + 10 * HARDNESS[self.rock], 1 + 1.5 * shelf)
        return self.surface.grid.step / FADE_M * rate

    def yielding(self) -> tuple[Field, Field]:
        """How readily the floor breaks, and how fully a front bears on it.

        A broad bank breaks a front gradually. Focus work where it meets
        the shelf, including the approaches to constrictions.
        """
        shelf = smoothstep(1600.0, SHELF_M, -self.surface.heights)
        offshore = smoothstep(0.0, self.surface.grid.step, -self.shore)
        return 1.3 - HARDNESS[self.rock], shelf * offshore

    def medium(self) -> Medium:
        """What carries a beam: where it bends, where it fades and what it reflects from."""
        rates = np.stack((*self.steering(), self.losses()), axis=-1)
        edges = interfaces(self.land, self.surface)
        return Medium(self.surface.grid, rates, edges, wraps=self.wraps)


def sources(bed: Seabed, members: Callable[[Distribution], Iterator[Member]]) -> tuple[Locus, ...]:
    """Rank deep offshore sites in open water, with spacing across the seam."""
    land, surface, shore = bed.land, bed.surface, bed.shore
    scale = land.scale
    span = scale.span
    spacing = 0.22 * span
    grid = surface.grid
    kept: list[Locus] = []
    for sea in land.waters:
        if not sea.open:
            continue
        support = Distribution(
            identity(sea.id, "pressure"),
            sea.id,
            sea.geometry,
            sea.geometry.area,
            spacing / 3,
            0,
            0.4,
            0,
        )
        for member in members(support):
            x, y = member.nominal.x, member.nominal.y
            i = round((y - grid.y.item(0)) / grid.step)
            j = round((x - grid.x.item(0)) / grid.step)
            i, j = min(max(i, 0), len(grid.y) - 1), min(max(j, 0), len(grid.x) - 1)
            depth, offshore = -surface.heights.item(i, j), -shore.item(i, j)
            suitability = smoothstep(750.0, 3250.0, depth) * smoothstep(0.0, 0.08 * span, offshore)
            if suitability <= 0:
                continue
            rng = Stream(key(member.id, "emission"))
            if rng.unit() >= suitability:
                continue

            def distance(other: Locus, x: float = x, y: float = y) -> float:
                dx = abs(x - other.centre[0])
                return hypot(
                    min(dx, scale.width - dx) if scale.cylindrical else dx, y - other.centre[1]
                )

            if any(distance(other) < spacing for other in kept):
                continue
            bearing = rng.uniform(0, tau)
            arms = rng.integers(3, 7)
            angles = tuple(bearing + tau * (k + rng.uniform(-0.4, 0.4)) / arms for k in range(arms))
            strength = rng.uniform(0.8, 1.6) * (0.5 + 0.5 * suitability)
            width = min(WIDTH_M * rng.uniform(0.7, 1.4), offshore / 3)
            kept.append(Locus(member.id, (x, y), strength, width, angles))
    return tuple(kept)


def emit(sites: tuple[Locus, ...], grid: Grid, period: float | None) -> Field:
    """Resolve the section of each physical aperture lying inside this map."""
    x0, y0, x1, y1 = grid.centres
    step = grid.step
    if period is not None and grid.step * len(grid.x) >= period:
        # The transport grid wraps the entire aperture at the longitude cut.
        x0_clip, x1_clip = -np.inf, np.inf
    else:
        x0_clip, x1_clip = x0, x1
    beams = [np.empty((0, 6))]
    for tag, site in enumerate(sites):
        x, y = site.centre
        if period:
            x += period * round(((x0 + x1) * 0.5 - x) / period)
        radius = 3 * site.width_m
        if (
            x + radius < x0 - step
            or x - radius > x1 + step
            or y + radius < y0 - step
            or y - radius > y1 + step
        ):
            continue
        for angle in site.bearings:
            dx, dy = cos(angle), sin(angle)
            # Clip before sampling. A nested view can be much smaller than
            # the source and need only the outer shoulder of one beam.
            lo, hi = -radius, radius
            for centre, slope, left, right in ((x, -dy, x0_clip, x1_clip), (y, dx, y0, y1)):
                if abs(slope) > SLOPE_EPSILON:
                    a, b = (
                        (left - 0.5 * step - centre) / slope,
                        (right + 0.5 * step - centre) / slope,
                    )
                    lo, hi = max(lo, min(a, b)), min(hi, max(a, b))
                elif not left - 0.5 * step <= centre < right + 0.5 * step:
                    hi = lo
            if hi <= lo:
                continue
            n = ceil(LANES_PER_CELL * (hi - lo) / step)
            width = (hi - lo) / n
            offset = lo + (np.arange(n, dtype=np.float64) + 0.5) * width
            flux = site.strength * np.exp(-((offset / site.width_m) ** 2)) * width / step
            beams.append(
                np.column_stack(
                    (
                        (x - x0 - offset * dy) / step + 0.5,
                        (y - y0 + offset * dx) / step + 0.5,
                        np.full(n, dx),
                        np.full(n, dy),
                        flux,
                        np.full(n, tag),
                    )
                )
            )
    return np.vstack(beams)


def interfaces(land: Continents, surface: Surface) -> Field:
    """Use vector shorelines so a thin island between wet cell centres still screens a beam."""
    grid = surface.grid
    lines = contourpy.contour_generator(grid.x, grid.y, surface.heights).lines(-SHELF_M)
    contours = [np.column_stack((a[:-1], a[1:])) for a in lines if isinstance(a, np.ndarray)]
    coast = segments(land.coast)
    shelf = np.vstack(contours) if contours else np.empty((0, 4))

    def interface(lines: Field, reflection: float, absorption: float) -> Field:
        start = [grid.x.item(0), grid.y.item(0)] * 2
        return np.column_stack(
            (
                (lines - start) / grid.step + 0.5,
                np.full(len(lines), reflection),
                np.full(len(lines), absorption),
            )
        )

    return np.vstack((interface(coast, 0.58, 0.31), interface(shelf, 0.22, 0.13)))


def propagate(
    bed: Seabed, sites: tuple[Locus, ...], period: float | None, parent: Pressure | None = None
) -> Pressure:
    grid = bed.surface.grid
    starts = emit(sites, grid, period)
    if parent:
        starts = np.vstack((starts, parent.arrivals.inflow(grid)))
    # Use the original beam as the reference at every scale. Resetting
    # tolerance at each crop repeatedly revives spent reflected branches.
    resolution = max((s.strength for s in sites), default=1.0) * 0.005 / LANES_PER_CELL
    paths = bed.medium().carry(starts, resolution)
    # Incoming lanes are known only to within the parent footprint.
    # Integrate over that uncertainty, up to the scale of a beam fold.
    aperture = min(WIDTH_M * 0.06, 0.65 * parent.arrivals.step) if parent else 0.0
    return field(sites, paths, bed.surface.heights, hypot(1.2, aperture / grid.step))


def field(sites: tuple[Locus, ...], paths: Arrivals, z: Field, sigma: float) -> Pressure:
    """Sum travelling flux while preserving opposing arrivals from the same source."""
    grid = paths.grid
    shape = (len(grid.y), len(grid.x))
    a = paths.rows
    labels = a[:, 0].astype(np.int64)

    # Integrate the sampled lanes over a local footprint. Resolve a
    # narrower beam at finer spacing without mixing land and water.
    wet = z < 0
    mode = ("nearest", "wrap" if paths.wraps else "nearest")

    def average(v: Field) -> Field:
        return ndi.gaussian_filter(v, sigma, mode=mode)

    fraction = average(wet.astype(float))
    support = np.where(wet, fraction, 1 - fraction)

    def total(v: Field) -> Field:
        values = (
            np.bincount(labels, weights=v, minlength=shape[0] * shape[1])
            .reshape(shape)
            .astype(np.float64)
        )

        return np.where(wet, average(values * wet), average(values * ~wet)) / support

    intensity = total(a[:, 2])
    x, y = total(a[:, 3]), total(a[:, 4])
    # The doubled angle measures alignment regardless of sign. Remove
    # the common travelling component so a right-angle crossing is not
    # mistaken for head-on opposition.
    weight = np.hypot(a[:, 3], a[:, 4])
    u = total((a[:, 3] ** 2 - a[:, 4] ** 2) / weight)
    v = total(2 * a[:, 3] * a[:, 4] / weight)
    standing = np.maximum(0.0, 0.5 * (intensity**2 + u * u + v * v) - x * x - y * y)
    opposition = np.divide(standing, intensity, out=np.zeros_like(x), where=intensity > 0)
    absorption = total(a[:, 5] + a[:, 6])
    return Pressure(sites, paths, intensity, x, y, opposition, absorption, sigma)


def excavate(layer: Pressure, bed: Seabed) -> tuple[Field, Field]:
    """Concentrated losses and standing fronts crush the receiving seabed."""
    mode = ("nearest", "wrap" if layer.arrivals.wraps else "nearest")
    load = ndi.gaussian_filter(layer.absorption + 0.14 * layer.opposition, 1.5, mode=mode)
    weakness, coverage = bed.yielding()
    work = load * weakness
    return -coverage * 400 * work / (work + 0.12), coverage


def resistance(intensity: Field) -> Field:
    """Travelling Pressure resists the near-surface wind."""
    return 1.0 / (1.0 + 1.5 * intensity)


def marine_force(
    layer: Pressure, terrain: Grid, shore: Field, stations: Grid, coast: Field
) -> MarineForce:
    """Keep direction and magnitude together when reducing a coastal footprint."""
    wet = shore <= 0
    wraps = layer.arrivals.wraps

    def at_sea(values: Field) -> Field:
        return np.where(wet, values, 0.0)

    peak = stations.strongest(terrain, at_sea(layer.intensity), wraps=wraps)
    east, north = stations.strongest_vector(
        terrain, at_sea(layer.flux_x), at_sea(layer.flux_y), wraps=wraps
    )
    return MarineForce(layer.origins(shore), np.where(coast <= 0, peak, 0.0), east, north)
