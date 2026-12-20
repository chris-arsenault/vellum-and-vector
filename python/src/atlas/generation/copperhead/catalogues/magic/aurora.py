"""Magnetic precipitation, mobile charge and the cleavage left in a host rock."""

from math import cos, pi, sin, tau

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS, Samples
from atlas.generation.copperhead.catalogues.magic.fields import Aurora
from atlas.generation.copperhead.catalogues.substrate import Spectra
from atlas.generation.copperhead.chance import Spectrum, draws
from atlas.generation.copperhead.grid import Grid, smoothstep
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.shapes import CRYSTAL_CLEAVAGE
from atlas.generation.materials.rock import ROCKS, RockFacts


def affinity(rock: RockFacts) -> float:
    """Ordered silica catches light. Open pores and broken joints let it escape."""
    return (0.24 + 0.76 * rock.quartz) * (1 - 0.65 * rock.porosity) * (1 - 0.36 * rock.jointing)


HOLD = np.array([affinity(ROCKS[k]) for k in ROCK_KEYS])


def sky(fields: Spectra) -> tuple[Field, Field]:
    """Long-run oval and today's narrower curtains share a tilted magnetic axis."""
    chart = fields.chart
    west, south, _, _ = chart.bounds
    angles = draws(fields.seed, "dipole", 1, 3) * tau
    pole, tilt, phase = angles.item(0), angles.item(1), angles.item(2)
    inclination = pi / 6 + pi / 9 * sin(tilt)
    # Open charts show a portion of a turn. A cylinder closes exactly at the seam.
    turn = chart.width if chart.cylindrical else 2 * max(chart.height, chart.width)
    lon = tau * (fields.x - west) / turn - pole
    low, high = chart.latitudes or (-90.0, 90.0)
    a, b = chart.ordinate(low), chart.ordinate(high)
    ordinate = a + (b - a) * (fields.y - south) / chart.height
    vertical = ordinate if chart.equal_area else np.sin(ordinate * pi / 2)
    magnetic = vertical * cos(inclination) + np.sqrt(1 - vertical**2) * sin(inclination) * np.cos(
        lon
    )
    # The residence belt is much broader than an individual fold of light.
    bend = fields.field(1, Spectrum(chart.span * 0.32, 5, hurst=0.8))
    latitude = np.arcsin(np.clip(magnetic, -1, 1))
    offset = np.abs(latitude + 0.22 * bend) - 0.99
    exposure = np.exp(-0.5 * (offset / 0.24) ** 2)
    folds = fields.field(2, Spectrum(chart.span * 0.14, 5, hurst=0.72))
    drift = offset + 0.24 * np.sin(3 * lon + phase) + 0.13 * folds
    # Individual sheets split and converge along the oval. Each has its
    # own active longitudes, so the whole belt need not be lit at once.
    sheets = draws(fields.seed, "curtains", 5, 4)
    incident = 0.035 * np.exp(-0.5 * (drift / 0.19) ** 2)
    for i in range(len(sheets)):
        wave = (2 + i) * lon + tau * sheets.item(i, 0)
        centre = 0.28 * (sheets.item(i, 1) - 0.5) + 0.09 * np.sin(wave)
        width = 0.013 + 0.026 * sheets.item(i, 2)
        light = 0.5 + 0.45 * np.cos(wave + bend + tau * sheets.item(i, 3))
        incident = np.maximum(incident, light * np.exp(-0.5 * ((drift - centre) / width) ** 2))
    return incident, exposure


def capture(incident: Field, hold: Field) -> tuple[Field, Field]:
    """The same caught, kept and drained split as the ice reservoir in V2."""
    caught = incident * (0.3 + 0.7 * hold)
    return caught * hold, caught * (1 - hold)


def migration(grid: Grid, drained: Field, *, wraps: bool, parent: Aurora | None) -> Field:
    """Resolve exchange among neighbouring beds within this band of detail."""
    # The parent already transported the broad component. Resolve a smaller
    # catchment, reading mobile charge beyond the cut for the entire kernel.
    sigma = 2.0
    if parent is None:
        return ndi.gaussian_filter(drained, sigma, mode=("nearest", "wrap" if wraps else "nearest"))
    pad = int(4 * sigma)
    x, y = np.meshgrid(
        grid.x.item(0) + grid.step * np.arange(-pad, len(grid.x) + pad, dtype=np.float64),
        grid.y.item(0) + grid.step * np.arange(-pad, len(grid.y) + pad, dtype=np.float64),
    )
    _, outside = capture(parent.incident, HOLD[parent.rock])
    mobile = parent.grid.linear(outside, x, y, wraps=parent.wraps)
    mobile[pad:-pad, pad:-pad] = drained
    return ndi.gaussian_filter(mobile, sigma)[pad:-pad, pad:-pad]


