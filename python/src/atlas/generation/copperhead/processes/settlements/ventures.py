"""Places founded because someone, often far away, wants a particular thing that is here."""

from collections.abc import Iterator
from dataclasses import dataclass, replace
from functools import cached_property
from math import sqrt
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import Point

from atlas.generation.copperhead.arrays import Field, Mask, identity, key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.settlements import SettlementRole as Role
from atlas.generation.copperhead.catalogues.ventures import FROM_SEA, TAKINGS, Aim, Part, works_role
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.processes.cultures.sampling import touched
from atlas.generation.copperhead.products.cultures.traits import (
    ClergyOrder,
    Faith,
    MagicStance,
    Refuge,
)
from atlas.generation.copperhead.spatial import Geometry

from .ground import Haunt, LocusKind, PhysicalLocus
from .land import Road, busy, rise
from .powers import CARRIED_M, Power, Powers
from .surroundings import Surroundings

# People a rich source, a great shrine or a prized herd supports when the whole world wants it.
WORKS_PEOPLE = 1_800.0
CRAFT_PEOPLE = 3_000.0
PILGRIM_PEOPLE = 2_200.0
TAKING_PEOPLE = 700.0
HIDDEN_PEOPLE = 260.0
TOLL_PEOPLE = 1_600.0
PROVISION_PEOPLE = 2_000.0
# Where goods change between barge and cart, every load is unpacked, stored and packed again. That
# takes three times the hands that a passing ship needs.
TRANSFER_PEOPLE = 6_000.0
# A realm keeps about one person in a hundred under arms along its borders.
UNDER_ARMS = 0.01
# Lords, courts, markets and crafts gather about a tenth of a district's people in its seat.
SEAT_SHARE = 0.1
# Fewer than this cannot keep a court or a weekly market.
LEAST_SEAT = 300.0
# A district below another is about half as wide, down to a market a day's walk from its villages.
DISTRICT_STEP = 0.5
MARKET_DAY_M = 25_000.0
# Country feeds this many people per km2 where it is poorest and where it is best. Where few can
# live, a place of a given size matters over more ground, and shows on a broader map.
POOR_KM2, GOOD_KM2 = 2.0, 30.0
# An army marches this far from home before its threat halves.
CAMPAIGN_M = 250_000.0
# Border country a garrison answers for, and the length its riders patrol between posts.
MARCHES_M = 25_000.0
PATROL_M = 100_000.0
# Guard kept on a quiet border, against one an enemy stands across.
QUIET_GUARD = 0.25
# A district shows on a map that can draw it at least this many times wider than its finest detail.
LEGIBLE = 10.0
# Ground this poor for its purpose founds nothing.
HOPELESS = 0.02
# Country people on each square kilometre where the civilization field is at its strongest.
WELL_SETTLED_KM2 = 40.0
# Share of a great river's flow that carries laden barges.
BARGES = 0.05
# Share of travellers to a greater town who do their business at a market on the way.
STOPPING = 0.7
# A market town gathers this close to where its paths meet.
MEETING_M = 3_000.0
# Workers live within an easy walk of what they work.
WALK_M = 3_000.0
# Divers and fishers sail this far out and are home by night.
BOAT_M = 15_000.0
# Beds of one good closer together than this are worked from one town.
FIELD_M = 12_000.0
# Founders accept a shared site almost as good as their own best.
GOOD_ENOUGH = 0.5
# Founders weigh sites steeply: one half as good is chosen an eighth as often.
JUDGEMENT = 3
# People of a realm halfway to sending its scholars and pilgrims anywhere.
GREAT_REALM = 100_000.0
# A lake this wide saves carters about as much walking as loading a boat costs them.
FERRIED_M = 15_000.0
# One household in thirty about a lake lives by its boats and landings.
BOATMEN = 0.03
# Ships that put in here use whichever landing is best within this distance.
ROADSTEAD_M = 10_000.0
# A strait that both shores can watch.
STRAIT_M = 15_000.0
# Magic weaker than this is not worth a school.
WORKABLE = 0.3
# Loads go out by the nearest road or landing.
OUTLET_M = 20_000.0


