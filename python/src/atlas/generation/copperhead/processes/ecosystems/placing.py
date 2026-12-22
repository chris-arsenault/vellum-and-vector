"""Give every family of landscapes its few great places, then gather lesser ones round them."""

from dataclasses import dataclass, field, replace
from functools import cached_property
from math import exp, pi, sqrt

import atlas_native
import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field, Indices, Mask, buffer, identity, key
from atlas.generation.copperhead.catalogues.ecosystems import (
    DIFFERENCES,
    EVERY,
    LANDSCAPES,
    WILDS,
    Controls,
    Magic,
    Traits,
    Wild,
)
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.country import Country, ramp
from atlas.generation.copperhead.families.places import REACH, Outlines, founded
from atlas.generation.copperhead.products.ecosystems import Gifts, Place
from atlas.generation.copperhead.subjects import Family, Subject

from .contest import Vigour
from .soil import Ground

# Share of a family's land that goes to its great places, and how each great
# place compares with the one before it.
GREAT_SHARE, STEP_DOWN = 0.75, 0.62
GREATS, LESSERS = (2, 3), (4, 6)
# How unevenly worlds favour one family over another, and one pairing over another.
WORLD_TASTE, PAIR_TASTE = 0.40, 0.35
# Lesser places gather within this many radii of a great one of their family.
GATHER = 4.0
# Great places of a family keep this many of their own radii apart, and lesser ones just clear.
APART, CLEAR = 3.2, 1.3
# A mark this much commoner under a kind than elsewhere is part of the kind.
EXPECTED = 3.0
# How much less a difference is worth each time another family has told it, and
# a kind each time its own family has.
TOLD, REPEATED = 0.6, 0.6
# How far a rare mark outranks a common one.
RARITY = 0.2
# The least a place's heart must show its difference, and how well its kind must do there.
LEAST_DIFFERENCE, SUITED = 0.30, 0.5
# A place that cannot grow to this share of its size has no room to be itself.
ROOM = 0.45
# Growth weaker than this does not hold ground.
LIVES = 0.12
# A kind has to do this well somewhere to be worth a place.
THRIVES = 0.3
# Half the width of a margin: a fixed part, and a part that grows with the place.
MARGIN_M, MARGIN_SHARE = 30_000.0, 0.20
# Ground over which a seat for a great or a lesser place is judged, as a share of its radius.
JUDGED = 0.25
# Distance within which a kind counts as common.
COMMON_M = 200_000.0
# How much rough country bends a border, and over what distance.
ROUGH, ROUGH_M = 0.17, 150_000.0
# Ground close to another place costs this much more to take.
CROWDED = 5.0
# Seats tried before a family goes without.
TRIES = 6
# Share of places that go to growth with magic in it, where the family can find any.
MAGICAL = 0.40
# How much less a place has to say when its magic is all that sets it apart.
ONLY_MAGIC = 0.5
# The least width of a place, against the smallest feature of the map.
REMARKED = 2.5


@dataclass(frozen=True)
class Ask:
    """One place a family still wants."""

    wild: Wild
    area_m2: float
    great: bool
    # Far from where its kind is common, instead of gathered near a great one.
    stray: bool = False
    # Whether the family looks for growth with magic in it first.
    magical: bool = False

    @property
    def radius_m(self) -> float:
        return sqrt(self.area_m2 / pi)


@dataclass(frozen=True)
class Offer:
    """What a pairing has to give anywhere on the map, without looking at each place."""

    # The best that any cell offers.
    best: float
    # All of it added up, and how much of that lies along the border of the map.
    total: float
    border: float

    @classmethod
    def of(cls, worth: Field, border: Mask) -> "Offer":
        return cls(float(worth.max()), float(worth.sum()), float(worth[border].sum()))

    def most(self, width: int) -> float:
        """The most a mean over so many cells each way can come to."""
        repeated = self.border * (width / 2 + 1) ** 2
        return min(self.best, (self.total + repeated) / width**2)


@dataclass(frozen=True)
class Pairing:
    """A kind of landscape on ground that would set it apart from its usual country."""

    kind: str
    sign: str
    # How strongly the kind shows the mark wherever it lives.
    usual: float
    offer: Offer

    @property
    def magic(self) -> Magic:
        return LANDSCAPES[self.kind].magic


