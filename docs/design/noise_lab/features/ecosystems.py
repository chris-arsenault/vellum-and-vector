"""Settle soil and living cover together. Every array holds one value per exposed cell.

Each ecosystem is judged on the soil and under the sky it would make. An ecosystem lasts where no
rival can get a foothold on that soil and outgrow it. Where several last, they
spread from the places only they can hold.
"""

from dataclasses import dataclass, replace
from functools import cached_property
from heapq import heapify, heappop, heappush

import numpy as np
from atlas.generation.copperhead.arrays import Field, Indices, Mask
from scipy import ndimage as ndi

from .ecosystem_parts import OPEN_SKY, ORDINARY, Assembly
from .river_work import ramp

# A rival needs this much of its best growth to gain a foothold on held ground.
FOOTHOLD = 0.15
# Standing growth keeps its ground against a rival this much stronger.
TENURE = 1.18
# Water stored by a metre of clay and by a metre of sand.
CLAY_STORE, SAND_STORE = 0.21, 0.07
# Yearly water that leaves level, sealed ground, in metres.
SEEP_AWAY = 0.10
# Metres of dead matter kept where rot takes a year's litter in a year.
LITTER_M = 0.10
# Rot that carries on without air.
DROWNED_ROT = 0.10

# How far closed growth raises its own rain, and bare ground loses it. Earth shows
# a third of this. The rest is exaggeration, and it tips middling country over.
OWN_WEATHER = 0.9

# Litter that drifts into standing water from the country around it.
DRIFT_M = 0.12
# Cells judged at a time.
BLOCK = 4096
# Food lost from ground that rain alone keeps waterlogged.
STARVED = 0.5


@dataclass(frozen=True)
class Ground:
    """What geology, water and weather leave before anything grows."""

    summer_c: Field
    winter_c: Field
    rain_m: Field
    demand_m: Field
    # Swing of the wet and dry halves about the mean, as a share of the rain.
    contrast: Field
    # River and spring water at the roots, and water only a buried source supplies.
    seep_m: Field
    deep: Field
    # Share of the year river, lake or spring water stands here.
    wet: Field
    mantle_m: Field
    sand: Field
    bases: Field
    salt: Field
    # Fall in metres per metre, and how freely the rock below takes water.
    slope: Field
    porous: Field
    # Dead matter already on the ground, washed in by rivers or grown by Greenwood.
    debris_m: Field

    def __len__(self) -> int:
        return len(self.rain_m)

    def at(self, cells) -> "Ground":
        return Ground(**{k: v[cells] for k, v in vars(self).items()})


@dataclass(frozen=True)
class Soil:
    """Ground as one ecosystem leaves it. Rows are ecosystems, columns are cells."""

    unmet: Field
    wet: Field
    organic_m: Field
    fertility: Field
    burn: Field
    leach: Field
    # Share of the year's demand that rain and rivers leave unmet.
    dry: Field

    def row(self, i: int, cells) -> "Soil":
        return Soil(**{k: v[i, cells][None] for k, v in vars(self).items()})

    def pick(self, rows: Indices) -> "Soil":
        cells = np.arange(rows.size)
        return Soil(**{k: v[rows, cells] for k, v in vars(self).items()})

    def under(self, rows: Indices) -> "Soil":
        return Soil(**{k: v[rows] for k, v in vars(self).items()})


def store(g: Ground, root_m: Field, organic_m: Field) -> Field:
    """Water the roots can keep from the wet half of the year for the dry half."""
    reach = np.minimum(g.mantle_m, root_m)
    return reach * (CLAY_STORE + (SAND_STORE - CLAY_STORE) * g.sand) + 0.5 * organic_m


def rot(g: Ground, wet: Field) -> Field:
    """Doubles with ten degrees and nearly stops under standing water."""
    warmth = 2 ** ((0.5 * (g.summer_c + g.winter_c) - 10) / 10)
    return 0.09 + warmth * (1 - (1 - DROWNED_ROT) * wet)


def sky(shade: Field) -> Field:
    """Rain over a growth, against rain over open country. Shaded ground feeds its own clouds."""
    return 1 + OWN_WEATHER * (shade - OPEN_SKY)


