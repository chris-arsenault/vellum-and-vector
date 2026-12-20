"""Reproduction through connected roots, with competing colonies and dormancy."""

from collections.abc import Iterator
from math import sqrt

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues.geography import Structure
from atlas.generation.copperhead.catalogues.landforms.definition import Feature, Landforms
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import gaussian, smoothstep
from atlas.generation.copperhead.skeletons import Accretion, rasterize_segments
from atlas.generation.copperhead.subjects import Distribution
from atlas.generation.materials.crust import CRUSTS
from atlas.generation.materials.rock import ROCKS, Rock

from .medium import Axis, Frame, Habitat, Model, Pattern, Style

ALIGNED_SPRINGS = 3
CONTACT_FLOOR = 0.045
GERMINATION_FLOOR = 0.012

REFERENCE_SPAN_M = 32000.0
FRONT_STEPS = 26


def reservoirs(f: Frame, count: int) -> Field:
    rng = Stream(key(f.source, "springs"))
    x, y = f.axes(f.bedrock.bearing if f.bedrock else rng.uniform(-1.2, 1.2))
    unit = f.extent_m / REFERENCE_SPAN_M
    x, y = x / unit, y / unit
    stock = np.zeros_like(x)
    for i in range(count):
        dx, dy = (0.0, 0.0) if i == 0 else (rng.normal(0, 4300), rng.normal(0, 4900))
        if f.bedrock and count == ALIGNED_SPRINGS:
            # Springs break through along strike.
            dy *= 0.16
        stock += np.exp(-((x - dx) ** 2 + (y - dy) ** 2) / rng.uniform(420, 1450) ** 2)
    return stock


def colonize(start: Field, soil: Field, threads: Field, time: int) -> tuple[Field, Field, Field]:
    """Advance only from living neighbours. Older confluences become new sources."""
    amount = start.copy()
    contact = np.zeros_like(start)
    age = np.zeros_like(start)
    speed = np.clip(0.22 * soil + 0.74 * threads + 0.035, 0, 1) * (soil > 0)
    for _ in range(time):
        edge = ndi.maximum_filter(amount, 3)
        supply = ndi.uniform_filter(amount, 3)
        # Pioneers travel fastest on a root. Surrounded sites can also
        # receive sap from every established neighbour through receptive soil.
        exchange = supply * soil
        contact = (edge * 0.77 + supply * 0.52) * speed + 0.28 * exchange * supply
        # Growth can outrun support. A poor exploratory tip left without enough
        # neighbours withers, while a connected patch feeds back into the front.
        born = np.where(contact > CONTACT_FLOOR, contact, 0.0)
        gain = amount * (0.64 * soil + 0.38 * threads + 0.57 * supply - 0.23)
        amount = np.clip(amount + gain * (1 - amount) + born * (1 - amount) - 0.04 * amount, 0, 1)
        age += amount
    return amount, age / time, contact


def greenwood(f: Frame) -> Pattern:
    sites, barriers, maturity = f.style
    unit = f.extent_m / REFERENCE_SPAN_M
    pores = f.noise("root substrate", f.step * 19)
    wet = f.noise("groundwater", 5600 * unit) + 0.7 * pores
    channels = np.abs(f.noise("bare stone", 3900 * unit) + 0.34 * f.noise("worn gaps", 1100 * unit))
    open_ground = smoothstep(
        (-0.05, 0.018, 0.065)[barriers], (0.06, 0.09, 0.17)[barriers], channels
    )
    if f.bedrock is not None:
        beds = f.bedrock
        # Fractures feed the aquifer. Exposed, sealed rock breaks the front.
        wet += 0.86 * (beds.permeability - 0.35) + 0.26 * beds.faults
        open_ground *= beds.land * smoothstep(0.06, 0.32, beds.permeability + 0.24 * beds.faults)
    substrate = open_ground * (0.12 + 0.88 * smoothstep(-0.46, 0.32, wet))
    if f.prior:
        old = f.carried("vitality")
        stock = f.carried("reservoirs")
        springs = f.carried("springs")
        substrate *= smoothstep(0.01, 0.32, f.carried("substrate") + 0.18 * pores)
        start = old * smoothstep(0.07, 0.6, substrate)
        # The parent already contains mature patches. Only expand across local gaps.
        duration = FRONT_STEPS
    else:
        springs = stock = reservoirs(f, (1, 3, 8)[sites])
        start = stock
        duration = round((0.25, 0.49, 0.8)[maturity] * f.extent_m / f.step)
    if f.bedrock is not None:
        springs = springs * (open_ground > 0)
        stock = stock * (open_ground > 0)
    start = np.clip(start, 0, 1) * (substrate > 0) * (start > GERMINATION_FLOOR)
    threads = filaments(f, substrate, start, open_ground)
    live, age, contact = colonize(start, substrate, threads, duration)
    if f.prior:
        age = np.maximum(age, f.carried("age") * live)
    # Repeated exchange turns colonized patches into reservoirs. Only the
    # exploratory fringe still depends on the geometry of its first tendrils.
    occupied = live * age
    neighbours = ndi.uniform_filter(occupied, 3)
    mature = occupied * neighbours * substrate
    junctions = live * (threads * (1 - 0.53 * age) + 0.65 * neighbours * age + 0.45 * mature)
    # Refinement reveals the same colony. Retain old stock and credit
    # only stores beyond those already established.
    reserves = np.maximum(stock, springs + occupied * (0.35 + 1.42 * mature))
    dry = smoothstep(-0.25, 0.28, f.noise("drought", 5300 * unit) - 0.45 * wet)
    sleeping = reserves * dry
    active = (
        live * (1 - 0.71 * dry) * (0.41 + 0.46 * age)
        + 0.35 * junctions
        + 0.27 * (reserves - sleeping)
    )
    edge = live * (1 - age) + np.maximum(contact - live, 0)
    fields = {
        "vitality": active,
        "substrate": substrate,
        "front": edge,
        "connections": junctions,
        "age": age,
        "transmission": contact * live,
        "dormant": sleeping,
        "reservoirs": reserves,
        "springs": springs,
    }
    if f.bedrock is not None:
        # Only connected, living exchange can carry material away. A large
        # dormant stock alone does not excavate the ground.
        flow = junctions * contact * live * (1 - dry)
        soluble = f.bedrock.solubility * f.bedrock.permeability
        fields["dissolution_m"] = 0.003 * f.extent_m * soluble * np.tanh(flow)
    return Pattern(fields, gaussian(edge, 0.95) * (0.4 + junctions))


