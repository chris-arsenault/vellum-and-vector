"""Cores feed branching faults. Cooling leaves a conductive record."""

from math import atan2, cos, exp, sin, tau

import numpy as np
from scipy import ndimage as ndi
from shapely import Point, box

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.contacts import trace
from atlas.generation.copperhead.grid import gaussian, smoothstep
from atlas.generation.copperhead.spatial import coords
from atlas.generation.materials.rock import ROCKS, Rock

from .medium import Frame, Model, Path, Pattern, belt, path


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
    for parent in parents:
        if not parent.geometry.intersects(boundary):
            continue
        rng = Stream(key(parent.id, f"forks/{length}"))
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
                key(parent.id, f"splay/{length}/{i}"),
                splay=True,
            ):
                points = steer(f, coords(branch), worth)
                if len(points) > 1:
                    children.append(
                        path(
                            parent.id,
                            f"fork/{length}/{i}",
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
    bearing = rng.unit() * tau
    boundary = box(*f.grid.centres)
    for i in range((1, 4, 17)[origin]):
        along = across = 0.0
        if i:
            if origin == 1:
                along, across = rng.normal(0, 3800), rng.normal(0, 780)
            else:
                along = rng.uniform(1300, 12800)
                across = rng.normal(0, along * 0.26)
        px = f.origin[0] + along * cos(bearing) - across * sin(bearing)
        py = f.origin[1] + along * sin(bearing) + across * cos(bearing)
        force = 1.0 if i == 0 else rng.uniform(0.35, 0.91) * exp(-abs(along) / 17000)
        radius = force * rng.uniform(520, 1600)
        cores += force * np.exp(-((f.x - px) ** 2 + (f.y - py) ** 2) / radius**2)
        arms = (8, 5, 2)[origin] if i == 0 else rng.integers(1, 4)
        for j in range(arms):
            heading = bearing + (j + rng.uniform(-0.25, 0.25)) * tau / arms
            for line in trace(
                boundary,
                Point(px, py),
                heading,
                640 * force,
                (11, 14),
                key(f.source, f"arm/{i}/{j}"),
                splay=True,
            ):
                points = steer(f, coords(line), worth)
                routes.append(path(f.source, f"vein/{i}/{j}", points, 300 * force, force))
    return cores, tuple(routes)


def fire(f: Frame) -> Pattern:
    origin, joints, age = f.style
    u, v = f.axes(0.47)
    basalt = smoothstep(
        -0.36, 0.36, f.noise("host rock", 6500) + 0.38 * f.noise("inclusions", f.step * 17)
    )
    shale, igneous = ROCKS[Rock.SHALE], ROCKS[Rock.BASALT]
    rock = shale.carries_fire + (igneous.carries_fire - shale.carries_fire) * basalt
    cracks = belt(np.sin((v + 2900 * f.noise("faults", 9200)) / 1260), 0.42)
    cross = belt(np.sin((u + 2400 * f.noise("joints", 4800)) / 770), 0.39)
    conductive = rock * (
        0.34 + 0.47 * basalt + (0.25, 0.68, 1.12)[joints] * (cracks + 0.65 * cross)
    )
    if f.prior:
        cores = f.carried("cores")
        trunks = f.paths()
        length, spacing = f.step * 29, f.step * 19
        conductive += 0.48 * f.carried("altered")
    else:
        cores, trunks = feed(f, origin, conductive)
        length, spacing = 3500.0, (2900.0, 1900.0, 1230.0)[joints]
    # Conducting trunks attract returning branches. A blockage retains part of the flow.
    worth = conductive + 0.85 * gaussian(f.lines(trunks), 1.5)
    routes = splays(f, trunks, length, spacing, worth)
    if not f.prior:
        branches = routes[len(trunks) :]
        routes = trunks + splays(f, branches, 1400, 1250, worth)
    flux = np.zeros_like(cores)
    east, north = np.zeros_like(cores), np.zeros_like(cores)
    obstruction = np.zeros_like(cores)
    for route in routes:
        line = f.lines((route,))
        xy = coords(route.geometry)
        flux += line
        # Carry direction along the local tangent, including returning branches.
        rows, cols = np.nonzero(line)
        if len(rows):
            delta = np.diff(xy, axis=0)
            mid = (xy[1:] + xy[:-1]) * 0.5
            where = np.column_stack((f.grid.x[cols], f.grid.y[rows]))
            nearest = np.argmin(np.sum((where[:, None, :] - mid[None, :, :]) ** 2, axis=2), axis=1)
            tangent = delta[nearest]
            weights = line[rows, cols] / (np.linalg.norm(tangent, axis=1) + 0.01 * f.step)
            east[rows, cols] += tangent[:, 0] * weights
            north[rows, cols] += tangent[:, 1] * weights
        obstruction += line * np.maximum(0, 0.87 - conductive)
    junction = np.maximum(flux - f.lines(routes), 0)
    secondary = gaussian(1.6 * junction + 0.92 * obstruction, 1.2)
    if f.prior:
        cores = cores * (1 + 0.43 * f.noise("individual cores", f.step * 12))
        # Existing junctions already store their parent-scale energy.
        secondary = secondary * 0.42
    cores += secondary
    openness = smoothstep(
        -0.28, 0.38, f.noise("sealing", 5100) + (0.62, 0.1, -0.27)[age] + 0.12 * conductive
    )
    altered = np.tanh(gaussian(flux, 1.1) * 2.4)
    if f.prior:
        altered = np.maximum(altered, 0.72 * f.carried("altered"))
    current = gaussian(flux, 0.64) * conductive * openness
    # Radiation traverses permeable beds farther and dissipates in tight ground.
    radiation = gaussian(current + cores * openness, 2.4)
    halo = gaussian(radiation, 6.5) * (0.46 + 0.86 * conductive)
    if f.prior:
        halo = 0.75 * f.carried("halo") + 0.25 * halo
    energy = cores * (0.12 + 0.88 * openness) + 0.77 * current + 0.83 * radiation + halo
    return Pattern(
        {
            "energy": energy,
            "cores": cores,
            "veins": current,
            "altered": altered,
            "conductance": conductive,
            "spent": altered * (1 - openness),
            "halo": halo,
            "buried": cores * smoothstep(0.15, 0.7, basalt),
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
