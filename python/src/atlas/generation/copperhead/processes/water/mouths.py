"""Fit the terminal fan to connected receiving water before committing shore edits."""

from dataclasses import dataclass, replace
from math import copysign, hypot, sqrt, tanh
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from scipy.spatial import cKDTree
from shapely.ops import nearest_points, substring

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask, identity, key
from atlas.generation.copperhead.catalogues import mouths
from atlas.generation.copperhead.chance import Spectrum, noise
from atlas.generation.copperhead.families.mouths import Fan
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.climate import Ocean
from atlas.generation.copperhead.products.shores import Arm, Mouth
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.products.water import River
from atlas.generation.copperhead.spatial import Geometry, area, union
from atlas.generation.copperhead.subjects import Radii, Subject

from .routing import Ground


@dataclass(frozen=True)
class Receiver:
    uid: UUID
    body: Geometry
    stage: float
    lake: bool
    spill: geo.Point | None = None


@dataclass(frozen=True)
class Contact:
    river: Subject[River]
    receiver: Receiver
    approach: geo.LineString
    fan: Fan
    slope: float

    def product(
        self,
        form: str,
        gain: Geometry,
        loss: Geometry,
        arms: tuple[Arm, ...],
        used: float,
    ) -> Subject[Mouth]:
        r = self.river.domain
        delivery = self.fan.delivery
        volume = r.work.sediment if r.work else 0.0
        mouth = Mouth(
            self.river.id,
            self.receiver.uid,
            r.outlet,
            form,
            self.receiver.stage,
            volume,
            used,
            delivery.exposure,
            delivery.drift,
            r.discharge,
            r.forming,
            arms,
            self.approach,
            gain,
            loss,
            volume - used,
        )
        body = area(union([gain, loss, *(a.channel for a in arms)]))
        span = hypot(body.bounds[2] - body.bounds[0], body.bounds[3] - body.bounds[1])
        return Subject(
            self.fan.uid,
            geo.Point(self.fan.origin),
            Radii(
                span,
                max(span, sqrt(r.area_m2) * (delivery.branching if arms else delivery.exposure)),
            ),
            mouth,
            body=body,
        )

    def inlet(self, bed: Ground, locked: Mask) -> Subject[Mouth] | None:
        load = self.fan.delivery
        width, depth = self.river.domain.dimensions
        profile = self.river.domain.profile
        grade = hypot(profile.grade(), depth / self.approach.length)
        reach = mouths.flared(width, depth, grade, load.exposure, load)
        if self.receiver.lake or reach < 4 * width or self.river.pinned:
            return None
        line = self.approach
        length = min(reach, line.length)
        valley = substring(line, line.length - length, line.length)
        if not isinstance(valley, geo.LineString):
            return None
        # Widen only the low, marine-accessible part of the valley.
        breadth = sqrt(length * width) * (1 + load.exposure) / (1 + self.fan.hardness)
        envelope = valley.buffer(breadth)
        pitch = bed.grid.step * breadth / (breadth + bed.grid.step * 6)
        patch = Grid.cover(envelope.bounds, pitch)
        x, y = patch.points()
        z = bed.grid.linear(bed.surface.heights, x, y, wraps=bed.wraps)
        dist = valley.distance(geo.points(x, y))
        t = valley.project(geo.points(x, y), normalized=True)
        level = np.interp(line.length - length * (1 - t), profile.along, profile.level)
        incision = level - depth + depth * (dist / (breadth * (0.14 + t))) ** 1.5
        low = np.minimum(-np.minimum(incision, z), (breadth * (0.16 + t) - dist) * depth / breadth)
        low[bed.grid.nearest(locked.astype(float), x, y) > 0] = -depth
        wet = geo.contains_xy(self.receiver.body, x, y)
        connected = ndi.binary_propagation(wet, mask=(low > 0) | wet)
        low[~connected] = -depth
        flooded = patch.above(low).intersection(envelope)
        loss = area(flooded.difference(self.receiver.body))
        if loss.area < length * width or not loss.intersects(self.receiver.body):
            return None
        return self.product("estuary", geo.Polygon(), loss, (), 0.0)

    def delta(self, bed: Ground, locked: Mask) -> Subject[Mouth] | None:
        fan = self.fan
        load = fan.delivery
        run = load.reach
        if run < load.width or not run:
            return None
        # Integrate over the actual shelf. Subcell bars remain vector geometry.
        radius = run * 2
        a, b = fan.origin.item(0), fan.origin.item(1)
        pitch = bed.grid.step * run / (run + 24 * bed.grid.step)
        west, south, east, north = bed.grid.centres
        bounds = (
            max(a - radius, west - pitch),
            max(b - radius, south - pitch),
            min(a + radius, east + pitch),
            min(b + radius, north + pitch),
        )
        patch = Grid.cover(bounds, pitch)
        if min(patch.x.size, patch.y.size) <= 1:
            return None
        arms = fan.layout()
        built = self.build(bed, locked, patch, arms)
        if not built:
            return None
        return self.outlets(bed, locked, arms, built)

    def build(
        self, bed: Ground, locked: Mask, patch: Grid, arms: tuple[Arm, ...]
    ) -> tuple[Geometry, float, Surface] | None:
        fan = self.fan
        load = fan.delivery
        run = load.reach
        pitch = patch.step
        x, y = patch.points()
        receiver = self.receiver
        water = geo.contains_xy(receiver.body, x, y)
        free = ~locked.ravel()[bed.cells(x, y)]
        if not (water & free).any():
            return None
        u, v = fan.local(x, y)
        offshore = ndi.distance_transform_edt(water) * pitch
        bed_z = bed.grid.linear(bed.surface.heights, x, y, wraps=bed.wraps) - receiver.stage
        z = np.minimum(bed_z, -offshore * load.slope)
        pts = np.column_stack((x.ravel(), y.ravel()))
        points = np.concatenate([geo.get_coordinates(arm.line) for arm in arms])
        shares: Field = np.concatenate([np.full(len(arm.line.coords), arm.share) for arm in arms])
        distance, index = cKDTree(points).query(pts)
        d: Field = np.asarray(distance, dtype=float).reshape(x.shape)
        indices: Indices = np.asarray(index, dtype=np.int64)
        q = shares[indices].reshape(x.shape)

        def variation(name: str, wave: float) -> Field:
            return noise(
                key(fan.uid, name), "mouth", pts, Spectrum(wave, hurst=0.56), pitch
            ).reshape(x.shape)

        wash = variation("wash", run * 0.29)
        grain = variation("sand", run * 0.08)
        tips = [np.array(arm.line.coords[-1]) for arm in arms if arm.terminal]
        tips = [(tip - fan.origin) @ fan.basis.T for tip in tips]
        rock = (
            bed.resistance.ravel()[bed.cells(x, y)]
            if bed.resistance is not None
            else np.zeros_like(x)
        )
        # The opposite bank of a narrow bay is shallow too. Transport
        # still has to cross the deeper water between here and there.
        travel = np.maximum(offshore, np.maximum(0.76 * v, -1.8 * v))
        rank, bank, near = mouths.banks(load, (u, v, travel), (d, q), tips, (wash, grain, rock))
        if load.drift:
            along: Field = u * copysign(1.0, load.drift) / run
            ridge: Field = 0.74 - 0.18 * along - 0.57 * np.maximum(0, along - 1.12) ** 2
            rank += (
                abs(load.drift)
                * np.exp(-(((v / run - ridge) / 0.095) ** 2))
                * mouths.ramp(along)
                * mouths.ramp((1.7 - along) * 4)
            )
        bank -= load.branching * (1 - near) * mouths.ramp(-5 * wash)
        bank -= 6 * mouths.ramp((np.hypot(u, v) / run - 1.18 - 0.4 * load.branching) / 0.41)
        bank -= 6 * mouths.ramp(-v / run / 0.42)
        eligible = water & free
        # Shelter behind a headland interrupts transport across the bay.
        for fraction in (0.25, 0.5, 0.75):
            a, b = fan.origin.item(0), fan.origin.item(1)
            eligible &= geo.intersects_xy(
                receiver.body, a + fraction * (x - a), b + fraction * (y - b)
            )
        seeds = eligible & (np.hypot(u, v) < 0.14 * run)
        if not seeds.any():
            return None
        eligible = ndi.binary_propagation(seeds, mask=eligible)
        # Deduct channel space before allocating the lobe, including at forks.
        width = load.width * 0.5 * q**0.45
        # Subcell passes are cut by their vector banks below. A full-depth
        # cut at a single coarse sample would leave a diamond-shaped pond.
        flow = mouths.ramp((1.35 - d / width) / 0.68) * mouths.ramp(4 * width / pitch)
        ceiling = np.where(eligible, bank - flow * np.maximum(0, bank + fan.depth * q**0.34), z)
        fill = mouths.spread(load.retained, z, ceiling, rank, pitch**2)
        raised = z + fill
        # Extend contours across the last half cell at the old shoreline.
        lip = ndi.maximum_filter(raised, size=3)
        profile = np.where(water, raised, lip)
        gain = area(patch.above(profile).intersection(receiver.body))
        if gain.area < run * load.width:
            return None
        return (
            gain,
            min(load.retained, float(fill.sum()) * pitch**2),
            Surface(patch, np.maximum(profile, 0.0)),
        )

    def outlets(
        self,
        bed: Ground,
        locked: Mask,
        arms: tuple[Arm, ...],
        built: tuple[Geometry, float, Surface],
    ) -> Subject[Mouth] | None:
        gain, used, relief = built
        receiver = self.receiver
        load = self.fan.delivery
        accepted = passes(arms, receiver.body, gain, bed, locked)
        if not accepted:
            return None
        channels = union(arm.channel for arm in accepted)
        gain = area(gain.difference(channels))
        if gain.is_empty or (receiver.spill and gain.distance(receiver.spill) < bed.grid.step):
            return None
        exits = sum(arm.terminal for arm in accepted)
        site = self.product(load.form(exits), gain, geo.Polygon(), accepted, used)
        return replace(site, domain=replace(site.domain, relief=relief))


