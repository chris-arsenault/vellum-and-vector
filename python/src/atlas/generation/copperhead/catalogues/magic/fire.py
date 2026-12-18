"""Cores feed branching faults. Cooling leaves a conductive record."""

from collections.abc import Iterator
from dataclasses import dataclass
from math import atan2, ceil, cos, exp, log1p, sin, sqrt, tau
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import LineString, Point, box
from shapely.ops import linemerge, substring

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.chance import Stream, noise
from atlas.generation.copperhead.contacts import trace
from atlas.generation.copperhead.families.population import Distribution
from atlas.generation.copperhead.grid import Grid, gaussian, smoothstep
from atlas.generation.copperhead.products.landforms import Feature, Group, Landforms
from atlas.generation.copperhead.products.provinces import ROCK_KEYS, Structure
from atlas.generation.copperhead.spatial import Geometry, coords, parts
from atlas.generation.materials.crust import CRUSTS
from atlas.generation.materials.rock import ROCKS, Rock

from .medium import Bedrock, Frame, Model, Path, Pattern, Style, belt, path

# Physical dimensions of the reference ore body used for the composition study.
REFERENCE_SPAN_M = 32000.0
HALO_SIGMA = 6.5
RADIATION_SIGMA = 2.4
FORK_CELLS = 29


def steer(f: Frame, points: Field, worth: Field) -> Field:
    # Test a fan across the chance walk. Keep the attachment to the parent fixed.
    delta = np.gradient(points, axis=0)
    normal = np.column_stack((-delta[:, 1], delta[:, 0]))
    offsets = normal[:, None, :] * np.linspace(-1.2, 1.2, 7)[None, :, None]
    fan = points[:, None, :] + offsets
    score = ndi.map_coordinates(
        worth,
        [(fan[:, :, 1] - f.grid.y.item(0)) / f.step, (fan[:, :, 0] - f.grid.x.item(0)) / f.step],
        order=1,
        mode="nearest",
    )
    score -= np.linspace(-0.3, 0.3, 7)[None, :] ** 2
    move = offsets[np.arange(len(points)), np.argmax(score, axis=1)]
    points[1:] += ndi.gaussian_filter1d(move, 1, axis=0)[1:]
    return points


def splays(
    f: Frame,
    parents: tuple[Path, ...],
    length: float,
    spacing: float,
    worth: Field,
) -> tuple[Path, ...]:
    """Smaller fractures must open from actual inherited strands."""
    boundary = box(*f.grid.centres)
    children: list[Path] = []
    # Different refinement steps can hit the same maximum branch length.
    # The fork belongs to the spacing that located it on the parent path.
    rank = f"{length}/{spacing}" if f.prior else str(length)
    for parent in parents:
        if not parent.geometry.intersects(boundary):
            continue
        rng = Stream(key(parent.id, f"forks/{rank}"))
        line = parent.geometry
        for i, d in enumerate(np.arange(rng.unit() * spacing, line.length, spacing)):
            p = line.interpolate(float(d))
            if not boundary.contains(p):
                continue
            q = line.interpolate(float(d) + length * 0.1)
            heading = atan2(q.y - p.y, q.x - p.x) + rng.choice([-1, 1]) * rng.uniform(0.35, 1.25)
            for branch in trace(
                boundary,
                Point(p.x, p.y),
                float(heading),
                length / 9,
                (4, 8),
                key(parent.id, f"splay/{rank}/{i}"),
                splay=True,
            ):
                points = steer(f, coords(branch), worth)
                if len(points) > 1:
                    children.append(
                        path(
                            parent.id,
                            f"fork/{rank}/{i}",
                            points,
                            length * 0.063,
                            parent.domain.force * rng.uniform(0.38, 0.82),
                        )
                    )
    return (*parents, *children)


