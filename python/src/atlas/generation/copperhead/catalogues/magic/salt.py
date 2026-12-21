"""A finite stock moves with brine and leaves successive crystallization fronts."""

from abc import ABC, abstractmethod
from collections.abc import Iterator
from dataclasses import dataclass, replace
from math import sqrt
from typing import Self, override

import numpy as np

from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.catalogues.geography import Structure
from atlas.generation.copperhead.catalogues.landforms.definition import (
    Feature,
    Landforms,
    Section,
    flooded,
)
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import gaussian, gradient, smoothstep
from atlas.generation.copperhead.subjects import Distribution
from atlas.generation.materials.rock import ROCKS, Rock

from .medium import Axis, Frame, Habitat, Model, Pattern, Style

# The original pool, pockets and pan were drawn across a 32 km reference site.
REFERENCE_M = 32_000.0
# Local exchange samples the finer capillaries, as in the lab's fivefold zoom.
REFERENCE_SAMPLES = 192
# The water levels of one, three and five climate cycles.
CYCLES = ((1.0,), (1.0, 0.69, 1.18), (1.0, 0.69, 1.18, 0.81, 1.38))
POCKETS = 1
# Depressions with no outlet, where lakes dried and left their salt.
CLOSED = (Section.BASIN, Section.RIFT)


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


def capillaries(f: Frame) -> Field:
    return f.noise("capillaries", f.step * 13)


@dataclass(frozen=True)
class Pores:
    """Where brine can move. Openness is signed, and negative where the ground is tight."""

    openness: Field
    seep: Field
    permeability: Field
    land: Field | float

    @classmethod
    def of(cls, f: Frame) -> Self:
        bed = f.bedrock
        scale = f.extent_m / REFERENCE_M
        openness = f.noise("porosity", 4200 * scale) + 0.42 * capillaries(f)
        cracks = np.abs(f.noise("salt fractures", f.step * 35) + 0.27 * openness)
        if bed is not None:
            openness += bed.porosity - 0.4
        seep = smoothstep(-0.32, 0.42, openness)
        carrier = (0.34, 0.57, 0.76)[f.style[1]]
        permeability = np.clip(0.13 + carrier * seep + 0.27 * np.exp(-cracks * 18), 0, 1)
        if bed is None:
            return cls(openness, seep, permeability, 1.0)
        wetted = permeability * (0.45 + bed.permeability) + 0.38 * bed.faults
        return cls(openness, seep, np.clip(wetted, 0, 1) * bed.land, bed.land)


@dataclass(frozen=True)
class Stock:
    """Salt still in store, moving as brine, and laid down as crystal."""

    reserve: Field
    brine: Field
    crystal: Field

    def rewet(self, wet: Field, permeability: Field) -> tuple["Stock", Field]:
        """Wetter spells dissolve the most accessible part of the preceding crust."""
        released = self.crystal * wet * permeability * 0.47
        supply = self.reserve * wet * 0.59
        return Stock(
            self.reserve - supply, self.brine + released + supply, self.crystal - released
        ), released

    def precipitate(self, capacity: Field) -> "Stock":
        """Brine beyond capacity settles on older crystal before it nucleates in open pores."""
        supersaturated = np.maximum(0, self.brine - capacity)
        seeds = gaussian(self.crystal, 1.2)
        solid = supersaturated * (0.45 + 0.5 * np.tanh(4 * seeds))
        return Stock(self.reserve, self.brine - solid, self.crystal + solid)


@dataclass(frozen=True)
class Shoreline(ABC):
    """The pressure surface a basin dries across, and where its brine gathers."""

    head: Field
    levels: tuple[float, ...]

    @abstractmethod
    def wet(self, level: float, pores: Pores) -> Field: ...

    @abstractmethod
    def rim(self, level: float, pores: Pores, crystal: Field) -> Field:
        """The strongest capillary pull, along the receding liquid boundary."""


@dataclass(frozen=True)
class Drying(Shoreline):
    """A basin drying for the first time, through each of its climate cycles."""

    @classmethod
    def of(cls, f: Frame, pores: Pores) -> Self:
        bed = f.bedrock
        source, _, history = f.style
        scale = f.extent_m / REFERENCE_M
        x, y = f.axes(bed.bearing if bed is not None else 0.38)
        # The source is the last connected pool, a string of pockets, or a broad pan.
        width = (4200, 8500, 12500)[source]
        depth = (4600, 3800, 9600)[source]
        basin = np.hypot(
            (x / scale + 3100 * f.noise("inlets", 11900 * scale)) / width,
            (y / scale + 2900 * f.noise("embayments", 8400 * scale)) / depth,
        )
        head = basin - 0.26 * pores.openness
        if bed is not None and bed.grade_m is not None:
            # The pressure surface follows local relief relative to the source.
            centre = len(head) // 2
            grade = bed.grade_m - bed.grade_m.item(centre, centre)
            head += 0.25 * np.tanh(grade / (0.004 * f.extent_m))
        return cls(head, CYCLES[history])

    def fill(self, f: Frame, pores: Pores) -> Stock:
        reserve = 1.85 * (1 - smoothstep(0.23, 1.23, self.head)) * (0.8 + 0.4 * pores.seep)
        if f.style[0] == POCKETS:
            scale = f.extent_m / REFERENCE_M
            reserve *= 0.38 + 0.84 * smoothstep(-0.21, 0.18, f.noise("pockets", 6300 * scale))
        reserve *= pores.land
        return Stock(reserve, reserve * 0.28, np.zeros_like(reserve))

    @override
    def wet(self, level: float, pores: Pores) -> Field:
        return 1 - smoothstep(level - 0.21, level + 0.13, self.head)

    @override
    def rim(self, level: float, pores: Pores, crystal: Field) -> Field:
        return np.exp(-(((self.head - level) / 0.107) ** 2))