@dataclass(frozen=True)
class Venture:
    """One actor's reason to found one place, before it has a site."""

    id: UUID
    aim: Aim
    role: Role
    people: float
    worth: Field
    why: str
    tag: str | None = None
    once: bool = False
    """One place in the world answers this. A finer map does not found a second."""

    @property
    def demand(self) -> Field:
        """People who would settle for this at each cell."""
        return self.people * self.worth / float(self.worth.max())


@dataclass(frozen=True)
class Founded:
    """A place, and everyone whose reasons met there. The first reason is the strongest."""

    at: Point
    cell: tuple[int, int]
    ventures: tuple[Venture, ...]
    breadth_m: float

    @property
    def id(self) -> UUID:
        return self.ventures[0].id

    @property
    def role(self) -> Role:
        return self.ventures[0].role

    @property
    def people(self) -> float:
        return sum(v.people for v in self.ventures)


@dataclass(frozen=True)
class Prospectus:
    """Every venture the known world would send into one map."""

    seed: int
    frame: Geometry
    land: Surroundings
    powers: Powers
    resolve_m: float

    def ventures(self) -> tuple[Venture, ...]:
        found = [
            *self.works(),
            *self.crafts(),
            *self.holy_places(),
            *self.takings(),
            *self.garrisons(),
            *self.tolls(),
            *self.ports_of_call(),
            *self.lake_landings(),
            *self.seats(),
        ]
        return tuple(v for v in found if v.people > 0 and v.worth.max() > HOPELESS)

    # The ground they choose from.

    @cached_property
    def inside(self) -> Mask:
        return np.asarray(geo.contains_xy(self.frame, *self.land.lines), dtype=bool)

    @cached_property
    def homes(self) -> Field:
        """Ground a village can stand on, better beside water and a way out."""
        land = self.land
        out = np.minimum(land.from_road_m, land.shore_m)
        ease = 0.6 + 0.2 * land.waterside + 0.2 * np.exp(-((out / OUTLET_M) ** 2))
        return self.inside * land.buildable * ease * (1 - land.dread)

    @cached_property
    def camps(self) -> Field:
        """Ground people put up with for something they badly want."""
        return self.inside * land_or_ice(self.land) * (0.3 + 0.7 * self.land.buildable)

    def near(self, shape: Geometry, reach_m: float) -> Field:
        cells = touched(self.land.grid, [shape]) > 0
        if shape.area:
            cells |= geo.contains_xy(shape, *self.land.lines)
        return np.exp(-((self.land.distance_to(cells) / reach_m) ** 2))

    @cached_property
    def realms(self) -> dict[UUID, Field]:
        lines = self.land.lines
        return {
            p.id: geo.contains_xy(p.ground, *lines).astype(np.float64) for p in self.powers.realms
        }

    def inland(self, power: Power) -> Field:
        return self.realms[power.id]

    def name(self, aim: Aim, *what: object) -> UUID:
        return identity(self.seed, "/".join(["venture", aim.value, *(str(w) for w in what)]))

    # What the world wants from here.

    def works(self) -> Iterator[Venture]:
        """The best beds of each good that some city lacks or already deals in."""
        beds: dict[str, list[PhysicalLocus]] = {}
        for locus in self.land.loci:
            here = locus.kind is LocusKind.RESOURCE and self.frame.covers(Point(locus.point))
            if here and self.workable(locus):
                beds.setdefault(locus.tag, []).append(locus)
        for material, loci in sorted(beds.items()):
            field, richness = richest(loci)
            at = Point(field[0].point)
            demand, buyer = self.land.civil.nearest_want(material, field[0].point)
            if buyer is None:
                continue
            holder = self.powers.holding(at)
            by = f" for {holder.name}" if holder else ""
            town, sea = buyer.name, material in FROM_SEA
            near = self.near(geo.MultiPoint([x.point for x in field]), BOAT_M if sea else WALK_M)
            yield Venture(
                self.name(Aim.WORK, material, *map(round, field[0].point)),
                Aim.WORK,
                works_role(material),
                WORKS_PEOPLE * demand * richness,
                near * (self.homes * self.near_shore if sea else self.camps),
                f"works {material.lower()}{by}, bought by {town}",
                material,
            )

    def workable(self, bed: PhysicalLocus) -> bool:
        """Beds in deep water too far out for a day's sail are left alone."""
        offshore = self.sailing_m.item(self.land.ground.cell_of(bed.point))
        return offshore <= (BOAT_M if bed.tag in FROM_SEA else WALK_M)

    @cached_property
    def sailing_m(self) -> Field:
        return self.land.distance_to(self.land.dry)

    @cached_property
    def near_shore(self) -> Field:
        return np.exp(-((self.land.shore_m / WALK_M) ** 2))

    def crafts(self) -> Iterator[Venture]:
        """Where a magic rises, its nearest great practitioners build, at home or abroad."""
        for craft, field in self.land.magic.items():
            if craft is Craft.HALLOWED:
                continue
            for holder, held in self.countries():
                strength = float((field * held).max())
                if strength < WORKABLE:
                    continue
                if holder and holder.stance(craft) is MagicStance.REFUSED:
                    continue
                r, c = np.unravel_index(int((field * held).argmax()), field.shape)
                x, y = self.land.lines
                pull, power = self.practitioner(craft, Point(x[r, c], y[r, c]), holder)
                if power is None:
                    continue
                host = holder.name if holder else "no realm"
                where = "" if power is holder else f" on the land of {host}"
                yield Venture(
                    self.name(Aim.CRAFT, power.id, craft.value, host, *self.sheet),
                    Aim.CRAFT,
                    Role.ARCANE_PORT,
                    CRAFT_PEOPLE * strength * pull,
                    held * field**2 * self.homes,
                    f"works {craft.value} for {power.name}{where}",
                )

    @cached_property
    def sheet(self) -> tuple[int, ...]:
        return tuple(round(edge) for edge in self.frame.bounds)

    def countries(self) -> Iterator[tuple[Power | None, Field]]:
        """Each realm's share of the map, then the land nobody holds."""
        free = self.inside.astype(np.float64)
        for power in self.powers.realms:
            held = self.inland(power) * self.inside
            free = free * (1 - held)
            if held.any():
                yield power, held
        if free.any():
            yield None, free

    def practitioner(
        self, craft: Craft, at: Point, holder: Power | None
    ) -> tuple[float, Power | None]:
        """The realm with most to gain. One that works the craft at home needs no other."""
        if holder and holder.practises(craft):
            return great(holder), holder
        best, chosen = 0.0, None
        for power in self.powers.realms:
            pull = great(power) * float(np.exp(-power.ground.distance(at) / CARRIED_M))
            if power.practises(craft) and pull > best:
                best, chosen = pull, power
        return best, chosen

    def holy_places(self) -> Iterator[Venture]:
        """A faith keeps its shrine in the open. Where the holy is refused, believers hide."""
        for shrine in self.land.loci:
            at = Point(shrine.point)
            if shrine.kind is not LocusKind.SANCTUARY or not self.frame.covers(at):
                continue
            power = self.powers.holding(at)
            uid = self.name(Aim.WORSHIP, *map(round, shrine.point))
            near = self.near(at, WALK_M)
            if power and power.stance(Craft.HALLOWED) is MagicStance.REFUSED:
                hidden = near * self.camps * (0.2 + 0.8 * self.land.quiet)
                why = f"keeps holy ground in secret, forbidden by {power.name}"
                people = HIDDEN_PEOPLE * shrine.strength
                yield Venture(uid, Aim.HIDE, Role.MONASTERY, people, hidden, why)
                continue
            faith = power.faith if power else self.local_faith(at)
            monks = faith is not None and faith.order is ClergyOrder.MONASTIC
            believers = power.population if power else 0
            reach = 0.2 + 0.8 * believers / (believers + GREAT_REALM)
            why = f"holy ground of {faith.name}" if faith else "holy ground of no single faith"
            yield Venture(
                uid,
                Aim.WORSHIP,
                Role.MONASTERY if monks else Role.SANCTUARY,
                PILGRIM_PEOPLE * reach * shrine.strength,
                near * self.camps,
                why,
            )

    def local_faith(self, at: Point) -> Faith | None:
        """Where no realm rules, holy ground belongs to the faith of the nearest town."""
        town = self.land.civil.town_at(*self.land.ground.cell_of((at.x, at.y)))
        return self.powers.faiths.get(town.faith) if town and town.faith else None

    def takings(self) -> Iterator[Venture]:
        """Each animal population is worth one place, for the best thing people get from it."""
        for haunt in self.land.haunts:
            offers = [v for trait in haunt.traits if (v := self.taking(haunt, trait))]
            if offers:
                yield max(offers, key=lambda v: v.people)

    def taking(self, haunt: Haunt, trait: str) -> Venture | None:
        taking = TAKINGS.get(trait)
        shape = part_of(haunt, taking.at) if taking else None
        if taking is None or shape is None or not shape.intersects(self.frame):
            return None
        near = self.near(shape.intersection(self.frame), WALK_M)
        hidden = taking.role in (Role.BANDIT_TOWN, Role.MONASTERY)
        ground = self.camps * (0.1 + 0.9 * self.land.quiet) if hidden else self.camps
        if taking.at == Part.EDGE:
            ground = ground * (1 - self.near(haunt.home, 1.0))
        return Venture(
            self.name(Aim.TAKE, haunt.id, trait, *self.sheet),
            Aim.HIDE if hidden else Aim.TAKE,
            taking.role,
            TAKING_PEOPLE * taking.worth * (0.3 + 0.7 * self.reached(near)),
            near * ground,
            f"{taking.why} the {haunt.title.lower()}",
            once=True,
        )

    def reached(self, near: Field) -> float:
        """How well towns and roads reach the best of this ground."""
        return float((near * self.land.peopled).max())

    # What the powers want of it.

    def garrisons(self) -> Iterator[Venture]:
        """Each realm posts its soldiers along the borders its enemies would come over."""
        for power in self.powers.realms:
            fronts = [(r, *front(power, r)) for p, r in self.powers.pairs() if p is power]
            quiet = QUIET_GUARD * power.border_m
            watched = quiet + sum(line.length * threat for _, line, threat in fronts)
            if not fronts:
                continue
            army = power.population * UNDER_ARMS
            refuge = power.refuge
            land = self.land
            ways_in = 0.15 + land.roadside + 0.6 * land.steep_country
            stand = self.inland(power) * ways_in * self.strongpoints(refuge) * self.camps
            for rival, line, threat in fronts:
                for post in posts(line.intersection(self.frame)):
                    at = post.centroid
                    yield Venture(
                        self.name(Aim.GUARD, power.id, rival.id, round(at.x), round(at.y)),
                        Aim.GUARD,
                        Role.FORTRESS,
                        army * post.length * threat / watched,
                        self.near(post, MARCHES_M / 2) * stand,
                        f"{power.name} watches {rival.name}",
                    )

    def strongpoints(self, refuge: Refuge) -> Field:
        """Where a people makes its stand is a matter of custom."""
        land = self.land
        if refuge is Refuge.HILLS:
            return 0.2 + 0.8 * land.steep_country
        if refuge is Refuge.WATER:
            return 0.2 + 0.8 * land.waterside
        return np.ones(land.shape)

    def tolls(self) -> Iterator[Venture]:
        """A realm that lives by tolls sits where ships must pass close to its shore."""
        land = self.land
        if not land.lanes:
            return
        reach = max(1, round(STRAIT_M / land.step_m))
        sea = ~land.dry
        shut = rise(land.around_mean(land.dry.astype(np.float64), reach), 0.35, 0.65)
        for lane in land.lanes:
            narrow = self.near(lane.line, land.step_m) * sea * shut * self.inside
            if narrow.max() <= 0 or busy(lane.traffic) <= 0:
                continue
            watched = land.around(narrow, STRAIT_M / 2) * self.near_shore * self.homes
            for power in self.powers.realms:
                if not (power.takes_tolls):
                    continue
                worth = watched * self.inland(power)
                if worth.max() <= 0:
                    continue
                goods = lane.goods[0].lower() if lane.goods else "trade"
                yield Venture(
                    self.name(Aim.TOLL, power.id, *map(round, lane.line.bounds)),
                    Aim.TOLL,
                    Role.HARBOR,
                    TOLL_PEOPLE * busy(lane.traffic) * float(narrow.max()),
                    worth,
                    f"{power.name} takes toll of ships carrying {goods}",
                )

    def ports_of_call(self) -> Iterator[Venture]:
        """Crews need water, stores and repairs, and someone settles to sell them."""
        calling: dict[tuple[float, float], list[Road]] = {}
        for lane in self.land.lanes:
            for at in lane.calls:
                if self.frame.covers(Point(at)):
                    calling.setdefault(at, []).append(lane)
        for at, lanes in calling.items():
            greatest = max(lanes, key=lambda lane: lane.traffic)
            goods = greatest.goods[0].lower() if greatest.goods else "trade"
            barges = all(lane.river for lane in lanes)
            # Where barges meet ships, the harbour lives by both.
            ships = busy(sum(lane.traffic for lane in lanes if not lane.river))
            loads = busy(sum(lane.traffic for lane in lanes if lane.river))
            banks = np.exp(-((self.land.river_m / WALK_M) ** 2)) if barges else self.near_shore
            yield Venture(
                self.name(Aim.PROVISION, *map(round, at)),
                Aim.PROVISION,
                Role.RIVER_HUB if barges else Role.HARBOR,
                PROVISION_PEOPLE * ships + TRANSFER_PEOPLE * loads,
                self.near(Point(at), ROADSTEAD_M) * banks * self.homes,
                f"{goods} changes between barge and cart here"
                if barges
                else f"ships carrying {goods} put in for water and stores",
            )

    def lake_landings(self) -> Iterator[Venture]:
        """Goods cross a wide lake by boat, from landings a day's cart apart along its shore."""
        land = self.land
        names, count = ndi.label(~land.dry)
        names = np.asarray(names)
        sea = set(np.unique(names[land.marine]).tolist())
        cell = land.step_m**2
        reach = max(1, round(MARKET_DAY_M / 2 / land.step_m))
        around = (2 * reach + 1) ** 2 * cell / 1e6
        neighbours = WELL_SETTLED_KM2 * around * land.around_mean(land.life, reach)
        x, y = land.lines
        for lake, box in enumerate(ndi.find_objects(names), start=1):
            if lake in sea or lake > count:
                continue
            area = float((names[box] == lake).sum()) * cell
            wide = area / (area + FERRIED_M**2)
            shore = ndi.binary_dilation(names == lake) & land.dry & self.inside
            # Counted from one origin, so that a finer map names the same landings.
            east, north = (np.floor(axis[shore] / MARKET_DAY_M).astype(int) for axis in (x, y))
            for i, j in sorted(set(zip(east.tolist(), north.tolist(), strict=True))):
                here = np.zeros(land.shape, dtype=bool)
                here[shore] = (east == i) & (north == j)
                people = BOATMEN * wide * float(neighbours[here].mean())
                if people < 1:
                    continue
                near = np.exp(-((land.distance_to(here) / WALK_M) ** 2))
                yield Venture(
                    self.name(Aim.PROVISION, "lake", i, j),
                    Aim.PROVISION,
                    Role.HARBOR,
                    people,
                    near * self.near_shore * self.homes * (0.4 + 0.6 * land.shelter),
                    "boats load here to carry the country's goods over the lake",
                )

    def seats(self) -> Iterator[Venture]:
        """Each realm divides its country into districts, as wide as its officers can ride."""
        for power in self.powers.realms:
            if power.people is None or not power.ground.intersects(self.frame):
                continue
            yield from Districts(self, power).seats()


