"""Compose local receiver edits once, with channel and spill reservations."""

from dataclasses import dataclass, replace
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from scipy.spatial import cKDTree
from shapely.ops import nearest_points, substring

from atlas.generation.copperhead.arrays import Field, Indices, Mask, key
from atlas.generation.copperhead.catalogues.mouths import levees, ramp, saturation, surf, wetness
from atlas.generation.copperhead.chance import Spectrum, noise
from atlas.generation.copperhead.families.mouths import inherited
from atlas.generation.copperhead.families.resolution import View, addressable
from atlas.generation.copperhead.families.water import family
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.climate import Ocean
from atlas.generation.copperhead.products.continents import Water as Sea
from atlas.generation.copperhead.products.shores import Arm, Mouth, Shores
from atlas.generation.copperhead.products.water import Lake, Water
from atlas.generation.copperhead.spatial import Geometry, area, polygons, union
from atlas.generation.copperhead.subjects import Subject

from .balance import Supply
from .mouths import Receiver, contact, shoreline
from .routing import Ground


def receivers(network: Water, seas: tuple[Sea, ...]) -> dict[UUID, Receiver]:
    result = {s.id: Receiver(s.id, s.geometry, 0.0, lake=False) for s in seas}
    for s in addressable(network.lakes):
        i = s.domain.outlet
        spill = None
        if i is not None:
            x, y = network.positions(np.array([i]))
            spill = geo.Point(x.item(), y.item())
        result[s.id] = Receiver(s.id, s.geometry, s.domain.stage_m, lake=True, spill=spill)
    for r in result.values():
        geo.prepare(r.body)
    return result


def protected(bed: Ground) -> Mask:
    locked = bed.barrier.copy()
    if bed.protected is not None:
        locked |= bed.protected
    if bed.frozen is not None:
        locked |= bed.frozen
    return locked


def potential(
    network: Water, bed: Ground, supply: Supply, marine: Mask, damp: Field
) -> tuple[Field, Field]:
    graph = network.drainage
    standing = network.submerged()
    wet = standing | marine
    channels = np.zeros_like(wet)
    depths = np.zeros_like(bed.surface.heights)
    for river in network.rivers.resolved:
        if river.domain.regime != "dry":
            cells = river.domain.cells
            channels.ravel()[cells] = True
            depths.ravel()[cells] = river.domain.dimensions[1]
    sources = wet | channels
    index = ndi.distance_transform_edt(~sources, return_indices=True)
    distance: Field = np.asarray(index[0], dtype=float)
    near: Indices = np.asarray(index[1], dtype=np.int64)
    if not sources.any():
        distance.fill(np.inf)
        near.fill(0)
    rows, cols = near[0, :, :], near[1, :, :]
    if network.change is None or network.deposits is None:
        raise ValueError("Missing relief")
    surface = bed.surface.heights + network.change
    levels = np.where(marine, 0.0, surface + graph.depth + depths)
    height = surface - levels[rows, cols]
    salt = marine.astype(float)
    salty = [s.domain.basin for s in network.lakes.resolved if s.domain.saline]
    salt[np.isin(graph.wet_labels(), salty)] = 1
    springs = graph.resurgences() + damp
    deficit = np.maximum(0.0, supply.mean_c * 0.04 - supply.available())
    result = wetness(
        height, distance, depths[rows, cols], springs, (bed.permeability, deficit, network.deposits)
    )
    return np.where(wet | protected(bed), 0.0, result), salt[rows, cols] * np.exp(-distance)


def deposits(s: Subject[Mouth], grid: Grid, channel: Field, gain: Mask) -> tuple[Field, Field]:
    """Sample the inherited fan and resolve smaller levees on the receiving grid."""
    m = s.domain
    patch = m.relief
    ground = np.zeros_like(channel)
    damp = np.zeros_like(channel)
    if patch is None or not gain.any():
        return ground, damp
    x, y = grid.points()
    u, v = x[gain], y[gain]
    h = patch.grid.linear(patch.heights, u, v)
    # Use physical distances even when a pass is narrower than the terrain cells.
    width = max(a.width for a in m.arms)
    depth = max(a.depth for a in m.arms)
    spacing = grid.step
    points = np.column_stack((u, v))
    lines = union(a.line for a in m.arms).intersection(geo.box(*grid.centres).buffer(width * 46))
    if lines.is_empty:
        distance = np.full_like(h, np.inf)
    else:
        valid_lines = lines if lines.is_valid else geo.make_valid(lines)
        stations = geo.get_coordinates(geo.segmentize(valid_lines, max(spacing, width * 0.5)))
        distance = np.asarray(cKDTree(stations).query(points)[0], dtype=float)
    samples = points - np.asarray(m.approach.coords[-1])
    grain = noise(key(s.id, "bars"), "levees", samples, Spectrum(width * 15, hurst=0.57), spacing)
    raised = levees(h, distance, width, depth, grain)
    ground[gain] = raised
    damp[gain] = saturation(raised, distance, depth, width)
    return ground, damp


