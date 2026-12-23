"""Constructed ground for the production resource forms."""

import numpy as np
from atlas.generation.copperhead.catalogues.resources.forms import (
    Ground,
    Habitat,
    Window,
    unit,
)


def valley(w: Window) -> Ground:
    cut = w.x + 0.18 * np.sin(4 * w.y) + 0.06 * w.texture(4, 0.45)
    hill = w.texture(5, 0.84) + 0.25 * w.texture(6, 0.23)
    relief = 120 + 45 * hill - 148 * np.exp(-((cut / 0.17) ** 2))
    return Ground(relief, unit(0.54 + 0.36 * w.texture(7, 0.72)), 0.42)


def coast(w: Window) -> Habitat:
    shore = w.y + 0.31 + 0.27 * np.sin(3.6 * w.x) + 0.21 * w.texture(32, 0.74)
    stream = abs(w.x + 0.15 * np.sin(w.y * 7) + 0.065 * w.texture(33, 0.52))
    wet = unit(0.28 + 0.24 * w.texture(34, 0.6) + 0.68 * np.exp(-stream * 8))
    z = 115 * shore * (1.1 - 0.65 * wet)
    return Habitat(
        z,
        z < 0,
        wet,
        unit(0.59 + 0.34 * w.texture(35, 0.84)),
        unit(0.64 + 0.42 * w.texture(36, 0.6)),
    )
