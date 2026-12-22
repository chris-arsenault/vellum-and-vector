"""Draw where living things came from, where each kind lives and where no animal does."""

from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
import shapely as geo
from atlas.generation.copperhead.products.biogeography import Biogeography
from matplotlib import patheffects

from .ecosystem_gallery import rgb
from .ecosystem_place_gallery import Finished
from .glacier_gallery import AMBER
from .ice import CYAN, WHITE
from .mouth_gallery import panel
from .river_gallery import save, sheet

HUES = ("#ff7a45", "#46d3e0", "#ffd24a", "#c77dff", "#7ee081", "#ff6fa8", "#8fb0ff", "#f0ece0",
        "#d99a5b", "#59b89a", "#e05555", "#a7c957")
SILENT = "#0c0f12"
EDGE = [patheffects.withStroke(linewidth=2.6, foreground="#0b1720")]


class Living(Finished):
    def __init__(self, w) -> None:
        super().__init__(w)
        self.life = w.read(Biogeography)

    def grey(self, grow: int):
        """The land by its living cover, faded so ranges can be drawn over it."""
        image = self.cover(grow)
        return 0.42 * image + 0.16 * image.mean(axis=2, keepdims=True) + 0.06

    def silent(self):
        return (self.life.animals.ravel()[self.country.cells] == 0)


def outlined(ax, f: Living, shape, grow: int, colour: str, width: float, fill: float) -> None:
    """One body in the picture's own pixels, cut at the shore."""
    grid = f.made.grid
    left, top = grid.x[0] - grid.step / 2, grid.y[-1] + grid.step / 2
    seen = shape.intersection(f.world.land.surface).intersection(f.world.scale.frame)
    for part in geo.get_parts(seen):
        if part.geom_type != "Polygon" or part.area < (3 * grid.step) ** 2:
            continue
        x, y = np.array(part.exterior.coords).T
        x, y = grow * (x - left) / grid.step, grow * (top - y) / grid.step
        ax.fill(x, y, color=colour, alpha=fill, lw=0)
        ax.plot(x, y, color=colour, lw=width)