@dataclass
class Edits:
    bed: Ground
    change: Field
    sediment: Field
    marine: Mask
    worked: Mask
    depth: Field
    labels: Indices
    locked: Mask
    damp: Field

    def accept(
        self, s: Subject[Mouth], receiver: Receiver, occupied: Geometry
    ) -> Subject[Mouth] | None:
        m = s.domain
        window = self.bed.surface.window(s.geometry.bounds, pad=self.bed.grid.step)
        if not window or occupied.intersects(s.geometry):
            return None
        x, y = window.grid.points()
        region = (
            slice(window.row, window.row + len(y)),
            slice(window.col, window.col + len(window.grid.x)),
        )
        gain = geo.intersects_xy(m.gain, x, y)
        lost = geo.intersects_xy(m.loss, x, y)
        ground = window.read(self.bed.surface.heights)
        change = window.read(self.change)
        relief = ground + change - m.stage
        channel = np.zeros_like(relief)
        for arm in m.arms:
            channel = np.maximum(channel, section(arm, x, y))
        cut = channel > 0
        changed = gain | lost | cut
        if (changed & self.locked[region]).any():
            return None
        if receiver.lake and not receiver.body.difference(m.gain).area:
            return None
        height, damp = deposits(s, window.grid, channel, gain)
        target: Field = np.where(cut, -channel, height)
        added: Field = np.where(gain | cut, np.maximum(0.0, target - relief), 0.0)
        # The fine patch and the grid approximate the same sediment. Charge
        # enough for both representations without adding their volumes.
        used = max(m.retained, added.sum().item() * self.bed.grid.step**2)
        if used > m.delivered:
            return None
        change += added
        window.read(self.sediment)[:] += added
        change[lost] -= np.maximum(0.0, relief[lost] + 0.5)
        change[cut] -= np.maximum(0.0, relief[cut] + channel[cut])
        self.damp[region][gain] = damp[gain]
        self.worked[region][:] |= changed
        if receiver.lake:
            depth = window.read(self.depth)
            labels = self.labels[region]
            depth[gain] = 0.0
            labels[gain] = 0
            wet = cut & (depth > 0)
            depth[wet] = channel[wet]
        else:
            mask = self.marine[region]
            mask[gain] = False
            mask[lost] = True
        return replace(s, domain=replace(m, retained=used, sediment=m.delivered - used))

    def beaches(self, network: Water, ocean: Ocean | None) -> None:
        """Exchange material between adjacent dry and wet cells at fixed stage."""
        bed = self.bed
        wet = self.marine | (self.depth > 0)
        lake = self.depth > 0
        protected = self.locked | self.worked | bed.rim()
        if network.channel_cells is not None:
            protected.ravel()[network.channel_cells] = True
        for s in network.rivers.resolved:
            protected.ravel()[s.domain.cells] = True
        for pool in network.lakes.resolved:
            if (spill := pool.domain.outlet) is not None:
                protected.ravel()[spill] = True
        coast = wet & ndi.binary_dilation(~wet) & ~protected
        if not coast.any():
            return
        energy = np.zeros_like(self.depth)
        if ocean:
            j, i = np.nonzero(coast & self.marine)
            energy[j, i] = ocean.read(ocean.exposure, bed.grid.x[i], bed.grid.y[j])
        if bed.wind:
            east, north = bed.wind
            fetch = bed.grid.step * np.sqrt(np.bincount(self.labels.ravel())[self.labels])
            energy[lake] = np.tanh(np.hypot(east[lake], north[lake]) * fetch[lake] / 3e5)
        surface = bed.surface.heights + self.change
        levels = np.where(self.marine, 0.0, surface + self.depth)
        rock = bed.resistance if bed.resistance is not None else np.ones_like(surface)
        transfer = np.zeros_like(surface)
        for axis, offset in ((0, 1), (0, -1), (1, 1), (1, -1)):
            beach = coast & np.roll(~(wet | protected), offset, axis)
            height = np.maximum(0.0, np.roll(surface, offset, axis) - levels)
            depth = np.maximum(0.0, levels - surface)
            amount = surf(
                height, depth, energy, np.roll(rock, offset, axis), (height + depth) / bed.grid.step
            )
            amount[~beach] = 0.0
            # Four neighbours can make a simultaneous claim on either cell.
            transfer += (amount - np.roll(amount, -offset, axis)) / 4
        self.depth[lake] -= transfer[lake]
        self.change += transfer
        self.sediment += np.maximum(0.0, transfer)
        self.worked |= np.not_equal(transfer, 0.0)