def thirst(g: Ground, use: Field, kept: Field, rain_m: Field) -> Field:
    """The share of the growth's dry season need that rain, rivers and stored water miss."""
    need = 0.5 * use * g.demand_m
    spare = np.maximum(0, 0.5 * rain_m * (1 + g.contrast) + 0.5 * g.seep_m - need)
    unmet = need - 0.5 * rain_m * (1 - g.contrast) - 0.5 * g.seep_m - np.minimum(kept, spare)
    return np.divide(np.maximum(0, unmet), need, out=np.zeros_like(unmet), where=need > 0)


def humus_store(g: Ground, a: Assembly) -> Field:
    """Stored water, counting the humus the growth would build on drained ground."""
    humus = LITTER_M * a.litter / rot(g, np.zeros_like(g.wet))
    return store(g, a.root_m, np.minimum(humus, 0.3))


def settle(g: Ground, a: Assembly) -> Soil:
    """The soil each ecosystem keeps once it has held the ground."""
    need = 0.5 * a.use * g.demand_m
    rain = g.rain_m * sky(a.shade)
    unmet = thirst(g, a.use, humus_store(g, a), rain)
    # Rain the growth cannot use either runs off, sinks or stands.
    excess = np.maximum(0, rain - 2 * need)
    escape = SEEP_AWAY + 300 * g.slope + 1.5 * g.porous + 0.8 * g.sand
    standing = excess**2 / (excess**2 + escape**2)
    wet = 1 - (1 - g.wet) * (1 - standing)
    wet = wet + a.sponge * (1 - wet) * ramp((rain / g.demand_m - 0.7) / 0.6 + g.wet)
    organic = LITTER_M * a.litter / rot(g, wet)
    leach = excess / (excess + 0.8)
    gift = 1.5 * a.mellow * np.minimum(organic, 0.16)
    # Standing rain brings no food. River and spring water does.
    fed = 1 - STARVED * standing * (1 - g.wet)
    fertility = np.clip(g.bases * (1 - 0.65 * leach) * fed + gift, 0, 1)
    burn = a.fuel * ramp((unmet - 0.05) / 0.45) * (1 - wet) * ramp(rain / 0.35)
    dry = np.clip(1 - (rain + g.seep_m) / g.demand_m, 0, 1)
    return Soil(unmet, wet, organic, fertility, burn, leach, dry)


def bare(g: Ground, a: Assembly) -> Soil:
    """Ground nothing has held yet, under a sky no growth has changed."""
    first = Assembly((a.members[-1],))
    empty = settle(g, first)
    debris = np.maximum(empty.organic_m, np.maximum(g.debris_m, DRIFT_M * empty.wet))
    return replace(empty, organic_m=debris)


def limits(g: Ground, a: Assembly, soil: Soil, unmet: Field) -> dict[str, Field]:
    """Each limit stands alone. Plenty of one thing never makes up for another."""
    depth = g.mantle_m + soil.organic_m
    fall = lambda value, most, span: 1 - ramp((value - most) / span)  # noqa: E731
    rise = lambda value, least, span: np.where(least > 0, ramp((value - least) / span + 1), 1.0)  # noqa: E731
    return {
        "summer too cold": ramp((g.summer_c - a.summer_c) / 5),
        "winter too cold": ramp((g.winter_c - a.winter_c) / 7),
        "winter too mild": fall(g.winter_c, a.mild_c, 5),
        "too dry": fall(unmet, a.drought, 0.25),
        "drowned": fall(soil.wet, a.flood, 0.22),
        "not wet enough": rise(soil.wet, a.marsh, 0.18),
        "too salt": fall(g.salt, a.salt, 0.15),
        "not salt enough": rise(g.salt, a.brine, 0.10),
        "too thin": np.where(a.depth_m > 0, ramp(depth / np.maximum(a.depth_m, 1e-9)), 1.0),
        "too poor": rise(soil.fertility, a.food, 0.10),
        "nothing to feed on": np.where(
            a.rot_m > 0,
            ramp(np.maximum(soil.organic_m, g.debris_m) / np.maximum(a.rot_m, 1e-9)),
            1.0,
        ),
        "no buried water": rise(g.deep, a.deep, 0.10),
        "burned out": fall(soil.burn, a.fire, 0.20),
        "not dry enough": rise(soil.dry, a.arid, 0.12),
        "too little sand": rise(g.sand, a.grit, 0.12),
    }


