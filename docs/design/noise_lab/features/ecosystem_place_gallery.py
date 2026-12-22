"""Draw a finished world of individual landscapes, and one of them on a finer map."""

from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, LANDSCAPES, OPEN_SKY, SOILS, WILDS
from atlas.generation.copperhead.catalogues.ecosystems.assembly import COMMON
from atlas.generation.copperhead.country import Country
from atlas.generation.copperhead.processes.ecosystems.margins import Presence
from atlas.generation.copperhead.processes.ecosystems.soil import sky
from atlas.generation.copperhead.products.ecosystems import Ecosystems
from atlas.generation.ecosystem_layers import BENEATH, UNDERGROWTH_COLOURS
from matplotlib import patheffects
from scipy import ndimage as ndi

from .ecosystem_gallery import GROUND, ICE, LAKE, SEA, legend, rgb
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
KIND = {k: c for w in WILDS for k, c in zip(w.kinds, HUES[w.key], strict=True)}
KIND |= {k: HUES[w.key][-1] for w in WILDS for k in w.stirred}
# Growth keeps some of its own colour under the magic it has taken up.
MAGIC = {
    "fire": "#ff5a26", "aurora": "#62e6e8", "pressure": "#6f8fe8", "salt": "#fff3dc",
    "greenwood": "#35e06a", "hallowed": "#ffd45a",
}
# Quiet country is pale, so that places stand out from it.
PLAIN = {
    "grass": "#b7bf97", "dry grass": "#c9c09b", "cold grass": "#b9bba2", "scrub": "#b3a688",
    "heath": "#aca2a0", "moss and lichen": "#b3b8ad", "woods": "#92a481", "open woods": "#a4b08c",
    "pine woods": "#8a9c90", "open pines": "#a0ad9f", "dry woods": "#a5a47c",
    "green woods": "#86a084", "wet woods": "#8da59a", "thorn country": "#bdb286",
    "reeds": "#9db5a8", "saltbush": "#c2b2a6", "bare waste": "#bfab98", "frozen waste": "#c3bcb2",
    "tidal scrub": "#98afa0", "barren": "#b5b1aa",
}
# Ground feeling less of a place than this is quiet country.
QUIET = 0.02
# Stand age over which a place's growth darkens to its old heart.
AGED_YEARS = 150.0


