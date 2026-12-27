"""Shared physical travel network for world siting, hinterland competition and trade routing.

Uses the exact physical ground of `civilization.Survey` (climb, ecosystems, roughness, ice, thirst,
hazards, navigable river barges, lakes, sea sailing and Veil doors) at full resolution for exact
hinterland catchments and at a dynamically coarsened stride for fast pairwise trade routing.
"""

from dataclasses import dataclass, replace
from functools import cached_property
from math import sqrt

import numpy as np

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.civilization import (
    DOOR_M,
    EMBARK_M,
    Journeys,
    Network,
    Sources,
    Survey,
    cells_of,
    easiest,
)

# Target node count for fast pairwise Dijkstra routing (keeps world stride ~2-3, tests stride 1).
TARGET_PAIRWISE_NODES = 42_000
# Busiest land trade corridors wear in and ease travel up to this share between equilibrium rounds.
MAX_WAY_EASE = 0.45
MIN_PATH_CELLS = 2
HALF = 0.5


@dataclass(frozen=True)
class CoarseView:
    """Coarsened projection of the shared physical travel network for fast pairwise routing."""

    stride: int
    grid: Grid
    wraps: bool
    going: Field
    afloat: Mask
    boats: Field
    shortcuts: tuple[tuple[int, int, float], ...]

    @property
    def shape(self) -> tuple[int, int]:
        return self.going.shape

    def cell_of(self, point: XY, period: float | None) -> int:
        cells, _ = cells_of(
            self.grid,
            np.array([point[0]], dtype=np.float64),
            np.array([point[1]], dtype=np.float64),
            period,
        )
        raw = int(cells.item(0))
        if raw >= 0:
            return raw
        col = int(
            np.clip(
                round((point[0] - float(self.grid.x[0])) / self.grid.step), 0, self.shape[1] - 1
            )
        )
        row = int(
            np.clip(
                round((point[1] - float(self.grid.y[0])) / self.grid.step), 0, self.shape[0] - 1
            )
        )
        return row * self.shape[1] + col

    def network(self, traffic: Field | None = None) -> Network:
        """Build the pairwise travel graph, optionally eased where prior rounds wore in land ways."""
        going = self.going
        if traffic is not None:
            used = traffic[traffic > 0.0]
            if used.size > 0:
                usual = float(np.median(used))
                worn = np.where(self.afloat, 0.0, traffic / (traffic + max(usual, 1e-9)))
                going = going * (1.0 - MAX_WAY_EASE * worn)
        return Network(
            self.grid,
            self.wraps,
            going,
            {"shore": (self.afloat.astype(np.int64), EMBARK_M)},
            self.shortcuts,
        )

    def transfer_cells(self, path: Indices) -> Indices:
        """Land cells along a path where goods transfer between open water/barge and overland."""
        if path.size < MIN_PATH_CELLS:
            return np.zeros(0, dtype=np.int64)
        afloat = self.afloat.ravel()[path]
        shore_flip = np.flatnonzero(afloat[:-1] != afloat[1:])
        quays = path[np.where(afloat[shore_flip], shore_flip + 1, shore_flip)]
        if not np.any(self.boats > 0.0):
            return quays
        river = (self.boats.ravel()[path] > 0.0) & ~afloat
        river_flip = np.flatnonzero(river[:-1] != river[1:])
        if river_flip.size == 0:
            return quays
        landings = path[np.where(river[river_flip], river_flip, river_flip + 1)]
        return np.unique(np.concatenate([quays, landings]))


@dataclass(frozen=True)
class TravelWays:
    """One shared physical travel network serving both full-res catchments and pairwise trade."""

    survey: Survey

    @property
    def full(self) -> Network:
        return self.survey.network

    @property
    def period(self) -> float | None:
        return self.survey.period

    def full_cell(self, point: XY) -> int:
        cells, _ = cells_of(
            self.survey.grid,
            np.array([point[0]], dtype=np.float64),
            np.array([point[1]], dtype=np.float64),
            self.period,
        )
        raw = int(cells.item(0))
        if raw >= 0:
            return raw
        r, c = self.survey.ground.cell_of(point)
        return r * self.survey.shape[1] + c

    def journeys(self, sources: Sources) -> Journeys:
        """Exact full-resolution travel catchments over terrain, rivers, lakes, seas and Veil."""
        return self.full.journeys(sources)

    @cached_property
    def coarse(self) -> CoarseView:
        """Dynamically strided view preserving narrow valleys, rivers, passes, lakes and Veil."""
        rows, cols = self.survey.shape
        stride = max(1, round(sqrt(max(1.0, (rows * cols) / TARGET_PAIRWISE_NODES))))
        boats = (
            self.survey.boats
            if self.survey.boats is not None
            else np.zeros(self.survey.shape, dtype=np.float64)
        )
        if stride == 1:
            return CoarseView(
                stride=1,
                grid=self.survey.grid,
                wraps=self.survey.wraps,
                going=self.survey.going,
                afloat=self.survey.afloat,
                boats=boats,
                shortcuts=self.survey.network.shortcuts,
            )

        c_rows, c_cols = rows // stride, cols // stride
        half = (stride - 1) * HALF * self.survey.grid.step
        grid = Grid(
            self.survey.grid.x[::stride][:c_cols] + half,
            self.survey.grid.y[::stride][:c_rows] + half,
            self.survey.grid.step * stride,
        )
        # Use lower-quartile going so narrow passes and river valleys remain open across blocks.
        going_c = easiest(self.survey.going, stride, lambda b: np.quantile(b, 0.20, axis=2))
        water_frac = easiest(
            self.survey.afloat.astype(np.float64), stride, lambda b: b.mean(axis=2)
        )
        afloat_c = np.asarray(water_frac >= HALF, dtype=bool)
        boats_c = easiest(boats, stride, lambda b: b.max(axis=2))
        wraps = self.survey.wraps and (cols % stride == 0)

        shortcuts: list[tuple[int, int, float]] = []
        stub = CoarseView(stride, grid, wraps, going_c, afloat_c, boats_c, ())
        for v in self.survey.ground.veil_links:
            if self.survey.covers(v.entry) and self.survey.covers(v.exit):
                a = stub.cell_of(v.entry, self.period)
                b = stub.cell_of(v.exit, self.period)
                if a != b:
                    shortcuts.append((a, b, DOOR_M))

        return CoarseView(
            stride=stride,
            grid=grid,
            wraps=wraps,
            going=going_c,
            afloat=afloat_c,
            boats=boats_c,
            shortcuts=tuple(shortcuts),
        )

    def path_between(self, predecessors: np.ndarray, end_cell: int) -> Indices:
        """Trace a Dijkstra predecessor row back to its source cell."""
        steps = [end_cell]
        cur = end_cell
        while (prev := int(predecessors[cur])) >= 0:
            steps.append(prev)
            cur = prev
        return np.array(steps, dtype=np.int64)


def without_roads_or_borders(survey: Survey) -> Survey:
    """Ensure the physical survey reflects pure terrain, rivers, lakes, seas and Veil doors."""
    return replace(survey, parent=None)
