"""Give a great population its offshoots, on ground it could have reached and that changed it."""

from dataclasses import dataclass, replace

import numpy as np

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.wildlife.animals import BEAST
from atlas.generation.copperhead.catalogues.wildlife.roles import MEGAFAUNA, RESIDENT
from atlas.generation.copperhead.products.biogeography import Population, Purpose
from atlas.generation.copperhead.spatial import Geometry

from .found import Found
from .maker import Maker

# How far off kin settle, against the breadth of the ground they came from.
NEAREST, FURTHEST = 1.6, 4.5
# Ground of an offshoot against that of the population it left.
SMALLER = 0.3
TRIED = 5
# Kin of one population, at most.
MOST = 2
LEAST_KG = 5.0


@dataclass(frozen=True)
class Kin:
    maker: Maker
    # Ground that other animals already hold.
    held: tuple[Geometry, ...]

    def of(self, whole: Found) -> list[Found]:
        """Smaller populations of the same animal wherever different country has changed it."""
        maker, ground = self.maker, self.maker.ground
        source = whole.subject
        parent = source.domain
        if parent.animal.body_key != BEAST or parent.role_key != MEGAFAUNA:
            return []
        seat, breadth = ground.cell(source.centre), source.radii.extent_m
        away = ground.level.distance(seat)
        reached = np.isfinite(ground.arrival(seat, ground.walking))
        fed = ground.food[parent.animal.feeds]
        near = (away > NEAREST * breadth) & (away < FURTHEST * breadth) & reached
        made: list[Found] = []
        changed = {(parent.animal.copes, parent.animal.magic)}
        for spot in ground.peaks(f"kin/{source.id}", np.where(near, fed, 0.0), TRIED, 2 * breadth):
            uid = identity(source.id, f"kin/{len(made)}")
            area_m2 = SMALLER * breadth**2
            held = ground.grown(spot, f"range/{uid}", area_m2, fed, ground.walking)
            body = ground.outline(held)
            if body.is_empty or len(made) == MOST or any(g.intersects(body) for g in self.held):
                continue
            copes, magic = maker.bestiary.hardship(held), ground.magic(spot)
            kg = min(parent.animal.kg, maker.bestiary.room(held, parent.animal.feeds))
            if (copes, magic) in changed or kg < LEAST_KG:
                continue
            changed.add((copes, magic))
            because = (
                "Left the main population for magical growth"
                if magic != parent.animal.magic and magic
                else "An offshoot changed by harder country"
                if copes != "nothing"
                else "An offshoot in easier country"
            )
            population = Population(
                RESIDENT,
                replace(parent.animal, copes=copes, magic=magic, kg=kg),
                Purpose("kin", because),
                maker.bestiary.where(spot),
                maker.xy(spot),
                maker.seats(uid, RESIDENT, held, ground.steep),
                kin=source.id,
            )
            made.append(Found(maker.subject(uid, population, body), (), 0.0))
        return made
