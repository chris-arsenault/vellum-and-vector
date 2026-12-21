"""River-mouth construction in metres, in a frame facing the receiving water."""

from collections.abc import Callable
from dataclasses import dataclass, replace
from math import cbrt, copysign, exp, hypot
from math import pow as power_of
from typing import overload

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import Stream

BAR_SPACING = 275.0
DRIFT_DOMINANCE = 0.4
WAVE_DOMINANCE = 0.36


@overload
def ramp(t: float) -> float: ...
@overload
def ramp(t: Field) -> Field: ...
def ramp(t: float | Field) -> float | Field:
    u = np.clip(t, 0, 1)
    return u * u * (3 - 2 * u)


@dataclass(frozen=True)
class Delivery:
    """Available sediment in cubic metres, incident wave action and signed drift."""

    volume: float
    exposure: float = 0
    drift: float = 0
    slope: float = 0.0027
    width: float = 272
    tendency: float = 0.5

    @property
    def retained(self) -> float:
        export = 0.48 * self.exposure + 0.20 * abs(self.drift)
        return self.volume / (1 + export * 4 ** (0.5 - self.tendency))

    @property
    def reach(self) -> float:
        # A widening fan over a dipping bed has roughly cubic storage.
        return cbrt(self.retained / self.slope)

    @property
    def branching(self) -> float:
        # How many channel widths of shallow shelf can the retained load fill?
        room = self.reach / hypot(self.width, BAR_SPACING)
        # A narrow stream cannot keep multiple cuts open through the bars.
        strength = ramp(self.width / BAR_SPACING)
        return float(ramp((room - 5) / 4.85) * strength * (1 - self.exposure) ** 2)

    def form(self, exits: int) -> str:
        if exits > 1:
            return "bird-foot"
        if abs(self.drift) > DRIFT_DOMINANCE:
            return "swept"
        return "rounded" if self.exposure > WAVE_DOMINANCE else "fan"

    def divide(
        self,
        main: Field,
        orientation: tuple[float, float],
        rng: Stream,
        resistance: Callable[[Field], float],
        bend: Callable[[str, Field, float], Field],
    ) -> list[tuple[Field, Field | float]]:
        """Subtract each branch from its station downstream, before clipping."""
        coast, heading = orientation
        power = self.branching
        run = self.reach
        share = np.ones(len(main))
        lines: list[tuple[Field, Field | float]] = [(main, share)]
        side = copysign(1.0, rng.uniform(-1, 1))
        # Each successive breach needs more room. Long branches leave early.
        for i, (threshold, station) in enumerate([(0.18, 0.23), (0.54, 0.51), (0.86, 0.83)]):
            if power < threshold:
                break
            start = coast + (station + rng.uniform(-0.12, 0.12)) * run
            index = int(np.argmin(abs(main[:, 1] - start)))
            a: Field = main[index, :]
            # Resistant banks can confine a marginal breakout.

            if power < threshold * (1 + 0.35 * resistance(a)):
                break
            if i == 0:
                # A mature fork carries two substantial streams. Both swing
                # away from the bar separating them.
                maturity = ramp((power - threshold) / 0.55)
                part = rng.uniform(0.35, 0.395) * (0.61 + 0.39 * maturity)
                along = (main[index:, 1] - a.item(1)) / run
                main[index:, 0] -= side * part * run * 0.61 * ramp(along / 0.74)
            else:
                part = share.item(index) * rng.uniform(0.10, 0.14)
            share[index:] -= part
            dx = run * side * rng.uniform(0.57, 0.98) * power_of(1 - station, 0.64)
            dy = run * rng.uniform(1.12, 1.57) * power_of(1 - station, 0.86)
            mid = a + np.array([dx * rng.uniform(0.34, 0.68), dy * 0.52])
            end = a + np.array([dx + dy * heading, dy])
            lines.append((bend(f"pass {i}", np.stack((a, mid, end)), 1.06), part))
            side *= -1
        return lines


def spread(available: float, bed: Field, ceiling: Field, weight: Field, area: float) -> Field:
    """Advance through preferred shallow sites until the incoming load runs out."""
    room = np.maximum(ceiling - bed, 0)
    order = np.argsort(-weight.ravel())
    cost = np.cumsum(room.ravel()[order]) * area
    threshold = np.interp(available, cost, weight.ravel()[order])
    fill = room * ramp((weight - threshold + 0.09) / 0.18)
    return fill * min(1.0, available / max(area * fill.sum(), 1.0))


