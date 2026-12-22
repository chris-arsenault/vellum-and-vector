"""Decide which ecosystem holds each cell.

An ecosystem lasts where no rival can get a foothold on the soil it keeps and
outgrow it. Where several last, they spread from the ground only they can hold.
"""

from collections.abc import Mapping
from dataclasses import dataclass
from types import MappingProxyType

import atlas_native
import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices, Mask, buffer, unpack
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, Assembly, Magic
from atlas.generation.copperhead.country import Country, ramp
from atlas.generation.copperhead.grid import components

from .soil import Ground, Soil, growth, kept, settle, sky, thirst

# A rival needs this much of its best growth to gain a foothold on held ground.
FOOTHOLD = 0.15
# Standing growth keeps its ground against a rival this much stronger.
TENURE = 1.18
# Litter that drifts into standing water from the country around it.
DRIFT_M = 0.12
NO_MAGIC: Mapping[Magic, Field] = MappingProxyType({})
# Cells judged at a time, so each batch stays in the processor's cache.
BLOCK = 4096


def blocks(count: int) -> list[slice]:
    return [slice(k, min(k + BLOCK, count)) for k in range(0, max(count, 1), BLOCK)]


def untouched(g: Ground, a: Assembly) -> Soil:
    """Ground nothing has held yet, under a sky no growth has changed."""
    bare = settle(g, a.some(np.array([a.size - 1])).traits)
    debris = np.maximum(bare.organic_m, np.maximum(g.debris_m, DRIFT_M * bare.wet))
    return bare._replace(organic_m=debris)


@dataclass(frozen=True)
class Challenge:
    """Rivals that could take ground from one holder."""

    holder: int
    rivals: Indices
    cells: Indices
    enters: Mask


@dataclass(frozen=True)
class Trial:
    """One batch of cells, with every ecosystem judged on the soil it would keep."""

    ground: Ground
    assembly: Assembly
    soil: Soil
    store: Field
    strength: Field
    viable: Mask

    @classmethod
    def on(cls, g: Ground, a: Assembly, favour: Field) -> "Trial":
        t = a.traits
        soil = settle(g, t)
        own = growth(g, t, soil, soil.unmet)
        strength = t.stature * own * favour
        strength[-1] = t.stature[-1]
        return cls(g, a, soil, kept(g, t), strength, own > FOOTHOLD)

    def begins(self) -> Mask:
        """Whether each could start on ground that nothing holds."""
        g, t = self.ground, self.assembly.traits
        unmet = thirst(g, t.use, self.store, g.rain_m)
        return self.viable & (growth(g, t, untouched(g, self.assembly), unmet) > FOOTHOLD)

    def challenge(self, holder: int) -> Challenge | None:
        cells = np.flatnonzero(self.viable[holder])
        stronger = self.strength[:, cells] > TENURE * self.strength[holder, cells]
        rows = np.flatnonzero(stronger.any(axis=1))
        if not rows.size:
            return None
        shade = self.assembly.traits.shade[holder]
        some, here = self.assembly.some(rows).traits, self.ground.at(cells)
        # A rival drinks from the holder's sky until it has the ground.
        store = self.store[np.ix_(rows, cells)]
        unmet = thirst(here, some.use, store, here.rain_m * sky(shade))
        entry = growth(here, some, self.soil.row(holder, cells), unmet)
        entry = np.minimum(entry, 1 - ramp((shade - some.dark) / 0.3))
        return Challenge(holder, rows, cells, (entry > FOOTHOLD) & stronger[rows])

    def decide(self) -> tuple[Mask, Mask]:
        """What can begin here, alone or in another's wake, and what lasts."""
        starts, lasts = self.begins(), self.viable.copy()
        found = [self.challenge(i) for i in np.flatnonzero(self.viable.any(axis=1)).tolist()]
        challenges = [c for c in found if c is not None]
        for c in challenges:
            lasts[c.holder, c.cells] = ~c.enters.any(axis=0)
        count = -1
        while count != (count := int(starts.sum())):
            for c in challenges:
                starts[np.ix_(c.rivals, c.cells)] |= c.enters & starts[c.holder, c.cells]
        return starts & self.viable, lasts


@dataclass(frozen=True)
class Stands:
    """The best version of each named landscape. Undergrowth never competes with its own stand."""

    # Rows are landscapes and columns are cells. A member is a row of the assembly.
    member: Indices
    strength: Field
    starts: Mask
    lasts: Mask

    @classmethod
    def judge(cls, g: Ground, a: Assembly, favour: Field) -> "Stands":
        """No cell affects another here, so batches are judged in turn."""
        made = [cls.batch(Trial.on(g.at(b), a, favour[:, b])) for b in blocks(g.rain_m.size)]
        return cls(
            np.concatenate([s.member for s in made], axis=1),
            np.concatenate([s.strength for s in made], axis=1),
            np.concatenate([s.starts for s in made], axis=1),
            np.concatenate([s.lasts for s in made], axis=1),
        )

    @classmethod
    def batch(cls, trial: Trial) -> "Stands":
        starts, lasts = trial.decide()
        rows = trial.assembly.rows
        # A version that lasts always comes before a stronger one that does not.
        rank = trial.strength * np.where(lasts, 1.0, 1e-3)
        member = np.stack([r[rank[r].argmax(axis=0)] for r in rows])
        return cls(
            member,
            np.take_along_axis(trial.strength, member, axis=0),
            np.stack([starts[r].any(axis=0) for r in rows]),
            np.stack([lasts[r].any(axis=0) for r in rows]),
        )

    def pioneers(self) -> Indices:
        """The strongest growth that can begin on each cell unaided."""
        return np.where(self.starts, self.strength, 0).argmax(axis=0)