@dataclass(frozen=True)
class Forcing:
    seas: tuple[Sea, ...]
    ocean: Ocean | None
    tendency: float
    supply: Supply


def banked(arm: Arm, gain: Geometry, outer: Geometry) -> Arm:
    """End a pass once the last levee gives way to the open receiver."""
    line = arm.line
    tip = geo.Point(line.coords[-1])
    if tip.distance(gain) <= arm.width:
        return arm
    zone = gain if gain.is_valid else geo.make_valid(gain)
    padded = zone.buffer(arm.width)
    if not padded.is_valid:
        padded = geo.make_valid(padded)
    path = line if line.is_valid else geo.make_valid(line)
    try:
        banks = path.intersection(padded)
    except geo.GEOSException:
        try:
            banks = geo.intersection(path, padded, grid_size=1e-3)
        except geo.GEOSException:
            return arm
    if banks.is_empty:
        return arm
    stations: Field = np.asarray(line.project(geo.points(geo.get_coordinates(banks))), dtype=float)
    end = stations.max().item()
    shortened = substring(line, 0, end)
    if (
        isinstance(shortened, geo.LineString)
        and outer.distance(line.interpolate(end)) <= arm.width * 0.51
    ):
        return replace(arm, line=shortened)
    return arm


def section(arm: Arm, x: Field, y: Field) -> Field:
    """Grade the banks into the bed, preserving a deep central channel."""
    depth = np.zeros_like(x)
    wet = geo.contains_xy(arm.channel, x, y)
    if wet.any():
        stations = geo.points(x[wet], y[wet])
        d: Field = np.asarray(arm.line.distance(stations), dtype=float)
        depth[wet] = arm.depth * (1 - ramp((2 * d / arm.width - 0.35) / 0.65))
    return depth


def outlet(arm: Arm, open_water: Geometry, receiver: Geometry) -> Arm | None:
    """Continue through a trapped pocket, following the outgoing bearing where feasible."""
    line = arm.line
    tip = geo.Point(line.coords[-1])
    if open_water.distance(tip) <= arm.width * 0.51:
        return arm
    core = open_water.buffer(-arm.width / 2)
    if core.is_empty:
        return None
    gap = tip.distance(core)
    back = line.interpolate(max(0.0, line.length - gap))
    lead = geo.Point(2 * tip.x - back.x, 2 * tip.y - back.y)
    for probe in (lead, tip):
        end = nearest_points(probe, core)[1]
        extension = geo.LineString([tip, end])
        if not receiver.covers(extension):
            continue
        reach = extension.length
        xy = geo.get_coordinates(geo.segmentize(extension, arm.width))
        t = np.linspace(0.0, 1.0, len(xy))
        texture = noise(
            key(arm.id, "outlet"), "breakthrough", xy, Spectrum(reach * 0.48), arm.width
        )
        cross = np.array([tip.y - end.y, end.x - tip.x])
        offset = texture * 0.18 * np.sin(np.pi * t) ** 2
        course = geo.LineString(xy + offset[:, None] * cross)
        if not receiver.covers(course):
            course = extension
        extended = geo.LineString([*line.coords, *list(course.coords)[1:]])
        if extended.is_simple:
            return replace(arm, line=extended)
    return None


