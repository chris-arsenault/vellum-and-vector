"""Measure the direct response to changing one input."""

from dataclasses import dataclass
from math import isfinite

import numpy as np


@dataclass(frozen=True, order=True)
class Edge:
    layer: str
    consumer: str


@dataclass(frozen=True)
class Effect:
    edge: Edge
    output: str
    perturbation: str
    area: str
    minimum: float
    unit: str
    direction: str = "either"
    fraction: float = 0.05
    # Distinct interventions can test components of a single public quantity.
    component: str = ""

    @property
    def source(self):
        return self.component or self.edge.layer

    def __post_init__(self):
        if (
            not isfinite(self.minimum)
            or self.minimum <= 0
            or not 0 < self.fraction <= 1
        ):
            raise ValueError("An impact needs positive magnitude and coverage")
        if self.direction not in {"either", "increase", "decrease"}:
            raise ValueError("Unknown response direction")
        if not all(
            x.strip() for x in (self.output, self.perturbation, self.area, self.unit)
        ):
            raise ValueError("Incomplete effect")


@dataclass(frozen=True)
class Measurement:
    status: str
    eligible: int
    affected: int
    peak: float | None
    mean_absolute: float | None


def measure(effect, delta, area):
    """Delta is perturbed minus control, in the output's native units."""
    if area.dtype != bool or delta.shape != area.shape:
        raise ValueError("Expected a boolean support on the output grid")
    sample = delta[area]
    if sample.size < 2:
        return Measurement("unexercised", sample.size, 0, None, None)
    if not np.isfinite(sample).all():
        return Measurement("invalid", sample.size, 0, None, None)
    response = {"increase": sample, "decrease": -sample, "either": abs(sample)}[
        effect.direction
    ]
    affected = int(np.count_nonzero(response >= effect.minimum))
    # A single outlier cannot satisfy an area claim.
    status = "pass" if affected >= max(2, effect.fraction * sample.size) else "weak"
    return Measurement(
        status,
        sample.size,
        affected,
        float(sample[np.argmax(abs(sample))]),
        float(abs(sample).mean()),
    )
