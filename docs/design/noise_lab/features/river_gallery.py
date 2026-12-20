"""Render the river experiments with a common light and physical scale."""

from pathlib import Path

import numpy as np
from matplotlib.patches import Rectangle

from .glacier_gallery import AMBER
from .ice import BG, CYAN, WHITE, plt
from .river_work import (
    DESCENT,
    FALLS,
    LENGTH,
    VALLEYS,
    Reach,
    Rock,
    ValleySite,
    cascade,
    concentration,
    ramp,
)


def mix(a, b, t):
    return a + (np.asarray(b) - a) * t[..., None]


def relief(z, pitch, colour, exaggeration):
    dy, dx = np.gradient(z * (exaggeration / pitch))
    light = (0.72 + 0.54 * dx + 0.44 * dy) / np.sqrt(1 + dx * dx + dy * dy)
    shade = 0.58 + 0.61 * light
    ray = z + np.arange(len(z))[:, None] * pitch * (0.8 / exaggeration)
    occlusion = np.maximum.accumulate(ray, axis=0) - ray
    shade *= 1 - 0.27 * ramp(occlusion * exaggeration / (pitch * 6))
    return np.clip(colour * shade[..., None], 0, 1)


def colourise(surface, pitch, wet, vertical):
    z = surface.ground
    dy, dx = np.gradient(z / pitch)
    steep = ramp(np.hypot(dx, dy) * 1.55)
    tone = ramp(0.52 + 2.1 * surface.grain + 0.24 * np.tanh((z - surface.water) / 70))
    grass = mix([0.35, 0.48, 0.34], [0.83, 0.77, 0.55], tone)
    stone = mix([0.30, 0.25, 0.24], [0.84, 0.72, 0.59], tone)
    gravel = mix([0.52, 0.34, 0.21], [0.96, 0.83, 0.63], tone)
    colour = mix(mix(grass, stone, steep), gravel, ramp((surface.water - z) / 2) * 0.78)
    land = relief(z, pitch, colour, vertical)
    if not wet:
        return land, z
    depth = np.maximum(0, surface.water - z)
    water = mix([0.33, 0.81, 0.77], [0.015, 0.30, 0.40], ramp(depth / 7))
    water += 0.18 * surface.grain[..., None]
    water = mix(
        water, [0.96, 1, 1], np.clip(surface.foam * (0.87 + 0.58 * surface.grain), 0, 1)
    )
    return np.where(surface.wet[..., None], water, land), np.maximum(z, surface.water)


