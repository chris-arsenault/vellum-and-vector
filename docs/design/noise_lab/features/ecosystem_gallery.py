"""Draw the ecosystem studies: climates, one landscape, two mushroom countries and a world."""

from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.chance import keyed
from scipy import ndimage as ndi

from .ecosystem_parts import Assembly
from .ecosystem_sites import (
    ARID,
    COOL,
    SEASONAL,
    TEMPERATE,
    TROPICAL,
    WEATHERS,
    Basin,
    Character,
    Favour,
    characters,
    world_site,
)
from .ecosystems import SOILS, Ground, Standing, develop, soil_kind
from .glacier_gallery import AMBER
from .ice import CYAN, WHITE
from .mouth_gallery import panel
from .river_gallery import save, sheet
from .river_work import ramp, sample

COVER = {
    "rainforest": "#0b4a2e", "jungle clearings": "#4c8a4f",
    "giant forest": "#0f6f6a", "giant parkland": "#5aa39a",
    "broadleaf forest": "#5c9a3a", "broadleaf parkland": "#93b85a",
    "conifer forest": "#2b4a63", "conifer parkland": "#6b8a9a",
    "dry forest": "#7c8a35", "savanna": "#c2a02c",
    "swamp forest": "#255a55", "wet parkland": "#5f9a7a",
    "mangrove": "#2c7a68", "open mangrove": "#6aa58c",
    "meadow": "#a9cf62", "steppe": "#e3cf6e", "cold steppe": "#b7ba84",
    "giant grassland": "#8fbf1f",
    "scrub": "#a8864a", "cactus country": "#8fa06a", "saltbush": "#c9a7a0", "heath": "#8c6d86",
    "tundra": "#a7b7a6", "peat bog": "#6a5140", "reed marsh": "#4fb3a0", "salt marsh": "#8cc6b8",
    "mushroom forest": "#a02c8c", "mushroom mire": "#5f2f91", "dry mushroom country": "#e8506e",
    "frostcap ground": "#a596ea",
    "sand sea": "#eda252", "stone desert": "#a86a48", "salt desert": "#f6efe6",
    "cold desert": "#cbb6a0", "barren": "#8d8a88",
}
GROUND = {
    "bare rock": "#8d8a88", "thin stony soil": "#b3a48d", "salt crust": "#f4eee6",
    "peat": "#3b2a22", "wet clay": "#5f7f86", "black earth": "#27231f",
    "bottomland": "#7a9a55", "sour sand": "#d8c7a0", "red earth": "#b4502f",
    "desert ground": "#e2b77d", "brown earth": "#8a5f3c",
}
# Other draws of continental character for the same world.
OTHERS = (11, 23)
SEA, LAKE, ICE = "#17384a", "#3f86a8", "#eef4f7"


def rgb(colour: str) -> np.ndarray:
    return np.array([int(colour[k : k + 2], 16) for k in (1, 3, 5)]) / 255


def painted(site, classes, names, palette, grow: int = 1):
    """Colour each cell by its class and shade it by the land."""
    colours = np.array([rgb(palette[n]) for n in names])
    image = np.broadcast_to(rgb(SEA), (*site.shape, 3)).copy()
    image.reshape(-1, 3)[site.country.cells] = colours[classes]
    image[site.ice] = rgb(ICE)
    image[site.water & (site.height > 0)] = rgb(LAKE)
    z = ndi.zoom(np.where(site.water, np.minimum(site.height, 0), site.height), grow, order=1)
    image = image.repeat(grow, axis=0).repeat(grow, axis=1)
    dy, dx = np.gradient(z)
    scale = 0.9 / max(float(np.percentile(np.hypot(dx, dy), 97)), 1e-9)
    light = np.clip(1 + 0.32 * np.tanh(scale * (dx + dy)), 0.6, 1.3)
    wet = (site.water & (site.height <= 0)).repeat(grow, axis=0).repeat(grow, axis=1)
    return np.clip(image * np.where(wet, 1, light)[..., None], 0, 1)


