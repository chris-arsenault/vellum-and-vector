"""Wind-driven basin circulation and upstream heat transport in degrees of arc."""

from dataclasses import dataclass

import numpy as np
from scipy.sparse import coo_matrix
from scipy.sparse.linalg import spsolve

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.products.climate import FREEZING_C, CurrentControls, Drift, Flow

from .planetary import PlanetaryGrid, gradient, smooth, unit

BOUNDARY_DEGREES = 3.0
WIND_DRIFT = 0.2
HEAT_REACH_DEGREES = 25.0
MIXING_DEGREES = 2.0
EPSILON = 1e-6


def equilibrium(planet: Planet, latitude: Field) -> Field:
    """The sea follows the planet's warmth and its latitude contrast, less sharply than the air."""
    return np.maximum(
        FREEZING_C, 0.42 * planet.sea_level_air(0.0) + 0.58 * planet.sea_level_air(latitude)
    )


@dataclass(frozen=True)
class Basin:
    world: PlanetaryGrid
    wind: Flow
    wraps: bool

    def circulation(self, controls: CurrentControls) -> Drift:
        """Solve V2's wind curl balance directly with zero streamfunction on land."""
        d = self.world
        half = d.grid.step / 2
        lat = d.latitudes()
        degree = d.chart.width / 360 if self.wraps else d.degrees(1)
        ax = np.maximum(1e-6, d.grid.step / degree * np.cos(np.radians(lat)))
        ay = np.maximum(1e-6, d.latitudes(half) - d.latitudes(-half))
        tx, ty = self.wind.east, self.wind.north
        curl = gradient(ty, wraps=self.wraps)[0] / ax - gradient(tx, wraps=self.wraps)[1] / ay
        beta = (-1 if controls.reverse_rotation else 1) * np.cos(np.radians(lat))
        friction = np.maximum(BOUNDARY_DEGREES, 0.55 * np.abs(beta) * ax)
        east = friction / ax**2 + beta / (2 * ax)
        west = friction / ax**2 - beta / (2 * ax)
        psi = self.solve(curl, east, west, friction / ay**2)
        dx, dy = gradient(psi, wraps=self.wraps)
        u, v = -dy / ay, dx / ax
        sea = d.coast <= 0
        typical = np.hypot(u[sea], v[sea]).mean() if sea.any() else 0.0
        scale = max(float(typical), np.finfo(float).tiny)
        return Drift(
            np.where(sea, controls.vigor * u / scale, 0.0),
            np.where(sea, controls.vigor * v / scale, 0.0),
        )

    def drift(self, base: Drift, controls: CurrentControls) -> Drift:
        """Replace wind drift on every refinement while keeping the basin gyre."""
        lat = self.world.latitudes()
        tx, ty = self.wind.east, self.wind.north
        sea = self.world.coast <= 0
        turn = -np.sign(lat) * np.pi / 4
        drag_x = tx * np.cos(turn) - ty * np.sin(turn)
        drag_y = tx * np.sin(turn) + ty * np.cos(turn)
        return Drift(
            np.where(sea, base.east + controls.vigor * WIND_DRIFT * drag_x, 0.0),
            np.where(sea, base.north + controls.vigor * WIND_DRIFT * drag_y, 0.0),
        )

    def solve(self, curl: Field, east: Field, west: Field, north: Field) -> Field:
        wet = self.world.coast <= 0
        psi = np.zeros_like(curl)
        y, x = np.nonzero(wet)
        if not len(y):
            return psi
        indices = np.full(wet.shape, -1)
        row = np.arange(len(y))
        indices[wet] = row
        rows, cols = [row], [row]
        data = [(east + west + 2 * north)[y, 0]]
        for dx, dy, term in ((1, 0, east), (-1, 0, west), (0, 1, north), (0, -1, north)):
            i, j = y + dy, x + dx
            if self.wraps:
                j = np.remainder(j, len(self.world.grid.x))
            valid = (
                (i >= 0) & (i < len(self.world.grid.y)) & (j >= 0) & (j < len(self.world.grid.x))
            )
            col = indices[i[valid], j[valid]]
            keep = col >= 0
            rows.append(row[valid][keep])
            cols.append(col[keep])
            data.append(-term[y[valid][keep], 0])
        matrix = coo_matrix(
            (np.concatenate(data), (np.concatenate(rows), np.concatenate(cols))),
            shape=(len(y), len(y)),
        )
        psi[wet] = spsolve(matrix.tocsc(), -curl[wet])
        return psi

    def rising(self) -> Field:
        d = self.world
        reach = max(d.degrees(2), d.grid.step)
        nx, ny = unit(*gradient(-d.coast, wraps=self.wraps))
        lat = d.latitudes()
        away = np.sign(lat) * (self.wind.north * nx - self.wind.east * ny)
        coastal = smooth(away / 0.6) * np.exp(np.minimum(0, d.coast) / reach)
        trades = smooth(1 - np.abs(lat) / 4) * smooth(-self.wind.east / 0.6)
        return np.where(d.coast <= 0, np.minimum(1, coastal + 0.7 * trades), 0.0)

    def carried(self, flow: Drift) -> Field:
        """Mix only wet samples. Keep the last water temperature beyond a stopped trace."""
        d = self.world
        sea = (d.coast <= 0).astype(float)
        here = equilibrium(d.chart.planet, d.latitudes()) + np.zeros_like(sea)
        along = self.advect(flow, here)
        heat = d.blur(along * sea, MIXING_DEGREES)
        weight = d.blur(sea, MIXING_DEGREES)
        return np.divide(heat, weight, out=here.copy(), where=weight > EPSILON)

    def advect(self, flow: Drift, here: Field) -> Field:
        d = self.world
        grid = d.grid
        step = grid.step * 0.5
        reach = d.degrees(HEAT_REACH_DEGREES) * np.minimum(2, flow.speed)
        active = (d.coast <= 0) & (reach >= step)
        x, y = grid.points()
        last = here.copy()
        total, weight, distance = (np.zeros_like(here) for _ in range(3))
        a, b, c, e = grid.centres
        a, b, c, e = a - step, b - step, c + step, e + step
        while active.any():
            px, py = x[active], y[active]

            last[active] = grid.linear(here, px, py, wraps=self.wraps)
            w = np.exp(-distance[active] / reach[active]) * step
            weight[active] += w
            total[active] += w * last[active]
            u, v = (
                grid.linear(flow.east, px, py, wraps=self.wraps),
                grid.linear(flow.north, px, py, wraps=self.wraps),
            )
            speed = np.hypot(u, v)
            dx, dy = unit(u, v)
            px, py = px - step * dx, py - step * dy
            if self.wraps:
                px = a + (px - a) % (c - a)
            valid = (
                (speed > EPSILON)
                & (px >= a)
                & (px <= c)
                & (py >= b)
                & (py <= e)
                & (grid.linear(d.coast, px, py, wraps=self.wraps) <= 0)
            )
            x[active], y[active] = px, py
            distance[active] += step * valid
            active[active] = valid
            active &= distance < 3 * reach
        tail = np.exp(-distance / np.maximum(reach, step)) * reach
        return np.divide(total + tail * last, weight + tail, out=here.copy(), where=weight > 0)
