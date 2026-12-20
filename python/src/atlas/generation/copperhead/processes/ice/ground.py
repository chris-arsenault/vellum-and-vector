"""Accumulation, flowing sections and the work left by two climates."""

from dataclasses import dataclass
from math import pow as power

import numpy as np
import shapely as geo
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, Indices, Mask, key
from atlas.generation.copperhead.catalogues.glaciers import CAP, TONGUE, Controls
from atlas.generation.copperhead.chance import Spectrum
from atlas.generation.copperhead.grid import Grid, finer, fractal2d, smoothstep
from atlas.generation.copperhead.patches import Deformation
from atlas.generation.copperhead.products.climate import Temperature, WorldPast
from atlas.generation.copperhead.products.ice import Ice, Instructions
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.spatial import union

from .flow import Flow, Laws, Network, downhill


@dataclass(frozen=True)
class Climate:
    air: Temperature
    rain_mm: Field
    exposure: Field
    past: WorldPast


@dataclass(frozen=True)
class Ground:
    surface: Surface
    marine: Mask
    erodibility: Field
    laws: Laws
    wraps: bool
    seed: int = 0

    def mobility(self) -> Field:
        """Basal roughness biases alternative descending paths along the same valley."""
        grid = self.surface.grid
        grain = fractal2d(
            *grid.points(),
            key(self.seed, "ice bed"),
            Spectrum(24000.0, hurst=0.55),
            pixel_span=grid.step,
        )
        return 2.6 * grain * power(24000.0 / grid.step, 0.55) + self.erodibility


@dataclass(frozen=True)
class Section:
    thickness: Field
    cap: Mask
    cut: Field


@dataclass(frozen=True)
class Work:
    active: Section
    stream: Flow
    retained: Field
    former: Field
    ground_charge: Field
    sea: Field
    inherited: Field
    change: Deformation
    deposits: Field


def components(mask: Mask, *, wraps: bool) -> Indices:
    labels = np.zeros(mask.shape, dtype=np.int64)
    ndi.label(mask, structure=np.ones((3, 3)), output=labels)
    if wraps:
        # Merge the labels that touch along the cylindrical cut.
        root = np.arange(labels.max() + 1)
        for j in np.flatnonzero(mask[:, 0]):
            for other in map(int, labels[max(0, j - 1) : j + 2, -1]):
                if other and root[other] != root[labels[j, 0]]:
                    root[root == root[other]] = root[labels[j, 0]]
        labels = root[labels]
    return labels


def caps(mask: Mask, grid: Grid, *, wraps: bool) -> Mask:
    labels = components(mask, wraps=wraps)
    sizes = np.bincount(labels.ravel()) * (grid.step / 1000) ** 2
    return mask & (sizes[labels] >= CAP.area_km2)


def section(bed: Ground, flow: Flow, snow: Field, c: Controls) -> Section:
    height = bed.surface.heights
    step = bed.surface.step
    mode = ("nearest", "wrap" if bed.wraps else "nearest")
    retained = np.maximum(0.0, snow - bed.laws.basal)
    cap = caps(retained > 0, bed.surface.grid, wraps=bed.wraps)
    gathered = flow.gross / step**2
    feed = flow.supported / step**2
    axis = (feed > 0) & ~bed.marine & ~bed.laws.barrier
    # The sides of a valley limit the width a given discharge can fill.
    relief = ndi.maximum_filter(height, size=3, mode=mode) - height
    fan = TONGUE.spread(relief, gathered)
    width = (0.45 + c.density) * np.cbrt(flow.gross) * 4
    survival = np.divide(feed, gathered, out=np.zeros_like(feed), where=gathered > 0)
    radius = width * (1 + 2 * fan) * np.cbrt(survival)
    core = TONGUE.depth(width, feed)
    # Interpolate the section of the nearest flowing trunk into its flanks.
    distance, nearest = ndi.distance_transform_edt(~axis, return_indices=True)
    j, i = nearest[0, :, :], nearest[1, :, :]
    reach = radius[j, i]
    fraction = distance * step / np.maximum(reach, np.finfo(float).eps)
    floor = smoothstep(1.0, 0.35, fraction)
    trunk = np.maximum(0, core[j, i] * floor - np.maximum(0, height - height[j, i]))
    # A connected cap thickens away from the margins.
    pad = np.pad(cap, ((1, 1), (0, 0)))
    interior = ndi.distance_transform_edt(pad)[1:-1] * step
    dome = CAP.depth(interior, ndi.gaussian_filter(retained, 1.0, mode=mode))
    # Only empty ground can borrow ice laterally. A melted flow has spent its supply.
    supply = np.where(gathered > 0, 0.0, feed[j, i] * floor)
    flank = np.maximum(0.0, supply - bed.laws.basal)
    fraction = np.divide(flank, supply, out=np.zeros_like(feed), where=supply > 0)
    trunk *= np.where(axis, 1.0, np.sqrt(fraction))
    thickness = np.where(cap, dome, trunk)
    thickness = np.where(bed.marine | bed.laws.barrier, 0.0, thickness)
    relief_above_floor = np.maximum(0, height - height[j, i]) * floor
    # Little work under stagnant sheet ice. Concentrated outlets cut deeply.
    sliding = np.tanh((gathered - snow).clip(min=0)) * smoothstep(0.0, 0.012, relief / step)
    work = np.where(
        cap,
        CAP.cut * dome * (0.06 + 0.94 * sliding),
        TONGUE.cut * trunk + 0.76 * relief_above_floor,
    )
    cut = np.where(thickness > 0, work * bed.erodibility * bed.laws.sliding(flow.charge), 0.0)
    return Section(thickness, cap, cut)


