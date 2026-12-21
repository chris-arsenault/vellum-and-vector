"""Draw a world of individual landscapes, and walk out of three of them."""

from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
from types import SimpleNamespace

import numpy as np
from matplotlib import patheffects
from scipy import ndimage as ndi

from .ecosystem_gallery import GROUND, ICE, LAKE, OTHERS, SEA, legend, rgb
from .ecosystem_gallery import painted as shaded
from .ecosystem_parts import OPEN_SKY, Assembly
from .ecosystem_places import (
    COMMON,
    FAMILIES,
    SOURCES,
    WORDS,
    Atlas,
    Country,
    Vigour,
    country,
)
from .ecosystem_sites import world_site
from .ecosystems import SOILS, sky, soil_kind
from .glacier_gallery import AMBER
from .ice import CYAN, WHITE
from .mouth_gallery import panel
from .river_gallery import save, sheet

# Each family has its own hue. Kinds within it are shades of that hue.
HUES = {
    "forest": ("#1d6b4f", "#24504f", "#4d8a3c", "#6f7f2f"),
    "jungle": ("#0a4a22",),
    "swamp": ("#2b7f86", "#3a9a94", "#58b3a6", "#8fcabb", "#4a5f63"),
    "desert": ("#e9a04c", "#b5673d", "#f3e9da", "#d3a98a", "#b99a4e"),
    "grassland": ("#dcc04a", "#c3b76a", "#a3c23a", "#c99a2a"),
    "moor": ("#8a5f8f", "#8f8fa8"),
    "mushroom": ("#c2358f", "#7435a8", "#ee5a6f", "#a99af0"),
}
KIND = {k: c for f, kinds in FAMILIES.items() for k, c in zip(kinds, HUES[f], strict=True)}
# Quiet country is pale, so that places stand out from it.
PLAIN = {
    "grass": "#b7bf97", "dry grass": "#c9c09b", "cold grass": "#b9bba2", "scrub": "#b3a688",
    "heath": "#aca2a0", "moss and lichen": "#b3b8ad", "woods": "#92a481", "open woods": "#a4b08c",
    "pine woods": "#8a9c90", "open pines": "#a0ad9f", "dry woods": "#a5a47c",
    "green woods": "#86a084", "wet woods": "#8da59a", "thorn country": "#bdb286",
    "reeds": "#9db5a8", "saltbush": "#c2b2a6", "bare waste": "#bfab98", "frozen waste": "#c3bcb2",
    "tidal scrub": "#98afa0", "barren": "#b5b1aa",
}


def plain(c: Country) -> np.ndarray:
    """The common name of what grows on each cell between the places."""
    names = np.array([COMMON.get(m.name, m.name) for m in c.assembly.members])
    return names[c.member]


def painted(c: Country, grow: int = 3) -> np.ndarray:
    site, atlas = c.atlas.site, c.atlas
    quiet = np.array([rgb(PLAIN.get(n, "#b5b1aa")) for n in plain(c)])
    # Full colour is a place's own growth. Other ground near it takes only a tint.
    hue = np.array([rgb(KIND[p.kind]) for p in atlas.places])
    tint = 0.35 * c.presence.most[:, None]
    colour = quiet + tint * (hue[c.presence.nearest] - quiet)
    own = c.held >= 0
    strength = 0.55 + 0.45 * c.presence.most[own, None]
    colour[own] = quiet[own] + strength * (hue[c.held[own]] - quiet[own])
    image = np.broadcast_to(rgb(SEA), (*site.shape, 3)).copy()
    image.reshape(-1, 3)[site.country.cells] = colour
    image[site.ice] = rgb(ICE)
    image[site.water & (site.height > 0)] = rgb(LAKE)
    land = ~(site.water & (site.height <= 0))
    z = ndi.zoom(np.where(land, site.height, 0), grow, order=1)
    dy, dx = np.gradient(z)
    light = np.clip(1 + 0.30 * np.tanh(0.9 * (dx + dy) / np.percentile(np.hypot(dx, dy), 97)), 0.65, 1.3)
    image, land = (v.repeat(grow, axis=0).repeat(grow, axis=1) for v in (image, land))
    return np.clip(image * np.where(land, light, 1)[..., None], 0, 1)