@dataclass(frozen=True)
class Seat:
    promise: float
    kind: str
    sign: str
    cell: int

    @property
    def magic(self) -> Magic:
        return LANDSCAPES[self.kind].magic

    @property
    def plain(self) -> str:
        return LANDSCAPES[self.kind].plain


@dataclass(frozen=True)
class Claim:
    ask: Ask
    seat: Seat
    cells: Indices
    radius_m: float

    @property
    def family(self) -> str:
        return self.ask.wild.key

    @property
    def margin_m(self) -> float:
        return MARGIN_M + MARGIN_SHARE * self.radius_m


def share_out(wild: Wild, room_m2: float, chance: Stream) -> list[Ask]:
    """Divide one family's land steeply, so its places differ in size as well as kind."""
    steps = STEP_DOWN ** np.arange(chance.integers(GREATS[0], GREATS[1] + 1), dtype=np.float64)
    great = GREAT_SHARE * room_m2 * steps / steps.sum()
    count = chance.integers(LESSERS[0], LESSERS[1] + 1)
    sizes = np.array([exp(0.5 * chance.normal(0, 1)) for _ in range(count)])
    small = (1 - GREAT_SHARE) * room_m2 * sizes / sizes.sum()
    asks = [Ask(wild, v, great=True) for v in great.tolist()] + [
        Ask(wild, v, great=False, stray=k == 0) for k, v in enumerate(small.tolist())
    ]
    return [replace(a, magical=chance.uniform(0, 1) < MAGICAL) for a in asks]


