"""Build signed coastal ground using the same banks and reaches that shaped the map."""

from dataclasses import dataclass, replace
from math import cos, sin
from math import pow as power

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues import island_bank, island_relief
from atlas.generation.copperhead.grid import Grid, smoothstep
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.terrain import Edit, Surface, Window

MIN_WINDOW_CELLS = 2


@dataclass(frozen=True)
class Coast:
    surface: Surface
    distance: Field
    coverage: Field

    def distance_on(self, grid: Grid, *, wraps: bool) -> Field:
        return self.surface.grid.linear(self.distance, *grid.points(), wraps=wraps)

    def retention(self, parent: "Coast", *, wraps: bool) -> Field:
        """How far to keep the parent's grade, falling to nothing at a new waterline."""
        old = parent.distance_on(self.surface.grid, wraps=wraps)
        return smoothstep(0.0, np.maximum(parent.surface.step, np.abs(old)), np.abs(self.distance))

    def inheriting(self, parent: "Coast", *, wraps: bool) -> "Coast":
        # A newly resolved island can put a beach in a formerly deep cell.
        # Restore the inherited grade as the old offshore distance is reached.
        weight = self.retention(parent, wraps=wraps)
        surface = parent.surface.refine(self.surface, self.distance, wraps=wraps, weight=weight)
        return replace(self, surface=surface)

    def blend_substrate(self, target: Field) -> Surface:
        """Coastal banks and reaches retain their own relief at the interface."""
        edit = Window(self.surface.grid).edit("blend", target, 1.0 - self.coverage)
        return self.surface.apply([edit])


def ground(land: Continents, grid: Grid, wavelength: float) -> Coast:
    x, y = grid.points()
    distance = land.distance(np.column_stack((x.ravel(), y.ravel()))).reshape(x.shape)
    # A land-only or sea-only domain can have no shoreline at any scale.
    distance = np.clip(distance, -wavelength, wavelength)
    level = 100.0 * smoothstep(0.0, 0.02 * wavelength, distance) - 200.0 * smoothstep(
        0.0, 0.08 * wavelength, -distance
    )
    surface = Surface(grid, level)
    edits: list[Edit] = []
    coverage = np.zeros_like(distance)

    def apply(window: Window, z: Field, weight: Field) -> None:
        accepted = window.read(distance)
        w = np.where(accepted * z > 0, weight, 0.0)
        edits.append(window.edit("blend", z, w))
        seen = window.read(coverage)
        np.maximum(seen, w, out=seen)

    offsets = (0.0, land.scale.width, -land.scale.width) if land.scale.cylindrical else (0.0,)
    for mass in land.land:
        for reach in mass.margins:
            span = reach.span
            c, s = cos(reach.bearing), sin(reach.bearing)
            for shift in offsets:
                a, b = reach.centre
                a += shift
                win = surface.window((a, b, a, b), 0.48 * span)
                if win is None or min(len(win.grid.x), len(win.grid.y)) < MIN_WINDOW_CELLS:
                    continue
                xx, yy = win.grid.points()
                dx, dy = (xx - a) / span, (yy - b) / span
                u, v = dx * c + dy * s, dy * c - dx * s
                shore = reach.model.sample(reach.terrain, u, v, grid.step / span)
                h, _ = shore.relief()
                apply(win, h * power(span, 0.58), smoothstep(0.48, 0.32, np.hypot(u, v)))

    # A group shares one bank and its submerged apron even if only one member is visible.
    seen: set[int] = set()
    for island in land.islands.resolved:
        site = island.domain.site
        if site is None or site.seed in seen:
            continue
        seen.add(site.seed)
        unit = site.unit_m
        nx, ny, *_ = site.nodes[site.member]
        for shift in offsets:
            ox, oy = island.centre.x + shift - unit * nx, island.centre.y - unit * ny
            bounds = (
                ox + unit * min(a - 1.85 * r for a, _, r, *_ in site.nodes),
                oy + unit * min(b - 1.85 * r for _, b, r, *_ in site.nodes),
                ox + unit * max(a + 1.85 * r for a, _, r, *_ in site.nodes),
                oy + unit * max(b + 1.85 * r for _, b, r, *_ in site.nodes),
            )
            win = surface.window(bounds, grid.step)
            if win is None or min(len(win.grid.x), len(win.grid.y)) < MIN_WINDOW_CELLS:
                continue
            local = Grid((win.grid.x - ox) / unit, (win.grid.y - oy) / unit, grid.step / unit)
            bank = island_bank.develop(site.style, list(site.nodes), local, site.seed)
            z = island_relief.relief(bank).heights
            apply(win, z * power(unit, 0.58), bank.potential)
    return Coast(surface.apply(edits), distance, coverage)
