"""Inspect the production Water checkpoint, including sub-resolution mouth geometry."""

from collections import Counter
from pathlib import Path

import numpy as np
import shapely as geo
from atlas.generation import checkpoint
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.processes import stages
from atlas.generation.geology_features import drainage
from matplotlib.collections import LineCollection
from scipy import ndimage as ndi

from .mouth_gallery import panel, save, sheet
from .river_gallery import mix, relief
from .river_work import ramp


def plan(world, box, pixels=612):
    """Read actual host and pass geometry at the requested extent."""
    net = world.water
    left, bottom, right, top = box
    step = (right - left) / pixels
    x, y = np.meshgrid(
        left + (np.arange(pixels) + 0.5) * step,
        np.arange(top - step / 2, bottom, -step),
    )
    clip = geo.box(*box)
    z = world.terrain.sample(x, y, wraps=world.wraps)
    ground = mix([0.36, 0.5, 0.32], [0.88, 0.79, 0.61], ramp(0.28 + z / 650))
    land = geo.intersects_xy(world.land.surface.intersection(clip), x, y)
    water = mix([0.16, 0.59, 0.65], [0.025, 0.15, 0.27], ramp(0.48 - z / 240))
    for lake in net.lakes.resolved:
        if lake.geometry.intersects(clip):
            land &= ~geo.contains_xy(lake.geometry, x, y)
    for s in net.mouths.resolved:
        m = s.domain
        if not s.geometry.intersects(clip):
            continue
        built = geo.intersects_xy(m.gain, x, y)
        if built.any():
            # Keep differences in bank height and saturation visible even
            # when the full scene also contains mountains.
            damp = net.grid.linear(
                net.shores.wetland, x[built], y[built], wraps=world.wraps
            )
            dry = mix(
                [0.60, 0.59, 0.32], [0.98, 0.87, 0.58], ramp((z[built] - m.stage) / 2.5)
            )
            ground[built] = mix(dry, [0.13, 0.43, 0.39], ramp(damp / 0.5))
    image = np.where(land[..., None], relief(z, step, ground, 2.6), water)
    mouths = {s.domain.host: s.domain for s in net.mouths.resolved}
    for s in addressable(net.rivers):
        m = mouths.get(s.id)
        line = m.approach if m and m.arms else s.geometry
        if not line.intersects(clip):
            continue
        width = s.domain.dimensions[0]
        ink = line.intersection(clip).buffer(max(step, width / 2))
        image[geo.contains_xy(ink, x, y)] = (
            [0.05, 0.36, 0.51] if s.domain.regime != "dry" else [0.63, 0.47, 0.31]
        )
    for m in mouths.values():
        for arm in m.arms:
            if arm.line.intersects(clip):
                image[
                    geo.contains_xy(arm.line.buffer(max(step, arm.width / 2)), x, y)
                ] = [0.05, 0.36, 0.51]
    return image


def examples(world, target):
    fig = sheet(
        "Generated river mouths",
        "Copperhead   /   High bars in gold, wet ground in teal   /   Channels have a two-pixel minimum   /   Scales vary",
        world.seed,
        11.5,
    )
    for i, (label, form, receiver) in enumerate(
        [
            ("Split delta", "bird-foot", "ocean"),
            ("Alongshore drift", "swept", "ocean"),
            ("Wave exposure", "rounded", "ocean"),
            ("Inland sea", None, "inland-sea"),
            ("Lake margin", None, "lake"),
            ("Estuary", "estuary", "ocean"),
        ]
    ):
        choices = [
            s
            for s in world.water.mouths.resolved
            if s.domain.outlet == receiver and (form is None or s.domain.form == form)
        ]
        if not choices:
            continue
        s = max(choices, key=lambda item: item.geometry.area)
        x, y = s.geometry.centroid.coords[0]
        span = s.radii.extent_m * 1.52
        box = (x - span / 2, y - span / 2, x + span / 2, y + span / 2)
        panel(fig, i, plan(world, box), label, f"{span / 1000:.1f} km", cols=3)
    save(fig, target)


def living_rivers(ax, net, west, north, half):
    """Overlay wet GIS courses on the same cell centres as the historical evidence."""
    grid = net.grid
    x0, y0 = grid.x[west], grid.y[north - 1]
    clip = geo.box(
        x0 - grid.step / 2,
        y0 - grid.step * (2 * half - 0.5),
        x0 + grid.step * (4 * half - 0.5),
        y0 + grid.step / 2,
    )
    dry = {s.id for s in net.rivers.resolved if s.domain.regime == "dry"}
    segments = []
    for m in drainage(net):
        if m.kind != "river" or m.id in dry or not m.geometry.intersects(clip):
            continue
        for part in geo.get_parts(m.geometry.intersection(clip)):
            if part.length:
                segments.append(
                    (geo.get_coordinates(part) - [x0, y0]) / [grid.step, -grid.step]
                )
    ax.add_collection(
        LineCollection(segments, colors="#fff0be", linewidths=0.9, capstyle="round")
    )


def traces(world, target):
    net = world.water
    h = net.history
    if not h:
        raise ValueError("Water has no historical comparison in this checkpoint")
    fig = sheet(
        "Evidence of earlier water",
        "Blue water   /   Amber exposed ground   /   Lower right shows present rivers in cream and possible drowned valleys in cyan",
        world.seed,
        10.3,
    )
    current = world.marine | net.submerged()
    base = np.where(current[..., None], [0.055, 0.26, 0.39], [0.33, 0.48, 0.34])
    for i, (label, mask, ink) in enumerate(
        [
            ("Intermittent margin", h.intermittent, [0.91, 0.8, 0.43]),
            ("Former lake bed", h.former, [0.99, 0.61, 0.25]),
            ("Raised shoreline", h.raised, [0.99, 0.61, 0.25]),
            ("Possible drowned valleys", h.drowned, [0.3, 0.97, 0.94]),
        ]
    ):
        image = base.copy()
        image[mask] = ink
        centre = np.unravel_index(
            ndi.uniform_filter(mask.astype(float), size=48).argmax(), mask.shape
        )
        y, x = centre
        half = min(100, len(image) // 2, len(image[0]) // 4)
        y = int(np.clip(y, half, len(image) - half))
        x = int(np.clip(x, 2 * half, len(image[0]) - 2 * half))
        crop = image[y - half : y + half, x - 2 * half : x + 2 * half][::-1]
        ax = panel(
            fig,
            i,
            crop,
            label,
            f"{mask.sum() * net.grid.step**2 / 1e6:,.0f} km² on map"
            if mask is not h.drowned
            else f"{4 * half * net.grid.step / 1000:,.0f} km across",
        )
        ax.images[0].set_interpolation("nearest")
        if mask is h.drowned:
            living_rivers(ax, net, x - 2 * half, y + half, half)
    save(fig, target)


def render(out: Path, source: Path):
    out.mkdir(exist_ok=True, parents=True)
    world = checkpoint.decode(source.read_bytes())
    if not isinstance(world, stages.World):
        raise TypeError("Expected a Copperhead world")
    geo.prepare(world.land.surface)
    paths = [out / f"{name}_s{world.seed}.png" for name in ("generated", "history")]
    examples(world, paths[0])
    traces(world, paths[1])
    print(
        Counter((s.domain.outlet, s.domain.form) for s in world.water.mouths.resolved)
    )
    return paths