def perspective(rgb, z, pitch, vertical, centre):
    """Orthographic view looking upstream. Interpolate visible facets front to back."""
    rows, cols = z.shape
    height = round(cols * 0.58)
    screen = (
        0.62 * (np.arange(rows) - rows // 2)[:, None] - vertical * (z - centre) / pitch
    )
    visible = np.minimum.accumulate(screen[::-1], axis=0)[::-1]
    scan = np.arange(height) - height // 2
    idx = np.column_stack(
        [np.searchsorted(line, scan, side="right") for line in visible.T]
    )
    idx = np.clip(idx, 1, rows - 1)
    x = np.arange(cols)
    a, b = screen[idx - 1, x], screen[idx, x]
    t = np.clip((scan[:, None] - a) / np.maximum(b - a, 1.0e-9), 0, 1)
    return mix(rgb[idx - 1, x], rgb[idx, x], t)


def sheet(title, subtitle, seed, height=10, width=15):
    fig = plt.figure(figsize=(width, height), facecolor=BG)
    fig.text(0.035, 1 - 0.51 / height, title, color=WHITE, fontsize=23, weight="bold")
    fig.text(0.035, 1 - 0.87 / height, subtitle, color=CYAN, fontsize=12)
    fig.text(
        0.965,
        1 - 0.47 / height,
        f"NOISE LAB    /    SEED {seed}",
        color=AMBER,
        ha="right",
        fontsize=11,
        weight="bold",
    )
    return fig


def save(fig, path):
    fig.savefig(path, dpi=140)
    plt.close(fig)


def forms(paths, seed, valleys, pixels=800):
    if valleys:
        reach = Reach.window(seed, 3600, pixels, 1.7)
        site = ValleySite.build(reach)
        forms = VALLEYS
        title = "One course, four valleys"
        caption = (
            "3.6 km across   /   Matched bends and upland noise   /   Looking upstream"
        )
        vertical, centre = 1.32, 135
    else:
        reach = Reach.window(seed, 236, pixels, 2.0)
        forms = FALLS
        title = "How a river spends its descent"
        caption = "236 m across   /   Sandstone over shale   /   36 m of descent over 480 m   /   Looking upstream"
        vertical, centre = 1.03, 23
    wet_view = sheet(title, caption, seed, 10.4)
    dry_view = sheet(title + "   ·   Exposed bed", caption, seed, 10.4)
    for i, form in enumerate(forms):
        surface = site.section(form) if valleys else cascade(reach, form)
        for wet, fig in [(True, wet_view), (False, dry_view)]:
            rgb, z = colourise(surface, reach.pitch, wet, vertical)
            image = perspective(rgb, z, reach.pitch, vertical, centre)
            x = 0.035 + 0.475 * (i % 2)
            y = 0.473 - 0.443 * (i // 2)
            ax = fig.add_axes([x, y, 0.455, 0.382])
            fig.text(x, y + 0.394, form.name, color=WHITE, fontsize=15, weight="bold")
            fig.text(
                x + 0.455, y + 0.394, form.setting, ha="right", color=AMBER, fontsize=12
            )
            ax.imshow(np.clip(image, 0, 1))
            ax.set_axis_off()
    save(wet_view, paths[0])
    save(dry_view, paths[1])


def regional(path, world):
    from .river_region import work

    raw, worked, pitch = work(world)
    width = pitch * raw.shape[1]
    fig = sheet(
        "Can you follow the river without the blue?",
        f"{width / 1000:.1f} km across   /   Generated regional terrain and courses   /   Identical lighting   /   River lines hidden",
        world.seed,
        8.95,
    )
    for i, (title, z) in enumerate(
        [("Before", raw), ("Valley envelope study", worked)]
    ):
        x = 0.035 + 0.475 * i
        ax = fig.add_axes([x, 0.055, 0.455, 0.763])
        colour = mix(
            [0.41, 0.54, 0.42],
            [0.87, 0.8, 0.66],
            ramp(
                (z - np.percentile(raw, 2))
                / max(np.ptp(np.percentile(raw, [2, 98])), 1.0)
            ),
        )
        ax.imshow(relief(z[::-1], pitch, colour[::-1], 10))
        ax.set_axis_off()
        fig.text(x, 0.836, title, color=WHITE, weight="bold", fontsize=15)
    fig.text(
        0.035,
        0.023,
        "Study only    /    Local cut based on width and slope. The connected grade and sediment pass are still pending.",
        color=AMBER,
        fontsize=11,
    )
    save(fig, path)


def profiles(path, seed):
    fig = sheet(
        "Where the drop goes",
        "480 m downstream   /   One supplied slope and two orders of rock   /   Elevation in metres",
        seed,
        9.5,
    )
    s = np.linspace(-LENGTH / 2, LENGTH / 2, 1601)[:, None]
    reach = Reach(seed, np.zeros((1, 1)), s, LENGTH / (len(s) - 1))
    ground = DESCENT * (1 - ramp(0.5 + s / 265)) + 15 * reach.trace("ground", 80) - 1
    x = s[:, 0] + LENGTH / 2
    cap = (Rock.SANDSTONE, Rock.SHALE)
    for i, form in enumerate(FALLS):
        left = 0.068 + 0.477 * (i % 2)
        bottom = 0.551 - 0.409 * (i // 2)
        ax = fig.add_axes([left, bottom, 0.416, 0.262], facecolor="#152938")
        section = cascade(reach, form)
        bed = section.ground[:, 0]
        water = section.water[:, 0]
        reverse = cascade(reach, form, *cap[::-1]).water[:, 0]
        ax.fill_between(x, -18, bed, color="#665341", alpha=0.6)
        ax.fill_between(x, bed, water, where=water > bed, color="#158eaf", alpha=0.7)
        for y, ink, style, label in [
            (ground[:, 0], "#d2d0c8", ":", "Starting terrain"),
            (bed, AMBER, "-", "Worked bed"),
            (reverse, "#e5acd6", "--", "Water with shale on top"),
            (water, CYAN, "-", "Water with sandstone on top"),
        ]:
            ax.plot(x, y, style, color=ink, label=label, lw=1.7)
        for spine in ax.spines.values():
            spine.set_visible(False)
        ax.set(
            xlim=(0, LENGTH),
            ylim=(-15, 45),
            xticks=np.arange(0, LENGTH + 1, 80),
            yticks=[-10, 0, 10, 20, 30, 40],
        )
        ax.tick_params(colors=WHITE, length=0, pad=6, labelsize=10)
        ax.grid(alpha=0.12)
        ax.set_title(
            form.name, loc="left", fontsize=15, color=WHITE, pad=11, weight="bold"
        )
    handles, labels = ax.get_legend_handles_labels()
    fig.legend(
        handles,
        labels,
        loc="lower center",
        bbox_to_anchor=(0.5, 0.042),
        ncol=4,
        fontsize=12,
        frameon=False,
        labelcolor=WHITE,
    )
    normal, reverse = (concentration(*pair) * DESCENT for pair in (cap, cap[::-1]))
    fig.text(
        0.5,
        0.022,
        f"Of the {DESCENT} m descent, ledges take {normal:.1f} m under sandstone and {reverse:.1f} m under shale. The rest follows the background grade.",
        ha="center",
        color=CYAN,
        fontsize=11,
    )
    save(fig, path)


def scales(path, seed):
    fig = sheet(
        "The same brink at three scales",
        "Controlled crops   /   Gold frames mark the next window   /   Each samples the original surface independently",
        seed,
        7.1,
    )
    widths = (1800, 540, 162)
    for i, width in enumerate(widths):
        reach = Reach.window(seed, width, 640, 1.0)
        scene = cascade(reach, FALLS[0])
        rgb, _ = colourise(scene, reach.pitch, True, 1.1)
        left = 0.035 + 0.315 * i
        ax = fig.add_axes([left, 0.106, 0.30, 0.634])
        ax.imshow(
            np.clip(rgb, 0, 1), extent=(-width / 2, width / 2, -width / 2, width / 2)
        )
        if i < 2:
            span = widths[i + 1]
            ax.add_patch(
                Rectangle(
                    (-span / 2, -span / 2), span, span, fill=False, edgecolor=BG, lw=3
                )
            )
            ax.add_patch(
                Rectangle(
                    (-span / 2, -span / 2),
                    span,
                    span,
                    fill=False,
                    edgecolor=AMBER,
                    lw=1.7,
                )
            )
        ax.set_axis_off()
        fig.text(
            left, 0.77, f"{width:,} m across", weight="bold", color=WHITE, fontsize=15
        )
        fig.text(
            left + 0.30,
            0.77,
            f"{reach.pitch:.2f} m/sample",
            ha="right",
            color=AMBER,
            fontsize=11,
        )
    fig.text(
        0.035,
        0.043,
        "Plan view    /    Flow runs from top to bottom. The crest stays at the centre while smaller rock joints come into view.",
        color=CYAN,
        fontsize=12,
    )
    save(fig, path)


def render(out: Path, seed: int, source: Path | None):
    from .water import study_pair

    out.mkdir(exist_ok=True, parents=True)
    _, world = study_pair(source or out, seed, None, source is not None)
    paths = []

    def target(name):
        path = out / f"{name}_s{seed}.png"
        paths.append(path)
        return path

    regional(target("terrain"), world)
    weather(target("weather"), world)
    profiles(target("profiles"), seed)
    scales(target("scales"), seed)
    for name, valleys in (("cascades", False), ("valleys", True)):
        forms((target(name), target(name + "_dry")), seed, valleys)
    viewer = out / f"rivers_s{seed}.html"
    template = Path(__file__).with_name("river_viewer.html").read_text()
    viewer.write_text(template.replace("SEED", str(seed)))
    paths.insert(0, viewer)
    return paths


def weather(path, world, pixels=780):
    from .river_weather import exposed, regional_wind

    wind = regional_wind(world)
    reach = Reach.window(world.seed, 236, pixels, 2)
    fresh = cascade(reach, FALLS[0])
    fig = sheet(
        "After the water leaves",
        "One sandstone ledge above shale   /   236 m across   /   Looking north   /   Arrows show the direction of air movement",
        world.seed,
        10.4,
    )
    for i, (title, air) in enumerate(
        [
            ("Newly exposed", None),
            ("Long dry · regional wind", wind),
            ("Long dry · still air", (0.0, 0.0)),
            ("Long dry · reversed wind", (-wind[0], -wind[1])),
        ]
    ):
        scene = fresh if air is None else exposed(reach, fresh, air)
        rgb, z = colourise(scene, reach.pitch, False, 1.03)
        image = perspective(rgb, z, reach.pitch, 1.03, 23)
        left = 0.035 + 0.475 * (i % 2)
        bottom = 0.473 - 0.443 * (i // 2)
        ax = fig.add_axes([left, bottom, 0.455, 0.382])
        ax.imshow(np.clip(image, 0, 1))
        ax.set_axis_off()
        fig.text(left, bottom + 0.394, title, color=WHITE, fontsize=15, weight="bold")
        if air and np.hypot(*air):
            east, north = np.asarray(air) / np.hypot(*air)
            ax.annotate(
                "",
                xy=(0.943 + 0.037 * east, 1.065 + 0.064 * north),
                xytext=(0.943 - 0.037 * east, 1.065 - 0.064 * north),
                xycoords="axes fraction",
                arrowprops={
                    "arrowstyle": "-|>",
                    "lw": 2.3,
                    "color": AMBER,
                    "mutation_scale": 18,
                },
            )
    save(fig, path)