def feed(f: Frame, origin: int, worth: Field) -> tuple[Field, tuple[Path, ...]]:
    """A geothermal focus, a fissure swarm or an impact strewn field."""
    rng = Stream(key(f.source, "cores"))
    cores = np.zeros_like(f.x)
    routes: list[Path] = []
    unit = f.extent_m / REFERENCE_SPAN_M
    bearing = f.bedrock.bearing if f.bedrock else rng.unit() * tau
    boundary = box(*f.grid.centres)
    if f.bedrock and f.bedrock.trunk:
        trunk = f.bedrock.trunk
        routes.append(trunk)
        # Spent segments carry the old mineral skeleton between active fields.
        if f.style[2] == 2:
            return cores, tuple(routes)
    for i in range((1, 4, 17)[origin]):
        along = across = 0.0
        if i:
            if origin == 1:
                along, across = rng.normal(0, 3800), rng.normal(0, 780)
            else:
                along = rng.uniform(1300, 12800)
                across = rng.normal(0, along * 0.26)
        along *= unit
        across *= unit
        px = f.origin[0] + along * cos(bearing) - across * sin(bearing)
        py = f.origin[1] + along * sin(bearing) + across * cos(bearing)
        force = 1.0 if i == 0 else rng.uniform(0.35, 0.91) * exp(-abs(along) / 17000)
        if f.bedrock and f.bedrock.trunk:
            force *= f.bedrock.trunk.domain.force
        radius = unit * force * rng.uniform(520, 1600)
        cores += force * np.exp(-((f.x - px) ** 2 + (f.y - py) ** 2) / radius**2)
        arms = (8, 5, 2)[origin] if i == 0 else rng.integers(1, 4)
        for j in range(arms):
            heading = bearing + (j + rng.uniform(-0.25, 0.25)) * tau / arms
            for line in trace(
                boundary,
                Point(px, py),
                heading,
                640 * unit * force,
                (11, 14),
                key(f.source, f"arm/{i}/{j}"),
                splay=True,
            ):
                points = steer(f, coords(line), worth)
                routes.append(path(f.source, f"vein/{i}/{j}", points, 300 * unit * force, force))
    return cores, tuple(routes)


