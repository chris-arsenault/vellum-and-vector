"""A finite stock moves with brine and leaves successive crystallization fronts."""

from collections.abc import Iterator
from dataclasses import dataclass
from math import sqrt

import numpy as np

from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.catalogues.geography import Structure
from atlas.generation.copperhead.catalogues.landforms.definition import Feature, Landforms, Section
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import gaussian, gradient, smoothstep
from atlas.generation.copperhead.subjects import Distribution
from atlas.generation.materials.rock import ROCKS, Rock

from .medium import Frame, Habitat, Model, Pattern, Style

# The original pool, pockets and pan were drawn across a 32 km reference site.
REFERENCE_M = 32_000.0
# Local exchange samples the finer capillaries, as in the lab's fivefold zoom.
REFERENCE_SAMPLES = 192
BED_DEPTH_SHARE = 0.0018


def redistribute(mobile: Field, attraction: Field, pace: Field, span: float) -> Field:
    """Each donor splits its mobile share between reachable pores.

    Normalize the same radial kernel over the available receiving sites.
    The return pass accumulates shares without a preferred grid direction.
    """
    share = mobile * pace
    receivers = gaussian(attraction, span)
    density = np.divide(share, receivers, out=np.zeros_like(share), where=receivers > 0)
    share = np.where(receivers > 0, share, 0.0)
    return mobile - share + attraction * gaussian(density, span)


@dataclass(frozen=True)
class SaltBasin:
    permeability: Field
    seep: Field
    travel: float
    pulses: tuple[float, ...]
    margins: Field
    crystal: Field
    brine: Field
    reserve: Field
    head: Field
    old: Field


def salt_basin(f: Frame) -> SaltBasin:
    source, carrier, history = f.style
    bed = f.bedrock
    scale = f.extent_m / REFERENCE_M
    x, y = f.axes(bed.bearing if bed is not None else 0.38)
    x, y = x / scale, y / scale
    capillaries = f.noise("capillaries", f.step * 13)
    pores = f.noise("porosity", 4200 * scale) + 0.42 * capillaries
    cracks = np.abs(f.noise("salt fractures", f.step * 35) + 0.27 * pores)
    if bed is not None:
        pores += bed.porosity - 0.4
    seep = smoothstep(-0.32, 0.42, pores)
    permeability = np.clip(
        0.13 + (0.34, 0.57, 0.76)[carrier] * seep + 0.27 * np.exp(-cracks * 18), 0, 1
    )
    if bed is not None:
        permeability = np.clip(permeability * (0.45 + bed.permeability) + 0.38 * bed.faults, 0, 1)
        permeability *= bed.land
    # Padding can grow without changing either the basin or the range of transport.
    travel = f.extent_m / f.step
    if f.prior:
        travel = min(travel / 5, REFERENCE_SAMPLES)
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
            (x + 3100 * f.noise("inlets", 11900 * scale)) / width,
            (y + 2900 * f.noise("embayments", 8400 * scale)) / depth,
        )
        head = basin - 0.26 * pores
        if bed is not None and bed.grade_m is not None:
            # The pressure surface follows local relief relative to the source.
            centre = len(head) // 2
            grade = bed.grade_m - bed.grade_m.item(centre, centre)
            head += 0.25 * np.tanh(grade / (0.004 * f.extent_m))
        reserve = 1.85 * (1 - smoothstep(0.23, 1.23, head)) * (0.8 + 0.4 * seep)
        if source == 1:
            reserve *= 0.38 + 0.84 * smoothstep(-0.21, 0.18, f.noise("pockets", 6300 * scale))
        crystal = np.zeros_like(head)
        old = crystal.copy()
        brine = reserve * 0.28
    if bed is not None:
        reserve *= bed.land
        brine *= bed.land
    return SaltBasin(
        permeability, seep, travel, pulses, margins, crystal, brine, reserve, head, old
    )


def salt(f: Frame) -> Pattern:
    b = salt_basin(f)
    bed = f.bedrock
    permeability, seep, travel, pulses, margins = (
        b.permeability,
        b.seep,
        b.travel,
        b.pulses,
        b.margins,
    )
    crystal, brine, reserve, head, old = b.crystal, b.brine, b.reserve, b.head, b.old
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
        if bed is not None:
            attract *= bed.land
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
            sigma = (0.013 + 0.048 * (1 - phase / 6)) * travel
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
    fields = {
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
    }
    if bed is not None:
        # Empty pores take the first crystals. A broken roof vents the pressure.
        excess = np.maximum(0, crystal - bed.porosity)
        confinement = bed.bedding * (1 - bed.jointing) * (1 - bed.faults) * bed.land
        fields["expansion_m"] = BED_DEPTH_SHARE * f.extent_m * confinement * np.tanh(excess)
    return Pattern(fields, front + 0.32 * fresh + 0.12 * mobilized)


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
    retained=("dissolved", "reserve"),
)


def supports(st: Structure, forms: Landforms) -> Iterator[Distribution]:
    """Ancient brine stock belongs to the basin, independent of modern drainage."""
    for host in forms.formations:
        basin = host.domain
        if basin.model != Section.BASIN or basin.marine or not host.geometry.area:
            continue
        span = sqrt(host.geometry.area)
        depth = abs(basin.relief)
        storage = depth / (depth + 0.004 * basin.width)
        yield Distribution(
            identity(host.id, f"salt/{st.seed}"),
            host.id,
            host.geometry,
            host.geometry.area * storage,
            spacing_m=0.85 * span,
            uncertainty_m=0.24 * span,
            concentration=0.5,
            clustering=0.35,
        )


def suitability(rock: Rock, fracture: float, height: float | None) -> float:
    if height is None or height < 0:
        return 0.0
    bed = ROCKS[rock]
    return (bed.porosity + bed.bedding) * (1 + fracture) / (1 + height)


def style(seed: int, host: Feature | None, rock: Rock, fracture: float) -> Style:
    rng = Stream(seed)
    bed = ROCKS[rock]
    broken = max(bed.jointing, fracture)
    breadth = host.domain.width / host.domain.length if host else bed.bedding
    source = 1 if rng.unit() < broken else 2 * int(rng.unit() < breadth)
    carrier = int(rng.unit() < bed.permeability) + int(rng.unit() < broken)
    return source, carrier, rng.integers(0, 3)


BASINS = Habitat(
    SALT,
    supports,
    suitability,
    style,
    "brine",
    apron=12,
    growth=16,
    samples_per_cell=1,
    samples_per_source=REFERENCE_SAMPLES,
)


def albedo_c(deposit: Field) -> Field:
    """Pale evaporites cool the surface under solar heating."""
    return -2.5 * np.tanh(deposit)


def smoothness(deposit: Field) -> Field:
    """Nothing on a glass flat slows the wind."""
    return 1 + 0.25 * np.tanh(deposit)


def thirst(deposit: Field) -> Field:
    """Dry crust draws water out of the air that crosses it."""
    return np.tanh(deposit)


def seasonal_swing(deposit: Field, dissolved: Field) -> Field:
    """Dry crust heats and cools fast. Standing brine evens out the year."""
    return 1 + 0.35 * (np.tanh(deposit) - np.tanh(dissolved))


def brine_c(dissolved: Field) -> Field:
    """Dense brine entrains cold subsurface water."""
    return -2.0 * np.tanh(dissolved)
