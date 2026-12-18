"""Island crowns, weathering and erosion on an established bank."""

from dataclasses import dataclass
from math import pow as power

import numpy as np

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.grid import lerp, norm01, smoothstep

from .island_bank import Bank


@dataclass(frozen=True)
class Relief:
    structure: Field
    hardness: Field
    initial: Field
    heights: Field
    drainage: Field


def ridge_orogen(
    bank: Bank, land_u: Field, collar_env: Field, weathering: Field
) -> tuple[Field, Field, Field]:
    grid_x, grid_y = bank.grid.points()
    seed = bank.seed
    dx = bank.grid.step
    node_budget = bank.budget
    ridge_structure = bank.ridge
    ridge_hardness = bank.hardness
    wx = bank.warp_x
    wy = bank.warp_y
    cliff_share = bank.cliff_share
    ridges_n = norm01(
        native.fractal2d(
            grid_x + 0.03 * wx,
            grid_y + 0.03 * wy,
            seed + 71,
            native.Spectrum(wavelength=0.14, octaves=7, hurst=0.84, mode="ridged"),
            pixel_span=dx,
        ),
        2.0,
        98.0,
    )
    up = node_budget * (
        0.28 * collar_env * (0.55 + 0.45 * ridges_n)
        + 0.86 * ridge_structure * smoothstep(0.0, 0.07, land_u)
    )
    hardness = np.clip(
        0.22 + 0.76 * ridge_hardness + 0.35 * cliff_share * smoothstep(0.12, 0.0, land_u),
        0.08,
        0.98,
    )
    crown_h = up * (1.0 - 0.44 * weathering * (1.0 - hardness))
    skw_vis = ridge_structure
    return crown_h, hardness, skw_vis


def volcanic_cone(
    bank: Bank, land_u: Field, collar_env: Field, weathering: Field
) -> tuple[Field, Field, Field]:
    grid_x, grid_y = bank.grid.points()
    nodes = bank.nodes
    seed = bank.seed
    dx = bank.grid.step
    node_budget = bank.budget
    nearest_r = bank.distance
    nearest_ang = bank.angle
    wx = bank.warp_x
    wy = bank.warp_y
    warped_x = bank.warped_x
    warped_y = bank.warped_y
    cliff_share = bank.cliff_share
    # Radial ribs + steep volcanic cone per island node + breached flooded crater bay on primary island!
    radial_rib = np.sin(11.0 * nearest_ang + 3.5 * wx) * 0.5 + 0.5
    rib_f = norm01(
        native.fractal2d(
            grid_x + 0.025 * wx,
            grid_y + 0.025 * wy,
            seed + 73,
            native.Spectrum(wavelength=0.09, octaves=7, hurst=0.84, mode="ridged"),
            pixel_span=dx,
        ),
        2.0,
        98.0,
    )
    cone = np.clip(1.0 - nearest_r * 0.88, 0.0, 1.0) ** 1.72
    up = node_budget * (1.08 * cone * (0.86 + 0.18 * rib_f + 0.08 * radial_rib) + 0.16 * collar_env)
    up *= smoothstep(0.0, 0.045, land_u)

    # Carve a dramatic flooded horseshoe crater bay opening SE on the primary volcanic island!
    cx0, cy0, rx0, ry0, _, _ = nodes[0]
    cr_r = np.hypot((warped_x - cx0) / (0.34 * rx0), (warped_y - cy0) / (0.34 * ry0))
    cr_bowl = 1.0 - smoothstep(0.62, 1.02, cr_r)
    breach_ang = np.arctan2(warped_y - cy0, warped_x - cx0)
    chute = smoothstep(0.55, 0.88, np.cos(breach_ang + 0.55)) * smoothstep(2.4, 0.4, cr_r)
    flood_cut = np.maximum(cr_bowl, 0.82 * chute)
    rim_collar = np.exp(-(((cr_r - 1.06) / 0.22) ** 2)) * (1.0 - 0.85 * chute)
    up = up * (1.0 - flood_cut) + 0.12 * rim_collar * node_budget

    hardness = np.clip(
        0.18
        + 0.52 * rib_f
        + 0.65 * rim_collar
        + 0.35 * cliff_share * smoothstep(0.10, 0.0, land_u),
        0.06,
        0.98,
    )
    crown_h = up * (1.0 - 0.48 * weathering * ((1.0 - hardness) ** 1.25)) - 0.14 * flood_cut
    skw_vis = np.clip(cone * rib_f + rim_collar, 0.0, 1.0)
    return crown_h, hardness, skw_vis