def legend(fig, names, palette, y: float, columns: int = 8):
    """Swatches with names, in inches from the foot of the sheet."""
    width, height = fig.get_size_inches()
    for i, name in enumerate(names):
        x = 0.035 * width + (i % columns) * 0.93 * width / columns
        up = y - 0.30 * (i // columns)
        ax = fig.add_axes([x / width, up / height, 0.22 / width, 0.16 / height])
        ax.set_facecolor(palette[name])
        ax.set_xticks([])
        ax.set_yticks([])
        fig.text((x + 0.30) / width, (up + 0.02) / height, name, color=WHITE, fontsize=10.5)


def present(outcomes, least: float = 0.004):
    total = sum(np.bincount(o.stand, minlength=len(o.names)) / len(o.stand) for o in outcomes)
    order = np.argsort(-total)
    return [outcomes[0].names[k] for k in order if total[k] > least]


def cover(site, o, grow: int = 1):
    return painted(site, o.stand, o.names, COVER, grow)


def soils(site, o, grow: int = 1):
    return painted(site, soil_kind(o, site.silt_m, site.river_m), SOILS, GROUND, grow)


def settled(job):
    """One basin under one climate, for a worker process."""
    seed, weather, lean, marks = job
    site = Basin(seed).under(weather)
    a = Assembly.all() if marks else Assembly.all().inert()
    favour = Favour(site, seed).over(a, {0: Character(lean)}) if lean else 1.0
    return site, develop(site.ground, site.country, favour, a)


def climates(path, seed):
    """Every mix of warmth and rain on four kinds of ground."""
    warmth, rain = np.linspace(-14, 30, 110), np.geomspace(0.08, 3.2, 90)[::-1]
    t, p = (v.ravel() for v in np.meshgrid(warmth, rain))
    shared = {
        "summer_c": t + 6, "winter_c": t - 6, "rain_m": p,
        "demand_m": np.maximum(0.2, 0.5 + 0.033 * t), "contrast": 0.3, "seep_m": 0.0, "deep": 0.0,
        "wet": 0.0, "mantle_m": 1.2, "sand": 0.35, "bases": 0.55, "salt": 0.0, "slope": 0.004,
        "porous": 0.3, "debris_m": 0.0,
    }
    grounds = (
        ("Rolling loam", "Drains freely", {}),
        ("Flat clay", "Rain stands on it", {"sand": 0.1, "slope": 0.0004, "porous": 0.05}),
        ("Over buried water", "A dead river still runs beneath", {"deep": 0.55}),
        ("River flat", "Floods for half the year",
         {"wet": 0.55, "seep_m": 0.8, "debris_m": 0.15, "slope": 0.0004}),
    )
    fig = sheet("Which living cover each climate allows",
                "Colour shows the strongest that can last   /   Hatched ground could go to more than one",
                seed, 15.4, 16)
    seen = []
    for i, (name, note, change) in enumerate(grounds):
        g = Ground(**{k: np.broadcast_to(np.asarray(v, float), t.shape) for k, v in
                      {**shared, **change}.items()})
        stands = Standing.judge(g, Assembly.all()).stands
        ready = stands.lasts & stands.starts
        best = np.where(ready.any(axis=0), np.where(ready, stands.strength, 0).argmax(axis=0),
                        stands.pioneer)
        image = np.array([rgb(COVER[n]) for n in stands.names])[best].reshape(len(rain), -1, 3)
        rows, cols = np.indices(image.shape[:2])
        shared_ground = stands.contested.reshape(image.shape[:2])
        image = np.where((shared_ground & ((rows + cols) % 6 == 0))[..., None], 0.75 * image, image)
        ax = panel(fig, i, image, name, note, rows=2.2)
        ax.set_aspect("auto")
        x, y, w, h = ax.get_position().bounds
        ax.set_position([x + 0.03, y + 0.02, w - 0.035, h - 0.02])
        ax.axis("on")
        ax.set_xticks([np.interp(v, warmth, np.arange(110)) for v in (-10, 0, 10, 20, 30)],
                      ["−10", "0", "10", "20", "30 °C"], color=WHITE)
        ax.set_yticks([np.interp(-np.log(v), -np.log(rain), np.arange(90)) for v in (3, 1, 0.3, 0.1)],
                      ["3 m", "1 m", "0.3", "0.1"], color=WHITE)
        seen += [stands.names[k] for k in np.unique(best)]
    legend(fig, [n for n in COVER if n in seen], COVER, 0.98)
    save(fig, path)


def landscapes(path, seed, results):
    fig = sheet("One landscape under six climates",
                "360 km across   /   Same rock, range, river and dead riverbed   /   Living cover above, its soil below",
                seed, 16.6, 18)
    for i, (weather, (site, o)) in enumerate(zip(WEATHERS, results, strict=True)):
        both = np.concatenate([cover(site, o, 2), soils(site, o, 2)])
        note = f"{weather.mean_c} °C   /   {weather.rain_m:.2f} m of rain"
        panel(fig, i, both, weather.name, note, cols=3, rows=2.32)
    fig.text(0.035, 1.62 / 16.6, "Living cover", color=AMBER, fontsize=11)
    legend(fig, present([o for _, o in results]), COVER, 1.32, 9)
    legend(fig, SOILS, GROUND, 0.42, 9)
    save(fig, path)


def pairs(path, seed, title, caption, rows, columns):
    """Rows of matched maps, with one legend."""
    fig = sheet(title, caption, seed, 4.1 * len(rows) + 2.4, 17)
    for i, (label, note, (site, o)) in enumerate(item for row in rows for item in row):
        panel(fig, i, cover(site, o, 2), label, note, cols=columns, rows=len(rows) + 0.28)
    legend(fig, present([o for row in rows for *_, (_, o) in row]), COVER, 0.72)
    save(fig, path)


def cap(ax, x, z, tall, colour, *, wet):
    """Wet caps are broad, crowded and low. Dry caps are tall, narrow and alone."""
    t = np.linspace(-1, 1, 25)
    if wet:
        for dx, size in ((-1.5, 0.6), (1.6, 0.75), (0, 1.0)):
            top, reach = z + tall * 0.55 * size, 2.1 * size
            ax.fill(x + dx + np.array([-0.24, 0.24, 0.17, -0.17]),
                    [z, z, top, top], color="#cdbfe0", zorder=4)
            ax.fill(x + dx + reach * t, top + 0.42 * tall * size * (1 - np.abs(t) ** 2.4)
                    - 0.10 * tall * np.abs(t) ** 3, color=colour, zorder=5, ec="#2b1638", lw=0.5)
        return
    top = z + 1.25 * tall
    ax.fill(x + np.array([-0.26, 0.26, 0.13, -0.13]), [z, z, top, top], color="#f0c9b8", zorder=4)
    ax.fill(x + 1.35 * t, top + 0.42 * tall * np.sqrt(1 - t**2) - 0.04 * tall, color=colour,
            zorder=5, ec="#53182a", lw=0.5)


def plant(ax, name, x, z, tall, lean):
    colour = COVER[name]
    if name == "mushroom forest":
        cap(ax, x, z, 1.35 * tall, colour, wet=False)
        cap(ax, x + 1.9, z, 0.45 * tall, colour, wet=True)
    elif "mushroom" in name or "frostcap" in name:
        cap(ax, x, z, tall, colour, wet="dry" not in name)
    elif "forest" in name or "parkland" in name or name in ("savanna", "mangrove", "open mangrove", "jungle clearings"):
        ax.plot([x, x], [z, z + tall], color="#4a3626", lw=2, zorder=4)
        for dx, dz, r in ((-0.3, 0.9, 260), (0.3, 0.95, 260), (0, 1.25, 330)):
            ax.scatter(x + dx, z + tall * dz, s=r, color=colour, zorder=5, lw=0)
    elif "scrub" in name or name in ("saltbush", "heath", "cactus country"):
        ax.scatter([x - 0.16, x + 0.16, x], z + tall * np.array([0.14, 0.14, 0.28]), s=60,
                   color=colour, zorder=5, lw=0)
    elif name != "barren" and "desert" not in name and name != "sand sea":
        for side in lean:
            ax.plot([x, x + 0.3 * side], [z, z + tall * 0.45], color=colour, lw=1.3, zorder=5)


def section(fig, box, site, o, seed, row, centre, half):
    """Cut the ground along one row. Heights and plants are drawn large."""
    cols = np.arange(centre - half, centre + half + 1)
    cells = row * site.shape[1] + cols
    km = (cols - centre) * site.country.step / 1000
    g, s = site.ground.at(cells), o.soil
    z = site.height[row, cols]
    z = 0.55 * (z - z.min()) - 0.02 * (z - z.min()) ** 2 / max(np.ptp(z), 1)
    soil, dead = 5.5 * np.minimum(g.mantle_m, 3), 34 * s.organic_m[cells]
    fine = np.linspace(km[0], km[-1], 900)
    at = lambda v: np.interp(fine, km, ndi.gaussian_filter1d(v, 1.0))  # noqa: E731
    top = at(z) + 0.35 * sample(seed, "section", fine, 0, 14, 0.1)
    ax = fig.add_axes(box, facecolor="#152938")
    below = top - at(dead) - at(soil)
    ax.fill_between(fine, -48, below, color="#59636b")
    ax.fill_between(fine, below, top - at(dead), color="#a9794c")
    ax.fill_between(fine, top - at(dead), top, color="#33241d")
    ax.fill_between(fine, -46, -46 + 26 * at(g.deep), color="#4db6d6", alpha=0.85)
    stand = at(s.wet[cells])
    ax.fill_between(fine, top, top + 3.2 * ramp((stand - 0.45) / 0.3), color="#4a93a8",
                    alpha=0.75, zorder=6, lw=0)
    places = np.arange(km[0] + 1.5, km[-1] - 1, 4.6)
    source = key(identity(seed, "ecosystem section"), "plants")
    # One draw moves each plant and the rest lean its blades or threads.
    draws = 2 * keyed(source, "lean", list(range(7 * len(places)))).reshape(-1, 7) - 1
    for x, draw in zip(places, draws, strict=True):
        x += 0.5 * draw[0]
        k = int(np.abs(km - x).argmin())
        name = o.names[o.stand[cells[k]]]
        base = np.interp(x, fine, top)
        plant(ax, name, x, base, 17, draw[1:])
        if name.startswith("dry mushroom"):
            for lean in 1.3 * draw[1:5]:
                depth = np.linspace(0, 1, 30)
                foot = -46 + 26 * np.interp(x, km, g.deep)
                run = sample(seed, f"thread/{x:.1f}/{lean:.2f}", depth, 0, 0.5, 0.05)
                ax.plot(x + lean * depth + 0.8 * run * depth, base + (foot - base) * depth,
                        color="#ffd9d2", lw=0.7, alpha=0.8, zorder=3)
    ax.set_xlim(km[0], km[-1])
    ax.set_ylim(-48, top.max() + 42)
    ax.set_yticks([])
    ax.tick_params(colors=WHITE)
    ax.set_xlabel("km along the dashed line", color=CYAN)


def mushrooms(path, seed, dry, wet, tall):
    fig = sheet("Three mushroom countries",
                "Same land and same rule   /   Climate and ground decide what the fungi live on   /   Heights and plants drawn large",
                seed, 20.4, 17)
    for i, (title, name, feeds, (site, o)) in enumerate((
        ("Hot and dry", "dry mushroom country", "Drinks from the buried river", dry),
        ("Hot and wet", "mushroom mire", "Feeds on drowned litter where trees starve", wet),
        ("Mild and wet", "mushroom forest", "Feeds on its own fallen caps", tall),
    )):
        fungi = np.flatnonzero(o.standing.assembly.led_by("fungi")[o.winner]
                               & (np.array(o.names)[o.stand] == name))
        rows, cols = np.divmod(fungi, site.shape[1])
        row = int(np.median(rows))
        centre = int(np.clip(np.median(cols[rows == row]), 36, site.shape[1] - 37))
        low = int(np.clip(row - 35, 0, site.shape[0] - 70))
        left = int(np.clip(centre - 60, 0, site.shape[1] - 120))
        image = cover(site, o)[low : low + 70, left : left + 120].repeat(4, 0).repeat(4, 1)
        y = 0.665 - 0.295 * i
        ax = fig.add_axes([0.035, y, 0.33, 0.242])
        ax.imshow(image, aspect="auto")
        ax.plot([(centre - 34 - left) * 4, (centre + 34 - left) * 4], [(row - low) * 4] * 2,
                color=WHITE, lw=1.4, ls=(0, (4, 3)))
        ax.axis("off")
        fig.text(0.035, y + 0.249, title, color=WHITE, fontsize=15, weight="bold")
        s, g = o.soil, site.ground
        stands, dead, deep = (float(v[fungi].mean()) for v in (s.wet, s.organic_m, g.deep))
        fig.text(0.385, y + 0.249,
                 f"{name.capitalize()}   ·   {feeds}   ·   water stands {stands:.0%} of the year   ·   "
                 f"{100 * dead:.0f} cm of dead matter   ·   buried water {deep:.2f}",
                 color=AMBER, fontsize=9.8)
        section(fig, [0.385, y, 0.58, 0.242], site, o, seed, row, centre, 34)
    legend(fig, present([dry[1], wet[1], tall[1]], 0.02), COVER, 0.45)
    save(fig, path)


def render(out: Path, seed: int):
    out.mkdir(parents=True, exist_ok=True)
    fungal, grassy, conifer = {"fungi": 2.0}, {"grass": 1.7}, {"needled": 1.4}
    jobs = [(seed, w, None, True) for w in WEATHERS]
    jobs += [(seed, w, None, False) for w in (COOL, SEASONAL, TROPICAL)]
    jobs += [(seed, w, lean, True) for w in (TEMPERATE, SEASONAL) for lean in (grassy, fungal, conifer)]
    with ProcessPoolExecutor(6) as pool:
        done = list(pool.map(settled, jobs))
    basins, still, leaning = done[:6], done[6:9], done[9:]
    by = dict(zip((w.name for w in WEATHERS), basins, strict=True))
    paths = [out / f"{n}_s{seed}.png" for n in ("climates", "landscapes", "mushrooms", "feedback", "character")]
    climates(paths[0], seed)
    landscapes(paths[1], seed, basins)
    mushrooms(paths[2], seed, by[ARID.name], by[TROPICAL.name], by[TEMPERATE.name])
    compared = (COOL, SEASONAL, TROPICAL)
    pairs(paths[3], seed, "What living things do to their own country",
          "Same land and climate   /   Above, growth changes its soil and its sky   /   Below, it leaves no mark",
          [[(w.name, "Growth remakes its country", by[w.name]) for w in compared],
           [(w.name, "Growth leaves no mark", r) for w, r in zip(compared, still, strict=True)]], 3)
    names = ("Grass favoured", "Fungi favoured", "Conifers favoured")
    pairs(paths[4], seed, "One land, three characters",
          "Same ground and climate   /   A continent's leaning decides only the ground that more than one could hold",
          [[(n, w.name, r) for n, r in zip(names, leaning[k : k + 3], strict=True)]
           for w, k in ((TEMPERATE, 0), (SEASONAL, 3))], 3)
    return paths


def world_case(job):
    """One draw of character over the whole world, for a worker process."""
    site, draw, wishes = job
    a = Assembly.all()
    favour = Favour(site, draw).over(a, characters(site, draw, wishes))
    return develop(site.ground, site.country, favour, a)


def world(out: Path, checkpoint: Path):
    """The kept world as it falls, its soils, and its southern continent given to fungi."""
    from atlas.generation import checkpoint as store
    from atlas.generation.copperhead.processes import stages  # noqa: F401  registers the products

    out.mkdir(parents=True, exist_ok=True)
    w = store.decode(checkpoint.read_bytes())
    site = world_site(w)
    row = site.country.cells // site.shape[1]
    # The largest continents, and of those the one lying furthest south.
    large = [n for n in range(1, 4) if (site.land == n).any()]
    south = max(large, key=lambda n: row[site.land == n].mean())
    jobs = [(site, w.seed, None), (site, w.seed, {south: ("fungi", 2.0)}), *((site, k, None) for k in OTHERS)]
    with ProcessPoolExecutor(len(jobs)) as pool:
        plain, fungal, *others = pool.map(world_case, jobs)
    paths = [out / f"world_{n}_s{w.seed}.png" for n in ("cover", "soils", "fungus")]
    for path, title, caption, image, names, palette in (
        (paths[0], "Living cover of the world", "Each continent draws its own character",
         cover(site, plain, 3), present([plain], 0.001), COVER),
        (paths[1], "Soil left by that cover", "The same result read as soil", soils(site, plain, 3), SOILS, GROUND),
        (paths[2], "The southern continent given to fungi",
         "An author's wish doubles the fungi's standing there. Cold, thirst and stronger rivals still apply",
         cover(site, fungal, 3), present([fungal], 0.001), COVER),
    ):
        fig = sheet(title, caption, w.seed, 12.2, 19)
        panel(fig, 0, image, "", cols=1, rows=1.12)
        legend(fig, names, palette, 0.80, 9)
        save(fig, path)
    here = np.isin(np.arange(len(site.land)), np.flatnonzero(site.land == south))
    drawn = [plain, *others]
    fig = sheet("One world, three draws of character",
                "Same land, climate and rivers   /   Only the luck and leaning of each continent change", w.seed, 24.5, 15)
    for i, (draw, o) in enumerate(zip((w.seed, *OTHERS), drawn, strict=True)):
        note = f"Ordinary country {o.ordinary:.0%}   /   mushrooms {o.share('fungi'):.0%}   /   desert {o.share('desert'):.0%}"
        panel(fig, i, cover(site, o, 2), f"Character {draw}", note, cols=1, rows=3.2)
        print(f"Character {draw}: {note}")
    legend(fig, present(drawn, 0.01), COVER, 0.95, 7)
    paths.append(out / f"world_characters_s{w.seed}.png")
    save(fig, paths[-1])
    print(f"Fungi hold {fungal.standing.assembly.led_by('fungi')[fungal.winner][here].mean():.0%} of the southern continent")
    for cause, share in sorted(fungal.reasons("fungi", here).items(), key=lambda i: -i[1]):
        print(f"  {share:.0%} of the rest: {cause}")
    return paths