def passes(
    arms: tuple[Arm, ...], sea: Geometry, gain: Geometry, bed: Ground, locked: Mask
) -> tuple[Arm, ...]:
    """Stop every pass at its own open exit. Reject a fork across a headland.

    The trunk may leave its banks before a planned fork. It ends there, and nothing forks beyond.
    """
    result: list[Arm] = []
    unbuilt: set[XY] = set()
    for arm in arms:
        line = arm.line
        fork = end_of(line, -1)
        if end_of(line, 0) in unbuilt:
            unbuilt.add(fork)
            continue
        xy = geo.get_coordinates(line)
        wet = geo.contains_xy(sea, xy[:, 0], xy[:, 1])
        dry = geo.intersects_xy(gain, xy[:, 0], xy[:, 1])
        spacing = line.length / (len(xy) - 1)
        reach = arm.width + spacing * 4
        apron = gain.buffer(reach)
        banks = geo.intersects_xy(apron, xy[:, 0], xy[:, 1])
        # Stop at the first break in the banks. A detached bar farther
        # out in the bay must not pull the mouth across open water.
        breaks = np.flatnonzero(~banks[1:] & (np.arange(1, len(wet)) * spacing > reach))
        if breaks.size and not arm.terminal:
            unbuilt.add(fork)
        terminal = arm.terminal or breaks.size > 0
        if terminal:
            last = breaks.item(0) if breaks.size else len(wet) - 1
            end = np.flatnonzero(wet & ~dry & (np.arange(len(wet)) > 0))
            if end.size:
                xy = xy[: end.item(int(np.argmin(abs(end - last - 1)))) + 1]
            # When the lobe buries the planned tip, the outlet check can
            # continue from there if the whole course lies over the receiver.
            line = geo.LineString(xy)
        if locked.ravel()[bed.cells(xy[:, 0], xy[:, 1])].any() or not wet[1 : len(xy)].all():
            return ()
        result.append(replace(arm, line=line, terminal=terminal))
    return tuple(result)


