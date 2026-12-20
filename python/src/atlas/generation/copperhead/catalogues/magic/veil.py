"""Tears propagate along the strained contact between two realized influences."""

from collections.abc import Callable
from dataclasses import dataclass, replace
from math import atan2, ceil, cos, hypot, pi, sin, sqrt
from uuid import UUID

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import XY, Field, key
from atlas.generation.copperhead.catalogues.fields import Door
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import gaussian, gradient, smoothstep
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.skeletons import sample_grid

from .medium import Axis, Frame, Influence, Model, Path, Pattern, Style, belt, path
from .pressure import WIDTH_M

STRONG_CONTACT = 0.10
DRIVE_FLOOR = -0.071
MIN_SEPARATION_SQUARED = 1.3


def interference(a: Field, b: Field, step: float) -> Field:
    """A change of dominance matters only inside the common footprint."""
    difference = a - b
    contrast = np.hypot(*gradient(difference)) / step
    return np.sqrt(a * b) * belt(difference, 0.79) * np.tanh(contrast * 6200)


# Each pair competes over a change of dominance, even when several
# contacts share the same rupture. A ward can seal an opening but
# cannot be a cause of a tear.
CONTACTS = (("energy", "retained"), ("pressure", "retained"), ("vitality", "deposit"))


FIELD_IDS = {"retained": "aurora.retained", "pressure": "pressure.intensity"}


def contributors(signals: list[Influence], active: Field) -> tuple[Influence, ...]:
    """Exclude unrelated patches sharing a rectangular work window."""
    amounts: dict[str, Field] = {}
    for s in signals:
        amounts[s.quantity] = np.maximum(amounts.get(s.quantity, 0.0), s.amount)
    valid: list[Influence] = []
    for s in signals:
        for pair in CONTACTS:
            if s.quantity not in pair:
                continue
            other = amounts.get(pair[1 - pair.index(s.quantity)])
            if other is not None and np.any(active * s.amount * other > VEIL.reach**2):
                valid.append(s)
                break
    return tuple(valid)


def spacing(step: float) -> float:
    # Resolve a strained front on the 6.2 km contrast scale. Once
    # substructure is visible use the native geological samples.
    return min(step, max(step / 3, 6200.0 / 5))


def style(load: Field, step: float) -> Style:
    # Compare the contact to its physical support instead of imposing
    # the same duration and resistance on every boundary.
    peak = load.max().item()
    width = np.count_nonzero(load > peak / 2) * step**2
    duration = 2 if width > 6200.0**2 else 1
    return (2, 0 if peak > STRONG_CONTACT else 1, duration)


def stability(openings: Field, charge: Field, ward: Field) -> Field:
    return openings * (1 - smoothstep(0.18, 0.65, charge)) * (1 - smoothstep(0.0, 0.35, ward))


def coastal(intensity: Field, shore: Field) -> Field:
    """The receiving coast, within a beam width of the waterline."""

    return intensity * np.exp(-((shore / WIDTH_M) ** 2))


def fronts(
    values: dict[str, Field], step: float, spread: float
) -> tuple[Field, Field, Field, Field]:
    """Sum local loads. The strongest contact supplies the fracture tangent."""

    def read(amount: Field) -> Field:
        v = gaussian(amount, spread)
        return v / (v + 0.24)

    fields = {k: read(v) for k, v in values.items()}
    zero = np.zeros_like(next(iter(values.values())))
    first = second = contrast = peak = total = zero
    for left, right in CONTACTS:
        if left not in fields or right not in fields:
            continue
        a, b = fields[left], fields[right]
        drive = interference(a, b, step)
        wins = drive > peak
        first = np.where(wins, values[left], first)
        second = np.where(wins, values[right], second)
        contrast = np.where(wins, a - b, contrast)
        peak = np.maximum(peak, drive)
        total = total + drive
    # Living roots relax the ground. Crystallized beds hold it open.
    total = (
        total * (1 - 0.6 * fields.get("vitality", zero)) * (1 + 0.8 * fields.get("deposit", zero))
    )
    return first, second, contrast, total