def growth(g: Ground, a: Assembly, soil: Soil, unmet: Field) -> Field:
    """The scarcest thing decides."""
    result = np.ones(np.broadcast_shapes(unmet.shape, soil.wet.shape))
    for value in limits(g, a, soil, unmet).values():
        np.minimum(result, value, out=result)
    return result


@dataclass(frozen=True)
class Standing:
    """What each ecosystem can do on every cell, before anywhere is awarded."""

    ground: Ground
    assembly: Assembly
    soil: Soil
    strength: Field
    # Can begin on bare ground or in the wake of growth that can. Lasts against
    # every rival once there.
    starts: Mask
    lasts: Mask

    @classmethod
    def judge(cls, g: Ground, a: Assembly, favour: Field | float = 1.0) -> "Standing":
        """No cell affects another here, so blocks that fit the cache are judged in turn."""
        favour = np.broadcast_to(favour, (len(a), len(g)))
        blocks = [slice(k, k + BLOCK) for k in range(0, len(g), BLOCK)]
        done = [cls.block(g.at(k), a, favour[:, k]) for k in blocks]
        soil = {k: np.concatenate([getattr(s.soil, k) for s in done], axis=1) for k in vars(done[0].soil)}
        rest = [np.concatenate([getattr(s, k) for s in done], axis=1) for k in ("strength", "starts", "lasts")]
        return cls(g, a, Soil(**soil), *rest)

    @classmethod
    def block(cls, g: Ground, a: Assembly, favour: Field) -> "Standing":
        soil = settle(g, a)
        own = growth(g, a, soil, soil.unmet)
        strength = a.stature * own * favour
        strength[-1] = a.stature[-1]
        viable = own > FOOTHOLD
        kept = humus_store(g, a)
        starts = viable & (growth(g, a, bare(g, a), thirst(g, a.use, kept, g.rain_m)) > FOOTHOLD)
        lasts = viable.copy()
        followers: list[tuple[int, Indices, Indices, Mask]] = []
        for i in range(len(a)):
            cells = np.flatnonzero(viable[i])
            if not cells.size:
                continue
            rivals = strength[:, cells] > TENURE * strength[i, cells]
            rows = np.flatnonzero(rivals.any(axis=1))
            if not rows.size:
                continue
            some = Assembly(tuple(a.members[k] for k in rows))
            here = g.at(cells)
            # A rival drinks from the holder's sky until it has the ground.
            unmet = thirst(here, some.use, kept[np.ix_(rows, cells)], here.rain_m * sky(a.shade[i]))
            enter = growth(here, some, soil.row(i, cells), unmet)
            enter = np.minimum(enter, 1 - ramp((a.shade[i] - some.dark) / 0.3))
            enters = (enter > FOOTHOLD) & rivals[rows]
            lasts[i, cells] = ~enters.any(axis=0)
            followers.append((i, rows, cells, enters))
        while True:
            before = int(starts.sum())
            for i, rows, cells, enters in followers:
                starts[np.ix_(rows, cells)] |= enters & starts[i, cells]
            if int(starts.sum()) == before:
                break
        return cls(g, a, soil, strength, starts & viable, lasts)

    @cached_property
    def stands(self) -> "Stands":
        """Undergrowth follows the ground from cell to cell. Only the stand above it competes."""
        names = tuple(dict.fromkeys(m.name for m in self.assembly.members))
        shape = len(names), len(self.ground)
        member = np.zeros(shape, dtype=np.int64)
        strength = np.zeros(shape)
        starts, lasts = np.zeros(shape, dtype=bool), np.zeros(shape, dtype=bool)
        cells = np.arange(shape[1])
        for i, name in enumerate(names):
            rows = np.flatnonzero([m.name == name for m in self.assembly.members])
            rank = self.strength[rows] * np.where(self.lasts[rows], 1.0, 1e-3)
            member[i] = rows[rank.argmax(axis=0)]
            strength[i] = self.strength[member[i], cells]
            starts[i] = self.starts[rows].any(axis=0)
            lasts[i] = self.lasts[rows].any(axis=0)
        return Stands(names, member, strength, starts, lasts)