def fire(f: Frame) -> Pattern:
    origin, joints, age = f.style
    unit = f.extent_m / REFERENCE_SPAN_M
    u, v = f.axes(f.bedrock.bearing if f.bedrock else 0.47)
    if f.bedrock is None:
        basalt = smoothstep(
            -0.36, 0.36, f.noise("host rock", 6500) + 0.38 * f.noise("inclusions", f.step * 17)
        )
        shale, igneous = ROCKS[Rock.SHALE], ROCKS[Rock.BASALT]
        rock = shale.carries_fire + (igneous.carries_fire - shale.carries_fire) * basalt
        burial = basalt
        intact = 0.34 + 0.47 * basalt
    else:
        rock = f.bedrock.conductance
        burial = f.bedrock.hardness
        intact = 0.34 + 0.47 * f.bedrock.jointing
    cracks = belt(np.sin((v / unit + 2900 * f.noise("faults", 9200 * unit)) / 1260), 0.42)
    cross = belt(np.sin((u / unit + 2400 * f.noise("joints", 4800 * unit)) / 770), 0.39)
    if f.bedrock is not None:
        cracks = np.maximum(f.bedrock.faults, cracks * f.bedrock.jointing)
    conductive = rock * (intact + (0.25, 0.68, 1.12)[joints] * (cracks + 0.65 * cross))
    if f.prior:
        cores = f.carried("cores")
        trunks = f.paths()
        length, spacing = min(f.step * FORK_CELLS, 1400 * unit), f.step * 19
        conductive += 0.48 * f.carried("altered")
    else:
        cores, trunks = feed(f, origin, conductive)
        length, spacing = 3500.0 * unit, (2900.0, 1900.0, 1230.0)[joints] * unit
    # Conducting trunks attract returning branches. A blockage retains part of the flow.
    worth = conductive + 0.85 * gaussian(f.lines(trunks), 1.5)
    routes = splays(f, trunks, length, spacing, worth)
    if not f.prior:
        branches = routes[len(trunks) :]
        routes = trunks + splays(f, branches, 1400 * unit, 1250 * unit, worth)
    flux = np.zeros_like(cores)
    east, north = np.zeros_like(cores), np.zeros_like(cores)
    for route in routes:
        xy = coords(route.geometry)
        rows, cols, line = f.stroke(xy, route.domain.force)
        flux[rows, cols] += line
        # Carry direction along the local tangent, including returning branches.
        if len(rows):
            delta = np.diff(xy, axis=0)
            mid = (xy[1:] + xy[:-1]) * 0.5
            where = np.column_stack((f.grid.x[cols], f.grid.y[rows]))
            nearest = np.argmin(np.sum((where[:, None, :] - mid[None, :, :]) ** 2, axis=2), axis=1)
            tangent = delta[nearest]
            weights = line / (np.linalg.norm(tangent, axis=1) + 0.01 * f.step)
            east[rows, cols] += tangent[:, 0] * weights
            north[rows, cols] += tangent[:, 1] * weights
    obstruction = flux * np.maximum(0, 0.87 - conductive)
    junction = np.maximum(flux - f.lines(routes), 0)
    secondary = gaussian(1.6 * junction + 0.92 * obstruction, 1.2)
    if f.prior:
        cores = cores * (1 + 0.43 * f.noise("individual cores", f.step * 12))
        # Existing junctions already store their parent-scale energy.
        secondary = secondary * 0.42
    cores += secondary
    openness = smoothstep(
        -0.28, 0.38, f.noise("sealing", 5100 * unit) + (0.62, 0.1, -0.27)[age] + 0.12 * conductive
    )
    altered = np.tanh(gaussian(flux, 1.1) * 2.4)
    if f.prior:
        altered = np.maximum(altered, 0.72 * f.carried("altered"))
    current = gaussian(flux, 0.64) * conductive * openness
    # Radiation traverses permeable beds farther and dissipates in tight ground.
    radiation = gaussian(current + cores * openness, RADIATION_SIGMA)
    halo = gaussian(radiation, HALO_SIGMA) * (0.46 + 0.86 * conductive)
    if f.prior:
        halo = 0.75 * f.carried("halo") + 0.25 * halo
    # Old conduits retain their baked margins after transmission stops.
    hardening = altered * (0.72 + 0.26 * np.tanh(current))
    energy = cores * (0.12 + 0.88 * openness) + 0.77 * current + 0.83 * radiation + halo
    return Pattern(
        {
            "energy": energy,
            "hardening": hardening,
            "cores": cores,
            "veins": current,
            "altered": altered,
            "conductance": conductive,
            "spent": altered * (1 - openness),
            "halo": halo,
            "buried": cores * smoothstep(0.15, 0.7, burial),
            "east": east * openness,
            "north": north * openness,
        },
        (secondary + current * 0.19) * (0.28 + altered),
        routes,
    )


FIRE = Model(
    "Fire",
    "energy",
    (
        ("Single core", "Fissure swarm", "Impact fan"),
        ("Tight rock", "Jointed beds", "Shattered rock"),
        ("Open", "Sealing", "Spent"),
    ),
    fire,
    0.095,
    0.007,
)


def supports(st: Structure, forms: Landforms) -> Iterator[Distribution]:
    """Available mineral stock scales with the area of the carrier rock."""

    def stock(uid: UUID, body: Geometry, share: float, spacing: float) -> Distribution:
        span = sqrt(body.area)
        return Distribution(
            identity(uid, f"fire/{st.seed}"),
            uid,
            body,
            body.area * share,
            spacing * span,
            0.14 * span,
            0.52,
            0.32,
        )

    for block in st.blocks:
        crust = CRUSTS[block.domain.crust]
        if crust.marine or not block.geometry.area:
            continue
        permeability = sum(s.share * ROCKS[s.key].carries_fire for s in crust.suite)
        yield stock(block.id, block.geometry, 0.003 * permeability, 0.58)
    # A belt can expose a separate ore body. Impacts deliver their own stock.
    for site in forms.formations:
        d = site.domain
        if d.group == Group.STRUCTURE or not site.geometry.area:
            continue
        # A formation exposes ore only when it intersects a mineralized
        # pocket. Larger exposures are more likely to intersect one.
        density = ROCKS[d.rock].carries_fire / REFERENCE_SPAN_M**2
        if Stream(key(site.id, "mineralization")).unit() >= 1 - exp(-density * site.geometry.area):
            continue
        exposure = ROCKS[d.rock].jointing
        if d.group == Group.IMPACT:
            yield stock(site.id, site.geometry, 0.82, 1.0)
        elif not d.marine:
            yield stock(site.id, site.geometry, 0.12 + 0.24 * exposure, 0.87)