def families(path: Path, f: Living):
    """Every family of living things over the ground it reached."""
    lines = f.life.lineages.subjects
    rows = -(-len(lines) // 3)
    fig = sheet("Where the families of living things reached",
                "Each began at its dot and spread over ground, straits and passes it could cross",
                f.world.seed, 1.6 + 3.55 * rows, 19)
    image, grid = f.grey(1), f.made.grid
    for i, s in enumerate(lines):
        note = f"takes up {', '.join(m.title() for m in s.domain.takes)}"
        ax = panel(fig, i, image, s.domain.title, note, cols=3, rows=rows)
        outlined(ax, f, s.geometry, 1, HUES[i % len(HUES)], 0.8, 0.42)
        x = (s.centre.x - grid.x[0]) / grid.step
        y = (grid.y[-1] - s.centre.y) / grid.step
        ax.plot(x, y, "o", ms=8, color=HUES[i % len(HUES)], mec=WHITE, mew=1.4)
        ax.set_xlim(0, image.shape[1])
        ax.set_ylim(image.shape[0], 0)
    save(fig, path)


def ranges(path: Path, f: Living, kingdom: str, title: str):
    """The kinds of one kingdom, with silent country in black."""
    kinds = [s for s in f.life.species.subjects if s.domain.kingdom.key == kingdom]
    kinds.sort(key=lambda s: -s.domain.range_m2)
    fig = sheet(title, "Outlines are ranges and overlap   /   Black is country no animal lives in   /   Areas in thousands of km²",
                f.world.seed, 10.9 + 0.205 * -(-len(kinds) // 3), 19)
    height = fig.get_size_inches()[1]
    grow = 2
    picture = f.grey(grow)
    if kingdom == "creatures":
        hush = np.zeros(f.country.shape, dtype=bool)
        hush.ravel()[f.country.cells] = f.silent()
        picture[hush[::-1].repeat(grow, 0).repeat(grow, 1)] = rgb(SILENT)
    ax = panel(fig, 0, picture, "", cols=1, rows=1.0)
    x, _, w, _ = ax.get_position().bounds
    tall = w * 19 / height * picture.shape[0] / picture.shape[1]
    ax.set_position([x, 1 - 1.15 / height - tall, w, tall])
    ax.set_xlim(0, picture.shape[1])
    ax.set_ylim(picture.shape[0], 0)
    for i, s in enumerate(kinds):
        hue = HUES[i % len(HUES)]
        strange = s.domain.strangeness != "ordinary"
        outlined(ax, f, s.geometry, grow, hue, 1.8 if strange else 0.7, 0.07 if strange else 0.0)
        grid = f.made.grid
        at = (grow * (s.centre.x - grid.x[0]) / grid.step, grow * (grid.y[-1] - s.centre.y) / grid.step)
        if 0 <= at[0] <= picture.shape[1] and 0 <= at[1] <= picture.shape[0]:
            ax.text(*at, str(i + 1), color=hue, fontsize=11 if strange else 8, weight="bold",
                    ha="center", va="center", path_effects=EDGE)
    top = height - 1.5 - tall * height
    per = -(-len(kinds) // 3)
    for i, s in enumerate(kinds):
        x, y = 0.035 + 0.315 * (i // per), (top - 0.205 * (i % per)) / height
        colour = {"ordinary": "#9fb0b9", "remarkable": WHITE, "wondrous": AMBER}[s.domain.strangeness]
        fig.text(x, y, str(i + 1), color=HUES[i % len(HUES)], fontsize=9.5, weight="bold")
        fig.text(x + 0.015, y, s.domain.title, color=colour, fontsize=9.5)
        fig.text(x + 0.29, y, f"{s.domain.range_m2 / 1e9:,.0f}k", color=CYAN, fontsize=8.5, ha="right")
    save(fig, path)


def region(path: Path, f: Living, child: Living):
    """What a region adds: rarer kinds, changed populations and gatherings."""
    known = {s.id for s in f.life.species.subjects}
    kinds = sorted(child.life.species.subjects, key=lambda s: -s.domain.range_m2)
    lines = [(s.domain.title, WHITE if s.id in known else AMBER) for s in kinds]
    changed = child.life.touched.subjects
    lines += [(s.domain.title, "#ff7a45") for s in changed]
    per = -(-len(lines) // 3)
    fig = sheet("The living kinds of a region",
                "White ranges come from the world map   /   Gold are rarer kinds this map is the first to show   /   Orange took up a magic   /   Blue are gatherings",
                f.world.seed, 17.4 + 0.205 * per, 19)
    height = fig.get_size_inches()[1]
    grow = 2
    picture = child.grey(grow)
    ax = panel(fig, 0, picture, "", cols=1, rows=1.0)
    tall = 15.2
    wide = tall * picture.shape[1] / picture.shape[0]
    ax.set_position([0.5 - wide / 38, 1 - (1.1 + tall) / height, wide / 19, tall / height])
    ax.set_xlim(0, picture.shape[1])
    ax.set_ylim(picture.shape[0], 0)
    for s in kinds:
        old = s.id in known
        outlined(ax, child, s.geometry, grow, WHITE if old else AMBER, 0.8 if old else 1.8, 0.0 if old else 0.08)
    for s in changed:
        outlined(ax, child, s.geometry, grow, "#ff7a45", 0.8, 0.22)
    for s in child.life.haunts.subjects:
        outlined(ax, child, s.geometry, grow, "#46b8ff", 1.2, 0.3)
    top = height - 1.5 - tall
    for i, (title, colour) in enumerate(lines):
        fig.text(0.035 + 0.315 * (i // per), (top - 0.205 * (i % per)) / height, title, color=colour, fontsize=9.5)
    save(fig, path)


def animals(path: Path, f: Living):
    ranges(path, f, "creatures", "The animals of the world")


def plants(path: Path, f: Living):
    ranges(path, f, "plants", "The plants of the world")


def drawn(job):
    """One sheet, for a worker process."""
    from atlas.generation import checkpoint as store
    from atlas.generation.copperhead.processes import stages  # noqa: F401  registers the products

    sheet_of, path, *maps = job
    sheet_of(path, *(Living(store.decode(m.read_bytes())) for m in maps))
    return path


def render(out: Path, checkpoint: Path, finer: Path | None = None) -> list[Path]:
    out.mkdir(parents=True, exist_ok=True)
    jobs = [(families, out / "families.png", checkpoint), (animals, out / "animals.png", checkpoint),
            (plants, out / "plants.png", checkpoint)]
    if finer:
        jobs.append((region, out / "region.png", checkpoint, finer))
    with ProcessPoolExecutor(len(jobs)) as pool:
        return list(pool.map(drawn, jobs))
