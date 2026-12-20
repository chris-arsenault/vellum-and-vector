"""Exposure experiment on the constructed fall. The lab river runs south."""

from dataclasses import replace

import numpy as np
from atlas.generation.copperhead.grid import Repose
from atlas.generation.materials.rock import ROCKS, Rock
from scipy import ndimage as ndi

from .river_work import Reach, Surface, ramp


def regional_wind(world) -> tuple[float, float]:
    from .river_region import window

    x, y = np.reshape(window(world), (2, 2)).mean(axis=0)
    flow = world.wind(np.array([x]), np.array([y]))
    return flow.east.item(), flow.north.item()


def exposed(reach: Reach, fresh: Surface, wind: tuple[float, float]) -> Surface:
    """Let jointed blocks slump, then transport loose grains in the surface wind."""
    cap, base = ROCKS[Rock.SANDSTONE], ROCKS[Rock.SHALE]
    z = fresh.ground
    # Resolve failure in blocks several metres across. Keep sub-block detail
    # in competent rock instead of diffusing the whole scene at display pitch.
    stride = round(2.6 / reach.pitch) or 1
    pitch = stride * reach.pitch
    blocks = np.s_[::stride, ::stride]
    bed = ndi.gaussian_filter(z, stride * 0.45)[blocks]
    fabric = reach.field("joints", 26, octaves=4)
    seams = ramp(0.5 + 3.4 * fabric[blocks])
    upper = ramp((bed - 20) / 9)
    hardness = base.hardness + upper * (cap.hardness - base.hardness)
    weathering = base.weathering + upper * (cap.weathering - base.weathering)
    resistance = hardness * (1 - seams) / weathering
    loose = Repose(0.55 * pitch, hard_boost=7, steps=148, rate=0.64).settle(
        bed, resistance
    )
    # A metre of displacement on the coarse grid is still a metre here.
    coords = np.indices(z.shape, dtype=float) / stride

    def expand(values):
        return ndi.map_coordinates(values, coords, order=3, mode="nearest")

    change = expand(loose - bed)
    broken = ramp(expand(ndi.gaussian_filter(np.abs(loose - bed), 1.3)) / 2.6)
    rubble = reach.field("fragments", 5, hurst=0.5)
    settled = z + change + broken * (expand(bed) - z + 3 * rubble + 3 * fabric)

    # Only loose material moves downwind. Local slopes facing the incoming
    # air supply more fines. Sample the existing wind once over this tiny site.
    east, north = wind
    speed = np.hypot(east, north)
    if speed:
        dy, dx = np.gradient(ndi.gaussian_filter(settled, 3 / reach.pitch), reach.pitch)
        facing = (east * dx - north * dy) / (speed * np.sqrt(1 + dx**2 + dy**2))
        load = ramp(0.46 + 0.65 * facing) * ramp(0.5 + 2 * fabric)
        stock = (
            base.soil_yield * np.maximum(change, 0) * 0.7
            + cap.weathered_texture * broken * 2
        )
        entrained = ndi.gaussian_filter(
            stock * load * np.tanh(3 * speed), 1.4 / reach.pitch
        )
        drift = ndi.shift(
            entrained,
            (-north * 36 / reach.pitch, east * 36 / reach.pitch),
            order=1,
            mode="constant",
        )
        settled += ndi.gaussian_filter(drift, 3.2 / reach.pitch) - entrained
    return replace(
        fresh,
        ground=settled,
        foam=np.zeros_like(z),
        grain=fresh.grain + broken * rubble,
    )
