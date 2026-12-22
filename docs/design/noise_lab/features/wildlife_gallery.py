"""Draw where a map's animal populations are and what holds each of them there."""

from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
from textwrap import shorten

import numpy as np
import shapely as geo
from atlas.generation.copperhead.products.biogeography import Biogeography
from atlas.generation.copperhead.spatial import copies
from atlas.generation.wildlife_layers import seen
from matplotlib import patheffects

from .ecosystem_gallery import rgb
from .ecosystem_place_gallery import Finished
from .glacier_gallery import AMBER
from .ice import CYAN, WHITE
from .mouth_gallery import panel
from .river_gallery import save, sheet

HUES = {"run": "#46d3e0", "shoal": "#5b9dff", "herd": "#ffd24a", "flyway": "#f4f1ff",
        "megafauna": "#ff7a45", "resident": "#7ee081"}
SILENT = "#0c0f12"
EDGE = [patheffects.withStroke(linewidth=3, foreground="#0b1720")]
WIDTH = 19.0


class Living(Finished):
    def __init__(self, w) -> None:
        super().__init__(w)
        self.life = w.read(Biogeography)

    def grey(self, grow: int):
        """The land by its living cover, faded so animals can be drawn over it."""
        image = self.cover(grow)
        image = 0.45 * image + 0.16 * image.mean(axis=2, keepdims=True) + 0.05
        for s in self.life.silences.resolved:
            x, y = self.made.grid.points()
            hush = geo.contains_xy(s.geometry, x, y) & self.made.exposed
            image[hush[::-1].repeat(grow, 0).repeat(grow, 1)] = rgb(SILENT)
        return image

    def at(self, points, grow: int):
        grid = self.made.grid
        return grow * (points[:, 0] - grid.x[0]) / grid.step, grow * (grid.y[-1] - points[:, 1]) / grid.step


def draw(ax, f: Living, shape, grow: int, hue: str, *, width: float = 1.4, fill: float = 0.18, dashed=False) -> None:
    """One body, way or spot in the picture's own pixels."""
    parts = [p for image in copies(shape, f.world.scale) for p in geo.get_parts(image)]
    for part in parts:
        if part.geom_type == "Point":
            x, y = f.at(geo.get_coordinates(part), grow)
            ax.plot(x, y, "o", ms=6, color=hue, mec="#0b1720", mew=1)
            continue
        line = part.exterior if part.geom_type == "Polygon" else part
        x, y = f.at(geo.get_coordinates(line), grow)
        if part.geom_type == "Polygon":
            ax.fill(x, y, color=hue, alpha=fill, lw=0)
        ax.plot(x, y, color=hue, lw=width, ls=(0, (4, 2)) if dashed else "-")


def held(f: Living, s):
    return seen(f.world, s, on_land=not s.domain.at_sea)