class Finished:
    """A generated map read back for drawing. Nothing here changes it."""

    def __init__(self, w, made: Ecosystems | None = None) -> None:
        self.world, self.made = w, made or w.read(Ecosystems)
        grid = self.made.grid
        cells = np.flatnonzero(self.made.exposed)
        self.country = Country(grid, cells, np.ones(cells.size), w.wraps, w.chart, w.seed)
        self.presence = Presence.felt(self.country, self.made.places)
        members = self.made.cover.ravel()[cells]
        self.kinds = EVERY.plain[members]
        self.magic = np.array(["+".join(m.magic) for m in EVERY.members])[members]
        self.strange = self.country.at(self.made.strange)
        self.beneath = BENEATH[members]
        self.years = self.country.at(self.made.stand_years)

    @property
    def places(self):
        return self.presence.places

    @property
    def quiet(self):
        return self.presence.most < QUIET

    @property
    def between(self):
        return ~self.quiet & (self.presence.owner < 0)

    def painted(self, colour, grow: int):
        """Cell colours over the water, shaded by the land."""
        w, shape = self.world, self.country.shape
        image = np.broadcast_to(rgb(SEA), (*shape, 3)).copy()
        image[w.water.submerged() & ~w.marine] = rgb(LAKE)
        image[(w.ice.thickness > 1) & ~w.marine] = rgb(ICE)
        image.reshape(-1, 3)[self.country.cells] = colour
        z = ndi.zoom(np.where(w.marine, 0, w.terrain.heights), grow, order=1)
        dy, dx = np.gradient(z)
        steep = max(np.percentile(np.hypot(dx, dy), 97), 1e-9)
        light = np.clip(1 + 0.30 * np.tanh(0.9 * (dx + dy) / steep), 0.65, 1.3)
        image, sea = (v.repeat(grow, 0).repeat(grow, 1) for v in (image, w.marine))
        return np.clip(image * np.where(sea, 1, light)[..., None], 0, 1)[::-1]

    def cover(self, grow: int = 3):
        quiet = np.array([rgb(PLAIN.get(COMMON.get(n, n), "#b5b1aa")) for n in self.kinds])
        if not self.places:
            return self.painted(quiet, grow)
        # Full colour is a place's own growth. Other ground near it takes only a tint.
        felt, near = self.presence.most[:, None], self.presence.ground.argmax(axis=0)
        kinds = np.array([LANDSCAPES[s.domain.kind].plain for s in self.places])
        hue = np.array([rgb(KIND[k]) for k in kinds])[near]
        own = (kinds[near] == self.kinds)[:, None] & (felt > 0)
        colour = quiet + np.where(own, 0.55 + 0.45 * felt, 0.35 * felt) * (hue - quiet)
        # Inside a place, its undergrowth tints the ground and old stands darken towards its heart.
        beneath = np.array([rgb(c) for c in UNDERGROWTH_COLOURS.values()])[self.beneath]
        aged = 1.12 - 0.22 * (1 - np.exp(-self.years / AGED_YEARS))
        parts = (0.85 * colour + 0.15 * beneath) * aged[:, None]
        return self.painted(np.where(own, parts, colour), grow)

    def enchanted(self, grow: int = 3):
        """Plain country in grey, and growth with magic in it by that magic."""
        base = np.array([rgb(PLAIN.get(COMMON.get(n, n), "#b5b1aa")) for n in self.kinds])
        base = 0.55 * (0.35 * base + 0.65 * base.mean(axis=1, keepdims=True))
        for magic in np.unique(self.magic[self.magic != ""]):
            here = self.magic == magic
            hue = np.mean([rgb(MAGIC[m]) for m in magic.split("+")], axis=0)
            base[here] = hue
        base[self.strange] = rgb("#e04fe8")
        return self.painted(base, grow)

    def classes(self, values, names, palette, grow: int):
        return self.painted(np.array([rgb(palette[n]) for n in names])[values], grow)


def label(ax, f: Finished, grow: int, *, every: bool = False):
    """Write great places on the map. Number the rest."""
    shape, owner = f.country.shape, f.presence.owner
    row, col = np.divmod(f.country.cells, shape[1])
    row = shape[0] - 1 - row
    edge = [patheffects.withStroke(linewidth=2.6, foreground="#0b1720")]
    keyed, boxes = [], []
    order = sorted(range(len(f.places)), key=lambda i: -f.places[i].domain.area_m2)
    for number, i in enumerate(order, 1):
        p, at = f.places[i].domain, np.flatnonzero(owner == i)
        keyed.append((number, p))
        if not at.size:
            continue
        r, c = row[at], col[at]
        # A place across the map's seam is labelled on its larger side.
        if np.ptp(c) > shape[1] / 2 and f.world.wraps:
            side = (c > shape[1] / 2) == (np.mean(c > shape[1] / 2) > 0.5)
            r, c = r[side], c[side]
        middle = np.hypot(r - np.median(r), c - np.median(c)).argmin()
        y, x = grow * r[middle], grow * c[middle]
        kind, difference = p.kind, p.title[len(p.kind) + 1 :]
        text = f"{number}"
        if p.great or every:
            half = (5.3 * max(len(kind), len(difference)) * grow / 3, 11 * grow)
            clear = all(abs(x - a) > half[0] + bw or abs(y - b) > half[1] + bh for a, b, bw, bh in boxes)
            x = np.clip(x, half[0], grow * shape[1] - half[0])
            y = np.clip(y, half[1], grow * shape[0] - half[1])
            if clear:
                boxes.append((x, y, *half))
                text = f"{number}\n{kind}\n{difference}"
        ax.text(x, y, text, color=WHITE, fontsize=8.4 if p.great else 7, ha="center", va="center",
                weight="bold" if p.great else "normal", linespacing=0.95, path_effects=edge)
    return keyed