def exits(
    m: Mouth, gain: Geometry, before: Geometry, frame: Geometry, grid: Grid
) -> tuple[Arm, ...]:
    """Block every approach before testing which pools lead out of the fan."""
    chart = geo.box(*grid.centres).buffer(grid.step / 2)
    if not any(a.terminal and chart.covers(geo.Point(a.line.coords[-1])) for a in m.arms):
        return m.arms
    closed = union([gain, *(a.channel for a in m.arms)])
    pools = polygons(before.difference(closed))
    if not pools:
        return ()
    outer = union(p for p in pools if p.intersects(frame.boundary))
    if outer.is_empty:
        # A lake can fit entirely within the work window.
        outer = max(pools, key=lambda p: p.area)
    result: list[Arm] = []
    for arm in m.arms:
        if not arm.terminal or not chart.buffer(-grid.step).covers(geo.Point(arm.line.coords[-1])):
            result.append(arm)
            continue
        branch = outlet(arm, outer, before)
        if branch is None:
            return ()
        if branch is arm:
            branch = banked(arm, gain, outer)
        else:
            others = union(a.channel for a in (*m.arms, *result) if a.id != arm.id)
            if branch.channel.difference(arm.channel).intersects(others):
                return ()
        result.append(branch)
    return tuple(result)


def connected(s: Subject[Mouth], receiver: Receiver, bed: Ground) -> Subject[Mouth] | None:
    """Keep a passage through each narrow ridge that would leave an enclosed pool."""
    m = s.domain
    if m.gain.is_empty:
        return s
    clearance = max(bed.grid.step, 2 * max(arm.width for arm in m.arms))
    frame = geo.box(*s.geometry.bounds).buffer(clearance)
    before = receiver.body.intersection(frame)
    gain = area(m.gain.intersection(before))
    for original in polygons(before):
        width = min(arm.width for arm in m.arms)
        parts = polygons(original.difference(gain))
        while len(parts) > 1:
            parts.sort(key=lambda g: -g.area)
            trunk = parts[0]
            passages = union(
                geo.LineString(nearest_points(trunk, pool)).buffer(width) for pool in parts[1:]
            )
            gain = area(gain.difference(passages))
            remaining = polygons(original.difference(gain))
            if len(remaining) >= len(parts):
                # A headland blocks the direct connection. Reopen the edge
                # of the deposit around it without cutting through rock.
                gain = area(gain.difference(original.exterior.buffer(width)))
                remaining = polygons(original.difference(gain))
                if len(remaining) >= len(parts):
                    return None
            parts = remaining
    arms = exits(m, gain, before, frame, bed.grid) if not gain.is_empty else ()
    if not arms:
        return None
    channels = union(a.channel for a in arms)
    gain = area(gain.difference(channels))
    if gain.is_empty:
        return None
    body = union([gain, channels])
    # The ledger belongs to the whole fan. Clipping cannot turn deposits
    # outside the crop back into material in transit.
    return replace(s, body=body, domain=replace(m, gain=gain, arms=arms))


def terminal_hosts(network: Water, old: list[Subject[Mouth]]) -> dict[UUID, Subject[Mouth]]:
    """Follow a resegmented trunk through all new confluences to its receiver."""
    prior = {s.domain.host: s for s in old}
    reaches = {s.id: s.domain for s in network.rivers.resolved}
    result: dict[UUID, Subject[Mouth]] = {}
    for uid, river in reaches.items():
        site = prior.get(river.inherited or uid)
        if not site:
            continue
        terminal = uid
        visited: set[UUID] = set()
        while terminal not in visited:
            visited.add(terminal)
            downstream = reaches[terminal].downstream
            if downstream not in reaches or downstream is None:
                break
            terminal = downstream
        if reaches[terminal].outlet == site.domain.outlet:
            result[terminal] = site
    return result