@dataclass(frozen=True)
class Spread:
    """Fronts leave each stronghold at once and stop at ground they cannot keep."""

    stands: Stands
    country: Country

    def strongholds(self) -> Indices:
        lasts = self.stands.lasts
        only = lasts.argmax(axis=0)
        alone = np.equal(lasts.sum(axis=0), 1)
        begins = np.take_along_axis(self.stands.starts, only[None], axis=0)[0]
        return np.where(alone & begins, only, -1)

    def race(self, held: Indices) -> Indices:
        stands = self.stands
        pace = self.country.toll / np.maximum(stands.strength, 1e-6) * stands.lasts
        sites = np.column_stack((held.astype(np.float64), np.zeros(held.size)))
        raw = atlas_native.front_contest(buffer(sites), self.country.graph, buffer(pace))
        return unpack(raw, 2)[:, 0].astype(np.int64)

    def openings(self, free: Mask) -> tuple[Indices, Indices]:
        """Each stretch of ground no front reached goes to whatever does best over all of it."""
        labels = components(self.country.mask(free), wraps=self.country.wraps)
        label = labels.ravel()[self.country.cells[free]]
        cells = np.flatnonzero(free)
        rank = np.where(self.stands.lasts & self.stands.starts, self.stands.strength, 0)[:, cells]
        body = np.unique(label, return_inverse=True)[1]
        totals = np.zeros((len(rank), body.max() + 1))
        for total, row in zip(totals, rank, strict=True):
            np.add.at(total, body, row)
        winner = totals.argmax(axis=0)
        order = np.lexsort((-rank[winner[body], np.arange(cells.size)], body))
        first = np.unique(body[order], return_index=True)[1]
        return cells[order[first]], winner

    def settle(self) -> Indices:
        """The row of the assembly that ends up on each cell."""
        stands = self.stands
        held = self.race(self.strongholds())
        able = (stands.lasts & stands.starts).any(axis=0)
        while (free := (held < 0) & able).any():
            seats, winners = self.openings(free)
            held[seats] = winners
            held = self.race(held)
        held = np.where(held < 0, stands.pioneers(), held)
        return np.take_along_axis(stands.member, held[None], axis=0)[0]


def contested(g: Ground, country: Country, a: Assembly, favour: Field) -> Indices:
    if not country.cells.size:
        return country.cells
    return Spread(Stands.judge(g, a, favour), country).settle()


@dataclass(frozen=True)
class Doing:
    """How well one landscape could do on some of the cells, and its best version on each."""

    cells: Indices
    fit: Field
    member: Indices


def doing(g: Ground, a: Assembly) -> tuple[Indices, Field]:
    """The best version of each named landscape on each cell, and how well it could do there."""
    fits: list[Field] = []
    best: list[Indices] = []
    t = a.traits
    for b in blocks(g.rain_m.size):
        here = g.at(b)
        soil = settle(here, t)
        own = growth(here, t, soil, soil.unmet)
        strength = own * t.stature
        # Doing well counts for more where nothing does much better.
        worth = own * np.sqrt(strength / np.maximum(strength.max(axis=0), 1e-9))
        best.append(np.stack([r[worth[r].argmax(axis=0)] for r in a.rows]))
        fits.append(np.stack([worth[r].max(axis=0) for r in a.rows]))
    return np.concatenate(best, axis=1), np.concatenate(fits, axis=1)


@dataclass(frozen=True)
class Vigour:
    """How well each named landscape could do on each cell, were it given the ground.

    Growth that has taken up a magic is judged only where that magic is felt.
    """

    size: int
    found: Mapping[str, Doing]

    @classmethod
    def judge(cls, g: Ground, strengths: Mapping[Magic, Field] = NO_MAGIC) -> "Vigour":
        size = g.rain_m.size
        found: dict[str, Doing] = {}
        for magic, strength in {(): np.ones(size), **strengths}.items():
            cells = np.flatnonzero(strength)
            if not cells.size and magic:
                continue
            rows = np.array([i for i, m in enumerate(EVERY.members) if m.magic == magic])
            some = EVERY.some(rows)
            best, fit = doing(g.at(cells), some)
            # The magic is one more thing the growth cannot do without.
            fit = np.minimum(fit, strength[cells])
            for name, member, how in zip(some.names, best, fit, strict=True):
                found[name] = Doing(cells, how, rows[member])
        return cls(size, found)

    def best(self, name: str) -> float:
        return float(self.found[name].fit.max()) if name in self.found else 0.0

    def of(self, name: str) -> Field:
        result = np.zeros(self.size)
        if name in self.found:
            result[self.found[name].cells] = self.found[name].fit
        return result

    def version(self, name: str) -> Indices:
        """The best undergrowth and way of growing for a landscape, or -1 where none could be."""
        result = np.full(self.size, -1, dtype=np.int64)
        if name in self.found:
            result[self.found[name].cells] = self.found[name].member
        return result
