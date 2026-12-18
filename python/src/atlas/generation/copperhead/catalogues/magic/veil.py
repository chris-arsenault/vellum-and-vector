"""Tears propagate along the strained contact between two realized influences."""

from math import atan2, cos, pi, sin, sqrt

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import gaussian, gradient, smoothstep
from atlas.generation.copperhead.skeletons import sample_grid

from .medium import Frame, Model, Path, Pattern, belt, path


def interference(a: Field, b: Field, step: float) -> Field:
    """A change of dominance matters only inside the common footprint."""
    difference = a - b
    contrast = np.hypot(*gradient(difference)) / step
    return np.sqrt(a * b) * belt(difference, 0.79) * np.tanh(contrast * 6200)


def best_turn(drive: Field, contact: Field, x: float, y: float, direction: float) -> float:
    def merit(turn: float) -> float:
        a = direction + turn
        px, py = x + 2 * cos(a), y + 2 * sin(a)
        return (
            sample_grid(drive, px, py) - 0.08 * abs(turn) - 0.21 * abs(sample_grid(contact, px, py))
        )

    return max((-0.84, -0.39, 0.0, 0.39, 0.84), key=merit)


def fracture(
    f: Frame, load: Field, contact: Field, toughness: Field
) -> tuple[tuple[Path, ...], Field]:
    dy, dx = gradient(gaussian(contact, 2))
    inherited = f.paths()
    relief = f.lines(inherited)
    remaining = load * (1 - 0.75 * np.tanh(7 * gaussian(relief, 3)))
    courses = list(inherited)
    n = len(load)
    # Each rupture discharges its neighbourhood before the next nucleation.
    rng = Stream(key(f.source, f"rupture/{f.step}"))
    x0, y0, _, _ = f.grid.centres
    while True:
        drive = np.minimum(gaussian(remaining, 1.4), remaining) - toughness
        i, j = divmod(int(np.argmax(drive)), n)
        peak = drive.item(i, j)
        if peak <= 0:
            break
        tangent = atan2(dy.item(i, j), dx.item(i, j)) + pi / 2
        points = [(float(j), float(i))]
        for direction_side, direction in enumerate((tangent, tangent + pi)):
            x, y = float(j), float(i)
            arm: list[tuple[float, float]] = []
            while 1 <= x < n - 1 and 1 <= y < n - 1:
                turn = best_turn(drive, contact, x, y, direction)
                direction += turn + rng.uniform(-0.17, 0.17)
                x += 1.45 * cos(direction)
                y += 1.45 * sin(direction)
                if sample_grid(drive, x, y) < -0.071 or any(
                    (x - a) ** 2 + (y - b) ** 2 < 1.3 for a, b in arm[:-2]
                ):
                    break
                arm.append((x, y))
            points = arm[::-1] + points if direction_side == 0 else points + arm
        if len(points) == 1:
            remaining[i, j] = 0
            continue
        xy = np.array(points) * f.step + (x0, y0)
        rupture = path(
            f.source, f"rupture/{f.step}/{len(courses)}", xy, 3 * f.step, min(1.0, peak + 0.51)
        )
        courses.append(rupture)
        # Long ruptures unload a broader strip than short splinters.
        reach = 2.6 + 0.48 * sqrt(rupture.geometry.length / f.step)
        band = gaussian(f.lines((rupture,)), reach)
        remaining *= 1 - 0.98 * np.tanh(5 * reach * band)
    return tuple(courses), remaining


def veil(f: Frame) -> Pattern:
    first, second = f.inputs
    sharpness, resistance, duration = f.style
    spread = (3.7, 1.9, 0.78)[sharpness]

    def read(amount: Field) -> Field:
        v = gaussian(amount, spread)
        return v / (v + 0.24)

    a, b = read(first.amount), read(second.amount)
    incident = interference(a, b, f.step) * (0.68, 1.0, 1.42)[duration]
    load = incident
    if f.prior:
        # A finer window resolves changes at the contact. Stress already
        # discharged by a parent tear cannot nucleate another parallel tear.
        old = f.carried("interference")
        residual = f.carried("residual")
        load = np.maximum(0, residual + incident - old)
    toughness = (0.12, 0.19, 0.28)[resistance] * (1 + 0.73 * f.noise("tensile faults", 18 * f.step))
    courses, residual = fracture(f, load, a - b, toughness)
    seams = f.lines(courses)
    release = load - residual
    # Released strain opens the faces nearest the rupture. The earlier
    # aperture survives even where the surrounding stress is spent.
    faces = gaussian(seams, 2.0)
    stress = gaussian(release, 2.0) * np.tanh(12 * faces)
    if f.prior:
        stress += 0.46 * f.carried("aperture")
    # Opposing displacements on the two faces of a seam. The inherited
    # displacement is in metres and survives outside a visible rupture.
    gy, gx = gradient(gaussian(seams, 3.1))
    east, north = -gx * f.step * 210, -gy * f.step * 210
    # Stable apertures survive only at local concentrations of persistent strain.
    sustained = gaussian(seams * load, 1.5)
    nuclei = np.equal(sustained, ndi.maximum_filter(sustained, 11))
    mouths = np.where(nuclei, smoothstep(0.03, 0.22, sustained), 0.0)
    openings = gaussian(mouths, 1.4) * 12
    if f.prior:
        east += f.carried("east")
        north += f.carried("north")
        openings = np.maximum(openings, 0.72 * f.carried("openings"))
    tear = seams + 0.85 * stress + openings
    return Pattern(
        {
            "tear": tear,
            "first": first.amount,
            "second": second.amount,
            "interference": incident,
            "strain": load,
            "seams": seams,
            "aperture": stress,
            "residual": residual,
            "openings": openings,
            "east": east,
            "north": north,
            "distortion": np.hypot(east, north),
        },
        stress + 0.33 * openings,
        courses,
    )


VEIL = Model(
    "Veil",
    "tear",
    (
        ("Diffuse contact", "Mixed edge", "Abrupt change"),
        ("Fragile", "Resisting", "Tough"),
        ("Brief", "Sustained", "Persistent"),
    ),
    veil,
    0.16,
    0.009,
)