@dataclass(frozen=True)
class Districts:
    """One realm's towns of the middle rank, from provincial seats down to weekly markets."""

    prospectus: Prospectus
    power: Power

    @cached_property
    def meeting(self) -> Field:
        """Where a district can easily come together."""
        land = self.prospectus.land
        ways = 0.3 + 0.4 * land.roadside + 0.3 * land.waterside
        return self.prospectus.homes * ways * (0.2 + 0.8 * land.living)

    @cached_property
    def barges(self) -> Field:
        land = self.prospectus.land
        return land.around(land.river_share, WALK_M)

    def widths(self) -> Iterator[float]:
        people = self.power.people
        width = 2 * self.power.reach_m if people else MARKET_DAY_M
        finest = max(MARKET_DAY_M, LEGIBLE * self.prospectus.resolve_m)
        while width >= finest:
            yield width
            width *= DISTRICT_STEP

    def seats(self) -> Iterator[Venture]:
        """Towns stand where country paths meet, greatest first, and take the custom passing by."""
        land, p = self.prospectus.land, self.prospectus
        x, y = land.lines
        meeting = self.meeting * p.inland(self.power)
        stands = [(t.at.x, t.at.y) for t in land.towns]
        custom = land.paths.flow
        for rank, width in enumerate(self.widths()):
            free = np.ones(land.shape)
            for sx, sy in stands:
                free *= np.hypot(x - sx, y - sy) > width / 2
            while (choice := meeting * free * crowd(custom * free)).max() > HOPELESS**2:
                r, c = self.draw(choice, rank, len(stands))
                away = np.hypot(x - x[r, c], y - y[r, c])
                free *= away > width / 2
                people = SEAT_SHARE * WELL_SETTLED_KM2 * custom.item(r, c)
                if people < LEAST_SEAT:
                    continue
                stands.append((x[r, c].item(), y[r, c].item()))
                custom = land.paths.after_stop(custom, (r, c), STOPPING)
                what = "governs a province" if rank == 0 else "holds a district market"
                river = self.barges.item(r, c) > BARGES
                yield Venture(
                    p.name(Aim.GOVERN, self.power.id, round(x[r, c]), round(y[r, c])),
                    Aim.GOVERN,
                    Role.RIVER_HUB if river else Role.MARKET,
                    people,
                    meeting * np.exp(-((away / MEETING_M) ** 2)),
                    f"{what} for {self.power.name}",
                )

    def draw(self, choice: Field, rank: int, turn: int) -> tuple[int, int]:
        name = self.prospectus.name(Aim.GOVERN, self.power.id, rank, turn, *self.prospectus.sheet)
        return pick(choice, keyed(0, "district seat", [key(name, "seat")]).item(0))