@dataclass(frozen=True)
class Stands:
    """The same judgement for each named landscape, with its best undergrowth."""

    names: tuple[str, ...]
    member: Indices
    strength: Field
    starts: Mask
    lasts: Mask

    @property
    def contested(self) -> Mask:
        return self.lasts.sum(axis=0) > 1

    @property
    def pioneer(self) -> Indices:
        """The strongest growth that can begin here unaided."""
        return np.where(self.starts, self.strength, 0).argmax(axis=0)


@dataclass(frozen=True)
class Country:
    """Where the exposed cells lie, and how hard each one is to cross."""

    cells: Indices
    shape: tuple[int, int]
    step: float
    toll: Field
    wraps: bool = False

    def grid(self, values: Field, fill: float = np.nan) -> Field:
        result = np.full(self.shape, fill, dtype=np.result_type(values, type(fill)))
        result.ravel()[self.cells] = values
        return result

    def neighbours(self) -> tuple[Indices, Field]:
        """Eight links from each cell. A missing neighbour is -1."""
        index = np.full(self.shape, -1)
        index.ravel()[self.cells] = np.arange(len(self.cells))
        row, col = np.divmod(self.cells, self.shape[1])
        links, lengths = [], []
        for dy, dx in ((0, 1), (1, 0), (0, -1), (-1, 0), (1, 1), (1, -1), (-1, 1), (-1, -1)):
            y, x = row + dy, col + dx
            if self.wraps:
                x = x % self.shape[1]
            inside = (y >= 0) & (y < self.shape[0]) & (x >= 0) & (x < self.shape[1])
            links.append(np.where(inside, index[y * inside, x * inside], -1))
            lengths.append(np.hypot(dx, dy))
        return np.stack(links, axis=1), np.array(lengths)


@dataclass(frozen=True)
class Outcome:
    standing: Standing
    country: Country
    # The named landscape on each cell, and the full ecosystem behind the name.
    stand: Indices
    winner: Indices
    # Travel since the nearest stronghold, or nought where there was no contest.
    arrival: Field

    @property
    def soil(self) -> Soil:
        return self.standing.soil.pick(self.winner)

    @property
    def names(self) -> tuple[str, ...]:
        return self.standing.stands.names

    def share(self, part: str) -> float:
        return float(self.standing.assembly.led_by(part)[self.winner].mean())

    @property
    def ordinary(self) -> float:
        """Share of the land under country nobody would cross the world to see."""
        return float(np.isin(np.array(self.names)[self.stand], list(ORDINARY)).mean())

    def reasons(self, part: str, within: Mask | None = None) -> dict[str, float]:
        """What keeps a part from ground it does not hold, by share of that ground."""
        s = self.standing
        rows = np.flatnonzero(s.assembly.led_by(part))
        some = Assembly(tuple(s.assembly.members[k] for k in rows))
        away = ~np.isin(self.winner, rows)
        if within is not None:
            away &= within
        table = limits(s.ground, some, s.soil.under(rows), s.soil.unmet[rows])
        names = list(table)
        stack = np.stack([np.broadcast_to(v, (len(rows), self.winner.size)) for v in table.values()])
        # Ask the member that comes nearest to fitting.
        best = stack.mean(axis=0).argmax(axis=0)
        chosen = stack[:, best, np.arange(best.size)]
        blocked = chosen.min(axis=0) <= FOOTHOLD
        cause = chosen.argmin(axis=0)
        count = np.bincount(cause[away & blocked], minlength=len(names)) / max(away.sum(), 1)
        result = {n: float(c) for n, c in zip(names, count, strict=True) if c > 0}
        result["outgrown by a rival"] = float((away & ~blocked).sum() / max(away.sum(), 1))
        return result