def drift(network: Network, cut: Field, cover: Field, height: Field) -> Field:
    """Carry debris to the ice margin. Steep forelands pass more load downstream."""
    target = network.target
    moving = network.moving
    slope = (height.ravel() - height.ravel()[target]) / network.grid.step
    room = ndi.maximum_filter(cut, size=3).ravel() * 0.45
    load = cut.ravel() * 0.28
    deposited = np.zeros_like(load)
    for front in network.layers(moving):
        next_cells = target[front]
        leave = np.where(cover.ravel()[front] > 0, 0.0, 0.8 / (1 + 60 * slope[front]))
        deposited[front] = np.minimum(
            room[front], np.where(moving[front], load[front] * leave, load[front])
        )
        np.add.at(load, next_cells, load[front] - deposited[front])
    return deposited.reshape(cut.shape)


def allowed(bed: Ground, edits: Instructions) -> Mask:
    mask = ~(bed.marine | bed.laws.barrier)
    grid = bed.surface.grid
    if edits.footprint is not None:
        mask &= geo.intersects_xy(edits.footprint, *grid.points())
    if edits.protected:
        mask &= ~geo.intersects_xy(union(edits.protected), *grid.points())
    return mask


FIRN_BALANCE_M = 0.06
ALPINE_HEIGHT_M = 350.0
ALPINE_SNOW_M = 0.18


def balance(bed: Ground, climate: Climate, c: Controls) -> tuple[Field, Field, Field]:
    mean, swing = climate.air.mean_c, climate.air.seasonal_range_c
    summer = c.summer(mean, swing)
    snow = climate.rain_mm * 0.001 * np.clip((5 - mean) / 12, 0, 1)
    budget = snow - 0.075 * np.maximum(0, summer - c.freezing_c)
    active = np.where((budget > FIRN_BALANCE_M) & (summer < c.freezing_c + 4), budget, 0.0)
    past = climate.past.glacial_maximum
    cold = c.past_cooling(mean, past.summer_cooling_c)
    old_snow = snow * past.rain
    alpine = (
        (bed.surface.heights > ALPINE_HEIGHT_M)
        & (old_snow > ALPINE_SNOW_M)
        & (summer < c.freezing_c + cold / 6)
    )
    sheet = (
        np.maximum(0, c.freezing_c + cold + 4 - summer) * 0.05
        if past.summer_cooling_c > 0
        else np.zeros_like(mean)
    )
    former = np.maximum(sheet, np.where(alpine, old_snow, 0.0))
    sea = c.sea(summer, mean - swing * 0.5, climate.exposure)
    return active, former, sea


def work(
    bed: Ground, climate: Climate, c: Controls, edits: Instructions, parent: Ice | None
) -> Work:
    grid = bed.surface.grid
    height = bed.surface.heights
    present, old, sea = balance(bed, climate, c)
    permitted = allowed(bed, edits)
    dry = ~(bed.marine | bed.laws.barrier)
    present *= dry
    episode = climate.past.glacial_maximum
    old *= dry & (height >= episode.sea_level_m)
    for pin in edits.pins:
        shape = pin.geometry
        if isinstance(shape, geo.LineString):
            if parent is None or not any(
                s.id == pin.id and s.pinned for s in parent.glaciers.resolved
            ):
                vertices = geo.get_coordinates(shape)
                heights = bed.surface.sample(vertices[:, 0], vertices[:, 1], wraps=bed.wraps)
                if np.any(np.diff(heights) > 0):
                    raise ValueError("Pinned glaciers must travel downhill")
            shape = shape.buffer(grid.step * 0.6)
        pinned = geo.intersects_xy(shape, *grid.points()) & dry
        present[pinned] = np.maximum(present[pinned], 0.35)
    target = downhill(height, bed.laws.barrier, wraps=bed.wraps, mobility=bed.mobility())
    network = Network(grid, target, dry, bed.laws)
    mean = climate.air.mean_c
    history = network.route(old, c.ablation(mean - c.past_cooling(mean, episode.summer_cooling_c)))
    former = section(bed, history, old, c)
    stream = network.route(present, c.ablation(mean), parent)
    active = section(bed, stream, present, c)
    # Snow that melts on contact with bare ground never enters a glacier.
    local_thaw = (stream.supported <= 0) & (stream.gross <= present * grid.step**2)
    present[local_thaw] = 0
    cut = np.maximum(former.cut, active.cut) * permitted
    cover = np.maximum(former.thickness, active.thickness)
    memory = np.maximum(history.ground_charge, stream.ground_charge)
    if parent:
        memory = np.maximum(memory, parent.read(parent.ground_charge, grid))
    carried = drift(network, cut, cover, height)
    deposits = carried * permitted
    change = deposits - cut
    inherited = np.zeros_like(change)
    if parent is None:
        return Work(
            active,
            stream,
            present,
            former.thickness,
            memory,
            sea,
            inherited,
            Deformation(change),
            deposits,
        )
    inherited = parent.read(parent.displacement, grid) * permitted
    previous = parent.grid.step
    support = permitted.astype(float)
    fine = finer(change, grid.step, previous, support)
    held = parent.read(parent.deposits_m, grid) * permitted
    deposits = np.maximum(0, held + finer(deposits, grid.step, previous, support))
    return Work(
        active,
        stream,
        present,
        former.thickness,
        memory,
        sea,
        inherited,
        Deformation(fine, change, previous),
        deposits,
    )