GREENWOOD = Model(
    "Greenwood",
    "vitality",
    (
        Axis("Springs", ("One spring", "Spring line", "Scattered wells")),
        Axis("Ground", ("Open beds", "Broken beds", "Bare barriers")),
        Axis("Growth", ("Exploring", "Spreading", "Mature")),
    ),
    greenwood,
    0.14,
    0.015,
    retained=("dormant",),
)


def supports(st: Structure, _forms: Landforms) -> Iterator[Distribution]:
    """Aquifer capacity comes from the exposed area and its permeable beds."""
    for block in st.blocks:
        crust = CRUSTS[block.domain.crust]
        if crust.marine or not block.geometry.area:
            continue
        storage = sum(s.share * ROCKS[s.key].permeability ** 2 for s in crust.suite)
        span = sqrt(block.geometry.area)
        yield Distribution(
            identity(block.id, f"greenwood/{st.seed}"),
            block.id,
            block.geometry,
            block.geometry.area * storage * 0.045,
            span * 0.55,
            span * 0.16,
            0.5,
            0.36,
        )


def suitability(rock: Rock, fracture: float, height: float | None) -> float:
    if height is None or height < 0:
        return 0.0
    bed = ROCKS[rock]
    return bed.permeability**2 * (1 + fracture) / (1 + height)


def style(seed: int, _host: Feature | None, rock: Rock, fracture: float) -> Style:
    rng = Stream(seed)
    beds = ROCKS[rock]
    springs = 1 if rng.unit() < fracture else 2 * int(rng.unit() < beds.permeability)
    barriers = int(rng.unit() > beds.permeability) + int(rng.unit() < beds.hardness)
    return springs, barriers, rng.integers(0, 3)


AQUIFERS = Habitat(
    GREENWOOD,
    supports,
    suitability,
    style,
    "spring",
    apron=FRONT_STEPS,
    growth=FRONT_STEPS,
    samples_per_cell=1,
)


def filaments(f: Frame, substrate: Field, start: Field, open_ground: Field) -> Field:

    # Exploratory filaments adhere to wet ground. Only contacts reached by
    # the live front can carry sap. Bare rock severs even a very dense mesh.
    n = len(f.grid.x)
    # Exploratory roots have a physical spacing. On a close refinement,
    # grow the scaffold at that spacing and resolve exchange at full detail.
    spacing = sqrt(f.step * f.extent_m / 48) if f.bedrock else f.step
    count = max(4, round(n * f.step / max(spacing, f.step)))
    bed = substrate if count == n else ndi.zoom(substrate, count / n, order=1)
    roots = start if count == n else ndi.zoom(start, count / n, order=1)
    scaffold = Accretion(count, round(count * count * 0.095), selectivity=1.45)
    segs, _ = scaffold.grow(bed, bed + 0.03, roots, key(f.source, "roots"))
    skeleton = rasterize_segments(segs, count)
    if count != n:
        skeleton = ndi.zoom(skeleton, n / count, order=1)
    if f.prior:
        skeleton = skeleton + 0.36 * f.carried("connections")
    return np.tanh(4 * skeleton) * open_ground


def breath(vitality: Field) -> Field:
    """Roots that reach deep water wet the passing air, where the canopy is alive."""
    return np.clip(vitality, 0.0, 1.0)


def canopy_drag(vitality: Field) -> Field:
    """Shelter grows with the fraction of air intercepted by living canopy."""
    return 1 - np.exp(-1.4 * vitality)


def conduits(connections: Field, reservoirs: Field, dormant: Field) -> Field:
    """Living roots hold open passages between otherwise isolated beds."""
    live = np.maximum(0, reservoirs - dormant)
    return np.tanh(5 * connections * (1 + live))
