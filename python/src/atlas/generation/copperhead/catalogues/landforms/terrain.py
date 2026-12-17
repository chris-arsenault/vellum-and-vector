"""How a construction changes the ground it encounters, in geological order."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from enum import IntEnum, auto
from typing import TYPE_CHECKING

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.products.terrain import accommodate

if TYPE_CHECKING:
    from atlas.generation.copperhead.products.relief import Patch
    from atlas.generation.copperhead.products.terrain import Edit, Window


class Stage(IntEnum):
    FAULT = auto()
    PLATFORM = auto()
    BASIN = auto()
    UPLIFT = auto()
    ERUPTION = auto()
    IMPACT = auto()


@dataclass(frozen=True)
class Treatment:
    stage: Stage
    change: Callable[[Window, Field, Patch], Edit | tuple[Edit, Edit]]
    apron: float = 0.0


def fault(w: Window, base: Field, p: Patch) -> tuple[Edit, Edit]:
    # Evaluate both halves so flexural shoulders survive outside the cuts.
    target = base + accommodate(base, p.relief_m)
    return (
        w.edit("raise", target, np.where(p.relief_m > 0.0, 1.0, 0.0)),
        w.edit("lower", target, np.where(p.relief_m < 0.0, 1.0, 0.0)),
    )


def uplift(w: Window, base: Field, p: Patch) -> Edit:
    # Overlapping branches of a range rise from a common foundation.
    return w.edit("raise", base + p.relief_m)


def datum(base: Field, p: Patch) -> float:
    return float(np.average(base, weights=p.coverage))


def platform(w: Window, base: Field, p: Patch) -> Edit:
    return w.edit("raise", base + (datum(base, p) - base) * p.coverage + p.relief_m)


def basin(w: Window, base: Field, p: Patch) -> Edit:
    # Cut through raised beds. Infill towards the tilted floor at the centre.
    depth = -p.relief_m
    floor = datum(base, p)
    core = depth / max(float(depth.max()), np.finfo(float).eps)
    return w.edit(
        "blend",
        base + accommodate(base, p.relief_m + core * (floor - base)),
        np.where(p.coverage > 0.0, 1.0, 0.0),
    )


def edifice(w: Window, base: Field, p: Patch) -> Edit:
    # The model already removed the collapsed roof from the constructed cone.
    # Grade the covered ground to its foundation so an old peak cannot refill it.
    return w.edit(
        "blend",
        datum(base, p)
        + np.divide(p.relief_m, p.coverage, out=np.zeros_like(base), where=p.coverage > 0.0),
        p.coverage,
    )


def impact(w: Window, base: Field, p: Patch) -> Edit:
    # Excavate existing terrain. Lose pre-impact relief inside the bowl,
    # retaining the existing slopes beneath the ejecta.
    cut: Field = np.maximum(0.0, -p.relief_m)
    loss = np.minimum(0.55 * p.coverage, cut / max(cut.max().item(), np.finfo(float).eps))
    return w.edit("add", accommodate(base, p.relief_m + loss * (datum(base, p) - base)))


FAULT = Treatment(Stage.FAULT, fault)
PLATFORM = Treatment(Stage.PLATFORM, platform)
BASIN = Treatment(Stage.BASIN, basin)
UPLIFT = Treatment(Stage.UPLIFT, uplift)
ERUPTION = Treatment(Stage.ERUPTION, edifice)
IMPACT = Treatment(Stage.IMPACT, impact, 0.46)
