"""Place individual landscapes, then settle the country between them.

Climate, soil and living cover say what each cell could carry. A place is one
expression of that: a seat chosen because something there is unusual for its
kind, a size of its own and a border that follows the ground. Its weather and
soil reach past the border, so the land between two places answers to both.
"""

from dataclasses import dataclass, replace
from functools import cached_property
from heapq import heappop, heappush

import numpy as np
from atlas.generation.copperhead.arrays import Field, Indices, Mask, identity, key
from atlas.generation.copperhead.chance import Stream
from scipy import ndimage as ndi

from .ecosystem_parts import OPEN_SKY, Assembly
from .ecosystem_sites import Character, Favour, Site, dust
from .ecosystems import BLOCK, Ground, Outcome, develop, growth, settle, sky
from .river_work import ramp, sample

# How people sort wild country. Difference is judged within a family.
FAMILIES = {
    "forest": ("giant forest", "conifer forest", "broadleaf forest", "dry forest"),
    "jungle": ("rainforest",),
    "swamp": ("swamp forest", "mangrove", "reed marsh", "salt marsh", "peat bog"),
    "desert": ("sand sea", "stone desert", "salt desert", "cold desert", "cactus country"),
    "grassland": ("steppe", "cold steppe", "giant grassland", "savanna"),
    "moor": ("heath", "tundra"),
    "mushroom": ("mushroom forest", "mushroom mire", "dry mushroom country", "frostcap ground"),
}
# How widely people speak of each. Deserts and plains are called great more often
# than woods, and marshes less.
BREADTH = {"forest": 1.0, "jungle": 1.0, "swamp": 0.7, "desert": 1.9, "grassland": 1.35,
           "moor": 0.7, "mushroom": 1.0}
# What sets a place apart, in the words a traveller would use.
WORDS = {
    "black earth": "on black earth", "white lime": "on white lime", "black basalt": "on black basalt",
    "old ash": "on old ash", "salt ground": "on salt ground", "ice-scoured": "scoured by old ice",
    "dead rivers": "along dead rivers", "buried water": "over buried water",
    "great river": "along a great river", "drowned": "half drowned", "many lakes": "among many lakes",
    "sea fog": "in sea fog", "storm-beaten": "beaten by storms", "rain shadow": "in a rain shadow",
    "rain island": "where the rain gathers", "deep frost": "in deep frost",
    "high plateau": "on a high plateau", "mountain-walled": "walled by mountains",
    "aurora-lit": "under the Aurora", "Greenwood roots": "over Greenwood roots",
    "Salt crystal": "among Salt crystal", "captured Fire": "warmed by captured Fire",
    "Hallowed": "on Hallowed ground",
}
# Where each difference comes from. All of them can make a place.
SOURCES = {
    "soil and rock": ("black earth", "white lime", "black basalt", "old ash", "salt ground", "ice-scoured"),
    "weather": ("sea fog", "storm-beaten", "rain shadow", "rain island", "deep frost"),
    "water": ("dead rivers", "buried water", "great river", "drowned", "many lakes"),
    "relief": ("high plateau", "mountain-walled"),
    "magic": ("aurora-lit", "Greenwood roots", "Salt crystal", "captured Fire", "Hallowed"),
}
# Land given to places. Their margins take about as much again as half of this,
# which leaves the owner's 40 to 50% quiet.
PLACED = 0.37
# Share of a family's land that goes to its great places, and how each great
# place compares with the one before it.
GREAT_SHARE, STEP_DOWN = 0.75, 0.62
GREATS, LESSERS = (2, 3), (4, 6)
# How unevenly worlds favour one family over another, and one pairing over another.
WORLD_TASTE, PAIR_TASTE = 0.40, 0.35
# Lesser places gather within this many radii of a great one of their family.
GATHER = 4.0
# Great places of a family keep this many of their own radii apart.
APART = 3.2
# A mark this much commoner under a kind than elsewhere is part of the kind.
EXPECTED = 3.0
# How much less a difference is worth each time another family has told it.
TOLD = 0.6
# The least a place's heart must show its difference.
LEAST_DIFFERENCE = 0.30
# How well the kind must do in the heart of its place.
SUITED = 0.5
# A place that cannot grow to this share of its size has no room to be itself.
ROOM = 0.45
# Growth weaker than this does not hold ground.
LIVES = 0.12
# Half the width of a margin: a fixed part, and a part that grows with the place.
MARGIN_M, MARGIN_SHARE = 30_000.0, 0.20
# Distance over which half a place's weather fades downwind.
CARRIED_M = 110_000.0
# Presence below this is quiet country, and above a half is the place itself.
QUIET, WITHIN = 0.10, 0.50
# How strongly neighbours seed the country between them with their own growth.
SEEDING = 1.3
# Degrees that full shade takes from summer, against open country.
SHADE_C = 5.0