@dataclass(frozen=True)
class Rewetting(Shoreline):
    """Local exchange through ground whose shorelines the parent already located.

    Crystals and liquid arrive separately. A joint can wet a previously dry bed.
    """

    margins: Field

    @classmethod
    def of(cls, f: Frame) -> Self:
        # Only resolve local capillary variation in the parent's pore pressure.
        head = f.carried("head") + 0.065 * capillaries(f)
        # The old shorelines stay as nucleation sites. Cracks still carry liquid.
        margins = np.zeros_like(head)
        for height in CYCLES[f.style[2]]:
            margins = np.maximum(margins, np.exp(-(((head - height) / 0.064) ** 2)))
        return cls(head, (0.68,), margins)

    @override
    def wet(self, level: float, pores: Pores) -> Field:
        return pores.permeability * level

    @override
    def rim(self, level: float, pores: Pores, crystal: Field) -> Field:
        # Old crystals seed renewed deposition where seepage reaches a margin.
        nuclei = gaussian(crystal, 1.6)
        return self.margins * (0.18 + np.tanh(nuclei)) * (0.24 + pores.seep)


@dataclass(frozen=True)
class Crust:
    """What one or more cycles left: the stock, its last change and what had dissolved."""

    stock: Stock
    previous: Field
    released: Field
    capacity: Field


def dry(shoreline: Shoreline, stock: Stock, pores: Pores, travel: float) -> Iterator[Crust]:
    """Advance liquid to the drying edge of each cycle in turn."""
    mobilized = np.zeros_like(stock.crystal)
    for level in shoreline.levels:
        previous = stock.crystal
        wet = shoreline.wet(level, pores)
        rim = shoreline.rim(level, pores, previous)
        attract = 0.05 + 0.55 * pores.permeability + rim * (4 + 6 * pores.permeability)
        attract *= pores.land
        stock, released = stock.rewet(wet, pores.permeability)
        mobilized = mobilized + released
        capacity = wet
        for phase in range(7):
            sigma = (0.013 + 0.048 * (1 - phase / 6)) * travel
            pace = 0.42 + 0.36 * pores.permeability
            moved = redistribute(stock.brine, attract, pace, sigma)
            # Shrinking water capacity leaves precipitate behind.
            capacity = (0.025 + wet * (1 - phase / 7)) * (1.04 - 0.58 * pores.permeability)
            stock = replace(stock, brine=moved).precipitate(capacity)
        yield Crust(stock, previous, mobilized, capacity)


def salt(f: Frame) -> Pattern:
    pores = Pores.of(f)
    # Padding can grow without changing either the basin or the range of transport.
    travel = f.extent_m / f.step
    if f.prior:
        shoreline = Rewetting.of(f)
        stock = Stock(
            f.carried("reserve") * pores.land,
            f.carried("dissolved") * pores.land,
            f.carried("deposit"),
        )
        crusts = tuple(dry(shoreline, stock, pores, min(travel / 5, REFERENCE_SAMPLES)))
        ancient = f.carried("ancient")
    else:
        shoreline = Drying.of(f, pores)
        crusts = tuple(dry(shoreline, shoreline.fill(f, pores), pores, travel))
        ancient = crusts[0].stock.crystal
    last = crusts[-1]
    crystal, brine = last.stock.crystal, last.stock.brine
    fresh = np.maximum(0, crystal - last.previous)
    front = np.hypot(*gradient(fresh))
    fields = {
        "deposit": crystal,
        "dissolved": brine,
        "ancient": ancient,
        "front": front,
        "saturation": brine / last.capacity,
        "released": last.released,
        "permeability": pores.permeability,
        "head": shoreline.head,
        "reserve": last.stock.reserve,
        "recent": fresh,
    }
    if f.bedrock is not None:
        fields["expansion_m"] = f.extent_m * f.bedrock.heave(crystal)
    return Pattern(fields, front + 0.32 * fresh + 0.12 * last.released)


SALT = Model(
    "Salt",
    "deposit",
    (
        Axis("Basin", ("Pool", "Pockets", "Pan")),
        Axis("Passage", ("Tight pores", "Seepage", "Open fissures")),
        Axis("History", ("First drying", "Three cycles", "Five cycles")),
    ),
    salt,
    0.065,
    0.004,
    retained=("dissolved", "reserve"),
)


def supports(st: Structure, forms: Landforms) -> Iterator[Distribution]:
    """Ancient brine stock lies where a closed basin or rift once held a lake.

    It belongs to the basin, independent of modern drainage.
    """
    for host in forms.formations:
        basin = host.domain
        if basin.model not in CLOSED or basin.marine or not host.geometry.area:
            continue
        lake = flooded(host)
        if not lake.area:
            continue
        span = sqrt(lake.area)
        depth = abs(basin.relief)
        storage = depth / (depth + 0.004 * basin.width)
        yield Distribution(
            identity(host.id, f"salt/{st.seed}"),
            host.id,
            lake,
            lake.area * storage,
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
    source = POCKETS if rng.unit() < broken else 2 * int(rng.unit() < breadth)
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


# Rarity is the chance of seeing no other island lake in a sample of ten lakes.
MIRAGE_SAMPLE = 10


def mirage(seed: int, frequency: float) -> bool:
    """Old shorelines sometimes reappear above an island in trapped brine."""
    return Stream(seed).unit() < (1 - frequency) ** MIRAGE_SAMPLE
