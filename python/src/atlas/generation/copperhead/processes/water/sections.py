"""Sample river sections over bounded parts of the incoming terrain."""

from dataclasses import dataclass
from functools import cached_property
from math import hypot, tanh
from math import pow as power

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from scipy.spatial import cKDTree

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.catalogues.river_work import (
    Contact,
    Geology,
    Valley,
    lowering,
    valley,
)
from atlas.generation.copperhead.catalogues.water import RiverWork
from atlas.generation.copperhead.chance import Spectrum, noise
from atlas.generation.copperhead.grid import Grid, Repose, smoothstep
from atlas.generation.copperhead.patches import Window
from atlas.generation.copperhead.products.water import Cascade, Profile, River
from atlas.generation.copperhead.spatial import Geometry

from .routing import Ground


@dataclass(frozen=True)
class Section:
    river: River
    form: Valley
    contact: Contact
    floor: float
    flank: float

    @cached_property
    def sweep(self) -> Field | None:
        if not self.form.retreat:
            return None
        p = self.river.profile
        incision = np.maximum(p.original - p.level, 0.0)
        return self.form.migration(self.contact, incision, p.along.item(-1))

    @property
    def extent(self) -> float:
        extra = float(self.sweep.max()) if self.sweep is not None else 0.0
        return 2 * (self.floor + self.flank + extra)

    def banks(self, seed: int, s: "Samples", grain: Field, bank: Field, spacing: float) -> Field:
        floor = self.floor * np.exp(1.6 * bank + 0.65 * grain)
        if self.sweep is None:
            return floor
        # Move the old valley axis relative to the surveyed river. Sample once per
        # station so a bend gains room on one bank and gives it up on the other.
        p = self.river.profile
        wavelength = 3 * (self.floor + float(np.mean(self.sweep)))
        bends = noise(seed, "canyon migration", p.xy, Spectrum(wavelength, hurst=0.8), spacing)
        drift = np.interp(s.along, p.along, np.tanh(7 * bends))
        reach = np.interp(s.along, p.along, self.sweep)
        width, _ = self.river.dimensions
        side = np.tanh(s.cross / width)
        return floor + reach + side * drift * (reach + 0.32 * floor)

    @classmethod
    def design(cls, r: River, material: Geology, controls: RiverWork) -> "Section":
        p = r.profile
        cell = r.cells.item(len(r.cells) // 2)
        site = material.contact(cell, p.descent)
        width, _ = r.dimensions
        # Short steps at a new confluence can be flat even in a deep canyon.
        # Use the surrounding walls as well as the water-surface gradient.
        pitch = max(r.gradient, 0.007 * max(0.0, r.confinement - 0.65))
        form = valley(site, pitch, r.forming)
        floor = width * form.floor * 4 ** (controls.floodplains - 0.6)
        # The shape retains a broad signature even where the channel is subpixel.
        flank = width * form.side + lowering(width, pitch, controls.incision) * (2 - site.ledge)
        flank += 1400 * power(r.forming / 100, 0.4) * (1 - form.cliff) ** 2 / (1 + r.confinement**2)
        return cls(r, form, site, floor, flank)


@dataclass(frozen=True)
class Samples:
    cells: Indices
    along: Field
    distance: Field
    cross: Field
    east: Field
    north: Field
    points: Field

    @classmethod
    def locate(cls, p: Profile, window: Window, bed: Ground, shift: float) -> "Samples":
        x, y = window.grid.points()
        points = np.column_stack((x.ravel() - shift, y.ravel()))
        # Project the local mesh onto its closest sampled segment.
        tree = cKDTree(p.xy)
        _, near = tree.query(points)
        i = np.asarray(near, dtype=np.int64)
        tangent = np.gradient(p.xy, axis=0)
        forward = np.sum((points - p.xy[i]) * tangent[i], axis=1) > 0
        left = np.clip(i - ~forward, 0, len(p.xy) - 2)
        vector = p.xy[left + 1] - p.xy[left]
        length = np.hypot(vector[:, 0], vector[:, 1])
        unit = vector / np.maximum(length[:, None], np.finfo(float).eps)
        ds: Field = np.clip(np.sum((points - p.xy[left]) * unit, axis=1), 0, length)
        delta = points - p.xy[left] - ds[:, None] * unit
        cross = unit[:, 0] * delta[:, 1] - unit[:, 1] * delta[:, 0]
        row, col = np.indices(x.shape, dtype=np.int64)
        cells = (row + window.row) * len(bed.grid.x) + (col + window.col)
        return cls(
            cells.ravel(),
            p.along[left] + ds,
            np.hypot(delta[:, 0], delta[:, 1]),
            cross,
            -unit[:, 1],
            unit[:, 0],
            points,
        )


@dataclass(frozen=True)
class Shape:
    cells: Indices
    change: Field
    room: Field
    flood: Geometry | None
    channel: Geometry | None
    bed_cells: Indices


def outline(window: Window, values: Field) -> Geometry | None:
    grid = window.grid
    if not np.any(values > 0) or min(grid.x.size, grid.y.size) <= 1:
        return None
    area = grid.above(values.reshape(len(grid.y), len(grid.x)))
    return None if area.is_empty else area


def ledges(s: Samples, falls: list[Cascade], p: Profile, joints: Field) -> Field:
    """Project the lip across bends, retaining the surveyed centre and fixed joins."""
    length = p.along.item(-1)
    shift = np.zeros_like(s.along)
    for f in falls:
        delta = s.along - f.station
        notch = f.brink(s.cross, length)
        reach = f.frontage * (2.0 + f.form.run)
        # An elbow shorter than the channel is wide would fan each shelf
        # around its nearest vertex. Use the strike of the bed away from the axis.
        lateral = smoothstep(0.0, 0.35 * f.width, s.distance)
        normal = ledge_axis(p, s, f)
        seams = f.form.dislocation(delta - notch, f.frontage, joints)
        local = delta + lateral * (normal - delta - seams)
        weight = np.exp(-((delta / reach) ** 2))
        tail = np.where(local < notch, f.station + notch, length - f.station - notch)
        distance = np.abs(local - notch)
        taper = np.maximum(0, 1 - distance / np.maximum(tail, np.finfo(float).eps))
        shift += weight * (delta - local) + taper * notch * np.exp(-((distance / reach) ** 2))
    return np.clip(s.along - shift, 0, length)


def ledge_axis(p: Profile, s: Samples, fall: Cascade) -> Field:
    # Away from the river, use the strike across the whole ledge.
    # Projecting a distant wall onto short bends creates parallel stripes.
    width = fall.width
    axis = geo.LineString(p.xy)
    a = axis.interpolate(max(0, fall.station - width))
    b = axis.interpolate(fall.station + width)
    origin = axis.interpolate(fall.station)
    dx, dy = b.x - a.x, b.y - a.y
    return ((s.points[:, 0] - origin.x) * dx + (s.points[:, 1] - origin.y) * dy) / hypot(dx, dy)


@dataclass(frozen=True)
class Scour:
    level: Field
    bed: Field
    radius: Field
    ribs: Field
    apron: Field
    rim: Field

    def shoulder(self, section: Section, distance: Field) -> Field:
        width, _ = section.river.dimensions
        span = section.contact.bank_run(width) + self.radius
        return self.apron * (1 - smoothstep(0.7 * self.radius, span, distance))

    def capacity(self, depth: float, ground: Field) -> Field:
        # The jet exports loose material. Filling a bank to the upstream water
        # level would rebuild a wall across the weathered rim.
        height = np.minimum(self.level, self.rim) + depth * 1.35
        return (1 - self.apron) * np.maximum(0.0, height - ground)


@dataclass(frozen=True)
class Carver:
    seed: int
    bed: Ground
    controls: RiverWork
    allowed: Mask
    geology: Geology

    @cached_property
    def clearance(self) -> Field:
        if self.allowed.all():
            return np.full(self.allowed.size, np.inf)
        return ndi.distance_transform_edt(self.allowed).ravel() * self.bed.grid.step

    @staticmethod
    def slump(rock: Contact, grid: Grid, target: Field) -> Field:
        # At a clipped map edge a bank can have no neighbours across one axis.
        if min(grid.x.size, grid.y.size) <= 1:
            return np.zeros_like(target)
        heights = target.reshape(len(grid.y), len(grid.x))
        strength = np.full_like(heights, rock.hardness)
        settled = Repose(0.55 * grid.step, hard_boost=7).settle(heights, strength)
        return settled.ravel() - target

    def scour(
        self,
        section: Section,
        s: Samples,
        falls: list[Cascade],
        grain: Field,
        bank: Field,
    ) -> Scour:
        """Open a basin downstream of the centre of the jet, independent of lip curvature."""
        ribs = np.zeros_like(grain)
        apron = np.zeros_like(grain)
        width, depth = section.river.dimensions
        radius = width * 0.5 * np.exp(0.78 * grain + bank)
        p = section.river.profile
        joints = (
            noise(
                self.seed,
                "fall outcrops",
                s.points,
                Spectrum(width * 0.86, hurst=0.68),
                self.bed.grid.step,
            )
            if falls
            else grain
        )
        at = ledges(s, falls, p, joints) if falls else s.along
        level = np.interp(at, p.along, p.level)
        bed = np.interp(at, p.along, p.bed)
        if not falls:
            return Scour(level, bed, radius, ribs, apron, level)
        rim = level.copy()
        for fall in falls:
            line = fall.descent(p.along.item(-1))
            front = fall.frontage
            normal = ledge_axis(p, s, fall)
            along = s.along - fall.station
            blend = smoothstep(1.0, 2.0, np.abs(along) / front)
            downstream = (1 - blend) * normal + blend * along
            delta = at - fall.station
            strength = smoothstep(0.0, depth, fall.pool)
            reach = front * (1.6 + fall.form.run)
            zone = strength * np.exp(-((downstream / reach) ** 2))
            apron = np.maximum(apron, zone)
            spread = np.exp(-((np.minimum(delta, 0.0) / (0.92 * front)) ** 2))
            recovery = section.form.tailwater(width, front)
            spread *= np.exp(-((np.maximum(delta - line.toe, 0.0) / recovery) ** 2))
            radius += (front - width) * 0.58 * spread
            tail = (downstream - line.toe) / width
            impact = smoothstep(0.0, width * 0.48, delta - line.toe * 0.65)
            energy = tanh(fall.drop_m / width) * fall.form.scour
            widening = section.contact.widening(tail, energy)
            radius += width * widening * impact * np.exp(0.78 * grain + 0.47 * joints)
            ribs += fall.form.outcrops(s.distance / front, delta / front, joints, section.contact)
            # Carve the wall independently of the individual streams. The face
            # recedes in uneven shelves, with columns left on the rim.
            margin = np.maximum(s.distance - 0.24 * front, 0.0)
            retreat = margin * (0.46 + 2.1 * bank + 1.6 * grain)
            run = margin * (1.5 - section.contact.ledge) + front * (0.45 + fall.form.run)
            across = downstream - line.toe * 0.32 - retreat + front * (0.34 * joints + 0.91 * grain)
            slope = smoothstep(-run, run, across)
            slope = fall.form.weather(slope, joints, section.contact)
            blend = smoothstep(0.0, 0.44 * front, margin)
            rim += blend * fall.drop_m * (line.progress(delta) - slope)
        radius *= np.exp(apron * (0.48 * joints + 0.37 * grain))
        return Scour(level, bed, radius, ribs, apron, rim)

    def carve(self, section: Section, s: Samples, falls: list[Cascade], window: Window) -> Shape:
        grid = window.grid
        river = section.river
        width, depth = river.dimensions
        grain = noise(
            self.seed, "river joints", s.points, Spectrum(width * 6, hurst=0.55), grid.step
        )
        bank = noise(self.seed, "river banks", s.points, Spectrum(section.flank * 3), grid.step)
        floor = section.banks(self.seed, s, grain, bank, grid.step)
        side = section.flank * np.exp(1.25 * bank + 0.74 * grain)
        cut = self.scour(section, s, falls, grain, bank)
        radius, level = cut.radius, cut.level
        floor = np.maximum(floor, (radius + 0.24 * width) * cut.apron)
        slope = section.form.rise(s.distance, floor, side, section.contact)
        floor_z = cut.rim + depth * (0.24 + np.clip(s.distance / floor, 0, 1) + grain)
        water = 1 - smoothstep(0.68 * radius, 1.35 * radius, s.distance)
        target = floor_z + water * (cut.bed - floor_z + depth * 3.05 * cut.ribs)
        old = self.bed.heights_at(s.cells)
        target += slope * (old - target)
        support = 1 - smoothstep(floor + side, floor + side + grid.step, s.distance)
        floor_mask = np.minimum(floor - s.distance, s.distance - radius)
        if river.regime == "dry":
            target = self.expose(section, s, target, old, grain)
            target += self.slump(section.contact, grid, target) * support * (1 - water)
        # Average narrow sections over their footprint on a coarse mesh.
        cover = np.minimum(1.0, (floor + side) / grid.step)
        centre = s.distance < grid.step * 0.72
        active = self.allowed.ravel()[s.cells]
        change = np.where(active, np.minimum(target - old, 0.0) * cover * support, 0.0)
        shoulder = cut.shoulder(section, s.distance) if falls else water
        wall = section.form.shoulder(
            self.clearance[s.cells], change, s.distance - radius, grain, section.contact
        )
        change *= 1 - wall * (1 - np.maximum(water, shoulder))
        deep = active & centre & (old > level) & (width >= grid.step * 0.5)
        change[deep] = np.minimum(change[deep], cut.bed[deep] - old[deep])
        # Exclude the high benches beside held ground from the active floodplain.
        if section.sweep is not None:
            floor_mask = np.minimum(floor_mask, level + 2 * depth - (old + change))
        space = cut.capacity(depth, old + change)
        room = np.where(active & (floor_mask > 0) & ~centre, space, 0.0)
        flood = (
            outline(window, np.where(active, floor_mask, -grid.step))
            if section.floor > grid.step
            else None
        )
        channel = None
        if width >= grid.step and river.regime != "dry":
            channel_bed = np.maximum(target, old + change) if falls else target
            extent = np.minimum(radius * 1.35 - s.distance, level - channel_bed)
            channel = outline(window, np.where(active, extent, -grid.step))
        core = active & (s.distance < radius) & (width >= grid.step)
        return Shape(s.cells, change, room, flood, channel, s.cells[core])

    def expose(self, section: Section, s: Samples, z: Field, old: Field, grain: Field) -> Field:
        """A weathered dry wall gives way along joints, with loose fines drifting leeward."""
        rock = section.contact.rock
        retreat = rock.weathering * (1 - section.contact.ledge * 0.65)
        across = np.zeros_like(z)
        if self.bed.wind is not None:
            east, north = self.bed.wind
            across = east.ravel()[s.cells] * s.east + north.ravel()[s.cells] * s.north
        width = section.floor + section.flank
        toe = np.exp(-(((s.cross / width - 0.42 * across) / 0.44) ** 2))
        wear = smoothstep(0.08, 0.96, s.distance / width)
        loose = (0.27 * toe * rock.soil_yield - 0.18 * wear) * retreat
        return z + (old - z) * np.clip(loose + 0.32 * grain, -0.45, 0.67)

    def patches(self, section: Section, falls: list[Cascade]) -> list[Shape]:
        if section.river.forming <= 0:
            return []
        p = section.river.profile
        pad = section.extent + self.bed.grid.step
        period = len(self.bed.grid.x) * self.bed.grid.step
        offsets = (0.0, period, -period) if self.bed.wraps else (0.0,)
        left, bottom = map(float, p.xy.min(axis=0))
        right, top = map(float, p.xy.max(axis=0))
        patches: list[Shape] = []
        for shift in offsets:
            bounds = (left + shift, bottom, right + shift, top)
            window = self.bed.surface.window(bounds, pad)
            if window:
                points = Samples.locate(p, window, self.bed, shift)
                patches.append(self.carve(section, points, falls, window))
        return patches