@dataclass(frozen=True)
class Place:
    """One landscape that exists once."""

    family: str
    kind: str
    # What is true of this one and of no other in its family.
    difference: str
    great: bool
    seat: int
    radius_m: float
    cells: Indices

    @property
    def title(self) -> str:
        return f"{self.kind} {WORDS[self.difference]}"


@dataclass(frozen=True)
class Vigour:
    """How well each named landscape could do on each cell, were it given the ground."""

    names: tuple[str, ...]
    member: Indices
    fit: Field

    @classmethod
    def judge(cls, g: Ground, a: Assembly) -> "Vigour":
        names = tuple(dict.fromkeys(m.name for m in a.members))
        rows = [np.flatnonzero([m.name == n for m in a.members]) for n in names]
        fits, best = [], []
        for start in range(0, len(g), BLOCK):
            here = g.at(slice(start, start + BLOCK))
            soil = settle(here, a)
            own = growth(here, a, soil, soil.unmet)
            strength = own * a.stature
            # Doing well counts for more where nothing does much better.
            standing = np.sqrt(strength / np.maximum(strength.max(axis=0), 1e-9))
            worth = own * standing
            best.append(np.stack([r[worth[r].argmax(axis=0)] for r in rows]))
            fits.append(np.stack([worth[r].max(axis=0) for r in rows]))
        return cls(names, np.concatenate(best, axis=1), np.concatenate(fits, axis=1))

    def of(self, name: str) -> Field:
        return self.fit[self.names.index(name)]