@dataclass
class Ledger:
    """Ground as places claim it, one at a time and the greatest first."""

    country: Country
    vigour: Vigour
    signs: dict[str, Field]
    chances: dict[str, Stream]
    claims: list[Claim] = field(default_factory=list[Claim])

    @classmethod
    def opened(cls, country: Country, vigour: Vigour, signs: dict[str, Field]) -> "Ledger":
        source = identity(country.seed, "ecosystem places")
        chances = {w.key: Stream(key(source, w.key)) for w in WILDS}
        return cls(country, vigour, signs, chances)

    @cached_property
    def owner(self) -> Indices:
        return np.full(self.country.cells.size, -1, dtype=np.int64)

    @cached_property
    def near(self) -> Mask:
        """Room kept between a claimed border and the next place."""
        return np.zeros(self.country.cells.size, dtype=bool)

    @cached_property
    def rough(self) -> Field:
        return np.exp(ROUGH * self.country.pattern("place borders", ROUGH_M))

    def asks(self, controls: Controls) -> list[Ask]:
        """A family with little ground to live on gets less of the world."""
        taste: dict[str, float] = {}
        for w in WILDS:
            ground = float(np.max([self.vigour.of(k) for k in w.kinds], axis=0).mean())
            lean = exp(WORLD_TASTE * self.chances[w.key].normal(0, 1))
            taste[w.key] = w.breadth * sqrt(ground) * lean * w.wish(controls)
        land = controls.places * self.country.cells.size * self.country.cell_m2
        total = sum(taste.values())
        if total <= 0:
            return []
        asks = [
            a
            for w in WILDS
            if taste[w.key] > 0
            for a in share_out(w, land * taste[w.key] / total, self.chances[w.key])
        ]
        return sorted(asks, key=lambda a: (not a.great, -a.area_m2))

    @cached_property
    def pairings(self) -> dict[str, list[Pairing]]:
        """Every kind with every mark that is unusual for it."""
        return {w.key: [p for kind in self.kinds(w) for p in self.marks(kind)] for w in WILDS}

    def kinds(self, wild: Wild) -> list[str]:
        """What this world can grow of a family, with every magic that changes it here."""
        found = [
            name
            for name, m in LANDSCAPES.items()
            if m.plain in wild.kinds or (m.magic and m.plain in wild.stirred)
        ]
        return [k for k in found if self.vigour.best(k) >= THRIVES]

    def marks(self, kind: str) -> list[Pairing]:
        doing, magic = self.vigour.found[kind], LANDSCAPES[kind].magic
        fit, result = doing.fit, list[Pairing]()
        for sign, field_ in self.signs.items():
            mark, source = field_[doing.cells], DIFFERENCES[sign].magic
            if source is not None:
                # Magic says something about a place only when the growth has taken it up.
                usual = 0.0 if source in magic else 1.0
            else:
                usual = float((fit * mark).sum() / fit.sum())
                if usual >= min(0.5, EXPECTED * float(field_.mean())):
                    usual = 1.0
            if usual < 1:
                worth = fit * np.maximum(mark - usual, 0)
                offer = Offer.of(worth, self.country.border[doing.cells])
                result.append(Pairing(kind, sign, usual, offer))
        return result

    def worth(self, p: Pairing) -> Field:
        return self.vigour.of(p.kind) * np.maximum(self.signs[p.sign] - p.usual, 0)

    def room(self, ask: Ask) -> Field:
        """Free ground at the right distance from the rest of the family."""
        room = np.where((self.owner < 0) & ~self.near, 1.0, 0.0)
        kin = [c for c in self.claims if c.family == ask.wild.key]
        away = {id(c): self.country.distance(c.seat.cell) for c in kin}
        for c in kin:
            clear = CLEAR * (ask.radius_m + c.radius_m)
            apart = APART * max(ask.radius_m, c.radius_m) if ask.great else clear
            room *= ramp((away[id(c)] - 0.7 * apart) / (0.3 * apart))
        greats = [away[id(c)] / (GATHER * c.radius_m) for c in kin if c.ask.great]
        # Magic rises where it will, and its places cannot gather.
        if greats and not ask.great and not ask.magical:
            reach = np.min(greats, axis=0)
            room *= ramp(reach - 0.6) if ask.stray else ramp((1.3 - reach) / 0.6)
        return room

    @cached_property
    def rarity(self) -> dict[str, float]:
        return {k: max(float(v.mean()), 1e-3) ** -RARITY for k, v in self.signs.items()}

    def luck(self, ask: Ask) -> list[tuple[float, Pairing]]:
        """How much each pairing appeals, wherever it might stand, from the most to the least."""
        chance = self.chances[ask.wild.key]
        width = self.country.width(JUDGED * ask.radius_m)
        kin = [c.seat for c in self.claims if c.family == ask.wild.key]
        told = [c.seat.sign for c in self.claims]
        used = [c.seat.magic for c in self.claims]
        found: list[tuple[float, Pairing]] = []
        for p in self.pairings[ask.wild.key]:
            if bool(p.magic) != ask.magical:
                continue
            # Each pairing has its own luck, and a kind already told has less to add.
            luck = exp(PAIR_TASTE * chance.normal(0, 1))
            plain = LANDSCAPES[p.kind].plain
            luck *= REPEATED ** sum(s.plain == plain for s in kin) * TOLD ** told.count(p.sign)
            if p.magic:
                luck *= TOLD ** used.count(p.magic)
            if DIFFERENCES[p.sign].magic is not None:
                luck *= ONLY_MAGIC
            luck *= self.rarity[p.sign]
            if not any(s.sign == p.sign for s in kin):
                found.append((luck, p))
        return sorted(found, key=lambda pair: -pair[0] * pair[1].offer.most(width))

    def seats(self, ask: Ask) -> list[Seat]:
        """The most promising pairings, each on its best free seat."""
        room = self.room(ask)
        width = self.country.width(JUDGED * ask.radius_m)
        found: list[Seat] = []
        for luck, p in self.luck(ask):
            # Judging a seat over the ground round it can only lower its promise.
            if len(found) == TRIES and luck * p.offer.most(width) <= found[-1].promise:
                break
            # The ground round a seat can be better than the seat, but a place starts where it lives.
            fit = self.vigour.of(p.kind)
            around = self.country.blur(self.worth(p), JUDGED * ask.radius_m)
            worth = np.where(fit > LIVES, around * room, 0.0)
            if ask.stray and not ask.magical:
                worth = worth * (1 - self.country.blur(fit, COMMON_M))
            cell = int(worth.argmax())
            found.append(Seat(worth.item(cell) * luck, p.kind, p.sign, cell))
            found = sorted(found, key=lambda s: -s.promise)[:TRIES]
        return found

    def grow(self, seat: Seat, area_m2: float) -> Indices:
        """Take the kindest ground outward from the seat until the place has its size."""
        c = self.country
        fit, mark = self.vigour.of(seat.kind), self.signs[seat.sign]
        pace = c.toll * self.rough * (1.6 - mark) / np.maximum(fit, 0.05)
        pace = np.where(self.near, CROWDED * pace, pace)
        pace = np.where((self.owner < 0) & (fit > LIVES), pace, 0.0)
        count = max(round(area_m2 / c.cell_m2), 1)
        taken = atlas_native.claim_ground(c.graph, buffer(pace), seat.cell, count)
        return np.array(taken, dtype=np.int64)

    def itself(self, claim: Claim) -> bool:
        """Whether a place has the room, the growth and the difference it was chosen for."""
        heart = claim.cells[: max(claim.cells.size // 3, 1)]
        shown = float(self.signs[claim.seat.sign][heart].mean())
        suited = float(self.vigour.of(claim.seat.kind)[heart].mean())
        held = claim.cells.size * self.country.cell_m2
        roomy = held >= ROOM * claim.ask.area_m2
        if claim.ask.magical and not claim.ask.great:
            # A lesser place is as small as its magic, if the map can still show it.
            roomy = held >= (REMARKED * self.country.chart.resolve_m) ** 2
        return roomy and shown >= LEAST_DIFFERENCE and suited >= SUITED

    def settle(self, ask: Ask) -> bool:
        """Seat one place, and say whether there was anywhere for it."""
        for seat in self.seats(ask):
            if seat.promise <= 0 or self.owner[seat.cell] >= 0:
                continue
            cells = self.grow(seat, ask.area_m2)
            claim = Claim(ask, seat, cells, sqrt(cells.size * self.country.cell_m2 / pi))
            if not self.itself(claim):
                continue
            self.owner[cells] = len(self.claims)
            self.claims.append(claim)
            self.near |= self.beside(claim)
            return True
        return False

    def beside(self, claim: Claim) -> Mask:
        """Ground within the margin of a place, or its own."""
        held = np.zeros(self.country.cells.size, dtype=bool)
        held[claim.cells] = True
        return self.country.beyond(held, claim.margin_m) < claim.margin_m


def gifts(claim: Claim, vigour: Vigour, g: Ground) -> Gifts:
    """A place is as sour, salt, wet and shaded as the ground at its middle."""
    versions = vigour.version(claim.seat.kind)[claim.cells]
    usual = EVERY.members[int(np.bincount(versions).argmax())]
    t: Traits[float] = usual.traits
    bases, salt, wet = (float(np.median(v[claim.cells])) for v in (g.bases, g.salt, g.wet))
    return Gifts(bases, salt, wet, t.shade, t.drift, usual.sends)


def places(ledger: Ledger, g: Ground, controls: Controls) -> Family[Place]:
    """Settle every ask in turn and give what was claimed its outline."""
    for ask in ledger.asks(controls):
        if not ledger.settle(ask) and ask.magical:
            ledger.settle(replace(ask, magical=False))
    c = ledger.country
    reach = REACH * max((claim.margin_m for claim in ledger.claims), default=0.0)
    exposed = np.zeros(c.shape, dtype=bool)
    exposed.ravel()[c.cells] = True
    outlines = Outlines(c.grid, exposed, c.wraps, reach)
    x, y = c.points
    made: list[Subject[Place]] = []
    for claim in ledger.claims:
        held = np.zeros(c.cells.size, dtype=bool)
        held[claim.cells] = True
        seat = claim.seat
        place = Place(
            claim.family,
            seat.kind,
            seat.sign,
            claim.ask.great,
            claim.cells.size * c.cell_m2,
            claim.margin_m,
            gifts(claim, ledger.vigour, g),
        )
        uid = identity(c.seed, f"place/{claim.family}/{seat.sign}")
        point = geo.Point(x.item(seat.cell), y.item(seat.cell))
        made.append(founded(uid, place, point, outlines.around(c.mask(held))))
    return Family(subjects=tuple(made))