def suitability(rock: Rock, fracture: float) -> float:
    return ROCKS[rock].carries_fire * (1 + 3 * fracture)


def style(seed: int, host: Feature | None, rock: Rock, fracture: float) -> Style:
    rng = Stream(seed)
    swarm = rng.unit() < 0.24 + 0.58 * fracture
    origin = 2 if host and host.domain.group == Group.IMPACT else int(swarm)
    joints = ROCKS[rock].jointing + 0.36 * fracture
    return (origin, int(joints > 0.32) + int(joints > 0.61), rng.integers(0, 3))


def bedrock(st: Structure, grid: Grid, bearing: float) -> Bedrock:
    x, y = grid.points()
    xy = np.column_stack((x.ravel(), y.ravel()))
    rock = st.sample(xy, nearest=True).rock
    faults = np.zeros_like(x)
    # A wide deformation band varies slowly over an individual ore body.
    # Sample each intersecting band at its own spacing and interpolate.
    frame = box(*grid.centres)
    tree, _, widths = st.network
    indices = np.asarray(
        tree.query(frame, predicate="dwithin", distance=float(np.max(widths, initial=0.0))),
        dtype=np.int64,
    )
    lines = parts(tree.geometries)

    def samples(axis: Field, low: float, high: float, width: float) -> tuple[slice, Field]:
        interval = slice(
            int(axis.searchsorted(low - width)), int(axis.searchsorted(high + width, side="right"))
        )
        points = axis[interval]
        if len(points) < 2:
            return interval, points
        span = points.item(-1) - points.item(0)
        count = ceil(span / (0.18 * width / 5)) + 1
        if count < len(points):
            points = np.linspace(points.item(0), points.item(-1), count)
        return interval, points

    for i in range(len(indices)):
        k = indices.item(i)
        width = widths.item(k)
        line = lines[k]
        sigma = 0.18 * width
        if line.distance(frame) > width:
            continue
        # Narrow fractures cover only a small part of a regional grid.
        a, b, c, d = line.bounds
        cols, xs = samples(grid.x, a, c, width)
        rows, ys = samples(grid.y, b, d, width)
        target = faults[rows, cols]
        if not target.size:
            continue
        xx, yy = np.meshgrid(xs, ys)
        distance = line.distance(np.asarray(geo.points(xx, yy)))
        if distance.shape != target.shape:
            zoom = (target.shape[0] / len(ys), target.shape[1] / len(xs))
            distance = ndi.zoom(distance, zoom, order=1)
        np.maximum(target, np.exp(-((distance / sigma) ** 2)), out=target)
    return Bedrock(
        np.array([ROCKS[k].carries_fire for k in ROCK_KEYS])[rock].reshape(x.shape),
        np.array([ROCKS[k].hardness for k in ROCK_KEYS])[rock].reshape(x.shape),
        np.array([ROCKS[k].jointing for k in ROCK_KEYS])[rock].reshape(x.shape),
        faults.reshape(x.shape),
        bearing,
    )


@dataclass(frozen=True)
class FireSystem:
    """A finite run of mineralization along a connected tectonic system."""

    id: UUID
    host: UUID
    axis: LineString
    width: float


