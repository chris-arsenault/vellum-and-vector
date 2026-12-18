"""Sanctity spreads along anchor links. A breach limits the whole enclosure."""

import numpy as np
from scipy import ndimage as ndi
from shapely import box

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import gaussian, gradient, smoothstep

from .medium import Frame, Model, Path, Pattern, path


def links(f: Frame, density: int, range_m: float) -> tuple[Field, tuple[Path, ...]]:
    rng = Stream(key(f.source, "sanctuaries"))
    n = (13, 26, 42)[density]
    # Inhibit sites in the immediate neighbourhood of an existing anchor.
    # The intercepted links below can form several nested circuits.
    sites = [f.origin]
    for _ in range(n * 3):
        x = rng.normal(f.origin[0], 6520)
        y = rng.normal(f.origin[1], 5220)
        if (
            abs(x - f.origin[0]) < 13200
            and abs(y - f.origin[1]) < 13200
            and all((x - a) ** 2 + (y - b) ** 2 > 9000**2 / n for a, b in sites)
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
            stock, weight * np.exp(-((f.x - x) ** 2 + (f.y - y) ** 2) / (weight * 940) ** 2)
        )
        for j in range(i):
            q = centres[j, :]
            vec = q - centres[i, :]
            length = float(np.linalg.norm(vec))
            if length > range_m * (0.53 + 0.54 * min(weight, power.item(j))):
                continue
            midpoint = q - vec * 0.5
            # A closer compatible anchor intercepts the connection.
            if np.any(np.linalg.norm(centres - midpoint, axis=1) < 0.47 * length):
                continue
            t = np.linspace(0, 1, 29)
            offset = ndi.gaussian_filter1d(rng.units(len(t)) - 0.5, 2.8)
            normal = np.array([-vec.item(1), vec.item(0)])
            points = centres[i, :] + np.outer(t, vec) + np.outer(np.sin(np.pi * t) * offset, normal)
            routes.append(path(f.source, f"link/{i}/{j}", points, 480, weight * power.item(j)))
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
            if not edges.intersects(line.interpolate(float(d))):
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
        wall = boundary >= level
        held = np.where(ndi.binary_fill_holes(wall) & ~wall, level, held)
    return held


def divert(incoming: Field, protected: Field) -> tuple[Field, Field]:
    # Redistribute each blocked parcel toward permeable gaps on its flanks.
    # The stream function records how much force still passes below each point.
    obstacle = gaussian(protected, 2)
    diverted = incoming * obstacle
    # A homogeneous interior cannot absorb its own diverted force. Prefer
    # passages with a low binding strength over small internal variations.
    capacity = (1 - obstacle) ** 2 * (1 - smoothstep(0.05, 0.38, protected))
    density = diverted / (ndi.gaussian_filter1d(capacity, 13, axis=0) + 1e-6)
    east = incoming - diverted + capacity * ndi.gaussian_filter1d(density, 13, axis=0)
    _, bend = gradient(np.cumsum(east - incoming, axis=0))
    return east, -bend


def hallowed(f: Frame) -> Pattern:
    population, reach, damage = f.style
    if f.prior:
        anchors = f.carried("anchors")
        network = strands(f, f.paths())
    else:
        anchors, network = links(f, population, (5100, 7850, 12500)[reach])
    wear = f.noise("breaks", 2350) + 0.35 * f.noise("local flaws", f.step * 12)
    integrity = 1 - smoothstep(0.63, 0.94, wear + (0.0, 0.18, 0.45)[damage])
    line = gaussian(f.lines(network), 1.12)
    edge = (1 - np.exp(-5 * line)) * integrity
    closed = enclosure(edge)
    # Closed paths strengthen the edges supporting them. Open arms still conduct.
    binding = ndi.maximum_filter(closed, 7)
    wall = edge * (0.86 + 0.68 * binding * (1 - edge))
    interior = enclosure(wall)
    if f.prior:
        # A partial loop in this crop can belong to a whole enclosing circuit.
        interior = np.maximum(interior, f.carried("interior"))
        wall = np.maximum(wall, 0.57 * f.carried("boundary") * integrity)
    sanctuary = np.maximum(np.maximum(interior, wall), anchors)
    incoming = f.carried("east") if f.prior else np.exp(-(((f.y - 900) / 7900) ** 2))
    extra = np.maximum(0, sanctuary - f.carried("sanctity")) if f.prior else sanctuary
    east, north = divert(incoming, extra)
    if f.prior:
        north += f.carried("north")
    rim = np.hypot(east, north) - incoming
    return Pattern(
        {
            "sanctity": sanctuary,
            "anchors": anchors,
            "boundary": wall,
            "interior": interior,
            "permeability": 1 - sanctuary,
            "incoming": incoming,
            "displaced": np.maximum(0, rim),
            "east": east,
            "north": north,
        },
        wall * (0.35 + binding + gaussian(np.maximum(0, rim), 2)),
        network,
    )


HALLOWED = Model(
    "Hallowed",
    "sanctity",
    (
        ("Scattered anchors", "Clustered anchors", "Crowded anchors"),
        ("Local links", "Long links", "Far links"),
        ("Intact", "Weak links", "Breached"),
    ),
    hallowed,
    0.18,
    0.025,
)