@dataclass
class Atlas:
    """Ground as places claim it, one at a time and the greatest first."""

    site: Site
    vigour: Vigour
    seed: int

    def __post_init__(self) -> None:
        c = self.site.country
        self.places: list[Place] = []
        self.owner = np.full(len(c.cells), -1)
        # Room left between a claimed border and the next place.
        self.near = np.zeros(len(c.cells), dtype=bool)
        self.links, self.lengths = c.neighbours()
        self.row, self.col = np.divmod(c.cells, c.shape[1])
        self.mode = ("nearest", "wrap" if c.wraps else "nearest")
        self.roughness = np.exp(1.5 * sample(self.seed, "place borders", self.col * c.step,
                                             self.row * c.step, 150_000, c.step))

    def blur(self, values: Field, reach_m: float) -> Field:
        c = self.site.country
        grid = c.grid(values, 0.0)
        # Two passes of a running mean fall away like a bell and cost the same at any width.
        width = max(round(np.sqrt(6 * (reach_m / c.step) ** 2 + 1)), 1)
        for _ in range(2):
            grid = ndi.uniform_filter(grid, width, mode=self.mode)
        return grid.ravel()[c.cells]

    def distance(self, cell: int) -> Field:
        c = self.site.country
        across = np.abs(self.col - self.col[cell])
        if c.wraps:
            across = np.minimum(across, c.shape[1] - across)
        return np.hypot(across, self.row - self.row[cell]) * c.step

    @cached_property
    def pairs(self) -> dict[str, list[tuple[str, str, Field]]]:
        """Every kind with every mark that would set it apart from its own usual ground."""
        result = {}
        for family, kinds in FAMILIES.items():
            result[family] = []
            for kind in kinds:
                fit = self.vigour.of(kind)
                if fit.max() < 0.3:
                    continue
                for sign, mark in self.site.signs.items():
                    usual = float((fit * mark).sum() / fit.sum())
                    if usual < min(0.5, EXPECTED * float(mark.mean())):
                        result[family].append((kind, sign, fit * np.maximum(mark - usual, 0)))
        return result

    @cached_property
    def broad(self) -> dict[tuple[str, str, bool], Field]:
        """The same pairings judged over the ground a place would take."""
        size = {True: 65_000.0, False: 24_000.0}
        return {
            (kind, sign, great): self.blur(value, reach)
            for pairs in self.pairs.values()
            for kind, sign, value in pairs
            for great, reach in size.items()
        }

    @cached_property
    def unlikely(self) -> dict[str, Field]:
        """Ground far from where a kind is common."""
        return {k: 1 - self.blur(self.vigour.of(k), 200_000) for ks in FAMILIES.values() for k in ks}

    def seats(self, family: str, great: bool, radius: float, stray: bool, chance: Stream):
        """Pairings in order of promise, each with its best free seat."""
        kin = [p for p in self.places if p.family == family]
        told = {p.difference for p in kin}
        room = np.where((self.owner < 0) & ~self.near, 1.0, 0.0)
        for p in kin:
            far = self.distance(p.seat)
            apart = APART * max(radius, p.radius_m) if great else 1.3 * (radius + p.radius_m)
            room *= ramp((far - 0.7 * apart) / (0.3 * apart))
        greats = [p for p in kin if p.great]
        if not great and greats:
            reach = np.min([self.distance(p.seat) / (GATHER * p.radius_m) for p in greats], axis=0)
            room *= ramp(reach - 0.6) if stray else ramp((1.3 - reach) / 0.6)
        found = []
        kinds = [p.kind for p in kin]
        everywhere = [p.difference for p in self.places]
        for kind, sign, _ in self.pairs[family]:
            # Each pairing has its own luck, and a kind already told has less to add.
            luck = np.exp(PAIR_TASTE * chance.normal(0, 1)) * 0.6 ** kinds.count(kind)
            luck *= TOLD ** everywhere.count(sign)
            if sign in told:
                continue
            value = self.broad[kind, sign, great] * room
            if stray:
                value = value * self.unlikely[kind]
            seat = int(value.argmax())
            # A rare mark is worth more than one shared by a tenth of the world.
            rarity = max(float(self.site.signs[sign].mean()), 1e-3) ** -0.2
            found.append((float(value[seat]) * luck * rarity, kind, sign, seat))
        return sorted(found, reverse=True)

    def grow(self, kind: str, sign: str, seat: int, area_m2: float) -> Indices:
        """Take the kindest ground outward from the seat until the place has its size."""
        c = self.site.country
        fit, mark = self.vigour.of(kind), self.site.signs[sign]
        cost = self.site.country.toll * self.roughness * (1.6 - mark) / np.maximum(fit, 0.05)
        cost = np.where(self.near, 5 * cost, cost)
        open_ = (self.owner < 0) & (fit > LIVES)
        want = round(area_m2 / c.step**2)
        taken: list[int] = []
        best = {seat: 0.0}
        heap = [(0.0, seat)]
        done = set()
        while heap and len(taken) < want:
            t, i = heappop(heap)
            if i in done:
                continue
            done.add(i)
            taken.append(i)
            for j, length in zip(self.links[i].tolist(), self.lengths.tolist(), strict=True):
                if j < 0 or j in done or not open_[j]:
                    continue
                reach = t + 0.5 * length * (cost[i] + cost[j])
                if reach < best.get(j, np.inf):
                    best[j] = reach
                    heappush(heap, (reach, j))
        return np.array(taken)

    def settle(self, family: str, great: bool, area_m2: float, stray: bool, chance: Stream) -> bool:
        radius = float(np.sqrt(area_m2 / np.pi))
        for score, kind, sign, seat in self.seats(family, great, radius, stray, chance)[:6]:
            if score <= 0 or self.owner[seat] >= 0:
                continue
            cells = self.grow(kind, sign, seat, area_m2)
            # The heart must still show the difference once the place has its shape.
            heart = cells[: max(len(cells) // 3, 1)]
            if len(cells) * self.site.country.step**2 < ROOM * area_m2:
                continue
            if self.site.signs[sign][heart].mean() < LEAST_DIFFERENCE:
                continue
            if self.vigour.of(kind)[heart].mean() < SUITED:
                continue
            place = Place(family, kind, sign, great, seat,
                          float(np.sqrt(len(cells) * self.site.country.step**2 / np.pi)), cells)
            self.owner[cells] = len(self.places)
            self.places.append(place)
            self.near |= self.outward(cells) < self.margin(place)
            return True
        return False

    def margin(self, p: Place) -> float:
        return MARGIN_M + MARGIN_SHARE * p.radius_m

    def outward(self, cells: Indices) -> Field:
        """Distance beyond a border, or below nought inside it."""
        c = self.site.country
        inside = np.zeros(c.shape, dtype=bool)
        inside.ravel()[c.cells[cells]] = True
        # Water beside a place is no border of it. Only other land is.
        land = np.zeros(c.shape, dtype=bool)
        land.ravel()[c.cells] = True
        beyond = ndi.distance_transform_edt(~inside)
        within = ndi.distance_transform_edt(inside | ~land)
        return (np.where(inside, 0.5 - within, beyond - 0.5) * c.step).ravel()[c.cells]


def place(site: Site, seed: int, vigour: Vigour, wishes: dict[str, float] | None = None) -> Atlas:
    """Give every family its few great places, then gather lesser ones round them."""
    atlas = Atlas(site, vigour, seed)
    land = len(site.country.cells) * site.country.step**2
    streams = {f: Stream(key(identity(seed, "ecosystem places"), f)) for f in FAMILIES}
    # A family with little ground to live on gets less of the world.
    ground = {f: float(np.max([vigour.of(k) for k in kinds], axis=0).mean()) for f, kinds in FAMILIES.items()}
    taste = {f: BREADTH[f] * np.sqrt(ground[f]) * np.exp(WORLD_TASTE * s.normal(0, 1)) * (wishes or {}).get(f, 1.0)
             for f, s in streams.items()}
    share = {f: PLACED * land * t / sum(taste.values()) for f, t in taste.items()}
    great, lesser = [], []
    for family, s in streams.items():
        count = s.integers(GREATS[0], GREATS[1] + 1)
        steps = STEP_DOWN ** np.arange(count)
        great += [(GREAT_SHARE * share[family] * v, family) for v in steps / steps.sum()]
        sizes = np.exp([0.5 * s.normal(0, 1) for _ in range(s.integers(LESSERS[0], LESSERS[1] + 1))])
        lesser += [((1 - GREAT_SHARE) * share[family] * v, family, k == 0)
                   for k, v in enumerate(sizes / sizes.sum())]
    for area, family in sorted(great, reverse=True):
        atlas.settle(family, True, area, False, streams[family])
    for area, family, stray in sorted(lesser, reverse=True):
        atlas.settle(family, False, area, stray, streams[family])
    return atlas


@dataclass(frozen=True)
class Presence:
    """How much of each place is felt on each cell. Rows are places."""

    ground: Field

    @property
    def most(self) -> Field:
        return self.ground.max(axis=0)

    @property
    def nearest(self) -> Indices:
        return self.ground.argmax(axis=0)


def felt(atlas: Atlas) -> Presence:
    c = atlas.site.country
    x, y = atlas.col * c.step, atlas.row * c.step
    wander = sample(atlas.seed, "place margins", x, y, 70_000, c.step)
    ground = []
    for i, p in enumerate(atlas.places):
        width = atlas.margin(p)
        presence = ramp(0.5 - 0.5 * (atlas.outward(p.cells) + 2.4 * width * wander) / width)
        # The border itself never leaves the ground the place holds.
        ground.append(np.where(atlas.owner == i, np.maximum(presence, WITHIN),
                               np.minimum(presence, WITHIN - 0.01)))
    return Presence(np.array(ground))


@dataclass(frozen=True)
class Country:
    """The finished land: places, their margins and the quiet between."""

    atlas: Atlas
    presence: Presence
    ground: Ground
    between: Outcome
    member: Indices
    # The place whose own growth stands on each cell, or -1 for common growth.
    held: Indices
    assembly: Assembly

    @property
    def quiet(self) -> Mask:
        return self.presence.most < QUIET

    @property
    def margin(self) -> Mask:
        return ~self.quiet & (self.atlas.owner < 0)

    @cached_property
    def rain_m(self) -> Field:
        """Rain that falls once everything standing has made its own weather."""
        return self.ground.rain_m * sky(self.assembly.shade[self.member, 0])

    @cached_property
    def soil(self) -> dict[str, Field]:
        """Every cell's soil under what finally grows there."""
        a, g = self.assembly, self.ground
        result = {}
        for start in range(0, len(g), BLOCK):
            cells = slice(start, start + BLOCK)
            made = settle(g.at(cells), a).pick(self.member[cells])
            for k, v in vars(made).items():
                result.setdefault(k, []).append(v)
        return {k: np.concatenate(v) for k, v in result.items()}


def changed(site: Site, atlas: Atlas, presence: Presence, a: Assembly) -> Ground:
    """Ground after every place has lent its neighbours some of its weather and soil."""
    g, c = site.ground, site.country
    bases, sand, salt, wet = (v.copy() for v in (g.bases, g.sand, g.salt, g.wet))
    near = np.zeros((3, len(g)))
    for i, p in enumerate(atlas.places):
        member = atlas.vigour.member[atlas.vigour.names.index(p.kind), p.cells]
        t = a.members[int(np.bincount(member).argmax())].traits
        here = presence.ground[i]
        near += here * np.array([np.log(sky(t.shade)), t.shade - OPEN_SKY, p.family == "desert"])[:, None]
        # Inside a place its own growth already makes the soil.
        lent = 0.7 * np.where(atlas.owner == i, 0.0, here)
        bases += lent * (np.median(g.bases[p.cells]) - bases)
        salt += lent * (np.median(g.salt[p.cells]) - salt)
        wet += lent * np.maximum(np.median(g.wet[p.cells]) - wet, 0)
    # Wind takes moist air, shade and sand on past the margin.
    east, north = site.wind
    carried = np.array([
        dust(c.grid(v, 0.0), east, north, c.step, wraps=c.wraps, half_m=CARRIED_M).ravel()[c.cells]
        for v in near
    ])
    rain, shade, grains = np.where(np.abs(near) > np.abs(0.7 * carried), near, 0.7 * carried)
    outside = atlas.owner < 0
    return replace(
        g, bases=bases, salt=salt, wet=wet,
        rain_m=g.rain_m * np.exp(outside * rain),
        summer_c=g.summer_c - outside * SHADE_C * shade,
        sand=sand + outside * 0.7 * np.clip(grains, 0, 1) * np.maximum(0.7 - sand, 0),
    )


LEAD = {m.name: m.dominant for m in Assembly.all().members}
# Growth a place sends out beneath its neighbours' own.
SENT = {"desert": "bare ground", "reeds": "moss"}


# Herds, fire and wind keep common country open. How strongly, and over what distance it changes.
OPENING, HERDS_M = 0.55, 170_000.0
GRAZED = 0.45
# How strongly rock and water underneath show through common growth.
UNDERFOOT = 0.7


def common_ground(site: Site, a: Assembly, seed: int) -> Field:
    """Quiet land changes as you cross it. Open and wooded country take turns, and the ground shows through."""
    c, g = site.country, site.ground
    row, col = np.divmod(c.cells, c.shape[1])
    herds = sample(seed, "quiet herds", col * c.step, row * c.step, HERDS_M, c.step) / 0.115
    lime = np.maximum(site.signs.get("white lime", np.zeros(len(g))), ramp((g.bases - 0.7) / 0.2))
    sour = ramp((g.sand - 0.45) / 0.3) * (1 - lime)
    damp = np.maximum(ramp(g.wet / 0.3), ramp((site.river_m - 0.4) / 0.6))
    result = np.zeros((len(a), len(g)))
    for k, m in enumerate(a.members):
        if m.dominant == "grass":
            result[k] = OPENING * (0.6 + herds) + UNDERFOOT * lime
            # Grazed turf holds green country that woods would take if it were left alone.
            result[k] += GRAZED * (m.coping == "sod")
        elif m.dominant == "trees":
            # Grass beneath the trees means light between them.
            result[k] = OPENING * (0.3 if m.companion == "grass" else -0.5) * herds
            result[k] += UNDERFOOT * {"flood-rooted": damp, "needled": sour}.get(m.coping, 0.0)
        elif m.dominant == "shrubs":
            result[k] = 0.4 * OPENING * herds + UNDERFOOT * sour
        elif m.dominant == "reeds":
            result[k] = UNDERFOOT * damp
    return np.exp(result)


def seeded(site: Site, atlas: Atlas, presence: Presence, a: Assembly, seed: int) -> Field:
    """Between two places, growth that mixes their parts does best."""
    favour = Favour(site, seed)
    result = favour.over(a, {n: Character({}) for n in np.unique(site.land).tolist()})
    result *= common_ground(site, a, seed)
    for i, p in enumerate(atlas.places):
        lead = LEAD[p.kind]
        sent = SENT.get(lead, lead)
        lift = np.exp(SEEDING * presence.ground[i])
        for k, m in enumerate(a.members):
            if m.companion == sent and m.dominant != lead:
                result[k] *= lift
    return result


def scattered(atlas: Atlas, presence: Presence) -> Indices:
    """A place's own growth thins towards its border and goes on in outliers beyond it."""
    c = atlas.site.country
    patches = sample(atlas.seed, "place outliers", atlas.col * c.step, atlas.row * c.step, 60_000, c.step)
    # Rank turns the pattern into even odds, so half the ground at a border is each country's.
    odds = np.empty(len(patches))
    odds[np.argsort(patches)] = (np.arange(len(patches)) + 0.5) / len(patches)
    lives = np.array([atlas.vigour.of(p.kind) > LIVES for p in atlas.places])
    reach = np.where(lives, presence.ground, 0.0)
    nearest = reach.argmax(axis=0)
    return np.where(reach.max(axis=0) > odds, nearest, -1)


def country(site: Site, seed: int, vigour: Vigour | None = None, wishes=None) -> Country:
    a = Assembly.all()
    vigour = vigour or Vigour.judge(site.ground, a)
    atlas = place(site, seed, vigour, wishes)
    presence = felt(atlas)
    g = changed(site, atlas, presence, a)
    # Rare growth belongs to places. The land between keeps to common kinds.
    common = Assembly(tuple(m for m in a.members if m.name in COMMON or m.dominant == "bare ground"))
    between = develop(g, site.country, seeded(site, atlas, presence, common, seed), common)
    index = {m.parts: i for i, m in enumerate(a.members)}
    member = np.array([index[m.parts] for m in common.members])[between.winner]
    held = scattered(atlas, presence)
    for i, p in enumerate(atlas.places):
        kind = vigour.names.index(p.kind)
        here = held == i
        member[here] = vigour.member[kind, here]
    return Country(atlas, presence, g, between, member, held, a)


# What covers unremarkable ground, and the plain words for it.
COMMON = {
    "meadow": "grass", "steppe": "dry grass", "cold steppe": "cold grass", "scrub": "scrub",
    "heath": "heath", "tundra": "moss and lichen", "broadleaf forest": "woods",
    "broadleaf parkland": "open woods", "conifer forest": "pine woods",
    "conifer parkland": "open pines", "dry forest": "dry woods", "jungle clearings": "green woods",
    "wet parkland": "wet woods", "savanna": "thorn country", "reed marsh": "reeds",
    "saltbush": "saltbush", "stone desert": "bare waste", "cold desert": "frozen waste",
    "open mangrove": "tidal scrub",
}