def label(ax, atlas, grow: int) -> list[tuple[int, object]]:
    """Write great places on the map. Number the rest."""
    c = atlas.site.country
    edge = [patheffects.withStroke(linewidth=2.6, foreground="#0b1720")]
    order = sorted(range(len(atlas.places)), key=lambda i: -len(atlas.places[i].cells))
    keyed, boxes = [], []
    for number, i in enumerate(order, 1):
        p = atlas.places[i]
        row, col = atlas.row[p.cells], atlas.col[p.cells]
        # A place across the map's seam is labelled on its larger side.
        if np.ptp(col) > c.shape[1] / 2:
            side = (col > c.shape[1] / 2) == (np.mean(col > c.shape[1] / 2) > 0.5)
            row, col = row[side], col[side]
        middle = np.hypot(row - np.median(row), col - np.median(col)).argmin()
        y, x = grow * row[middle], grow * col[middle]
        difference = WORDS[p.difference]
        keyed.append((number, p))
        text = f"{number}"
        if p.great:
            half = (3.3 * max(len(p.kind), len(difference)) * grow / 3 * 1.6, 11 * grow)
            clear = all(abs(x - bx) > half[0] + bw or abs(y - by) > half[1] + bh for bx, by, bw, bh in boxes)
            x = np.clip(x, half[0], grow * c.shape[1] - half[0])
            y = np.clip(y, half[1], grow * c.shape[0] - half[1])
            if clear:
                boxes.append((x, y, *half))
                text = f"{number}\n{p.kind}\n{difference}"
        ax.text(x, y, text, color=WHITE, fontsize=8.4 if p.great else 7, ha="center", va="center",
                weight="bold" if p.great else "normal", linespacing=0.95, path_effects=edge)
    return keyed