def end_of(line: geo.LineString, i: int) -> XY:
    return line.coords[i][0], line.coords[i][1]


def shoreline(
    river: Subject[River], targets: dict[UUID, Receiver], mouths: dict[UUID, Mouth]
) -> Subject[River]:
    """The solver routes to a wet cell. The visible course ends on its bank."""
    downstream = river.domain.downstream
    if river.body is None or river.pinned or downstream is None or downstream not in targets:
        return river
    receiver = targets[downstream]
    if receiver.lake:
        return river
    mouth = mouths.get(river.id)
    if mouth and mouth.arms:
        # Even when the fan is too small to publish separately, follow
        # the main pass through its deposits rather than the old wet cell.
        path = list(mouth.approach.coords)
        for arm in mouth.arms:
            if arm.line.coords[0] != path[-1]:
                continue
            path.extend(list(arm.line.coords)[1:])
            if arm.terminal:
                break
        return replace(river, body=geo.LineString(path))
    bank = river.geometry.difference(receiver.body)
    return replace(river, body=bank) if not bank.is_empty else river


def contact(
    river: Subject[River], receiver: Receiver, bed: Ground, ocean: Ocean | None, tendency: float
) -> Contact | None:
    r = river.domain
    approach = connection(r, receiver, bed.grid.step)
    if approach is None:
        return None
    station = approach.length
    origin = np.array(approach.coords[-1])
    g = bed.grid
    width, depth = r.dimensions
    tangent = origin - np.array(approach.interpolate(max(0.0, station - g.step)).coords[0])
    if not np.linalg.norm(tangent) or not width:
        return None
    tangent /= np.linalg.norm(tangent)
    # Integrate the water-side directions. Avoid pointing a bend back into the coast.
    angles = np.arange(24) * np.pi / 12
    directions = np.column_stack((np.cos(angles), np.sin(angles)))
    radius = min(g.step, sqrt(receiver.body.area) * 0.18)
    probes = origin + directions * radius
    valid: Mask = geo.contains_xy(receiver.body, probes[:, 0], probes[:, 1])
    if not valid.any():
        return None
    opening = directions[valid].mean(axis=0) + 0.48 * tangent
    axis: Field = directions[valid][int(np.argmax(directions[valid] @ opening)), :]
    x, y = probes[valid, 0], probes[valid, 1]
    shelf = receiver.stage - g.linear(bed.surface.heights, x, y, wraps=bed.wraps)
    slope = float(np.mean(np.maximum(shelf, 0))) / radius
    slope = hypot(slope, depth / sqrt(receiver.body.area))
    rock = bed.resistance.item(r.cells.item(-2)) if bed.resistance is not None else 0.5
    exposure = drift = 0.0
    if ocean and not receiver.lake:
        exposure = float(np.mean(ocean.read(ocean.exposure, x, y)))
        movement = ocean.sample(x, y)
        cross = float(movement.east.mean()) * axis.item(1) - float(
            movement.north.mean()
        ) * axis.item(0)
        drift = float(tanh(cross) * sqrt(exposure))
    elif bed.wind:
        u, v = bed.wind
        wind = hypot(u.item(r.cells.item(-1)), v.item(r.cells.item(-1)))
        exposure = float(tanh(wind * sqrt(receiver.body.area) / 3e5))
    volume = r.work.sediment if r.work else 0.0
    delivery = mouths.supply(
        mouths.Delivery(volume, exposure, drift, slope, width, tendency), depth, rock
    )
    uid = identity(river.id, "mouth")
    return Contact(river, receiver, approach, Fan(uid, origin, axis, delivery, depth, rock), slope)


def connection(r: River, receiver: Receiver, step: float) -> geo.LineString | None:
    line = geo.LineString(r.profile.xy)
    wet = line.intersection(receiver.body)
    if wet.is_empty:
        if line.distance(receiver.body) > step:
            return None
        ends = geo.LineString(nearest_points(geo.Point(line.coords[-1]), receiver.body))
        if ends.is_empty:
            return None
        line = geo.LineString([*line.coords, ends.coords[-1]])
        station = line.length
    else:
        stations: Field = np.asarray(
            line.project(geo.points(geo.get_coordinates(wet))), dtype=float
        )
        station = stations.min().item()
    if station <= 0:
        return None
    approach = substring(line, 0, station)
    if not isinstance(approach, geo.LineString):
        return None
    return approach
