"""Place great beasts and resident animals at the spots where they would change a journey."""

from collections.abc import Callable, Iterable
from dataclasses import dataclass

import numpy as np

from atlas.generation.copperhead.arrays import Field, Mask
from atlas.generation.copperhead.catalogues.wildlife import ANCHORS, Anchor
from atlas.generation.copperhead.catalogues.wildlife.roles import HERD, MEGAFAUNA, RUN
from atlas.generation.copperhead.products.biogeography import Animal, Population, Purpose

from .animals import KG_PER_TONNE, sized
from .found import Found
from .ground import FELT
from .maker import Maker

# Breadth of the ground each holds against the map, and the weight of one animal in tonnes.
BREADTHS = {MEGAFAUNA: (0.028, 0.055), "resident": (0.015, 0.032)}
TONNES = {MEGAFAUNA: (2.0, 60.0), "resident": (0.03, 0.9)}
SEA_TONNES, BIRD_TONNES = (2.0, 60.0), (0.0005, 0.012)
# Megafauna is at least this heavy. Ground that cannot feed animals this big has none.
LEAST_TONNES = 1.0
# Spots weighed for each reason, and how far apart they lie.
TRIED, APART = 4, 0.09
# Land cut off by the sea is an island worth its own animal between these shares of a map.
ISLAND = (0.0004, 0.02)
# Slopes against the usual slope of the land that make a cliff or a mountain.
SHEER = 3.0
# Landscapes felt less than this leave country quiet.
QUIET = 0.05


@dataclass(frozen=True)
class Territories:
    maker: Maker
    # Movements already placed, which draw animals of their own.
    movements: tuple[Found, ...]

    def at(self, role: str) -> Field:
        """The moments of the movements of one role, as spots worth one."""
        ground = self.maker.ground
        spots = np.zeros(ground.open.size)
        for f in self.movements:
            if f.role_key == role:
                spots[ground.cell(f.spot)] = 1.0
        return spots

    def fields(self) -> dict[str, Callable[[], Field]]:
        """How well each reason to be somewhere holds on every cell."""
        ground, passing = self.maker.ground, self.maker.traffic
        inputs = ground.inputs
        usual = max(float(np.median(ground.steep[ground.open])), 1e-9)
        width, step = ground.width, ground.level.step

        def steepness() -> Field:
            steep: Field = ground.level.blur(ground.steep, 2 * step) / usual / SHEER
            return np.minimum(steep, 1.0)

        def beside_land(values: Field, reach: float) -> Field:
            return np.where(ground.open, ground.level.blur(values, reach), 0.0)

        def island() -> Field:
            sizes = np.bincount(ground.lands, minlength=1) / ground.open.size
            sizes[0] = 0.0
            share = sizes[ground.lands]
            found = (share > ISLAND[0]) & (share < ISLAND[1]) & ground.open
            return np.where(found, 0.6, 0.0)

        def quiet() -> Field:
            presence = ground.presence
            fed = np.max([ground.food["grazer"], ground.food["browser"]], axis=0)
            return np.where(ground.open & (presence < QUIET), fed, 0.0) * 0.45

        def rich() -> Field:
            deep = np.minimum(-ground.heights / 300.0, 1.0)
            return np.where(ground.sea, (0.1 + inputs.rich_sea.ravel()) * deep, 0.0)

        tight = 1 / (1 + ground.room / (0.01 * width))
        return {
            "falls": lambda: self.at(RUN),
            "crossing": lambda: self.at(HERD),
            "pass": lambda: np.cbrt(passing * tight * steepness()) * ground.open,
            "waterhole": lambda: np.where(ground.open, 2 * ground.drought, 0.0)
            * np.minimum(4 * beside_land(inputs.wetland.ravel(), 2 * step), 1.0),
            "wallow": lambda: np.minimum(3 * ground.wet, 1.0) * passing**0.5 * ground.open,
            "island": island,
            "cliffs": lambda: steepness()
            * np.minimum(5 * beside_land(ground.sea * (0.1 + inputs.rich_sea.ravel()), 3 * step), 1.0),
            "magic": lambda: np.where(ground.spell > FELT, ground.spell, 0.0),
            "plain": quiet,
            "rich sea": rich,
        }  # fmt: skip

    def ground_for(self, anchor: Anchor) -> tuple[Field, Field]:
        """How well it feeds on each cell, and what it costs to cross."""
        ground = self.maker.ground
        if anchor.at_sea:
            water = ground.sea.astype(np.float64)
            return water, water
        eats = [anchor.feeds] if anchor.feeds else list(ground.food)
        fed = np.max([ground.food[k] for k in eats], axis=0)
        return np.maximum(fed, ground.spell), ground.walking

    def animal(self, anchor: Anchor, seat: int, held: Mask, heavy: float) -> Animal:
        bestiary = self.maker.bestiary
        if not anchor.walks:
            weights = SEA_TONNES if anchor.at_sea else BIRD_TONNES
            magic = () if anchor.at_sea else self.maker.ground.magic(seat)
            kg = KG_PER_TONNE * sized(*weights, heavy)
            return Animal(anchor.feeds, "nothing", "", kg, magic, anchor.body)
        feeds = anchor.feeds or bestiary.feeding(held)
        # Running fish and passing herds feed a hunter that its own ground could not.
        most = anchor.plenty * bestiary.room(held, feeds)
        kg = min(KG_PER_TONNE * sized(*TONNES[anchor.role], heavy), most)
        return Animal(feeds, bestiary.hardship(held), "", kg, self.maker.ground.magic(seat))

    def settle(self, anchor: Anchor, seat: int, worth: float) -> Found | None:
        maker, ground = self.maker, self.maker.ground
        uid = maker.uid(anchor.role, seat)
        wide, heavy = maker.draw(uid, 2)
        area_m2 = (sized(*BREADTHS[anchor.role], wide) * ground.width) ** 2
        held = ground.grown(seat, f"range/{uid}", area_m2, *self.ground_for(anchor))
        body = ground.outline(held, at_sea=anchor.at_sea)
        if body.is_empty:
            return None
        animal = self.animal(anchor, seat, held, heavy)
        if anchor.role == MEGAFAUNA and animal.kg < LEAST_TONNES * KG_PER_TONNE:
            return None
        population = Population(
            anchor.role,
            animal,
            Purpose(anchor.use, anchor.because),
            maker.bestiary.where(seat, on_land=not anchor.at_sea),
            maker.xy(seat),
            maker.seats(uid, anchor.role, held, ground.steep),
        )
        return Found(maker.subject(uid, population, body), (), worth, follows=anchor.follows)

    def options(self, role: str) -> Iterable[Found]:
        ground, fields = self.maker.ground, self.fields()
        for anchor in ANCHORS.values():
            if anchor.role != role:
                continue
            values = fields[anchor.key]()
            for seat in ground.peaks(anchor.key, values, TRIED, APART * ground.width):
                if found := self.settle(anchor, seat, values.item(seat)):
                    yield found