def banks(
    supply: Delivery,
    coordinates: tuple[Field, Field, Field],
    channels: tuple[Field, Field],
    tips: list[Field],
    texture: tuple[Field, Field, Field],
) -> tuple[Field, Field, Field]:
    x, y, offshore = coordinates
    d, q = channels
    wash, grain, rock = texture
    # Build a broad apron against the old coast. Wave action rounds its front.
    run = max(supply.width, supply.reach)
    t = np.maximum(0, offshore) / run
    cross = np.abs(x / run - 0.55 * supply.drift * t)
    surf = supply.exposure
    wedge = 0.87 * cross + 0.84 * t
    rounded = np.hypot(0.87 * cross, 0.89 * t)
    rank: Field = -(1 - surf) * wedge - surf * rounded
    # Flooding builds higher banks beside the active passes. Their lateral
    # reach runs out downstream, leaving low backwaters between the levees.
    taper = 1 - ramp(t / 1.4)
    belt = (0.106 + 0.19 * taper) * run * q**0.25
    near = np.exp(-d / belt)
    rank += near * supply.branching * (0.88 + 0.46 * t)
    # Deposits thin as the flow escapes into open water.
    for tip in tips:
        radius: Field = np.hypot(x - tip.item(0), y - tip.item(1))
        rank -= 0.94 * supply.branching * (1 - ramp(radius / (0.21 * run)))
    rank += (0.83 * wash + 0.24 * grain - 0.12 * rock) * (1 - 0.81 * surf)
    bank = (
        0.22
        + 0.71 * surf
        + 1.72 * near**1.4
        + 0.35 * (1 - supply.branching)
        + (1 - surf * 0.65) * (5.2 * wash + 1.38 * grain - 0.63 * rock)
    )
    return rank, bank, near


def supply(
    load: Delivery,
    depth: float,
    resistance: float,
) -> Delivery:
    """Only the mobile fraction of cumulative earthwork reaches the active lobe."""
    slope, tendency = load.slope, load.tendency
    mobility = depth / (depth + slope * BAR_SPACING * (1 + resistance))
    retention = mobility / (1 + resistance * 4 ** (0.5 - tendency))
    return replace(load, volume=load.volume * retention)


def flared(width: float, depth: float, slope: float, exposure: float, load: Delivery) -> float:
    """Marine penetration where a low valley is open to waves and sediment is swept away."""
    penetration = depth / slope
    return penetration * (0.45 + exposure) * exp(-load.reach / (penetration + width))


def wetness(
    height: Field,
    distance: Field,
    flood: Field,
    springs: Field,
    losses: tuple[Field, Field, Field],
) -> Field:
    """Opportunity for saturation on connected, poorly drained ground."""
    pores, deficit, sediment = losses
    access = np.exp(-distance) * np.exp(-np.maximum(0, height) / (1.2 + flood))
    supply = access + (1 - access) * (1 - np.exp(-springs))
    drainage = pores / (1 + np.sqrt(sediment)) + np.maximum(0, deficit)
    return supply / (1 + 3 * drainage)


def surf(height: Field, depth: Field, energy: Field, resistance: Field, slope: Field) -> Field:
    """Regrade mobile banks into a shallow beach without crossing the waterline.

    On steep, resistant coasts wave action removes little of the scarp.
    The harmonic mean limits removal by both exposed bank and submerged room.
    """
    loose = 1 / (1 + resistance * (1 + 12 * slope))
    capacity = height * depth / (height + depth + np.finfo(float).eps)
    return capacity * loose * ramp(energy)


def levees(height: Field, distance: Field, width: float, depth: float, grain: Field) -> Field:
    """Floods pile up natural levees. Backwaters settle closer to the water table."""
    belt = np.exp(-distance / (3 * width))
    texture = np.tanh(4 * grain)
    ridge = depth * 0.31 * belt
    plain = height * (0.60 + 0.36 * texture) + depth * 0.035 * (1 + texture)
    return plain + ridge


def saturation(height: Field, distance: Field, depth: float, width: float) -> Field:
    """Shallow backswamps stay wet beyond the channel's immediate flood belt."""
    return np.exp(-height / (0.18 * depth)) * np.exp(-distance / (width * 46))