def systems(st: Structure) -> Iterator[FireSystem]:
    """Chance of a deep source rises with connected fractured length.

    Supply decays along strike. Most systems run out on part of a single
    trace, but a persistent one can follow linked traces through many rocks.
    """
    faults: dict[UUID, list[LineString]] = {}
    breadth: dict[UUID, float] = {}
    for t in st.paths:
        if t.domain.role.admits_splays:
            group = t.domain.system
            faults.setdefault(group, []).extend(
                line for line in parts(geo.get_parts(t.geometry)) if isinstance(line, LineString)
            )
            breadth[group] = max(breadth.get(group, 0.0), t.domain.width)
    for group, lines in faults.items():
        axes = (
            line for line in parts(geo.get_parts(linemerge(lines))) if isinstance(line, LineString)
        )
        axis = max(axes, key=lambda a: a.length, default=None)
        if axis is None or not axis.length:
            continue
        # One deep ignition per 6000 km of connected faults on average.
        rng = Stream(key(group, "fire system"))
        if rng.unit() >= 1 - exp(-axis.length / 6_000_000):
            continue
        persistence = -log1p(-Stream(key(group, "persistence")).unit())
        length = min(axis.length, persistence * (axis.length * 0.25 + breadth[group]))
        # Contrasts in the host rock trap stock. Where the fracture crosses
        # a province contact, centre the mineralized run on one such trap.
        width = sqrt(breadth[group] * REFERENCE_SPAN_M)
        stations = np.linspace(0, axis.length, 1 + ceil(axis.length / (width / 2)))
        probes = axis.interpolate(stations)
        provinces = st.locate(geo.get_coordinates(probes), nearest=True)
        changes = np.flatnonzero(np.diff(provinces))
        if len(changes):
            i = changes.item(rng.integers(0, len(changes)))
            contact = (stations.item(i) + stations.item(i + 1)) / 2
            start = max(0.0, min(contact - length / 2, axis.length - length))
        else:
            start = rng.unit() * (axis.length - length)
        course = substring(axis, start, start + length)
        if isinstance(course, LineString):
            # Mineralization wanders inside the deformation band. Bend the
            # whole trunk before subdivision so adjacent ends always meet.
            spacing = width / 12
            xy = coords(course.segmentize(spacing))
            tangent = np.gradient(xy, axis=0)
            direction = np.column_stack((-tangent[:, 1], tangent[:, 0]))
            direction /= np.maximum(np.linalg.norm(direction, axis=1, keepdims=True), 1e-9)
            offset = noise(key(group, "fire"), "fissure", xy, width, spacing)
            trunk = LineString(xy + direction * offset[:, None] * width * 0.24)
            yield FireSystem(identity(group, "fire"), group, trunk, width)


@dataclass(frozen=True)
class District:
    centre: Point
    course: LineString
    strength: float
    style: Style


def districts(system: FireSystem, st: Structure) -> Iterator[District]:
    """Adjacent districts share the exact ends of the conducting trunk."""
    axis = system.axis
    count = ceil(axis.length / system.width)
    # Uneven fracture spacing sets the size of each catchment along strike.
    lengths = 0.45 + Stream(key(system.id, "catchments")).units(count)
    stations: Field = np.zeros(count + 1)
    stations[1:] = np.cumsum(lengths)
    stations *= axis.length / stations.item(-1)
    centres = [
        axis.interpolate((stations.item(i) + stations.item(i + 1)) / 2) for i in range(count)
    ]
    rocks = st.sample(np.array([(p.x, p.y) for p in centres]), nearest=True).rock
    rng = Stream(key(system.id, "storage"))
    # A single supply reaches the whole system. Resistant contacts dam the
    # flow and leave stock behind. A depleted run preserves its old path.
    supply = 1.0
    for i, centre in enumerate(centres):
        rock = ROCKS[ROCK_KEYS[rocks.item(i)]]
        course = substring(axis, stations.item(i), stations.item(i + 1))
        if not isinstance(course, LineString):
            continue
        transmission = 1 - exp(-rock.carries_fire)
        stored = supply * (1 - transmission)
        force = supply * transmission
        supply -= stored * course.length / axis.length
        age = int(rng.unit() > force) + int(rng.unit() > force)
        joints = int(rock.jointing > 0.32) + int(rock.jointing > 0.61)
        yield District(centre, course, force, (int(stored > 0.46), joints, age))
