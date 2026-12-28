"""Work out what every population on a map has done to the ground it uses.

Everything follows from the shapes a population was given and from its traits, so a finer
map finds the same changes in the same places and shows more of their texture.
"""

from collections import defaultdict
from collections.abc import Mapping
from dataclasses import dataclass, replace
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.ecosystems import Magic
from atlas.generation.copperhead.catalogues.wildlife import FAR, HOME, ROAD, Push, Quantity
from atlas.generation.copperhead.country import Country, ramp
from atlas.generation.copperhead.products.biogeography import Biogeography, Population, Site
from atlas.generation.copperhead.products.ecosystems import Brought, Worn
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import BoundaryIndex, Geometry, GroundIndex, copies, parts
from atlas.generation.copperhead.subjects import Subject

from .ground import Ground

# How hard scattered and massed animals use their home, against a crowd that covers it.
THIN, THICK = 0.55, 1.25
# How much of a massed animal's life is spent on its road, against its home.
WALKING = 0.8
# Widths of a way or an edge beyond which nothing is left of it.
BEYOND = 2.5
# How far below the waves a reef stops, in metres.
AWASH_M = 3.0
# Cells beside water over which digging and heaping fade.
BANK = 2.5
# Patches fill a little under half of what they are drawn on.
FILLS = 0.15


@dataclass(frozen=True)
class Tread:
    ground: Ground
    level: Country

    @property
    def chart(self) -> Scale:
        return self.ground.scale

    def use(self, site: Subject[Site]) -> Field:
        """How strongly each cell belongs to a site, from nought to one."""
        x, y = self.level.points
        result, width = np.zeros(x.size), site.domain.width_m
        if width <= 0.0:
            return result
        for image in copies(site.geometry, self.chart) if self.level.wraps else [site.geometry]:
            if image.is_empty:
                continue
            minx, miny, maxx, maxy = image.bounds
            pad = BEYOND * width
            west, south, east, north = minx - pad, miny - pad, maxx + pad, maxy + pad
            near = np.flatnonzero((x >= west) & (x <= east) & (y >= south) & (y <= north))
            if near.size:
                points = np.column_stack((x[near], y[near]))
                np.maximum.at(result, near, self.within(image, points, width))
        return result

    @staticmethod
    def within(body: Geometry, points: Field, width: float) -> Field:
        if body.area:
            inward = GroundIndex(parts(geo.get_parts(body))).signed(points)
            return ramp(0.5 + 0.5 * inward / width)
        return np.exp(-((BoundaryIndex([body]).distances(points) / width) ** 2))

    def patches(self, uid: UUID, trait: str, breadth_m: float) -> Field:
        """The spots a habit comes back to, the same for everything the habit does."""
        return ramp(1.3 * self.level.pattern(f"patches/{trait}/{uid}", breadth_m) - FILLS)

    def trodden(self, p: Population, sites: list[Subject[Site]]) -> Mapping[str, Field]:
        """How much each part of its country is used, and each thing it has made."""
        found: dict[str, Field] = {}
        for s in sites:
            here = self.use(s)
            kind = s.domain.kind
            found[kind] = np.maximum(found[kind], here) if kind in found else here
        crowd = p.form.between(THIN, THICK)
        for part in (HOME, FAR, ROAD):
            if part in found:
                found[part] = crowd * found[part]
        nowhere = np.zeros(self.level.cells.size)
        road = WALKING * p.form.gathered * found.get(ROAD, nowhere)
        found[HOME] = np.maximum.reduce([found.get(HOME, nowhere), found.get(FAR, nowhere), road])
        return found

    def worn(self, made: Biogeography) -> tuple[Worn, Brought]:
        """Every change by every population. Changes add up, so the order never matters."""
        nothing = np.zeros(self.level.cells.size)
        total = {q: nothing.copy() for q in Quantity}
        seeds: list[tuple[int, Field]] = []
        spells: list[tuple[Magic, Field]] = []
        used_by: dict[UUID | None, list[Subject[Site]]] = defaultdict(list)
        for s in made.sites.resolved:
            used_by[s.parent].append(s)
        for s in made.populations.resolved:
            own = self.done(s, used_by[s.id])
            for quantity, change in own.items():
                total[quantity] += change
            if s.domain.growth >= 0 and Quantity.SOWN in own:
                seeds.append((s.domain.growth, own[Quantity.SOWN]))
            if s.domain.spell and Quantity.SPELLBOUND in own:
                spells.append((s.domain.spell, own[Quantity.SPELLBOUND]))
        total[Quantity.HEIGHT] = self.raised(total[Quantity.HEIGHT])
        worn = Worn(**{q.value: v for q, v in total.items()})
        return worn, Brought(tuple(seeds), tuple(spells))

    def done(self, s: Subject[Population], sites: list[Subject[Site]]) -> dict[Quantity, Field]:
        """What one population does, by the quantities it changes."""
        pushes = [(t.key, push) for t in s.domain.traits for push in t.pushes]
        own: dict[Quantity, Field] = {}
        if not pushes:
            return own
        used = self.trodden(s.domain, sites)
        for trait, push in pushes:
            if push.where in used:
                change = push.by * self.felt(s.id, trait, push, used, s.domain.home_m)
                own[push.quantity] = own.get(push.quantity, np.zeros_like(change)) + change
        return own

    def felt(
        self, uid: UUID, trait: str, push: Push, used: Mapping[str, Field], home_m: float
    ) -> Field:
        here = used[push.where].copy()
        near = np.flatnonzero(here)
        if push.patches and near.size:
            some = replace(
                self,
                level=replace(self.level, cells=self.level.cells[near], toll=self.level.toll[near]),
            )
            here[near] *= some.patches(uid, trait, push.patches * home_m)
        return here

    def raised(self, asked: Field) -> Field:
        """Metres the ground really moves. Digging stops at the lowest ground near by, so it never
        drains a river, and a reef stops short of the air. Heaps keep off the banks of water.
        """
        g = self.ground
        if not asked.any():
            return asked
        room = np.where(g.sea, np.maximum(-g.heights - AWASH_M, 0.0), g.rises)
        filled = room * -np.expm1(-np.abs(asked) / np.maximum(room, 1e-9))
        water = (g.channel > 0) | ~g.open
        banks = ramp(g.level.beyond(water, BANK * g.step) / (BANK * g.step))
        ashore = np.where(asked < 0, -filled * ~water, asked * banks)
        return np.where(g.sea, np.where(asked > 0, filled, 0.0), ashore)
