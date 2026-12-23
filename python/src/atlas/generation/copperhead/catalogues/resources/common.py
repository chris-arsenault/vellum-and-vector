"""Everyday materials in the rock, soil and cover already present."""

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.catalogues.ecosystems import EVERY
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS
from atlas.generation.materials.rock import ROCKS

# Each entry is a combination, so timber never hides workable rock or loose clay.
GOODS = ("Building stone", "Timber", "Clay", "Peat")
COMBINATIONS = tuple(
    ", ".join(g for i, g in enumerate(GOODS) if flags & (1 << i)) or "None"
    for flags in range(1 << len(GOODS))
)


# Material hardness, sand fraction, wet fraction and organic depth for everyday use.
WORKABLE, FINE, DAMP, ORGANIC_M, BOGGY = 0.38, 0.45, 0.18, 0.35, 0.55


def woodland(cover: Indices) -> Mask:
    return np.array([m.dominant == "trees" for m in EVERY.members] + [False])[cover]


def ordinary(rock: Indices, cover: Indices, wet: Field, organic: Field, exposed: Mask) -> Field:
    durable = np.array([ROCKS[k].hardness for k in ROCK_KEYS] + [0.0])[rock]
    fine = np.array([ROCKS[k].weathered_texture for k in ROCK_KEYS] + [0.0])[rock]
    wooded = woodland(cover)
    stone = durable > WORKABLE
    clay = (fine < FINE) & (wet > DAMP)
    peat = (organic > ORGANIC_M) & (wet > BOGGY)
    return np.where(exposed, stone + 2 * wooded + 4 * clay + 8 * peat, 0).astype(float)
