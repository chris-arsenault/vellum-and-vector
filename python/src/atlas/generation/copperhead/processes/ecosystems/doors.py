"""Growth from far away that takes hold where Veil has torn the world open."""

from collections.abc import Iterator
from dataclasses import dataclass

import numpy as np
from scipy.special import ndtr

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask, key
from atlas.generation.copperhead.catalogues.ecosystems import ALL, EVERY
from atlas.generation.copperhead.catalogues.magic.veil import Opening
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.country import Country, ramp
from atlas.generation.copperhead.products.ecosystems import Stranger, Weather

from .margins import Presence
from .reach import LIVES
from .soil import Ground, growth, settle

# How far the air of the other side reaches round a tear.
BREATH_M = 45_000.0
# Patches in which the growth of the other side holds.
PATCHES_M = 25_000.0


@dataclass(frozen=True)
class Doors:
    """Tears on one map, and what each lets through."""

    country: Country
    ground: Ground
    member: Indices
    openings: tuple[Opening, ...]
    known: tuple[Stranger, ...] = ()

    def around(self, point: XY) -> Field:
        """Metres from a point to every cell, the short way round the world."""
        x, y = self.country.points
        across = np.abs(x - point[0])
        if self.country.wraps:
            across = np.minimum(across, self.country.chart.width - across)
        return np.hypot(across, y - point[1])

    def beyond(self, opening: Opening, presence: Presence) -> Indices:
        """Cells on the other side. A tear with no partner opens on one of the world's places."""
        mouths = {o.id: o.point for o in self.openings}
        if opening.partner is not None and opening.partner in mouths:
            return np.flatnonzero(self.around(mouths[opening.partner]) < BREATH_M)
        away = self.around(opening.point) > 2 * BREATH_M
        held = [np.flatnonzero((presence.owner == i) & away) for i in range(len(presence.places))]
        held = [cells for cells in held if cells.size]
        if not held:
            return np.zeros(0, dtype=np.int64)
        return held[Stream(key(opening.id, "the other side")).integers(0, len(held))]

    def strangers(self, presence: Presence) -> Iterator[Stranger]:
        """A finer map keeps what its parent saw come through, and looks through new tears."""
        known = {s.id: s for s in self.known}
        for opening in self.openings:
            if opening.id in known:
                yield known[opening.id]
                continue
            cells = self.beyond(opening, presence)
            # Bare ground beyond a tear sends nothing through it.
            rows = self.member[cells]
            rows = rows[rows != ALL.size - 1]
            if not rows.size:
                continue
            air = Weather._make(
                float(np.median(getattr(self.ground, name)[cells])) for name in Weather._fields
            )
            yield Stranger(opening.id, opening.point, int(np.bincount(rows).argmax()), air)

    def through(self, strangers: tuple[Stranger, ...]) -> tuple[Ground, Indices, Mask]:
        """The ground under the air of the other side, and what holds it."""
        g, member = self.ground, self.member.copy()
        strange = np.zeros(member.size, dtype=bool)
        if not strangers:
            return g, member, strange
        odds = np.maximum(ndtr(self.country.pattern("tear outliers", PATCHES_M)), LIVES)
        for s in strangers:
            felt = 1 - ramp(self.around(s.point) / BREATH_M)
            blown = {
                name: value + felt * (there - value)
                for name, there in s.weather._asdict().items()
                for value in (getattr(g, name),)
            }
            there = g._replace(**blown)
            t = EVERY.some(np.array([s.member])).traits
            soil = settle(there, t)
            lives = growth(there, t, soil, soil.unmet)[0]
            held = (lives > LIVES) & (felt > odds)
            member[held], strange[held] = s.member, True
            g = Ground._make(np.where(held, a, b) for a, b in zip(there, g, strict=True))
        return g, member, strange