def mesa_atoll(
    bank: Bank, land_u: Field, _collar_env: Field, weathering: Field
) -> tuple[Field, Field, Field]:
    grid_x, grid_y = bank.grid.points()
    seed = bank.seed
    dx = bank.grid.step
    node_budget = bank.budget
    wx = bank.warp_x
    wy = bank.warp_y
    warped_x = bank.warped_x
    warped_y = bank.warped_y
    # Cliffed stepped flat-topped table mesa islands (Faroe / Staffa / Orkney) with joint-cut valleys & tilted basalt trap benches!
    swell = native.fractal2d(
        grid_x,
        grid_y,
        seed + 77,
        native.Spectrum(wavelength=0.22, octaves=5, hurst=0.86, mode="fbm"),
        pixel_span=dx,
    )
    joints = norm01(
        native.fractal2d(
            grid_x + 0.03 * wx,
            grid_y + 0.03 * wy,
            seed + 78,
            native.Spectrum(wavelength=0.11, octaves=6, hurst=0.82, mode="ridged"),
            pixel_span=dx,
        ),
        3.0,
        97.0,
    )
    cap_level = node_budget * (0.54 + 0.18 * swell + 0.12 * (warped_x - warped_y))
    # Notch rim inward along fracture joints for dramatic cliff alcoves & promontories
    mesa_wall = smoothstep(0.0, 0.11, land_u - 0.05 * (1.0 - joints))
    n_beds = 4.0
    ph = np.clip((mesa_wall + 0.08 * swell) * n_beds, 0.0, n_beds)
    stepped = (
        np.floor(ph) + 0.82 * smoothstep(0.0, 0.34, ph - np.floor(ph)) + 0.18 * (ph - np.floor(ph))
    ) / n_beds
    valley_carve = 0.28 * smoothstep(0.68, 0.96, 1.0 - joints) * smoothstep(0.05, 0.30, mesa_wall)
    up = cap_level * (0.20 * mesa_wall + 0.80 * stepped) * (1.0 - valley_carve)
    hardness = np.clip(0.24 + 0.68 * smoothstep(0.60, 0.92, mesa_wall) * joints, 0.10, 0.98)
    crown_h = up * (1.0 - 0.32 * weathering * (1.0 - hardness))
    skw_vis = mesa_wall * joints
    return crown_h, hardness, skw_vis


CROWNS = {"ridge_orogen": ridge_orogen, "volcanic_cone": volcanic_cone, "mesa_atoll": mesa_atoll}


def relief(bank: Bank) -> Relief:
    """Model vertical relief without moving the waterline decided during formation."""

    def fit(h: Field) -> Field:
        # Both the solver and gallery use strictly positive land and negative water.
        return np.where(bank.shore > 0, np.maximum(h, 0.003), np.minimum(h, -0.003))

    st, seed = bank.style, bank.seed
    grid_x, grid_y = bank.grid.points()
    dx = bank.grid.step
    zoom = bank.zoom
    raw_land = bank.raw_land
    wx, wy = bank.warp_x, bank.warp_y
    cliff_share, bathy, stack_peaks = bank.cliff_share, bank.bathy, bank.stacks

    weath = norm01(
        native.fractal2d(
            grid_x + 0.03 * wx,
            grid_y + 0.03 * wy,
            seed + 51,
            native.Spectrum(wavelength=0.085, octaves=7, hurst=0.82, mode="billow"),
            pixel_span=dx,
        ),
        2.0,
        98.0,
    )
    weathering = 1.0 - weath
    if bank.rim is not None:
        h1, hardness, skw_vis = fit(bank.shore), bank.hardness, bank.rim
        h2 = native.gaussian(h1, 0.45)
        drainage = np.ones_like(h2)

    else:
        land_u = np.clip(raw_land / 0.55, 0.0, 1.35)
        # Perimeter ramp: cliff_share -> abrupt step jump at coastline; (1-cliff_share) -> gentle concave strand
        cliff_profile = smoothstep(0.0, 0.055, land_u) * (
            0.34 + 0.66 * smoothstep(0.04, 0.55, land_u)
        )
        cove_profile = np.clip(land_u / 0.85, 0.0, 1.0) ** 1.45
        collar_env = lerp(cove_profile, cliff_profile, cliff_share)

        crown_h, hardness, skw_vis = CROWNS[st.crown](bank, land_u, collar_env, weathering)

        h1 = fit(np.where(raw_land > 0.0, np.maximum(crown_h, 0.004), bathy) + stack_peaks)
        # Stream-power carve strictly on positive island land while preserving bathymetry below 0!
        pos_land = np.maximum(h1, 0.0)
        incised, drainage = native.incise(
            pos_land, hardness, kappa=0.038 / power(zoom, 0.18), diffusion=0.03, iters=7
        )
        incised = native.talus(
            incised,
            hardness,
            base_talus=0.016 / power(zoom, 0.45),
            hard_boost=4.2,
            rate=0.35,
            iters=6,
        )
        h2 = np.where(
            h1 > 0.0, np.maximum(native.gaussian(incised, 0.4), 0.003), native.gaussian(h1, 0.45)
        )

    return Relief(skw_vis, hardness, h1, fit(h2), drainage)