def populations(path: Path, f: Living, title: str, known=frozenset()):
    """Every population with its ways and spots, and why each is where it is."""
    found = f.life.populations.subjects
    order = list(HUES)
    found = sorted(found, key=lambda s: (s.domain.kin is not None, order.index(s.domain.role_key)))
    parts: dict = {}
    for s in f.life.sites.subjects:
        parts.setdefault(s.parent, []).append(s)
    grow = 2
    picture = f.grey(grow)
    tall = WIDTH * 0.93 * picture.shape[0] / picture.shape[1]
    height = 1.7 + tall + 0.36 * -(-len(found) // 2)
    fig = sheet(title, "Areas are country an animal holds   /   Dashed lines are journeys   /   Numbers mark the spot that matters   /   Black has no animals",
                f.world.seed, height, WIDTH)
    ax = panel(fig, 0, picture, "", cols=1, rows=1.0)
    ax.set_position([0.035, 1 - (1.15 + tall) / height, 0.93, tall / height])
    for s in found:
        hue = HUES[s.domain.role_key]
        old = s.id in known
        draw(ax, f, held(f, s), grow, hue, width=0.8 if s.domain.kin or old else 1.6,
             fill=0.10 if s.domain.kin else 0.24)
        for part in parts.get(s.id, []):
            if part.domain.kind in {"trail", "flyway"}:
                draw(ax, f, part.geometry, grow, hue, width=1.7, dashed=True)
            elif part.geometry.geom_type == "Point":
                draw(ax, f, part.geometry, grow, hue)
    for i, s in enumerate(found):
        x, y = f.at(np.array([s.domain.moment]), grow)
        if 0 <= x[0] <= picture.shape[1] and 0 <= y[0] <= picture.shape[0]:
            ax.text(x[0], y[0], str(i + 1), color=HUES[s.domain.role_key], fontsize=14, weight="bold",
                    ha="center", va="center", path_effects=EDGE)
    ax.set_xlim(0, picture.shape[1])
    ax.set_ylim(picture.shape[0], 0)
    per = -(-len(found) // 2)
    for i, s in enumerate(found):
        d = s.domain
        x, y = 0.035 + 0.475 * (i // per), (height - 1.55 - tall - 0.36 * (i % per)) / height
        hue = HUES[d.role_key]
        fig.text(x, y, str(i + 1), color=hue, fontsize=11, weight="bold")
        fig.text(x + 0.018, y, f"{d.title}, {d.where}", color=WHITE if d.kin is None else "#9fb0b9", fontsize=10)
        fig.text(x + 0.018, y - 0.15 / height, shorten(f"{d.purpose.because}. {d.purpose.use}.", 110), color=CYAN, fontsize=8.5)
        if s.id in known:
            fig.text(x + 0.45, y, "from the world map", color=AMBER, fontsize=8, ha="right")
    save(fig, path)


def reach(f: Living, s, parts):
    """The box round everything a population uses, unrolled past the map's own cut."""
    width = f.world.scale.width
    middle = s.domain.moment[0]
    boxes = []
    for shape in (s.geometry, *(p.geometry for p in parts)):
        for g in geo.get_parts(shape):
            west, south, east, north = g.bounds
            turn = round((middle - (west + east) / 2) / width) * width if f.world.wraps else 0
            boxes.append((west + turn, south, east + turn, north))
    b = np.array(boxes)
    return b[:, 0].min(), b[:, 1].min(), b[:, 2].max(), b[:, 3].max()


KINDS = {"megafauna": "Megafauna", "herd": "Travelling herd", "flyway": "Migrating birds", "run": "Fish run"}


def closer(path: Path, f: Living):
    """One of each kind, close enough to see why it is where it is."""
    height, tall = 21.6, 8.6
    fig = sheet("Why these animals are here", "One of each kind, with the country each one uses", f.world.seed, height, WIDTH)
    grow = 4
    picture = f.grey(grow)
    found = f.life.populations.subjects
    for i, (role, label) in enumerate(KINDS.items()):
        s = next((s for s in found if s.domain.role_key == role and not s.domain.animal.body_key == "sea beast"), None)
        if s is None:
            continue
        uses = [p for p in f.life.sites.subjects if p.parent == s.id]
        west, south, east, north = reach(f, s, uses)
        cx, cy = (west + east) / 2, (south + north) / 2
        half = 0.62 * max(east - west, (north - south) * 1.1, 0.12 * f.world.scale.width)
        ax = fig.add_axes((0.035 + 0.475 * (i % 2), 1 - (1.5 + tall + (i // 2) * (tall + 1.35)) / height, 0.455, tall / height))
        x, y = f.at(np.array([[cx - half, cy + half / 1.005], [cx + half, cy - half / 1.005]]), grow)
        roll = int(round(x[0])) if f.world.wraps else 0
        ax.imshow(np.roll(picture, -roll, axis=1), extent=(roll, roll + picture.shape[1], picture.shape[0], 0), interpolation="nearest")
        hue = HUES[role]
        draw(ax, f, held(f, s), grow, hue, width=2, fill=0.25)
        if role == "megafauna":
            for other in found:
                if other.domain.role_key == "run":
                    draw(ax, f, other.geometry, grow, HUES["run"], width=1.6)
        for p in uses:
            way = p.domain.kind in {"trail", "flyway"}
            if way or p.geometry.geom_type == "Point":
                draw(ax, f, p.geometry, grow, hue, width=2, dashed=way)
        named = {}
        for p in uses:
            if p.domain.kind not in {"trail", "flyway"}:
                named.setdefault(p.domain.title, p)
        named.setdefault("Heart of its ground", None) if role == "megafauna" else None
        for title, p in named.items():
            for turn in (-1, 0, 1):
                spot = p.geometry.representative_point() if p else geo.Point(s.domain.moment)
                px, py = f.at(np.array([[spot.x + turn * f.world.scale.width, spot.y]]), grow)
                ax.text(px[0], py[0] - 10, title, color=WHITE, fontsize=10, ha="center", path_effects=EDGE, clip_on=True)
        ax.set_xlim(x[0], x[1])
        ax.set_ylim(y[1], y[0])
        ax.set_axis_off()
        top = 1 - (1.5 + tall + (i // 2) * (tall + 1.35)) / height
        d = s.domain
        fig.text(0.035 + 0.475 * (i % 2), top - 0.27 / height, f"{label}: {d.title}, {d.where}", color=hue, fontsize=12, weight="bold")
        fig.text(0.035 + 0.475 * (i % 2), top - 0.5 / height, f"{d.purpose.because}. {d.purpose.use}. {d.purpose.seasons}.", color=CYAN, fontsize=9.5)
    save(fig, path)


def world(path: Path, f: Living):
    populations(path, f, "The animals this world turns on")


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
    jobs = [(world, out / "populations.png", checkpoint), (closer, out / "why-here.png", checkpoint)]
    if finer:
        jobs.append((region, out / "region.png", checkpoint, finer))
    with ProcessPoolExecutor(len(jobs)) as pool:
        return list(pool.map(drawn, jobs))