def crowd(custom: Field) -> Field:
    """Towns grow up where most country people pass."""
    most = float(custom.max())
    return custom / most if most > 0 else custom


def pick(worth: Field, roll: float) -> tuple[int, int]:
    """Draw a cell, strongly favouring the best ground."""
    chances = ((worth.ravel() / float(worth.max())) ** JUDGEMENT).cumsum()
    cell = int(np.searchsorted(chances, roll * chances.item(-1), side="right"))
    r, c = divmod(min(cell, chances.size - 1), worth.shape[1])
    return r, c


def great(power: Power) -> float:
    people = power.population
    return people / (people + GREAT_REALM)


def front(power: Power, rival: Power) -> tuple[Geometry, float]:
    """The border an enemy would cross, and how near its armies are."""
    gap = power.ground.distance(rival.ground)
    bold = rival.aggressive
    near = 1 / (1 + (gap / CAMPAIGN_M) ** 2)
    line = power.border_within(rival.ground.buffer(gap + 2 * MARCHES_M))
    return line, near * (1.0 if bold else 0.6)


def posts(line: Geometry) -> Iterator[Geometry]:
    """Divide a border into the stretches that single garrisons patrol."""
    if line.length <= 0:
        return
    west, south, east, north = line.bounds
    across, up = (max(1, round(side / PATROL_M)) for side in (east - west, north - south))
    for i in range(across):
        for j in range(up):
            cell = geo.box(
                west + (east - west) * i / across,
                south + (north - south) * j / up,
                west + (east - west) * (i + 1) / across,
                south + (north - south) * (j + 1) / up,
            ).buffer(1.0)
            part = line.intersection(cell)
            if part.length > 0:
                yield part


