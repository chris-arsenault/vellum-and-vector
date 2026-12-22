"""Draw where a map's animals live, and what each of them has done to the country."""

from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
from textwrap import fill

import numpy as np
import shapely as geo
from atlas.generation.copperhead.catalogues.wildlife import AIR, LAND, ROAD, WATER
from atlas.generation.copperhead.products.biogeography import Biogeography
from atlas.generation.copperhead.products.ecosystems import Ecosystems, LivedIn
from atlas.generation.copperhead.spatial import copies
from atlas.generation.wildlife_layers import seen
from matplotlib import patheffects

from .ecosystem_gallery import rgb
from .ecosystem_place_gallery import Finished
from .glacier_gallery import AMBER
from .ice import CYAN, WHITE
from .mouth_gallery import panel
from .river_gallery import save, sheet

HUES = {LAND: "#ff9a45", AIR: "#f4f1ff", WATER: "#5fd4ea"}
WORK = "#ffe14d"
SILENT = "#0c0f12"
EDGE = [patheffects.withStroke(linewidth=3, foreground="#0b1720")]
WIDTH = 19.0
# Populations shown before and after, and pictures across.
CLOSE, ACROSS = 8, 4


class Living(Finished):
    """A map with its animals. Pictures show the country as they have made it."""

    def __init__(self, w) -> None:
        super().__init__(w, w.living)
        self.life = w.read(Biogeography)
        self.changed = w.read(LivedIn).changed
        self.parts: dict = {}
        for s in self.life.sites.resolved:
            self.parts.setdefault(s.parent, []).append(s)

    def faded(self, grow: int):
        """The land by its living cover, faded so animals can be drawn over it."""
        image = self.cover(grow)
        image = 0.5 * image + 0.16 * image.mean(axis=2, keepdims=True) + 0.05
        for s in self.life.silences.resolved:
            x, y = self.made.grid.points()
            hush = geo.contains_xy(s.geometry, x, y) & self.made.exposed
            image[hush[::-1].repeat(grow, 0).repeat(grow, 1)] = rgb(SILENT)
        return image

    def at(self, points, grow: int):
        grid = self.made.grid
        return grow * (points[:, 0] - grid.x[0]) / grid.step, grow * (grid.y[-1] - points[:, 1]) / grid.step


def draw(ax, f: Living, shape, grow: int, hue: str, *, width: float = 1.4, alpha: float = 0.18, dashed=False) -> None:
    """One body, way or spot in the picture's own pixels."""
    parts = [p for image in copies(shape, f.world.scale) for p in geo.get_parts(image)]
    for part in parts:
        if part.is_empty:
            continue
        if part.geom_type == "Point":
            x, y = f.at(geo.get_coordinates(part), grow)
            ax.plot(x, y, "o", ms=4, color=hue, mec="#0b1720", mew=1)
            continue
        line = part.exterior if part.geom_type == "Polygon" else part
        x, y = f.at(geo.get_coordinates(line), grow)
        if part.geom_type == "Polygon":
            ax.fill(x, y, color=hue, alpha=alpha, lw=0)
        ax.plot(x, y, color=hue, lw=width, ls=(0, (4, 2)) if dashed else "-")


def uses(ax, f: Living, s, grow: int, *, width: float, alpha: float) -> None:
    """The countries, road and works of one population."""
    p = s.domain
    works = {w.key for t in p.traits for w in t.works}
    for part in f.parts.get(s.id, []):
        kind = part.domain.kind
        shape = part.geometry if kind == ROAD else seen(f.world, part, on_land=p.realm_key != WATER)
        hue = WORK if kind in works else HUES[p.realm_key]
        draw(ax, f, shape, grow, hue, width=width, alpha=alpha, dashed=kind == ROAD)


