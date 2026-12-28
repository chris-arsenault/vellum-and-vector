"""Settle the country between places, where weather, soil and growth of several of them meet."""

from dataclasses import dataclass
from functools import cached_property

import numpy as np
from scipy.special import ndtr

from atlas.generation.copperhead.arrays import Field, Indices, Mask, key
from atlas.generation.copperhead.catalogues.ecosystems import (
    ALL,
    EVERY,
    OPEN_SKY,
    SHARED,
)
from atlas.generation.copperhead.catalogues.ecosystems.assembly import ORDINARY
from atlas.generation.copperhead.catalogues.ecosystems.parts import COPING, DOMINANTS
from atlas.generation.copperhead.country import Country, ramp
from atlas.generation.copperhead.families.places import REACH, strays
from atlas.generation.copperhead.products.climate import Flow
from atlas.generation.copperhead.products.ecosystems import Downwind, Ecosystems, Place
from atlas.generation.copperhead.spatial import GroundIndex
from atlas.generation.copperhead.subjects import Family, Subject

from .contest import Vigour, contested
from .placing import LIVES
from .soil import Ground, sky
from .survey import dust

# Presence at the border of a place, where half the ground is still its own.
BORDER = 0.5
# How far, in half-margins, and over what distance a border's influence wanders.
WANDER, WANDER_M = 0.28, 70_000.0
# Distance over which half a place's weather fades downwind, and the share the wind takes up.
CARRIED_M, CARRIED = 110_000.0, 0.7
# How much of its soil a place lends the ground just beyond it.
LENT = 0.7
# Degrees that full shade takes from summer, against open country.
SHADE_C = 5.0
# Sandiest ground blown sand can make of its neighbours.
SANDY = 0.7
# How strongly neighbours seed the country between them with their own growth.
SEEDING = 1.3
# Patches of a place's growth beyond its border.
OUTLIERS_M = 60_000.0
# How far, and over what distance, old fires, pests and storms decide what does well.
FORTUNE, FORTUNE_M = 0.035, 900_000.0
# Distance over which herds and fires come and go.
HERDS_M = 170_000.0
# How strongly a finer map holds to what its parent found growing.
KEPT = 0.6


@dataclass(frozen=True)
class Presence:
    """How much of each place is felt on each cell. Rows are places."""

    places: tuple[Subject[Place], ...]
    ground: Field

    @classmethod
    def felt(cls, country: Country, family: Family[Place]) -> "Presence":
        x, y = country.points
        wander = WANDER * country.pattern("place margins", WANDER_M)
        ground = np.zeros((len(family.resolved), x.size))
        for row, s in zip(ground, family.resolved, strict=True):
            if s.geometry.is_empty:
                continue
            width = s.domain.margin_m
            if width <= 0.0:
                continue
            minx, miny, maxx, maxy = s.geometry.bounds
            pad = REACH * width
            west, south, east, north = minx - pad, miny - pad, maxx + pad, maxy + pad
            near = np.flatnonzero((x >= west) & (x <= east) & (y >= south) & (y <= north))
            if not near.size:
                continue
            index = GroundIndex([s.geometry])
            inward = index.signed(np.column_stack((x[near], y[near])))
            felt = ramp(BORDER + BORDER * (inward / width - wander[near]))
            # Wandering influence never moves the border itself.
            row[near] = np.where(
                inward >= 0, np.maximum(felt, BORDER), np.minimum(felt, BORDER - 0.01)
            )
        return cls(family.resolved, ground)

    @property
    def most(self) -> Field:
        return self.ground.max(axis=0, initial=0.0)

    @cached_property
    def owner(self) -> Indices:
        """The place each cell lies in, or -1 between them."""
        if not self.places:
            return np.full(self.ground.shape[1], -1, dtype=np.int64)
        return np.where(self.most >= BORDER, self.ground.argmax(axis=0), -1)

    def held(self, country: Country, vigour: Vigour) -> Indices:
        """A place's growth thins towards its border and goes on in outliers beyond it."""
        if not self.places:
            return self.owner
        lives = np.stack([vigour.of(s.domain.kind) > LIVES for s in self.places])
        reach = np.where(lives, self.ground, 0.0)
        # The pattern becomes even odds, so half the ground at a border is each country's.
        odds = ndtr(country.pattern("place outliers", OUTLIERS_M))
        return np.where(reach.max(axis=0) > odds, reach.argmax(axis=0), -1)


