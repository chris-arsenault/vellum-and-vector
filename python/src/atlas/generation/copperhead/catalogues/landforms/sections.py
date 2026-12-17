"""Signed relief on established tectonic axes and through structural basins."""

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.tectonics import Role
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import fractal2d, smoothstep

from .definition import Formation, Section

SECTIONS = {
    Role.TRENCH: (Section.TRENCH, -2.85, "subduction-trench"),
    Role.RIDGE: (Section.RIDGE, 1.45, "spreading-ridge"),
    Role.TRANSFORM: (Section.TRANSFORM, -0.028, None),
    Role.RIFT: (Section.RIFT, -0.021, None),
    Role.OPENING: (Section.RIFT, -0.021, None),
}


def section(
    f: Formation, u: Field, v: Field, *, dx: Field, dy: Field, step: float, seed: int
) -> Field:
    model = f.model
    hw = 0.5 * f.width
    if f.half_widths:
        # Follow the same physical breadth as the parent tectonic band.
        stations = np.linspace(-0.5, 0.5, len(f.half_widths))
        v = v * hw / np.interp(u, stations, f.half_widths)
    r = 2 * np.abs(v)
    if model == Section.TRENCH:
        # V2 asymmetric foredeep and flexural rise in the oriented path frame.
        tv = fractal2d(dx, dy, seed + 2, hw * 0.75, 8, hurst=0.8, mode="billow", pixel_span=step)
        fv = fractal2d(dx, dy, seed + 3, hw * 1.1, 7, hurst=0.82, pixel_span=step)
        foredeep = (1 - smoothstep(0.15, 1.15, np.abs(2 * v + 0.12))) * (
            0.72 + 0.34 * tv + 0.16 * fv
        )
        outer = 0.16 * (1 - smoothstep(0.0, 0.45, np.abs(2 * v - 0.82)))
        return foredeep - outer
    if model == Section.RIDGE:
        # Echelon spreading centres, each split by an axial graben.
        flank = max(0.065 * hw, min(0.40 * hw, f.relief / 0.3))
        n = max(1, round(0.8 * f.length / hw))
        rng = Stream(seed)
        breaks = np.cumsum(0.65 + 0.70 * rng.units(n))
        breaks = breaks / breaks.item(-1)
        starts = np.concatenate((np.zeros(1), breaks[:-1]))
        slot = np.searchsorted(starts[1:], u + 0.5)
        at = (u + 0.5 - starts[slot]) / (breaks[slot] - starts[slot])
        offsets = rng.units(n)
        shift = ((slot % 2) - 0.5) * 0.14 + (offsets[slot] - 0.5) * 0.06
        across = np.abs(v - shift) * f.width / flank
        noise = fractal2d(
            dx, dy, seed + 1, flank * 1.55, 12, hurst=0.85, mode="ridged", pixel_span=step
        )
        high = np.exp(-across) * smoothstep(0.0, 0.14, np.minimum(at, 1 - at))
        graben = 0.42 * smoothstep(0.68, 0.96, high)
        return np.maximum(0.0, 0.42 * (1 - r) + 0.58 * high + 0.18 * noise - graben)
    if model == Section.BASIN:
        return smoothstep(1.0, 0.25, 2 * np.hypot(u, v)) * (1 + 0.4 * v)
    if model == Section.RIFT:
        return smoothstep(0.64, 0.28, r) - 0.28 * np.exp(-(((r - 0.72) / 0.17) ** 2))
    return np.exp(-((r / 0.23) ** 2))