def deposit(seed: int, chart: Scale, grid: Grid, samples: Samples, parent: Aurora | None) -> Aurora:
    fields = Spectra(key(seed, "aurora"), chart, grid)
    shape = fields.x.shape
    rock = samples.rock.reshape(shape)
    grain = samples.grain.reshape(shape)
    hold = HOLD[rock]
    wraps = parent is None and chart.cylindrical

    def inherit(values: Field) -> Field:
        if parent is None:
            raise ValueError("Aurora inheritance needs a parent")
        return parent.grid.linear(values, fields.x, fields.y, wraps=parent.wraps)

    if parent is None:
        incident, exposure = sky(fields)
    else:
        # A local anomaly can concentrate a curtain, never create a second sky.
        anomaly = fields.field(3, Spectrum(8 * parent.grid.step, 5, hurst=0.7))
        incident = inherit(parent.incident) * (1 + 0.65 * np.tanh(2 * anomaly))
        exposure = inherit(parent.exposure)
    kept, drained = capture(incident, hold)
    retained = kept + hold * migration(grid, drained, wraps=wraps, parent=parent)
    # Repeated deposition fills receptive sites even where the sky is now dark.
    crystal = 1 - np.exp(-4 * exposure * hold**2)
    axis = grain
    if parent is not None:
        # Zooming is not a new epoch. Resolve a mixture of the inherited and
        # local response, with the bed itself deciding how much charge it holds.
        old_hold = inherit(HOLD[parent.rock])
        retained = 0.5 * (retained + inherit(parent.retained) * hold / old_hold)
        # A fracture plane has no arrow. Average its doubled bearing so a
        # 180-degree reversal carries the same information through a crop.
        old = parent.crystal
        east = inherit(old * np.cos(2 * parent.axis))
        north = inherit(old * np.sin(2 * parent.axis))
        axis = 0.5 * np.arctan2(
            north + crystal * np.sin(2 * grain), east + crystal * np.cos(2 * grain)
        )
    return Aurora(grid, wraps, incident, exposure, retained, crystal, axis, rock)


def cleave(layer: Aurora, heights: Field, shore: Field) -> tuple[Field, Field]:
    """Grow adjoining faces along two cleavage planes from the exposed relief."""
    grid = layer.grid
    # At each resolution grow the newly visible prisms. No open-water source
    # or bathymetric gradient may project a wall back onto the beach.
    reach = 6
    strength = smoothstep(0.03, 0.77, layer.crystal) * smoothstep(0, grid.step * reach, shore)
    active = strength > 0
    if not active.any():
        return np.zeros_like(heights), strength
    mode = ("nearest", "wrap" if layer.wraps else "nearest")
    z = np.maximum(0, heights)
    # Local relief sets the slope of each face. A plane falling away from a
    # high point can overgrow a steep flank, but has no purchase on flat land.
    rough = np.abs(z - ndi.gaussian_filter(z, reach, mode=mode))
    fall = 1.25 * ndi.gaussian_filter(rough, reach, mode=mode)[active] / reach
    rows, cols = np.nonzero(active)
    x, y = grid.x[cols], grid.y[rows]
    face = z.copy()
    for cleavage in CRYSTAL_CLEAVAGE:
        angle = layer.axis[active] + cleavage.bearing_rad
        dx, dy = np.cos(angle) * grid.step, np.sin(angle) * grid.step
        origin = face[active]
        envelope = origin
        for distance in range(1 - reach, reach):
            if distance:
                adjacent = grid.linear(
                    face, x + distance * dx, y + distance * dy, wraps=layer.wraps
                )
                # Attenuate the last part of the face. Cutting off a full
                # height prism at its search radius leaves a second cliff.
                weight = 1 - smoothstep(0.4, 1.0, abs(distance) / reach)
                growth = weight * (adjacent - origin - abs(distance) * fall)
                envelope = np.maximum(envelope, origin + growth)
        face[active] = envelope
    # Material filling a face comes from the surrounding host. Subtract
    # the local mean over that same footprint to leave both cuts and rises.
    growth = (face - z) * strength
    weight = ndi.gaussian_filter(strength, reach, mode=mode)
    mean = ndi.gaussian_filter(growth, reach, mode=mode)
    return growth - strength * np.divide(
        mean, weight, out=np.zeros_like(mean), where=weight > 0
    ), strength


def cooling_c(incident: Field, retained: Field) -> Field:
    """Incoming light favours cold air. Charged ground keeps it cold after the light has moved."""
    return 3 * np.clip(incident, 0.0, 1.0) + 2 * np.clip(retained, 0.0, 1.0)


def pressure_change(incident: Field) -> Field:
    """Cold air sinks beneath a bright sky and builds a local high."""
    return 2 * incident


def regional_pressure(incident: Field) -> Field:
    """Bright curtains sustain a high well beyond the falling light."""
    return pressure_change(incident) * incident


def stillness(incident: Field) -> Field:
    """The share of the wind that still blows under a curtain."""
    return 1 - 0.45 * np.clip(incident, 0.0, 1.0)


def ice_retention(charge: Field) -> Field:
    """Fraction of an ordinary summer's melt lost from charged ice."""
    return 1 / (1 + np.maximum(0, charge))


def sliding(charge: Field) -> Field:
    """How deeply charged ice cuts while moving over the bed."""
    return 1 + 0.4 * np.tanh(charge)


def ice_memory(carried: Field, released: Field) -> Field:
    """A fraction binds at the toe. A strong flush carries more charge away."""
    return 0.35 * carried / (1 + released)


def summit_frost_c(height: Field, retained: Field, crystal: Field) -> Field:
    """Cooling of snow in charged crystal highlands, beyond the air's lapse rate.

    A tall collector traps repeated falls of light. Dark crystal alone cannot
    hold snow and charged coastal ground lacks the relief of a summit.
    """
    collector = smoothstep(400.0, 1500.0, height)
    binding = np.sqrt(np.maximum(0.0, crystal * retained))
    return 30.0 * collector * (-np.expm1(-105.0 * binding))