@dataclass(frozen=True)
class Between:
    """The ground outside every place, with what its neighbours do to it."""

    country: Country
    presence: Presence
    parent: Ecosystems | None = None

    @property
    def outside(self) -> Mask:
        return self.presence.owner < 0

    @cached_property
    def beside(self) -> Downwind:
        """Weather and sand of the places themselves, before the wind takes them on."""
        gifts = [s.domain.gifts for s in self.presence.places]
        shade = np.array([g.shade for g in gifts])
        drift = np.array([g.drift for g in gifts])
        ground = self.presence.ground
        return Downwind(np.log(sky(shade)) @ ground, (shade - OPEN_SKY) @ ground, drift @ ground)

    def carried(self, wind: Flow) -> Downwind:
        """What the wind brings to every cell of the map, water included."""
        c = self.country
        if self.parent is not None:
            # A finer map cannot see what blows in from beyond its edge, and its parent could.
            parent, points = self.parent, c.grid.points()
            return Downwind._make(parent.read(v, *points) for v in parent.downwind)
        path, reach = (wind.east, wind.north), CARRIED_M / c.step
        return Downwind._make(
            CARRIED * dust(c.raster(v), path, reach, wraps=c.wraps) for v in self.beside
        )

    def changed(self, g: Ground, wind: Downwind) -> Ground:
        """Ground after every place has lent its neighbours some of its weather and soil."""
        bases, salt, wet = g.bases.copy(), g.salt.copy(), g.wet.copy()
        for s, felt in zip(self.presence.places, self.presence.ground, strict=True):
            # Inside a place its own growth already makes the soil.
            lent = LENT * felt * self.outside
            own = s.domain.gifts
            bases += lent * (own.bases - bases)
            salt += lent * (own.salt - salt)
            wet += lent * np.maximum(own.wet - wet, 0)
        rain, shade, grains = (
            self.outside * np.where(np.abs(here) > np.abs(far), here, far)
            for here, far in zip(self.beside, map(self.country.at, wind), strict=True)
        )
        blown = LENT * np.clip(grains, 0.0, 1.0) * np.maximum(SANDY - g.sand, 0)
        return g._replace(
            bases=bases,
            salt=salt,
            wet=wet,
            rain_m=g.rain_m * np.exp(rain),
            summer_c=g.summer_c - SHADE_C * shade,
            sand=g.sand + blown,
        )

    def fortune(self) -> Field:
        """Old fires, pests and storms help a part in one region and set it back in the next."""
        luck = np.zeros((SHARED.size, self.country.cells.size))
        for part in (*DOMINANTS, *COPING):
            rows = SHARED.led_by(part)
            if rows.size:
                luck[rows] += FORTUNE * self.country.pattern(f"fortune/{part}", FORTUNE_M)
        ordinary = [m.name in ORDINARY for m in SHARED.members]
        luck[ordinary] = np.minimum(luck[ordinary], 0.0)
        return luck

    def quiet(self, g: Ground, lime: Field, river_m: Field) -> Field:
        """Open and wooded country take turns, and the ground shows through."""
        herds = self.country.pattern("herds", HERDS_M)
        lime = np.maximum(lime, ramp((g.bases - 0.7) / 0.2))
        sour = ramp((g.sand - 0.45) / 0.3) * (1 - lime)
        damp = np.maximum(ramp(g.wet / 0.3), ramp((river_m - 0.4) / 0.6))
        t = SHARED.traits
        return t.grazed + t.herds * herds + t.lime * lime + t.sour * sour + t.damp * damp

    def seeded(self) -> Field:
        """Between two places, growth that mixes their parts does best."""
        lift = np.zeros((SHARED.size, self.country.cells.size))
        for s, felt in zip(self.presence.places, self.presence.ground, strict=True):
            gifts = s.domain.gifts
            sent = gifts.sends
            rows = [m.companion == sent and m.dominant != sent for m in SHARED.members]
            lift[rows] += SEEDING * felt
        return lift

    def remembered(self) -> Field:
        """What the parent map found here does best, where this map's own ground allows it."""
        if self.parent is None:
            return np.zeros((SHARED.size, self.country.cells.size))
        c, found = self.country, self.parent
        points = np.column_stack(c.points)
        points += strays(key(c.seed, "remembered"), points, found.grid.step, c.step)
        shares = {
            name: found.growing(np.flatnonzero(name == EVERY.plain), *points.T)
            for name in ALL.names
        }
        return KEPT * np.stack([shares[m.name] for m in SHARED.members])

    def common(self, g: Ground, lime: Field, river_m: Field) -> Indices:
        """The row of the whole catalogue that ordinary country carries on each cell."""
        lean = self.fortune() + self.quiet(g, lime, river_m) + self.seeded() + self.remembered()
        return ALL.where(SHARED)[contested(g, self.country, SHARED, np.exp(lean))]