def land_or_ice(land: Surroundings) -> Field:
    return np.maximum(land.open_land, 0.2 * land.above_water)


def part_of(haunt: Haunt, part: str) -> Geometry | None:
    if part in (Part.HOME, Part.EDGE):
        return haunt.home
    return haunt.parts.get(part) or haunt.parts.get(Part.HOME)


def richest(loci: list[PhysicalLocus]) -> tuple[list[PhysicalLocus], float]:
    """The best group of beds one town can work, best bed first."""
    best: list[PhysicalLocus] = []
    most = 0.0
    for heart in loci:
        at = Point(heart.point)
        group = [x for x in loci if at.distance(Point(x.point)) <= FIELD_M]
        total = 1 - float(np.prod([1 - 0.6 * x.strength for x in group]))
        if total > most:
            rest = [x for x in group if x is not heart]
            best, most = [heart, *rest], total
    return best, most


@dataclass(frozen=True)
class Settling:
    """Sites for the ventures, greatest first, sharing a place where their needs meet."""

    land: Surroundings
    resolve_m: float
    standing: frozenset[UUID]
    answered: frozenset[str] = frozenset()
    """Reasons that places on the parent map already answer."""

    def breadth(self, people: float, cell: tuple[int, int]) -> float:
        """Breadth of country a place matters to, which decides the maps that show it."""
        feeds = POOR_KM2 + (GOOD_KM2 - POOR_KM2) * self.land.living.item(cell)
        return 1_000.0 * sqrt(people / feeds)

    def found(self, ventures: tuple[Venture, ...]) -> tuple[Founded, ...]:
        ranked = sorted(
            (v for v in ventures if not self.settled(v)), key=lambda v: (-v.people, str(v.id))
        )
        rolls = keyed(0, "venture site", [key(v.id, "site") for v in ranked], 1)
        placed: list[Founded] = []
        # Everyone still looking for a site, by how well each cell suits them.
        others = np.zeros(self.land.shape)
        for venture in ranked:
            others += venture.demand
        for i, venture in enumerate(ranked):
            others -= venture.demand
            host = self.host(venture, placed)
            if host is None:
                if not self.served(venture):
                    placed.append(self.new(venture, others, rolls.item(i, 0)))
                continue
            old = placed[host]
            ventures_there = (*old.ventures, venture)
            people = sum(v.people for v in ventures_there)
            placed[host] = replace(
                old, ventures=ventures_there, breadth_m=self.breadth(people, old.cell)
            )
        return tuple(p for p in placed if p.breadth_m >= self.resolve_m)

    def settled(self, venture: Venture) -> bool:
        return venture.id in self.standing or (venture.once and venture.why in self.answered)

    def host(self, venture: Venture, placed: list[Founded]) -> int | None:
        """The place already founded that suits this venture nearly as well as its own best."""
        best = float(venture.worth.max())
        offers = [(venture.worth.item(p.cell), -i) for i, p in enumerate(placed)]
        if not offers:
            return None
        worth, i = max(offers)
        return -i if worth >= GOOD_ENOUGH * best else None

    @cached_property
    def built_ground(self) -> Mask:
        """Ground already occupied by standing towns' physical urban footprints."""
        occupied = np.zeros(self.land.shape, dtype=bool)
        x, y = self.land.lines
        for town in self.land.towns:
            radius_m = max(self.resolve_m, town.extent_m) if town.extent_m > 0.0 else 0.0
            if radius_m <= 0.0:
                continue
            occupied |= np.hypot(x - town.at.x, y - town.at.y) <= radius_m
        return occupied

    def served(self, venture: Venture) -> bool:
        """A standing town in the right spot (or whose built footprint covers it) takes up the work."""
        grid = self.land.ground
        best = float(venture.worth.max())
        threshold = GOOD_ENOUGH * best
        if self.built_ground.any() and bool((venture.worth[self.built_ground] >= threshold).any()):
            return True
        inside = [t for t in self.land.towns if self.on_map(t.at)]
        cells = [grid.cell_of((t.at.x, t.at.y)) for t in inside]
        return any(venture.worth.item(c) >= threshold for c in cells)

    def on_map(self, at: Point) -> bool:
        x, y = self.land.grid.x, self.land.grid.y
        return x.item(0) <= at.x <= x.item(-1) and y.item(0) <= at.y <= y.item(-1)

    def new(self, venture: Venture, others: Field, roll: float) -> Founded:
        """Settle on good ground outside standing urban footprints, better where others join."""
        worth = np.where(self.built_ground, 0.0, venture.worth)
        usable = worth if float(worth.max()) > 0.0 else venture.worth
        r, c = pick(usable * (1 + np.maximum(others, 0.0) / venture.people), roll)
        x, y = self.land.lines
        at = Point(x.item(r, c), y.item(r, c))
        return Founded(at, (r, c), (venture,), self.breadth(venture.people, (r, c)))
