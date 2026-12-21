"""Draw every magic in every kind of growth: how it looks, what lies under it, where it lives."""

from dataclasses import dataclass
from functools import cached_property
from pathlib import Path

import numpy as np
from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, TOUCHES, Magic
from atlas.generation.copperhead.catalogues.ecosystems.magic import touches
from atlas.generation.copperhead.catalogues.ecosystems.parts import DOMINANTS
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.processes.ecosystems.soil import Ground, growth, settle
from atlas.generation.ecosystem_layers import COVER_COLOURS as COVER

from .ecosystem_gallery import rgb
from .glacier_gallery import AMBER
from .ice import CYAN, WHITE
from .river_gallery import save, sheet

# One familiar landscape stands for each kind of growth, on ground that suits it.
STANDS_FOR = {
    "trees": ("broadleaf forest", {}),
    "grass": ("steppe", {}),
    "shrubs": ("scrub", {}),
    "moss": ("tundra", {}),
    "reeds": ("reed marsh", {"wet": 0.5, "seep_m": 0.8, "debris_m": 0.1, "slope": 0.0004}),
    "fungi": ("mushroom forest", {"wet": 0.2, "debris_m": 0.15, "seep_m": 0.4}),
    "desert": ("sand sea", {"sand": 0.8}),
}
LOAM = {
    "contrast": 0.3, "seep_m": 0.0, "deep": 0.0, "wet": 0.0, "mantle_m": 1.2, "sand": 0.35,
    "bases": 0.55, "salt": 0.0, "slope": 0.004, "porous": 0.3, "debris_m": 0.0,
}
GLOW = {
    "fire": "#ff6a2b", "aurora": "#7df3f0", "pressure": "#9fb4f5", "salt": "#fff4df",
    "greenwood": "#4be37c", "hallowed": "#ffd45a",
}
WARMTH, RAIN = np.linspace(-34, 30, 56), np.geomspace(0.06, 3.2, 44)[::-1]
LIVES = 0.2


@dataclass(frozen=True)
class Variant:
    """One kind of growth with one magic in it, on its own ground under every climate."""

    lead: str
    magic: Magic

    @cached_property
    def rows(self) -> np.ndarray:
        plain = STANDS_FOR[self.lead][0]
        return np.array([i for i, m in enumerate(EVERY.members)
                         if m.plain == plain and m.magic == self.magic], dtype=np.int64)

    @cached_property
    def judged(self):
        t, p = (v.ravel() for v in np.meshgrid(WARMTH, RAIN))
        air = {"summer_c": t + 8, "winter_c": t - 8, "rain_m": p,
               "demand_m": np.maximum(0.2, 0.5 + 0.033 * t)}
        known = {**LOAM, **air, **STANDS_FOR[self.lead][1]}
        g = Ground(**{k: np.broadcast_to(np.asarray(v, float), t.shape) for k, v in known.items()})
        traits = EVERY.some(self.rows).traits
        soil = settle(g, traits)
        return growth(g, traits, soil, soil.unmet), soil

    @property
    def fit(self) -> Field:
        return self.judged[0].max(axis=0)

    def under(self, cell: int) -> tuple[int, float, float]:
        """The best version in one climate, its dead matter and its fertility."""
        fits, soil = self.judged
        best = int(fits[:, cell].argmax())
        dead, rich = (np.broadcast_to(v, fits.shape)[best, cell] for v in (soil.organic_m, soil.fertility))
        return int(self.rows[best]), float(dead), float(rich)


def mixed(a: str, b, share: float) -> np.ndarray:
    return (1 - share) * rgb(a) + share * np.asarray(b)


def tint(magic: Magic) -> np.ndarray:
    return np.mean([rgb(GLOW[m]) for m in magic], axis=0) if magic else rgb("#c9c4b8")