def spread(standing: Standing, country: Country) -> Outcome:
    """Fronts leave each stronghold at once and stop at ground they cannot keep."""
    stands = standing.stands
    lasts, strength, starts = stands.lasts, stands.strength, stands.starts
    count = lasts.sum(axis=0)
    only = lasts.argmax(axis=0)
    size = count.size
    cells = np.arange(size)
    winner = np.full(size, -1)
    arrival = np.zeros(size)
    held = (count == 1) & starts[only, cells]
    winner[held] = only[held]
    links, lengths = country.neighbours()
    cost = np.full(size, np.inf)
    cost[held] = 0
    pace = country.toll / np.maximum(strength, 1e-6)
    sure = held.copy()

    def race(heap):
        while heap:
            t, i, k = heappop(heap)
            if t > cost[i] or winner[i] != k:
                continue
            for j, length in zip(links[i].tolist(), lengths.tolist(), strict=True):
                if j < 0 or sure[j] or not lasts[k, j]:
                    continue
                reach = t + 0.5 * length * (pace[k, i] + pace[k, j])
                if reach < cost[j]:
                    cost[j], winner[j] = reach, k
                    heappush(heap, (reach, j, k))

    # Only the edge of a stronghold can send anything out.
    near = np.where(links >= 0, ~sure[np.maximum(links, 0)], False).any(axis=1)
    heap = [(0.0, int(i), int(winner[i])) for i in np.flatnonzero(sure & near)]
    heapify(heap)
    race(heap)
    # Contested ground no front reached goes to whichever member can start there
    # and is strongest over the whole of it.
    while True:
        open_ground = (winner < 0) & (count > 0) & (lasts & starts).any(axis=0)
        if not open_ground.any():
            break
        labels, total = ndi.label(country.grid(open_ground, False), structure=np.ones((3, 3)))
        label = labels.ravel()[country.cells]
        rank = np.where(lasts & starts, strength, 0)
        for body in range(1, total + 1):
            inside = np.flatnonzero(label == body)
            k = int(rank[:, inside].sum(axis=1).argmax())
            i = inside[rank[k, inside].argmax()]
            winner[i], cost[i] = k, 0.0
            race([(0.0, int(i), k)])
        sure = winner >= 0
    left = winner < 0
    winner[left] = stands.pioneer[left]
    arrival[np.isfinite(cost)] = cost[np.isfinite(cost)]
    return Outcome(standing, country, winner, stands.member[winner, cells], arrival)


def develop(
    g: Ground, country: Country, favour: Field | float = 1.0, assembly: Assembly | None = None
) -> Outcome:
    return spread(Standing.judge(g, assembly or Assembly.all(), favour), country)


SOILS = (
    "bare rock", "thin stony soil", "salt crust", "peat", "wet clay", "black earth",
    "bottomland", "sour sand", "red earth", "desert ground", "brown earth",
)


def soil_kind(o: Outcome, silt_m: Field, river_m: Field) -> Indices:
    """Name the finished soil from its measured properties."""
    g, s = o.standing.ground, o.soil
    index = {name: i for i, name in enumerate(SOILS)}
    tests = [
        ("bare rock", g.mantle_m + s.organic_m < 0.08),
        ("salt crust", g.salt > 0.55),
        ("peat", (s.organic_m > 0.32) & (s.wet > 0.45)),
        ("thin stony soil", g.mantle_m < 0.30),
        ("wet clay", s.wet > 0.55),
        ("black earth", (s.fertility > 0.62) & (s.organic_m > 0.09) & (s.leach < 0.25)
         & (silt_m > 0.35)),
        ("bottomland", river_m > 0.5),
        ("desert ground", s.organic_m < 0.022),
        ("sour sand", s.fertility < 0.20),
        ("red earth", (g.summer_c + g.winter_c > 38) & (s.leach > 0.25)),
    ]
    result = np.full(len(g), index["brown earth"])
    for name, test in reversed(tests):
        result[test] = index[name]
    return result
