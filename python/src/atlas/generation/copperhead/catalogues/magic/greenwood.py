"""Reproduction through connected roots, with competing colonies and dormancy."""

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import gaussian, smoothstep
from atlas.generation.copperhead.skeletons import dla_skeleton, rasterize_segments

from .medium import Frame, Model, Pattern


def reservoirs(f: Frame, count: int) -> Field:
    rng = Stream(key(f.source, "springs"))
    x, y = f.axes(rng.uniform(-1.2, 1.2))
    stock = np.zeros_like(x)
    for i in range(count):
        dx, dy = (0.0, 0.0) if i == 0 else (rng.normal(0, 4300), rng.normal(0, 4900))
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
        born = np.where(contact > 0.045, contact, 0.0)
        gain = amount * (0.64 * soil + 0.38 * threads + 0.57 * supply - 0.23)
        amount = np.clip(amount + gain * (1 - amount) + born * (1 - amount) - 0.04 * amount, 0, 1)
        age += amount
    return amount, age / time, contact


def greenwood(f: Frame) -> Pattern:
    sites, barriers, maturity = f.style
    pores = f.noise("root substrate", f.step * 19)
    wet = f.noise("groundwater", 5600) + 0.7 * pores
    channels = np.abs(f.noise("bare stone", 3900) + 0.34 * f.noise("worn gaps", 1100))
    open_ground = smoothstep(
        (-0.05, 0.018, 0.065)[barriers], (0.06, 0.09, 0.17)[barriers], channels
    )
    substrate = open_ground * (0.12 + 0.88 * smoothstep(-0.46, 0.32, wet))
    if f.prior:
        old = f.carried("vitality")
        stock = f.carried("reservoirs")
        substrate *= smoothstep(0.01, 0.32, f.carried("substrate") + 0.18 * pores)
        start = old * smoothstep(0.07, 0.6, substrate)
        # The parent already contains mature patches. Only expand across local gaps.
        duration = 26
    else:
        stock = reservoirs(f, (1, 3, 8)[sites])
        start = stock
        duration = round((0.25, 0.49, 0.8)[maturity] * len(f.grid.x))
    start = np.clip(start, 0, 1) * (substrate > 0) * (start > 0.012)
    # Exploratory filaments adhere to wet ground. Only contacts reached by
    # the live front can carry sap. Bare rock severs even a very dense mesh.
    n = len(f.grid.x)
    segs, _ = dla_skeleton(
        substrate,
        substrate + 0.03,
        start,
        key(f.source, "roots"),
        nc=n,
        particles=round(n * n * 0.095),
        stick_exp=1.45,
    )
    skeleton = rasterize_segments(segs, n)
    if f.prior:
        skeleton = skeleton + 0.36 * f.carried("connections")
    threads = np.tanh(4 * skeleton) * open_ground
    live, age, contact = colonize(start, substrate, threads, duration)
    if f.prior:
        age = np.maximum(age, f.carried("age") * live)
    # Repeated exchange turns colonized patches into reservoirs. Only the
    # exploratory fringe still depends on the geometry of its first tendrils.
    occupied = live * age
    neighbours = ndi.uniform_filter(occupied, 3)
    mature = occupied * neighbours * substrate
    junctions = live * (threads * (1 - 0.53 * age) + 0.65 * neighbours * age + 0.45 * mature)
    reserves = stock + occupied * (0.35 + 1.42 * mature)
    dry = smoothstep(-0.25, 0.28, f.noise("drought", 5300) - 0.45 * wet)
    sleeping = reserves * dry
    active = (
        live * (1 - 0.71 * dry) * (0.41 + 0.46 * age)
        + 0.35 * junctions
        + 0.27 * (reserves - sleeping)
    )
    edge = live * (1 - age) + np.maximum(contact - live, 0)
    return Pattern(
        {
            "vitality": active,
            "substrate": substrate,
            "front": edge,
            "connections": junctions,
            "age": age,
            "transmission": contact * live,
            "dormant": sleeping,
            "reservoirs": reserves,
        },
        gaussian(edge, 0.95) * (0.4 + junctions),
    )


GREENWOOD = Model(
    "Greenwood",
    "vitality",
    (
        ("One spring", "Spring line", "Scattered wells"),
        ("Open beds", "Broken beds", "Bare barriers"),
        ("Exploring", "Spreading", "Mature"),
    ),
    greenwood,
    0.14,
    0.015,
)
