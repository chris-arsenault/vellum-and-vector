"""Noise Lab sheets for delivery, exposure, confinement and former shorelines."""

from pathlib import Path

import numpy as np
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.processes.climate.planetary import history
from scipy import ndimage as ndi

from .mouths import Shelf, Supply, delta, inlet
from .river_gallery import (
    AMBER,
    CYAN,
    WHITE,
    mix,
    perspective,
    relief,
    save,
    sheet,
)
from .river_work import Reach, ramp
from .waterlines import LakeHistory, continental_shelf, lake, ocean


def terrain(form, wet=True, contours=False):
    site = form.site
    z = form.ground - form.level
    pitch = site.reach.pitch
    detail = 0.6 * site.wash + 0.58 * site.grain
    hills = ramp(z / 76)
    land = mix(
        [0.26, 0.42, 0.27], [0.76, 0.75, 0.49], ramp(0.45 + detail + 0.28 * site.rock)
    )
    stone = mix([0.42, 0.32, 0.23], [0.88, 0.78, 0.60], ramp(0.66 + detail))
    land = mix(land, stone, hills)
    sand = mix([0.66, 0.47, 0.29], [0.99, 0.88, 0.61], ramp(0.65 + detail))
    fen = mix([0.11, 0.32, 0.26], [0.64, 0.74, 0.38], ramp(0.46 + detail))
    land = mix(land, sand, ramp((2.4 - z) / 1.85))
    land = mix(land, fen, form.marsh * 0.94)
    land = mix(land, [0.45, 0.32, 0.24], ramp(-z / 22) * 0.85)
    bottom = relief(z, pitch, land, 5.2)
    if not wet:
        return bottom
    water = mix([0.43, 0.84, 0.76], [0.047, 0.47, 0.54], ramp(-z / 6.8))
    water = mix(water, [0.035, 0.19, 0.31], ramp(-z / 23))
    water = mix(water, [0.025, 0.113, 0.21], ramp(-z / 142))
    water += (0.038 * detail)[..., None]
    if contours:
        # Same absolute contours for every panel, including the shelf.
        lines = np.abs((z + 5) % 10 - 5)
        contour = 1 - ramp(lines / np.maximum(0.08, np.hypot(*np.gradient(z)) * 0.85))
        water *= 1 - 0.17 * contour[..., None]
        bottom *= 1 - 0.21 * contour[..., None]
    return np.clip(np.where(form.wet[..., None], water, bottom), 0, 1)