def populations(path: Path, f: Living, title: str, known=frozenset()):
    """Every population with its countries and road, and what is true of it."""
    found = sorted(f.life.populations.subjects, key=lambda s: -s.domain.home_m)
    found = [s for s in found if s.geometry.intersects(f.world.domain)]
    grow = 2
    picture = f.faded(grow)
    tall = WIDTH * 0.93 * picture.shape[0] / picture.shape[1]
    per, row = -(-len(found) // 2), 0.78
    height = 1.9 + tall + row * per
    fig = sheet(title, "Orange walks   /   White flies   /   Blue swims   /   Yellow is something the animals made   /   Black has no animals",
                f.world.seed, height, WIDTH)
    ax = panel(fig, 0, picture, "", cols=1, rows=1.0)
    ax.set_position([0.035, 1 - (1.15 + tall) / height, 0.93, tall / height])
    for s in found:
        uses(ax, f, s, grow, width=0.9 if s.id in known else 1.6, alpha=0.22)
    for i, s in enumerate(found):
        x, y = f.at(np.array([s.domain.heart]), grow)
        if 0 <= x[0] <= picture.shape[1] and 0 <= y[0] <= picture.shape[0]:
            ax.text(x[0], y[0], str(i + 1), color=HUES[s.domain.realm_key], fontsize=14, weight="bold",
                    ha="center", va="center", path_effects=EDGE)
    ax.set_xlim(0, picture.shape[1])
    ax.set_ylim(picture.shape[0], 0)
    for i, s in enumerate(found):
        d = s.domain
        x, y = 0.035 + 0.475 * (i // per), (height - 1.6 - tall - row * (i % per)) / height
        fig.text(x, y, str(i + 1), color=HUES[d.realm_key], fontsize=11, weight="bold")
        fig.text(x + 0.018, y, f"{d.title}, {d.where}", color=WHITE, fontsize=10.5)
        facts = fill(". ".join(t.fact for t in d.traits), 125)
        fig.text(x + 0.018, y - 0.09 / height, facts, color=CYAN, fontsize=8.5, va="top")
        if s.id in known:
            fig.text(x + 0.45, y, "from the world map", color=AMBER, fontsize=8, ha="right")
    save(fig, path)


def struck(f: Living, s) -> int:
    """Cells of its country whose growth is not what it would have been."""
    x, y = f.made.grid.points()
    return int((geo.contains_xy(s.geometry, x, y) & f.changed).sum())


def changes(path: Path, f: Living):
    """The country of the hardest hitters without them, and with them."""
    before = Finished(f.world, f.world.read(Ecosystems))
    grow = 5
    was, now = before.cover(grow), f.cover(grow)
    found = sorted(f.life.populations.subjects, key=lambda s: -struck(f, s))[:CLOSE]
    size = WIDTH * 0.94 / ACROSS
    block, rows = size + 1.45, len(found) // 2
    height = 1.3 + block * rows
    fig = sheet("What the animals did", "The same country without them on the left, and with them on the right", f.world.seed, height, WIDTH)
    for i, s in enumerate(found):
        cx, cy = f.at(np.array([s.domain.heart]), grow)
        half = 0.8 * s.domain.home_m / f.made.grid.step * grow
        top = 1.3 + block * (i // 2)
        for k, image in enumerate((was, now)):
            left = 0.03 + (2 * (i % 2) + k) * 0.94 / ACROSS
            ax = fig.add_axes((left, 1 - (top + 1.15 + size) / height, 0.94 / ACROSS - 0.006, size / height))
            wide = image.shape[1]
            for turn in (-1, 0, 1) if f.world.wraps else (0,):
                ax.imshow(image, extent=(turn * wide, (turn + 1) * wide, image.shape[0], 0), interpolation="nearest")
            if k:
                uses(ax, f, s, grow, width=1.2, alpha=0.0)
            ax.set_xlim(cx[0] - half, cx[0] + half)
            ax.set_ylim(cy[0] + half, cy[0] - half)
            ax.set_axis_off()
        d, left = s.domain, 0.03 + 2 * (i % 2) * 0.94 / ACROSS
        fig.text(left, 1 - (top + 0.2) / height, f"{d.title}, {d.where}", color=HUES[d.realm_key], fontsize=12, weight="bold")
        facts = fill(". ".join(t.fact for t in d.traits), 105)
        fig.text(left, 1 - (top + 0.32) / height, facts, color=CYAN, fontsize=9, va="top")
    save(fig, path)


def world(path: Path, f: Living):
    populations(path, f, "The animals of a world")


def region(path: Path, f: Living, child: Living):
    populations(path, child, "The animals of a region", frozenset(s.id for s in f.life.populations.subjects))


def drawn(job):
    """One sheet, for a worker process."""
    from atlas.generation import checkpoint as store
    from atlas.generation.copperhead.processes import stages  # noqa: F401  registers the products

    sheet_of, path, *maps = job
    sheet_of(path, *(Living(store.decode(m.read_bytes())) for m in maps))
    return path


def render(out: Path, checkpoint: Path, finer: Path | None = None) -> list[Path]:
    out.mkdir(parents=True, exist_ok=True)
    jobs = [(world, out / "populations.png", checkpoint), (changes, out / "changes.png", checkpoint)]
    if finer:
        jobs.append((region, out / "region.png", checkpoint, finer))
    with ProcessPoolExecutor(len(jobs)) as pool:
        return list(pool.map(drawn, jobs))