def stalk(ax, lead: str, x: float, tall: float, colour, bark, lean, bare: bool):
    """One plant. Growth that never rots stands bare."""
    if lead in ("trees", "fungi"):
        ax.plot([x, x], [0, tall], color=bark, lw=2.2, zorder=4)
    if lead == "trees" and bare:
        for side, up in ((-1, 0.55), (1, 0.7), (-1, 0.85), (1, 0.95)):
            ax.plot([x, x + 0.35 * side], [tall * up, tall * (up + 0.22)], color=bark, lw=1.3, zorder=4)
    elif lead == "trees":
        for dx, dz, r in ((-0.22, 0.85, 85), (0.24, 0.92, 90), (0, 1.12, 125)):
            ax.scatter(x + dx, tall * dz, s=r * (0.5 + tall / 2.2), color=[colour], zorder=5, lw=0)
    elif lead == "fungi":
        t = np.linspace(-1, 1, 25)
        ax.fill(x + 0.5 * t, tall + 0.34 * tall * np.sqrt(1 - t**2), color=colour, zorder=5, lw=0)
    elif lead == "shrubs":
        ax.scatter([x - 0.13, x + 0.15, x], tall * np.array([0.35, 0.3, 0.75]), s=55, color=[colour], zorder=5, lw=0)
    elif lead == "moss":
        ax.scatter(x + 0.3 * lean[:4], np.full(4, 0.05), s=60, marker="o", color=[colour], zorder=5, lw=0)
    elif lead in ("grass", "reeds"):
        for v in lean:
            ax.plot([x + 0.18 * v, x + (0.34 if lead == "grass" else 0.2) * v], [0, tall * (0.8 + 0.2 * abs(v))],
                    color=colour, lw=1.3, zorder=5)
            if lead == "reeds":
                ax.plot(x + 0.2 * v, tall * (0.8 + 0.2 * abs(v)), "|", color=bark, ms=7, mew=2, zorder=6)


def marks(ax, magic: Magic, draws):
    """What the magic itself shows among the growth."""
    spots = 6 * draws[:, 0]
    if "fire" in magic:
        ax.scatter(spots, 0.12 + 0.7 * draws[:, 1], s=9, color=GLOW["fire"], zorder=7, lw=0)
        ax.fill_between([0, 6], -1.0, -0.82, color=GLOW["fire"], alpha=0.75, zorder=3, lw=0)
    if "aurora" in magic:
        for x, tall in zip(spots, 0.25 + 0.5 * draws[:, 1], strict=True):
            ax.fill([x - 0.07, x, x + 0.07], [0, tall, 0], color=GLOW["aurora"], alpha=0.85, zorder=6, lw=0)
    if "pressure" in magic:
        for y, a in ((0.28, 0.5), (0.52, 0.32), (0.78, 0.18)):
            ax.fill_between(np.linspace(0, 6, 60), y - 0.09, y + 0.11 + 0.07 * np.sin(np.linspace(0, 9, 60) + 7 * y),
                            color=GLOW["pressure"], alpha=a, zorder=7, lw=0)
    if "salt" in magic:
        ax.fill_between([0, 6], -0.05, 0.05, color=GLOW["salt"], zorder=5, lw=0)
    if "greenwood" in magic:
        x = np.linspace(0, 6, 160)
        for deep, turn in ((0.3, 0.0), (0.5, 2.0), (0.68, 4.0)):
            ax.plot(x, -deep + 0.09 * np.sin(2.3 * x + turn) + 0.04 * np.sin(6.1 * x + 3 * turn),
                    color=GLOW["greenwood"], lw=1.5, zorder=4)
    if "hallowed" in magic:
        ax.fill_between([0, 6], 0, 2.1, color=GLOW["hallowed"], alpha=0.13, zorder=1, lw=0)


def scene(ax, v: Variant, row: int, dead: float, seed: int):
    made = EVERY.members[row]
    t = made.traits
    draws = keyed(key(identity(seed, f"{v.lead}/{'+'.join(v.magic)}"), "scene"), "plants", list(range(84))).reshape(14, 6)
    cover = COVER[made.plain]
    ax.set_facecolor("#152938")
    ax.fill_between([0, 6], -1.0, 0, color="#a9794c", zorder=2, lw=0)
    ax.fill_between([0, 6], -min(1.4 * dead, 0.95), 0, color="#2c1f19", zorder=2, lw=0)
    if v.lead == "desert":
        x = np.linspace(0, 6, 90)
        ax.fill_between(x, 0, 0.32 + 0.24 * np.sin(1.5 * x + 1) + 0.05 * np.sin(4 * x),
                        color=mixed(cover, tint(v.magic), 0.35 if v.magic else 0), zorder=4, lw=0)
    # Heights are drawn alike for each kind of growth, so that only a magic changes them.
    usual = {"trees": 1.05, "grass": 0.75, "shrubs": 0.5, "moss": 0.1, "reeds": 0.95, "fungi": 0.85}.get(v.lead, 0)
    plain = EVERY.members[Variant(v.lead, ()).rows[0]].traits
    tall = usual * (t.stature / plain.stature)
    for i, d in enumerate(draws[: 14 if v.lead == "moss" else 8]):
        colour = mixed(cover, tint(v.magic), 0.42 if v.magic else 0)
        stalk(ax, v.lead, 0.4 + 5.3 * (i + 0.6 * d[0]) / (13.6 if v.lead == "moss" else 7.6),
              tall * (0.8 + 0.4 * d[1]), colour, "#d9cdb8" if "salt" in v.magic else "#5a4230", 2 * d - 1,
              "salt" in v.magic)
    marks(ax, v.magic, draws)
    ax.set_xlim(0, 6)
    ax.set_ylim(-1.0, 2.1)
    ax.set_xticks([])
    ax.set_yticks([])