def contact(
    inputs: tuple[Influence, ...], step: float, spread: float
) -> tuple[Field, Field, Field, Field]:
    if not inputs[0].quantity:
        # The flat study supplies two contributors directly.
        left, right = inputs
        x, y = gaussian(left.amount, spread), gaussian(right.amount, spread)
        a, b = x / (x + 0.24), y / (y + 0.24)
        return left.amount, right.amount, a - b, interference(a, b, step)
    values: dict[str, Field] = {}
    for signal in inputs:
        v = values.setdefault(signal.quantity, np.zeros_like(signal.amount))
        np.maximum(v, signal.amount, out=v)
    return fronts(values, step, spread)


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
    # The next rupture only changes the load near its own course.
    # Keep the same neighbourhood for the blur when updating a subwindow.
    drive = np.minimum(gaussian(remaining, 1.4), remaining) - toughness
    while True:
        i, j = divmod(int(np.argmax(drive)), n)
        peak = drive.item(i, j)
        if peak <= 0:
            break
        tangent = atan2(dy.item(i, j), dx.item(i, j)) + pi / 2
        points = [(float(j), float(i))]
        for direction_side, heading in enumerate((tangent, tangent + pi)):
            direction = heading
            x, y = float(j), float(i)
            arm: list[tuple[float, float]] = []
            while 1 <= x < n - 1 and 1 <= y < n - 1:
                turn = best_turn(drive, contact, x, y, direction)
                direction += turn + rng.uniform(-0.17, 0.17)
                x += 1.45 * cos(direction)
                y += 1.45 * sin(direction)
                if sample_grid(drive, x, y) < DRIVE_FLOOR or any(
                    (x - a) ** 2 + (y - b) ** 2 < MIN_SEPARATION_SQUARED for a, b in arm[:-2]
                ):
                    break
                arm.append((x, y))
            points = arm[::-1] + points if direction_side == 0 else points + arm
        if len(points) == 1:
            remaining[i, j] = 0
            drive[i, j] = -toughness[i, j]
            continue
        xy = np.array(points) * f.step + (x0, y0)
        rupture = path(
            f.source, f"rupture/{f.step}/{len(courses)}", xy, 3 * f.step, min(1.0, peak + 0.51)
        )
        courses.append(rupture)
        # Long ruptures unload a broader strip than short splinters.
        reach = 2.6 + 0.48 * sqrt(rupture.geometry.length / f.step)
        pad = ceil(4 * reach) + 6
        xs, ys = [p[0] for p in points], [p[1] for p in points]
        top, bottom = max(0, int(min(ys)) - pad), min(n, int(max(ys)) + pad + 1)
        left, right = max(0, int(min(xs)) - pad), min(n, int(max(xs)) + pad + 1)
        zone = np.s_[top:bottom, left:right]
        band = gaussian(f.lines((rupture,))[zone], reach)
        remaining[zone] *= 1 - 0.98 * np.tanh(5 * reach * band)
        halo = np.s_[max(0, top - 6) : bottom + 6, max(0, left - 6) : right + 6]
        local = gaussian(remaining[halo], 1.4)
        r, c = min(6, top), min(6, left)
        drive[zone] = (
            np.minimum(local[r : r + bottom - top, c : c + right - left], remaining[zone])
            - toughness[zone]
        )
    return tuple(courses), remaining


def veil(f: Frame) -> Pattern:
    sharpness, resistance, duration = f.style
    spread = (3.7, 1.9, 0.78)[sharpness]
    if f.inputs:
        first, second, contrast, incident = contact(f.inputs, f.step, spread)
    else:
        # Both causes can be beyond a child which sees only the displaced ground.
        first = second = contrast = incident = np.zeros_like(f.x)
    incident = incident * (0.68, 1.0, 1.42)[duration]
    if f.footprint is not None:
        incident *= f.footprint
    load = incident
    if f.prior:
        # A finer window resolves changes at the contact. Stress already
        # discharged by a parent tear cannot nucleate another parallel tear.
        old = f.carried("interference")
        residual = f.carried("residual")
        load = np.maximum(0, residual + incident - old)
    toughness = (0.12, 0.19, 0.28)[resistance] * (1 + 0.73 * f.noise("tensile faults", 18 * f.step))
    courses, residual = fracture(f, load, contrast, toughness)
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
    fresh = f.lines(courses[len(f.paths()) :]) if f.prior else seams
    gy, gx = gradient(gaussian(fresh, 3.1))
    east, north = -gx * f.step * 210, -gy * f.step * 210
    # Stable apertures survive only at local concentrations of persistent strain.
    sustained = gaussian(fresh * load, 1.5)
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
            "first": first,
            "second": second,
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
        Axis("Contact", ("Diffuse contact", "Mixed edge", "Abrupt change")),
        Axis("Ground", ("Fragile", "Resisting", "Tough")),
        Axis("Duration", ("Brief", "Sustained", "Persistent")),
    ),
    veil,
    0.16,
    0.009,
    ("distortion",),
)


def mobility(shore: Field, step: float) -> Field:
    """Feather motion at the fixed waterline."""
    return smoothstep(0.0, 2 * step, np.abs(shore))


@dataclass(frozen=True)
class Opening:
    id: UUID
    tear: UUID
    point: XY
    partner: UUID | None = None


def pair(stable: list[Opening], scale: Scale) -> tuple[Opening, ...]:
    """Pair each mouth with a distant independent one. An unmatched mouth stays wild."""

    def distance(a: Opening, b: Opening) -> float:
        dx = abs(a.point[0] - b.point[0])
        return hypot(
            min(dx, scale.width - dx) if scale.cylindrical else dx, a.point[1] - b.point[1]
        )

    result: list[Opening] = []
    left = sorted(stable, key=lambda o: o.id)
    while left:
        a = left.pop()
        if left:
            b = max(left, key=lambda b: distance(a, b))
            if distance(a, b) > scale.span * 0.1:
                left.remove(b)
                result.extend((replace(a, partner=b.id), replace(b, partner=a.id)))
                continue
        result.append(a)
    return tuple(result)


def doors(openings: tuple[Opening, ...], pressure_at: Callable[[XY], float]) -> tuple[Door, ...]:
    """Air falls through each pair of openings from high pressure to low."""
    mouths = {o.id: o for o in openings}
    found: list[Door] = []
    for a in openings:
        b = mouths.get(a.partner) if a.partner else None
        if b is None or a.id > b.id:
            continue
        if pressure_at(a.point) < pressure_at(b.point):
            found.append(Door(b.point, a.point))
        else:
            found.append(Door(a.point, b.point))
    return tuple(found)