def gazetteer(fig, keyed, top: float, columns: int = 4):
    """Every place with what sets it apart."""
    height = fig.get_size_inches()[1]
    rows = -(-len(keyed) // columns)
    for n, (number, p) in enumerate(keyed):
        x, y = 0.035 + 0.236 * (n // rows), (top - 0.205 * (n % rows)) / height
        fig.text(x, y, f"{number}", color=KIND[LANDSCAPES[p.kind].plain], fontsize=9.5, weight="bold")
        fig.text(x + 0.014, y, p.title, color=WHITE if p.great else "#b9c7cf", fontsize=9.5)
        fig.text(x + 0.218, y, f"{p.area_m2 / 1e9:,.0f}k", color=CYAN, fontsize=8.5, ha="right")


def world(path: Path, f: Finished):
    fig = sheet("A world of particular places",
                "Each is seated where its kind can live and something sets it apart   /   Pale ground is quiet country   /   Areas in thousands of km²",
                f.world.seed, 13.9, 19)
    ax = panel(fig, 0, f.cover(), "", cols=1, rows=1.3)
    x, _, w, h = ax.get_position().bounds
    ax.set_position([x, 0.913 - h, w, h])
    gazetteer(fig, label(ax, f, 3), 3.05)
    held = np.mean(f.presence.owner >= 0)
    fig.text(0.965, 0.922, f"Places {held:.0%}   /   in between {f.between.mean():.0%}   /   quiet {f.quiet.mean():.0%}",
             color=AMBER, fontsize=12, ha="right")
    save(fig, path)


def magic(path: Path, f: Finished):
    """Where growth has taken up a magic, and the places that made."""
    made = [i for i, s in enumerate(f.places) if LANDSCAPES[s.domain.kind].magic]
    fig = sheet("Where living things have taken up magic",
                "Colour shows growth changed by a magic   /   Named places are landscapes that magic made   /   Everything else is grey",
                f.world.seed, 12.6, 19)
    ax = panel(fig, 0, f.enchanted(), "", cols=1, rows=1.2)
    x, _, w, h = ax.get_position().bounds
    ax.set_position([x, 0.905 - h, w, h])
    f.presence = Presence(tuple(f.places[i] for i in made), f.presence.ground[made])
    label(ax, f, 3, every=True)
    names = [m.capitalize() for m in MAGIC] + ["Two together, blended", "Through a Veil tear"]
    legend(fig, names, dict(zip(names, [*MAGIC.values(), "#b0a070", "#e04fe8"], strict=True)), 1.0, 8)
    fig.text(0.965, 0.915, f"{np.mean(f.magic != ''):.1%} of the land   /   {len(made)} magical places",
             color=AMBER, fontsize=12, ha="right")
    save(fig, path)


def ground(path: Path, f: Finished):
    """The soil under everything, and the rain that growth raises or loses."""
    w, e, c = f.world, f.made, f.country
    fig = sheet("The soil and weather of the same world",
                "Above, soil under what grows there   /   Below, rain raised or lost by places and carried downwind",
                w.seed, 20.6, 15)
    kinds = [s.key for s in SOILS]
    soils = f.classes(e.soil.ravel()[c.cells], kinds, GROUND, 2)
    panel(fig, 0, soils, "Soil", "", cols=1, rows=2.08)
    before = w.rainfall(*w.terrain.grid.points()).annual_mm.ravel()[c.cells] / 1000 * sky(OPEN_SKY)
    change = np.log(c.at(e.earth.rain_m) / before)
    steps = np.linspace(-0.45, 0.45, 9)
    names = [f"{np.exp(v) - 1:+.0%}" for v in steps]
    dry, even, wet = rgb("#d9863b"), rgb("#4a4f52"), rgb("#39b7d8")
    colours = [even + abs(v) / 0.45 * ((wet if v > 0 else dry) - even) for v in steps]
    palette = {n: "#" + "".join(f"{round(255 * q):02x}" for q in col) for n, col in zip(names, colours, strict=True)}
    nearest = np.abs(change[:, None] - steps).argmin(axis=1)
    panel(fig, 1, f.classes(nearest, names, palette, 2), "Rain against open country", "", cols=1, rows=2.08)
    legend(fig, kinds, GROUND, 1.25, 6)
    legend(fig, names, palette, 0.45, 9)
    save(fig, path)


def cropped(f: Finished, bounds, grow: int):
    """The part of a map's cover that lies within some bounds."""
    west, south, east, north = bounds
    grid = f.made.grid
    rows = np.flatnonzero((grid.y >= south) & (grid.y <= north))
    cols = np.flatnonzero((grid.x >= west) & (grid.x <= east))
    top = len(grid.y) - 1 - rows[-1]
    return f.cover(grow)[grow * top : grow * (top + rows.size), grow * cols[0] : grow * (cols[-1] + 1)]


def ladder(path: Path, f: Finished, five: Finished, through: Finished, straight: Finished):
    """One small piece of ground on every map: the world, a region, and two finer maps of it."""
    bounds = through.world.scale.bounds
    fig = sheet("The same ground at every scale",
                "Refined from the world to a region, then finer   /   and straight from the world",
                f.world.seed, 17, 19)
    for i, (m, name) in enumerate(((f, "World"), (five, "Region"),
                                   (through, "Finer, through the region"), (straight, "Finer, from the world"))):
        panel(fig, i, cropped(m, bounds, 2), name, f"One cell every {m.made.grid.step / 1000:.2f} km",
              cols=2, rows=2)
    save(fig, path)


def closer(path: Path, f: Finished, child: Finished):
    """The same ground on the world and on a finer map made from it."""
    grid, grow = f.made.grid, 3
    coarse = cropped(f, child.world.scale.bounds, grow)
    fig = sheet("One place on a finer map",
                "Left, as the world map drew it   /   Right, the same ground refined from it",
                f.world.seed, 9.4, 19)
    panel(fig, 0, coarse, "World", f"One cell every {grid.step / 1000:.1f} km", cols=2, rows=1.35)
    ax = panel(fig, 1, child.cover(2), "Region", f"One cell every {child.made.grid.step / 1000:.1f} km", cols=2, rows=1.35)
    gazetteer(fig, label(ax, child, 2, every=True), 0.95, 3)
    save(fig, path)


def drawn(job):
    """One sheet, for a worker process."""
    from atlas.generation import checkpoint as store
    from atlas.generation.copperhead.processes import stages  # noqa: F401  registers the products

    sheet_of, path, *maps = job
    sheet_of(path, *(Finished(store.decode(m.read_bytes())) for m in maps))
    return path


def render(out: Path, checkpoint: Path, region: Path | None = None,
           finer: tuple[Path, Path] | None = None) -> list[Path]:
    """Draw a finished world, and a map refined from it if there is one.

    Two finer maps of one piece of that region, one made through it and one straight from the
    world, add the same ground at every scale.
    """
    out.mkdir(parents=True, exist_ok=True)
    jobs = [(world, out / "places.png", checkpoint), (ground, out / "places_ground.png", checkpoint),
            (magic, out / "places_magic.png", checkpoint)]
    if region:
        jobs.append((closer, out / "places_region.png", checkpoint, region))
    if region and finer:
        jobs.append((ladder, out / "places_scales.png", checkpoint, region, *finer))
        jobs.append((closer, out / "places_finer.png", region, finer[0]))
    with ProcessPoolExecutor(len(jobs)) as pool:
        return list(pool.map(drawn, jobs))