def gazetteer(fig, keyed, atlas, top: float, columns: int = 4):
    """Every place with what sets it apart."""
    height = fig.get_size_inches()[1]
    step2 = atlas.site.country.step**2 / 1e9
    rows = -(-len(keyed) // columns)
    for n, (number, p) in enumerate(keyed):
        x, y = 0.035 + 0.236 * (n // rows), (top - 0.205 * (n % rows)) / height
        fig.text(x, y, f"{number}", color=KIND[p.kind], fontsize=9.5, weight="bold")
        fig.text(x + 0.014, y, p.title, color=WHITE if p.great else "#b9c7cf", fontsize=9.5)
        fig.text(x + 0.218, y, f"{len(p.cells) * step2:,.0f}k", color=CYAN, fontsize=8.5, ha="right")


def world(path: Path, c: Country, seed: int):
    atlas = c.atlas
    fig = sheet("A world of particular places",
                "Each is seated where its kind can live and something sets it apart   /   Pale ground is quiet country   /   Areas in thousands of km²",
                seed, 13.9, 19)
    ax = panel(fig, 0, painted(c), "", cols=1, rows=1.3)
    x, _, w, h = ax.get_position().bounds
    ax.set_position([x, 0.913 - h, w, h])
    keyed = label(ax, atlas, 3)
    gazetteer(fig, keyed, atlas, 3.05)
    held = np.mean(atlas.owner >= 0)
    fig.text(0.965, 0.922, f"Places {held:.0%}   /   in between {c.margin.mean():.0%}   /   quiet {c.quiet.mean():.0%}",
             color=AMBER, fontsize=12, ha="right")
    save(fig, path)


def ground(path: Path, c: Country, seed: int):
    """The soil under everything, and the rain that growth raises or loses."""
    site = c.atlas.site
    read = SimpleNamespace(standing=SimpleNamespace(ground=c.ground), soil=SimpleNamespace(**c.soil))
    fig = sheet("The soil and weather of the same world",
                "Above, soil under what grows there   /   Below, rain raised or lost by places and carried downwind",
                seed, 20.6, 15)
    kinds = soil_kind(read, site.silt_m, site.river_m)
    panel(fig, 0, shaded(site, kinds, SOILS, GROUND, 2), "Soil", "", cols=1, rows=2.08)
    change = np.log(c.rain_m / (site.ground.rain_m * sky(OPEN_SKY)))
    steps = np.linspace(-0.45, 0.45, 9)
    names = [f"{np.exp(v) - 1:+.0%}" for v in steps]
    dry, even, wet = rgb("#d9863b"), rgb("#4a4f52"), rgb("#39b7d8")
    colours = [even + abs(v) / 0.45 * ((wet if v > 0 else dry) - even) for v in steps]
    palette = {n: "#" + "".join(f"{round(255 * q):02x}" for q in col) for n, col in zip(names, colours, strict=True)}
    classes = np.abs(change[:, None] - steps).argmin(axis=1)
    panel(fig, 1, shaded(site, classes, names, palette, 2), "Rain against open country", "", cols=1, rows=2.08)
    legend(fig, SOILS, GROUND, 1.25, 6)
    legend(fig, names, palette, 0.45, 9)
    save(fig, path)


def walks(path: Path, c: Country, seed: int, families=("desert", "mushroom", "jungle")):
    """Average the country at each distance from a border, from the heart outward."""
    atlas = c.atlas
    site = atlas.site
    fig = sheet("Walking out of three great places",
                "Everything at each distance from the border, averaged round the whole place   /   The border is at nought",
                seed, 19.2, 17)
    height = 19.2
    common = plain(c)
    beside = np.array([m.companion for m in c.assembly.members])[c.member]
    lead = np.array([m.dominant for m in c.assembly.members])[c.member]
    names = np.array([n if b in ("bare ground", d) else f"{n} with {b}" for n, b, d in zip(common, beside, lead, strict=True)])
    image = painted(c, 4)
    for row, family in enumerate(families):
        near = c.presence.nearest
        i = max((k for k, p in enumerate(atlas.places) if p.family == family and p.great),
                key=lambda k: ((atlas.owner < 0) & (near == k) & ~c.quiet).sum())
        p = atlas.places[i]
        out = atlas.outward(p.cells) / 1000
        mine = (atlas.owner == i) | ((atlas.owner < 0) & ((near == i) | c.quiet))
        names_here = np.where(c.held == i, p.kind, names)
        edges = np.arange(-100, 241, 14.0)
        middle = edges[:-1] + 7
        level = np.where(mine, np.digitize(out, edges) - 1, -1)
        bins = [np.flatnonzero(level == b) for b in range(len(middle))]
        kept = [b for b, cells in enumerate(bins) if len(cells) > 15]
        x = middle[kept]
        foot = 1 - (6.7 + 5.75 * row) / height
        # The country itself, with room to see out of it.
        rows, cols = atlas.row[p.cells], atlas.col[p.cells]
        half = 52
        top = int(np.clip(np.median(rows) - half, 0, site.shape[0] - 2 * half))
        left = int(np.clip(np.median(cols) - half * 1.15, 0, site.shape[1] - 2.3 * half))
        ax = fig.add_axes([0.035, foot, 0.36, 4.85 / height])
        ax.imshow(image[4 * top : 4 * (top + 2 * half), 4 * left : 4 * int(left + 2.3 * half)], aspect="auto")
        ax.axis("off")
        fig.text(0.035, foot + 4.95 / height, p.title[0].upper() + p.title[1:], color=WHITE, fontsize=15, weight="bold")
        shares = {n: np.array([np.mean(names_here[bins[b]] == n) for b in kept]) for n in np.unique(names_here[np.concatenate(bins)])}
        main = sorted(shares, key=lambda n: (n != p.kind, -shares[n].sum()))
        shown = [n for n in main if shares[n].max() > 0.07]
        ax = fig.add_axes([0.445, foot + 2.35 / height, 0.52, 2.5 / height], facecolor="#0f1d27")
        base = np.zeros(len(x))
        for n in shown:
            word = n.split(" with ")[0]
            colour = KIND.get(n) or PLAIN.get(word, "#b5b1aa")
            shade = 0.86 if " with fungi" in n else 1.0
            ax.fill_between(x, base, base + shares[n], color=shade * rgb(colour), lw=0.8, edgecolor="#0f1d27")
            k = int(shares[n].argmax())
            if shares[n][k] > 0.12:
                at = float(np.clip(x[k], x[0] + 28 if n == p.kind else 38, x[-1] - 30))
                j = int(np.abs(x - at).argmin())
                ax.text(at, base[j] + shares[n][j] / 2, n, color=WHITE if n == p.kind else "#14222c",
                        fontsize=9.5, ha="center", va="center", weight="bold" if n == p.kind else "normal")
            base = base + shares[n]
        ax.set_ylim(0, 1)
        ax.set_yticks([])
        ax.set_xticks([])
        fig.text(0.445, foot + 4.95 / height, "What grows", color=AMBER, fontsize=11)
        lines = (("Rain, m a year", c.rain_m, CYAN, 1.35), ("Dead matter in the soil, cm", 100 * c.soil["organic_m"], "#e0b080", 0.0))
        for title, values, colour, up in lines:
            ax2 = fig.add_axes([0.445, foot + up / height, 0.52, 0.72 / height], facecolor="#152938")
            y = np.array([np.mean(values[bins[b]]) for b in kept])
            ax2.plot(x, y, color=colour, lw=2.2)
            ax2.set_ylim(0, 1.15 * y.max())
            ax2.tick_params(colors=WHITE, labelsize=9)
            ax2.set_xlim(x[0], x[-1])
            fig.text(0.445, foot + (up + 0.78) / height, title, color=colour, fontsize=10.5)
            ax2.axvline(0, color=WHITE, lw=1, ls=":")
            if up:
                ax2.set_xticks([])
        fig.text(0.965, foot - 0.36 / height, "km from the border", color=CYAN, fontsize=9.5, ha="right")
        ax.axvline(0, color=WHITE, lw=1, ls=":")
        ax.set_xlim(x[0], x[-1])
    save(fig, path)


def summary(atlas: Atlas) -> str:
    """How many places each kind of difference makes."""
    source = {d: s for s, ds in SOURCES.items() for d in ds}
    told = [source[p.difference] for p in atlas.places]
    return ", ".join(f"{s} {told.count(s)}" for s in SOURCES)


def drawn(job):
    """One draw of places over a world, with its sheets, for a worker process."""
    site, vigour, seed, out, full = job
    c = country(site, seed, vigour)
    paths = [out / f"places_s{seed}.png"]
    world(paths[0], c, seed)
    if full:
        paths += [out / f"places_{n}_s{seed}.png" for n in ("ground", "margins")]
        ground(paths[1], c, seed)
        walks(paths[2], c, seed)
    print(f"Draw {seed}: places {np.mean(c.atlas.owner >= 0):.0%}, in between {c.margin.mean():.0%}, "
          f"quiet {c.quiet.mean():.0%}. Set apart by: {summary(c.atlas)}", flush=True)
    return paths


def render(out: Path, checkpoint: Path, others=OTHERS) -> list[Path]:
    """Draw the places of one world, and two other draws of them."""
    from atlas.generation import checkpoint as store
    from atlas.generation.copperhead.processes import stages  # noqa: F401  registers the products

    out.mkdir(parents=True, exist_ok=True)
    w = store.decode(checkpoint.read_bytes())
    site, seed = world_site(w), w.seed
    vigour = Vigour.judge(site.ground, Assembly.all())
    jobs = [(site, vigour, seed, out, True), *((site, vigour, k, out, False) for k in others)]
    with ProcessPoolExecutor(len(jobs)) as pool:
        return [p for paths in pool.map(drawn, jobs) for p in paths]