def candidates(
    network: Water,
    site: tuple[Ground, View],
    forcing: Forcing,
    targets: dict[UUID, Receiver],
    old: list[Subject[Mouth]],
) -> list[Subject[Mouth]]:
    bed, view = site
    ocean, tendency = forcing.ocean, forcing.tendency
    prior = terminal_hosts(network, old)
    proposals: list[Subject[Mouth]] = []
    used: set[UUID] = set()
    locked = protected(bed)
    for river in addressable(network.rivers):
        r = river.domain
        if not r.downstream or r.downstream not in targets or river.pinned:
            continue
        receiver = targets[r.downstream]
        earlier = prior.get(river.id)
        if earlier and earlier.id not in used:
            # Preserve the whole fan even when the refined host is split upstream.
            m = earlier.domain
            path = geo.LineString([*r.profile.xy, earlier.centre.coords[0]])
            proposals.append(
                replace(
                    earlier, domain=replace(m, host=river.id, approach=path, receiver=receiver.uid)
                )
            )
            used.add(earlier.id)
            continue
        item = contact(river, receiver, bed, ocean, tendency)
        if not item:
            continue
        candidate = item.delta(bed, locked)
        if candidate is None and r.outlet == "ocean":
            candidate = item.inlet(bed, locked)
        if candidate:
            proposals.append(candidate)
    for s in old:
        if s.id in used or view.frame.covers(s.centre):
            continue
        # The junction can be outside the crop while a single pass crosses it.
        receiver = max(
            (
                t
                for t in targets.values()
                if t.body.intersects(s.geometry) and t.lake == (s.domain.outlet == "lake")
            ),
            key=lambda t, shape=s.geometry: t.body.intersection(shape).area,
            default=None,
        )
        if receiver:
            proposals.append(replace(s, domain=replace(s.domain, receiver=receiver.uid)))
    return proposals


def finish(
    network: Water, bed: Ground, forcing: Forcing, view: View, parent: Water | None
) -> Water:
    if network.change is None or network.deposits is None:
        raise ValueError("Missing river earthwork")
    seas, supply = forcing.seas, forcing.supply
    locked = protected(bed)
    graph = network.drainage
    edits = Edits(
        bed,
        network.change.copy(),
        network.deposits.copy(),
        bed.marine.copy(),
        np.zeros_like(locked),
        graph.depth.copy(),
        graph.wet_labels().copy(),
        locked,
        np.zeros_like(graph.depth),
    )
    targets = receivers(network, seas)
    old = inherited(parent.mouths, view) if parent else []
    used = {s.id for s in old}
    proposals = candidates(network, (bed, view), forcing, targets, old)
    accepted: list[Subject[Mouth]] = []
    lakes: dict[UUID, list[Geometry]] = {}
    ocean_edits: list[Mouth] = []
    # Reserve larger outlets first. A competing fan cannot spend the same shelf twice.
    for s in sorted(proposals, key=lambda s: (s.id not in used, -s.domain.delivered, s.id)):
        m = s.domain
        target = targets[m.receiver]
        occupied = union(
            other.geometry for other in accepted if other.geometry.intersects(s.geometry)
        )
        fitted = connected(s, target, bed)
        adjusted = edits.accept(fitted, target, occupied) if fitted else None
        if not adjusted:
            continue
        accepted.append(adjusted)
        m = adjusted.domain
        if target.lake:
            lakes.setdefault(target.uid, []).append(m.gain)
        else:
            ocean_edits.append(m)

    edits.beaches(network, forcing.ocean)
    maxima = np.zeros(graph.basins.max().item() + 1)
    np.maximum.at(maxima, edits.labels, edits.depth)

    def reshape(lake: Subject[Lake]) -> Subject[Lake]:
        outline = lake.geometry
        if lake.id in lakes:
            outline = area(outline.difference(union(lakes[lake.id])))
        depth = maxima.item(lake.domain.basin)
        return replace(lake, body=outline, domain=replace(lake.domain, depth_m=depth))

    outlets = {s.domain.host: s.domain for s in accepted}
    rivers = tuple(shoreline(s, targets, outlets) for s in network.rivers.subjects)
    graph = replace(graph, depth=edits.depth, basins=edits.labels.ravel())
    network = replace(
        network,
        drainage=graph,
        rivers=replace(network.rivers, subjects=rivers),
        change=edits.change,
        deposits=edits.sediment,
        lakes=replace(network.lakes, subjects=tuple(map(reshape, network.lakes.subjects))),
        mouths=family(view, accepted),
    )
    fertility, salt = potential(network, bed, supply, edits.marine, edits.damp)
    shores = Shores(
        union(m.gain for m in ocean_edits),
        union(m.loss for m in ocean_edits),
        edits.marine,
        edits.worked,
        fertility,
        salt,
    )
    return replace(network, shores=shores)