def range_chart(ax, v: Variant):
    """Where it can live among all climates, over what the plain growth could hold."""
    plain, now = (f.fit.reshape(len(RAIN), -1) > LIVES for f in (Variant(v.lead, ()), v))
    image = np.full((*plain.shape, 3), rgb("#1c3444"))
    image[plain] = rgb("#66747c")
    image[now] = tint(v.magic)
    image[now & ~plain & (np.indices(plain.shape).sum(axis=0) % 5 == 0)] *= 0.72
    ax.imshow(image, aspect="auto", interpolation="nearest")
    ax.set_xticks([])
    ax.set_yticks([])


def draw(path: Path, seed: int, title: str, magics: list[Magic]):
    leads = list(DOMINANTS)
    width, height = 25.0, 2.15 + 1.95 * len(magics)
    fig = sheet(title, "Left: how it stands and the dead matter under it   /   Right: the climates it can live in, cold to hot and dry to wet   /"
                "   Grey is what the plain growth holds and this cannot   /   Striped is new ground   /   Soil is how rich it is, dust what a desert gives the wind", seed, height, width)
    left, step = 2.75, (width - 2.75 - 0.4) / len(leads)
    for i, lead in enumerate(leads):
        fig.text((left + i * step) / width, 1 - 1.28 / height, lead.capitalize(), color=AMBER, fontsize=14, weight="bold")
    for j, magic in enumerate(magics):
        top = height - 1.5 - 1.95 * j
        changes = touches(magic)
        name = " + ".join(m.capitalize() for m in magic) or "No magic"
        fig.text(0.4 / width, (top - 0.22) / height, name, color=WHITE, fontsize=13, weight="bold")
        words, line = (changes[-1].part.about if changes else "What grows on its own.").split(), ""
        lines = []
        for w in words:
            if len(line) + len(w) > 29:
                lines, line = [*lines, line], ""
            line = f"{line} {w}".strip()
        fig.text(0.4 / width, (top - 0.36) / height, "\n".join([*lines, line]), color=CYAN, fontsize=9.3, va="top", linespacing=1.35)
        for i, lead in enumerate(leads):
            x = left + i * step
            v = Variant(lead, magic)
            if not v.rows.size:
                fig.text((x + 0.45 * step) / width, (top - 0.75) / height, "no way in", color="#6d7f8a", fontsize=10, ha="center")
                continue
            both = np.minimum(Variant(lead, ()).fit, v.fit)
            cell = int((both if both.max() > LIVES else v.fit).argmax())
            row, dead, rich = v.under(cell)
            a = fig.add_axes([x / width, (top - 1.35) / height, 0.62 * step / width, 1.35 / height])
            scene(a, v, row, dead, seed)
            b = fig.add_axes([(x + 0.645 * step) / width, (top - 1.35) / height, 0.30 * step / width, 1.35 / height])
            range_chart(b, v)
            fig.text(x / width, (top - 1.52) / height, EVERY.members[row].name, color=WHITE, fontsize=9.6)
            fig.text((x + 0.945 * step) / width, (top - 1.52) / height, f"dust {EVERY.members[row].traits.drift:.2f}" if lead == "desert" else f"soil {rich:.2f}", color=CYAN, fontsize=8.6, ha="right")
    save(fig, path)


def render(out: Path, seed: int) -> list[Path]:
    single = [m for m in TOUCHES if len(m) == 1]
    paths = [out / f"magic_growth_s{seed}.png", out / f"magic_meetings_s{seed}.png"]
    draw(paths[0], seed, "Every magic in every kind of growth", [(), *single])
    draw(paths[1], seed, "Where two magics meet", [m for m in TOUCHES if len(m) == 2])
    return paths