def panel(fig, index, image, label, note="", *, cols=2, rows=2):
    width, height = fig.get_size_inches()
    dx, dy = width * 0.94 / cols, (height - 1.26) / rows
    x = width * 0.035 + dx * (index % cols)
    y = 1.14 + dy * (index // cols)
    w = dx - 0.16
    ax = fig.add_axes(
        [x / width, 1 - (y + dy) / height, w / width, (dy - 0.42) / height]
    )
    ax.imshow(image)
    ax.axis("off")
    fig.text(
        x / width,
        1 - (y + 0.30) / height,
        label,
        fontsize=14,
        color=WHITE,
        weight="bold",
    )
    fig.text(
        (x + w) / width,
        1 - (y + 0.29) / height,
        note,
        fontsize=11.5,
        color=AMBER,
        ha="right",
    )
    return ax


def oblique(form, wet):
    factor = 2.8
    z = np.maximum(form.ground, form.level) if wet else form.ground
    return perspective(terrain(form, wet), z, form.site.reach.pitch, factor, form.level)


def studies(site):
    yield (
        "supply",
        "What the river builds",
        "Same sheltered shelf   /   More sediment arrives from left to right in each row",
        (
            ("Plain outlet", "No sediment", Supply(0)),
            ("Single outlet", "15 million m³", Supply(15e6)),
            ("Developing delta", "65 million m³", Supply(65e6)),
            ("Bird’s-foot delta", "150 million m³", Supply(150e6)),
        ),
    )
    yield (
        "drift",
        "What the sea carries away",
        "Same delivery of 150 million m³   /   Changing exposure and direction of shore drift",
        (
            ("Sheltered", "Tapered passes", Supply(150e6)),
            ("Wave exposed", "Reworked front", Supply(150e6, 1)),
            ("Drift to the left", "Westward spit", Supply(150e6, 0.85, -1)),
            ("Drift to the right", "Eastward spit", Supply(150e6, 0.85, 1)),
        ),
    )
    yield (
        "receiver",
        "When does a river divide?",
        "Same delivery of 150 million m³   /   Each comparison changes one condition from the upper left",
        (
            ("Sheltered shelf", "272 m river   ·   2.7 m/km", Supply(150e6)),
            ("Steep drop", "30 m/km", Supply(150e6, slope=0.03)),
            ("Narrow river", "65 m wide", Supply(150e6, width=65)),
            ("Exposed shelf", "Strong waves", Supply(150e6, 1)),
        ),
    )
    yield (
        "inlets",
        "A river valley meets the sea",
        "Same branching valleys   /   Higher water reaches farther inland   /   Last pair changes only bank resistance",
        (
            ("Confined channel", "Stage −5 m", lambda: inlet(site, -5, 0.45)),
            ("Tapered inlet", "Stage +2 m", lambda: inlet(site, 2, 0.45)),
            ("Drowned tributaries", "Stage +10 m", lambda: inlet(site, 10, 0.45)),
            ("Resistant walls", "Stage +10 m", lambda: inlet(site, 10, 1.1)),
        ),
    )
    yield (
        "margins",
        "Two shores of a lake",
        "Shallow western flats and a steep eastern headland   /   Same water level throughout",
        (
            ("Rock and shallows", "Before deposition", lambda: lake(site, 0, 0)),
            ("New fan", "25 million m³", lambda: lake(site, 25e6, 0.36)),
            ("Sheltered margin", "100 million m³", lambda: lake(site, 100e6, 0.15)),
            ("Across a long fetch", "100 million m³", lambda: lake(site, 100e6, 0.92)),
        ),
    )


def compare(site, target):
    seed = site.reach.seed
    stages = {}
    for name, title, description, items in studies(site):
        wet = sheet(title, description, seed, 10.37)
        dry = sheet(title + "   ·   Bed", description, seed, 10.37)
        plan = sheet(
            title + "   ·   Plan",
            "12 km square   /   Contours every 10 m on land and below water   /   The river enters from above",
            seed,
            16.15,
        )
        for i, (label, note, study) in enumerate(items):
            form = delta(site, study) if isinstance(study, Supply) else study()
            for fig, wet_ink in [(wet, True), (dry, False)]:
                panel(fig, i, oblique(form, wet_ink), label, note)
            panel(plan, i, terrain(form, contours=True), label, note)
            if i == 3 and name == "supply":
                stages["delta"] = form
            if i == 2 and name == "inlets":
                stages["estuary"] = form
            if i == 2 and name == "margins":
                stages["fan"] = form
        for fig, suffix in [(wet, ""), (dry, "_dry"), (plan, "_plan")]:
            save(fig, target(name + suffix))
    return stages


def lake_map(study, stage, running=False):
    basin = study.basin
    s = basin.site
    ground = basin.ground
    stream = basin.stream
    tint = ramp(0.52 + 0.7 * s.wash + 0.52 * s.grain + 0.16 * s.rock)
    land = mix([0.33, 0.31, 0.24], [0.86, 0.73, 0.49], tint)
    alluvium = mix([0.56, 0.37, 0.25], [0.95, 0.78, 0.52], tint)
    land = mix(land, alluvium, study.former.wet * 0.85)
    land = mix(land, [0.93, 0.88, 0.67], study.intermittent * 0.76)
    land = mix(land, [0.47, 0.29, 0.19], stream)
    image = relief(ground, s.reach.pitch, land, 7)
    water = mix(
        [0.37, 0.84, 0.79], [0.016, 0.24, 0.38], ramp((stage.level - ground) / 12)
    )
    wet = stage.wet.copy()
    if running:
        water = np.where(stage.wet[..., None], water, [0.16, 0.61, 0.69])
        wet |= stream > 0.5
    return np.where(wet[..., None], water, image)


def line(ax, mask, colour, width=1.5):
    if mask.any() and not mask.all():
        ax.contour(mask.astype(float), levels=[0.5], colors=[colour], linewidths=width)


def history_sheet(site, target):
    seed = site.reach.seed
    h = LakeHistory.study(site)
    old = history(seed, Planet()).pluvial
    fig = sheet(
        "How far did the lake reach?",
        "One 12 km basin   /   Trial wet and dry levels today   /   The older lake uses the planet’s wetter climate",
        seed,
        16.15,
    )
    for i, (stage, title, running) in enumerate(
        [
            (h.flood, "High water today", True),
            (h.low, "Low water and a dry channel", False),
            (h.former, f"{round(old.age_years, -2):,.0f} years ago", True),
            (h.normal, "Surviving traces", False),
        ]
    ):
        im = lake_map(h, stage, running)
        if i == 3:
            im = mix(im, [1.0, 0.65, 0.24], h.relict * 0.52)
            im = mix(im, [0.31, 0.84, 0.83], h.intermittent * 0.71)
        km2 = stage.wet.sum() * site.reach.pitch**2 / 1e6
        ax = panel(
            fig,
            i,
            im,
            title,
            f"{km2:.1f} km² of lake" if i != 3 else "Teal seasonal  /  Amber ancient",
        )
        if i == 3:
            line(ax, h.flood.wet, "#063b48", 1.1)
            shore = h.former.wet.astype(float)
            # Break the old trace where the channel or a resistant scarp interrupts it.
            eroded = (h.basin.stream > 0.02) | (site.rock > 0.79)
            ax.contour(
                np.ma.masked_where(eroded, shore),
                levels=[0.5],
                colors=["#ffe699"],
                linewidths=2,
            )
    save(fig, target("former_lake"))


def coast_history(site, target):

    seed = site.reach.seed
    past = history(seed, Planet())
    form = continental_shelf(site)
    low, now, high = [
        ocean(form.ground, h)
        for h in [past.glacial_maximum.sea_level_m, 0, past.high_stand.sea_level_m]
    ]
    fig = sheet(
        "Where the sea used to be",
        "One shelf at three sea levels   /   Modern and former coastlines on the same terrain   /   12 km across",
        seed,
        16.15,
    )
    for i, (stage, title) in enumerate(
        [
            (low, "Glacial low stand"),
            (high, "High stand"),
            (now, "Today"),
            (now, "The submerged bed"),
        ]
    ):
        land = terrain(form, False)
        p = site.reach.pitch
        if i == 3:
            im = mix(land, [0.10, 0.36, 0.44], now.wet * 0.42)
            im = relief(form.ground, p, im, 5)
        else:
            wet = mix(
                [0.37, 0.82, 0.78],
                [0.033, 0.23, 0.34],
                ramp((stage.level - form.ground) / 32),
            )
            im = np.where(stage.wet[..., None], wet, land)
            im = mix(im, [0.15, 0.66, 0.75], (~stage.wet) * form.channel)
        if i == 2:
            im = mix(im, [1.0, 0.69, 0.19], high.exposed(now) * 0.7)
        tag = [
            f"{low.level:.0f} m",
            f"+{high.level:.1f} m",
            "Raised shore in amber",
            "Earlier valley in teal",
        ][i]
        ax = panel(fig, i, im, title, tag)
        if i == 2:
            line(ax, high.wet, AMBER)
        if i == 3:
            line(ax, now.wet, WHITE)
            line(ax, low.wet, AMBER)
            im = mix(im, [0.24, 0.94, 0.89], (now.wet & ~low.wet) * form.channel * 0.86)
            ax.images[0].set_data(im)
    save(fig, target("former_sea"))


def section_sheet(forms, target):
    site = forms["delta"].site
    fig = sheet(
        "Across the waterline",
        "Elevations in metres relative to the receiving water   /   Dashed line shows the incoming bed   /   All sections span 12 km",
        site.reach.seed,
        11.4,
    )
    for i, (title, form, s) in enumerate(
        [
            ("Bird’s-foot delta", forms["delta"], 800),
            ("Drowned valley", forms["estuary"], 1040),
            ("Lake fan", forms["fan"], -50),
        ]
    ):
        y = 0.64 - 0.29 * i
        ax = fig.add_axes([0.035, y, 0.189, 0.248])
        ax.imshow(terrain(form))
        ax.set_axis_off()
        j = np.argmin(abs(site.reach.s[:, 0] - s))
        ax.axhline(j, color=WHITE, lw=1)
        chart = fig.add_axes([0.28, y + 0.022, 0.682, 0.206], facecolor="#1c3340")
        chart.set_title(title, color=WHITE, loc="left", fontsize=15, weight="bold")
        x = site.reach.x[0] / 1000
        z = form.ground[j] - form.level
        bed = form.original[j] - form.level
        low = min(z.min(), bed.min()) - 2
        chart.fill_between(x, low, z, color="#785f49")
        chart.fill_between(x, z, 0, where=z < 0, color="#258ba3", interpolate=True)
        chart.plot(x, z, color=AMBER, lw=1.5)
        chart.plot(x, bed, color=WHITE, lw=1.3, ls="--")
        chart.axhline(0, color=CYAN, lw=1.1)
        chart.set_xlim(-6, 6)
        chart.set_ylim(low, max(z.max() + 2, 5))
        chart.tick_params(colors=WHITE)
        chart.set_axisbelow(True)
        chart.grid(alpha=0.16, axis="y")
        chart.spines[:].set_visible(False)
        chart.set_ylabel("Height (m)", color=WHITE)
    chart.set_xlabel("Distance from centre (km)", color=WHITE)
    save(fig, target("sections"))


def variants(seed, target):
    fig = sheet(
        "Nine river mouths",
        "Left to right, exposure increases   /   Each row shares a seed   /   Delivery and shelf slope vary independently",
        seed,
        11.25,
    )
    modes = ("Sheltered", "Moderate", "Exposed")
    for row, key in enumerate([seed, seed + 6, seed + 40]):
        site = Shelf.build(Reach.window(key, 12000, 432, 1))
        for col, exposure in enumerate([0.08, 0.48, 0.93]):
            mass = [55, 105, 155][(col + row) % 3]
            slope = [0.0022, 0.003, 0.004][(row - col) % 3]
            form = delta(site, Supply(mass * 1e6, exposure, slope=slope))
            panel(
                fig,
                3 * row + col,
                oblique(form, True),
                f"{modes[col]}  ·  {key}",
                f"{mass} Mm³   /   {slope * 1000:g} m/km",
                cols=3,
                rows=3,
            )
    save(fig, target("variation"))


def stages_sheet(form, target):
    s = form.site
    seed = s.reach.seed
    fig = sheet(
        "Building land at the mouth",
        "12 km square   /   The river divides over a shallow shelf. Bar growth competes with channels for the same ground.",
        seed,
        11.5,
    )

    def mineral(field, scale):
        return mix([0.09, 0.20, 0.26], [0.99, 0.72, 0.32], ramp(field / scale))

    wet = terrain(form)
    initial = mix([0.46, 0.81, 0.74], [0.05, 0.20, 0.30], ramp(-form.original / 15))
    initial = np.where((form.original > 0)[..., None], terrain(form, False), initial)
    for i, (image, label) in enumerate(
        [
            (initial, "01   Incoming shelf"),
            (mineral(form.channel, 1), "02   Channels"),
            (mineral(s.rock, 1), "03   Resistant ground"),
            (mineral(form.deposits, 10), "04   Deposition up to 10 m"),
            (terrain(form, False), "05   Bed and exposed lobes"),
            (wet, "06   Water and land"),
        ]
    ):
        panel(fig, i, image, label, cols=3)
    save(fig, target("stages"))


def scales(form, target):
    from matplotlib.patches import Rectangle

    s = form.site
    r = s.reach
    fig = sheet(
        "Along one drowned bank",
        "Three samples of one constructed inlet   /   The boxes mark the next view   /   Water above, exposed valley below",
        r.seed,
        11.5,
    )
    edge = ndi.binary_dilation(form.wet) & ~form.wet
    distance = np.hypot(r.x - 1400, r.s - 300)
    j, i = np.unravel_index(np.where(edge, distance, np.inf).argmin(), edge.shape)
    centre = (r.x[0, i], r.s[j, 0])
    for col, span in enumerate([12000, 2400, 480]):
        if col:
            reach = Reach.window(r.seed, span, 540, 1)
            site = Shelf.build(
                Reach(r.seed, reach.x + centre[0], reach.s + centre[1], reach.pitch)
            )
            form = inlet(site, 10, 0.45)
        for row in (0, 1):
            ax = panel(
                fig,
                col + row * 3,
                terrain(form, wet=row == 0),
                f"{span:,} m",
                ("Water", "Bed")[row],
                cols=3,
            )
            if col < 2:
                reach = form.site.reach
                corner = np.array(centre) - [reach.x.min(), reach.s.min()] - span / 10
                ax.add_patch(
                    Rectangle(
                        corner / reach.pitch,
                        span / 5 / reach.pitch,
                        span / 5 / reach.pitch,
                        ec=WHITE,
                        fill=False,
                        lw=1.4,
                    )
                )
    save(fig, target("scales"))


STUDIES = [
    (
        "Delivery",
        "supply",
        "Follow the river to sea as more sediment arrives. A large fork separates the two main passes. Smaller channels diverge farther downstream. The pale pools between them include a former course.",
    ),
    (
        "Drift",
        "drift",
        "Follow the downstream tips as the wave exposure rises. The lower panels reverse the direction of transport along the shore.",
    ),
    (
        "Receiver",
        "receiver",
        "Compare the upper left with a deeper coast, a narrower river and stronger waves. Each receives the same bulk sediment volume.",
    ),
    (
        "Estuaries",
        "inlets",
        "Trace the sea back into the side valleys. Compare the two lower banks at the same stage.",
    ),
    (
        "Lake shores",
        "margins",
        "The darker green indicates low, poorly drained ground. The rocky headland stays high as the fan grows.",
    ),
    (
        "Dry lake beds",
        "former_lake",
        "One connected basin. The upper pair uses illustrative departures from the modern level. The past climate changes the water balance. Only ground beyond the wettest modern footprint counts as old lake bed.",
    ),
    (
        "Sea levels",
        "former_sea",
        "Amber marks the high shoreline on land and the low shoreline on the shelf. Teal follows the submerged course on the shelf.",
    ),
    (
        "Variation",
        "variation",
        "Rows use different seeds. Columns increase exposure. Each row and column samples three sediment volumes and three shelf slopes.",
    ),
    (
        "Construction",
        "stages",
        "Follow the channels over the shelf. Sediment can fill the space beside an arm while the channel remains open.",
    ),
    (
        "Sections",
        "sections",
        "White transects locate each section. The river forks through new deposits in the first panel. Each plot has its own vertical scale.",
    ),
    (
        "Three scales",
        "scales",
        "These views resample the same inlet in smaller windows. They test the form in isolation before integration into Water.",
    ),
]


def viewer(out: Path, seed: int) -> Path:
    import json

    template = Path(__file__).with_name("river_viewer.html").read_text()
    options = {"start": 0, "beds": 5, "plans": 5, "studies": STUDIES}
    html = template.replace(
        "/* STUDY OPTIONS */", f"window.studyOptions = {json.dumps(options)};"
    )
    path = out / f"mouths_s{seed}.html"
    path.write_text(
        html.replace("River studies", "River mouths and shores").replace(
            "SEED", str(seed)
        )
    )
    return path


def render(out: Path, seed: int):
    out.mkdir(parents=True, exist_ok=True)
    paths = []

    def target(name):
        path = out / f"{name}_s{seed}.png"
        paths.append(path)
        return path

    site = Shelf.build(Reach.window(seed, 12000, 760, 1))
    forms = compare(site, target)
    history_sheet(site, target)
    coast_history(site, target)
    variants(seed, target)
    section_sheet(forms, target)
    stages_sheet(forms["delta"], target)
    scales(forms["estuary"], target)
    return [viewer(out, seed), *paths]
