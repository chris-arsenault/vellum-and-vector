"""A finite stock moves with brine and leaves successive crystallization fronts."""

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.grid import gaussian, gradient, smoothstep

from .medium import Frame, Model, Pattern


def redistribute(mobile: Field, attraction: Field, pace: Field, span: float) -> Field:
    """Each donor splits its mobile share between reachable pores.

    Normalize the same radial kernel over the available receiving sites.
    The return pass accumulates shares without a preferred grid direction.
    """
    share = mobile * pace
    density = share / gaussian(attraction, span)
    return mobile - share + attraction * gaussian(density, span)


def salt(f: Frame) -> Pattern:
    source, carrier, history = f.style
    x, y = f.axes(0.38)
    capillaries = f.noise("capillaries", f.step * 13)
    pores = f.noise("porosity", 4200) + 0.42 * capillaries
    cracks = np.abs(f.noise("salt fractures", f.step * 35) + 0.27 * pores)
    seep = smoothstep(-0.32, 0.42, pores)
    permeability = np.clip(
        0.13 + (0.34, 0.57, 0.76)[carrier] * seep + 0.27 * np.exp(-cracks * 18), 0, 1
    )
    pulses = ((1.0,), (1.0, 0.69, 1.18), (1.0, 0.69, 1.18, 0.81, 1.38))[history]
    margins = np.zeros_like(x)
    if f.prior:
        # Crystals and liquid arrive separately. A joint can wet a previously dry bed.
        crystal = f.carried("deposit")
        brine = f.carried("dissolved")
        reserve = f.carried("reserve")
        # Only resolve local capillary variation. The broad pore pressure
        # already located the shorelines in the parent.
        head = f.carried("head") + 0.065 * capillaries
        old = f.carried("ancient")
        # Retain the old shorelines as nucleation sites during local rewetting.
        # Cracks still carry liquid via permeability.
        for height in pulses:
            margins = np.maximum(margins, np.exp(-(((head - height) / 0.064) ** 2)))
        pulses = (0.68,)
    else:
        # The source is the last connected pool, a string of pockets, or a broad pan.
        width = (4200, 8500, 12500)[source]
        depth = (4600, 3800, 9600)[source]
        basin = np.hypot(
            (x + 3100 * f.noise("inlets", 11900)) / width,
            (y + 2900 * f.noise("embayments", 8400)) / depth,
        )
        head = basin - 0.26 * pores
        reserve = 1.85 * (1 - smoothstep(0.23, 1.23, head)) * (0.8 + 0.4 * seep)
        if source == 1:
            reserve *= 0.38 + 0.84 * smoothstep(-0.21, 0.18, f.noise("pockets", 6300))
        crystal = np.zeros_like(head)
        old = crystal.copy()
        brine = reserve * 0.28
    capacity = np.ones_like(head)
    mobilized = np.zeros_like(head)
    previous = crystal.copy()
    for turn, level in enumerate(pulses):
        previous = crystal.copy()
        wet = (
            1 - smoothstep(level - 0.21, level + 0.13, head)
            if not f.prior
            else permeability * level
        )
        # The strongest capillary pull is along the receding liquid boundary.
        if f.prior:
            # Old crystals seed renewed deposition where seepage reaches a margin.
            nuclei = gaussian(crystal, 1.6)
            rim = margins * (0.18 + np.tanh(nuclei)) * (0.24 + seep)
        else:
            rim = np.exp(-(((head - level) / 0.107) ** 2))
        attract = 0.05 + 0.55 * permeability + rim * (4 + 6 * permeability)
        # Wetter spells dissolve the most accessible part of the preceding crust.
        released = crystal * wet * permeability * 0.47
        mobilized += released
        crystal = crystal - released
        supply = reserve * wet * 0.59
        reserve = reserve - supply
        brine = brine + released + supply
        # Advance liquid to the drying edge. Shrinking water capacity leaves
        # precipitate on older crystal seeds before it nucleates in open pores.
        for phase in range(7):
            sigma = (0.013 + 0.048 * (1 - phase / 6)) * len(head)
            brine = redistribute(brine, attract, 0.42 + 0.36 * permeability, sigma)
            capacity = (0.025 + wet * (1 - phase / 7)) * (1.04 - 0.58 * permeability)
            supersaturated = np.maximum(0, brine - capacity)
            seeds = gaussian(crystal, 1.2)
            solid = supersaturated * (0.45 + 0.5 * np.tanh(4 * seeds))
            crystal = crystal + solid
            brine = brine - solid
        if turn == 0 and not f.prior:
            old = crystal.copy()
    fresh = np.maximum(0, crystal - previous)
    front = np.hypot(*gradient(fresh))
    return Pattern(
        {
            "deposit": crystal,
            "dissolved": brine,
            "ancient": old,
            "front": front,
            "saturation": brine / capacity,
            "released": mobilized,
            "permeability": permeability,
            "head": head,
            "reserve": reserve,
            "recent": fresh,
        },
        front + 0.32 * fresh + 0.12 * mobilized,
    )


SALT = Model(
    "Salt",
    "deposit",
    (
        ("Pool", "Pockets", "Pan"),
        ("Tight pores", "Seepage", "Open fissures"),
        ("First drying", "Three cycles", "Five cycles"),
    ),
    salt,
    0.065,
    0.004,
)
