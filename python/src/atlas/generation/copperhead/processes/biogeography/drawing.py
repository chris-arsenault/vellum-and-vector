"""Draw which populations a map has: where they live, how they lie, and what is true of them."""

from collections import Counter
from collections.abc import Iterable
from dataclasses import dataclass
from math import exp
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.catalogues.wildlife import (
    AIR,
    LAND,
    REALMS,
    TRAITS,
    WATER,
    Form,
    Trait,
)
from atlas.generation.copperhead.chance import keyed, ranked
from atlas.generation.copperhead.country import ramp
from atlas.generation.copperhead.products.biogeography import Population

from .ground import Ground

# Populations a map shows where all of it is country they can use.
POPULATIONS = 17
# Breadth of the greatest home against the map, for scattered and for massed animals, and how
# fast the rest shrink.
WIDE, CLOSE, SHRINKS = 0.125, 0.085, 0.42
# Share of a map each realm needs before it holds all the populations it could.
ENOUGH = {LAND: 0.2, AIR: 0.2, WATER: 0.15}
# How likely a trait stays once another population here has it.
AGAIN = 0.08
# How much likelier animals are to change the world than only to matter in it.
SHAPES = 1.9
# Chance of a third trait.
THIRD = 0.45


@dataclass(frozen=True)
class Plan:
    """A population before it has found its country."""

    uid: UUID
    realm: str
    form: Form
    traits: tuple[Trait, ...]
    home_m: float


def realms(ground: Ground, source: UUID) -> list[str]:
    """The realm of each population to come, in the order they choose their country."""
    usable = {
        LAND: float(ground.open.mean()),
        AIR: float(ground.open.mean()),
        WATER: float(ground.sea.mean()),
    }
    found = [
        r.key
        for r in REALMS.values()
        for _ in range(round(POPULATIONS * r.share * min(usable[r.key] / ENOUGH[r.key], 1.0)))
    ]
    draws = keyed(0, "animal realms", [key(source, "order")], max(len(found), 1)).ravel()
    return [found[i] for i in np.argsort(draws[: len(found)]).tolist()]


def told(uid: UUID, realm: str, form: Form, used: Counter[str]) -> tuple[Trait, ...]:
    """Two or three facts. How an animal lies tilts the odds and never settles them."""
    scales = 2 * np.array([form.gathered, form.roaming, form.bold]) - 1
    odds = {
        i: (
            t,
            exp(float(scales @ np.array(t.tilt)))
            * AGAIN ** used[t.key]
            * (SHAPES if t.shapes_land else 1.0),
        )
        for i, t in enumerate(TRAITS.values())
        if realm in t.realms
    }
    order = ranked(0, "animal traits", [(key(uid, "traits"), odds)])[0]
    count = 3 if keyed(0, "animal traits", [key(uid, "count")]).item() < THIRD else 2
    # What it does to the land comes first, since anyone there would say it first.
    return tuple(sorted(order[:count], key=lambda t: not t.shapes_land))


def plans(ground: Ground, known: Iterable[Population]) -> list[Plan]:
    """The greatest first. A finer map has fewer to add where it was given many."""
    bounds = "/".join(f"{b:.0f}" for b in ground.scale.bounds)
    source = identity(ground.inputs.seed, f"animals/{bounds}")
    given = list(known)
    used = Counter(k for p in given for k in p.trait_keys)
    waiting = realms(ground, source)
    for p in given:
        if p.realm_key in waiting:
            waiting.remove(p.realm_key)
    made: list[Plan] = []
    for k, realm in enumerate(waiting):
        uid = identity(source, str(k))
        # Extremes are likelier than the middle of each scale.
        scales = ramp(keyed(0, "animal form", [key(uid, "form")], 3).ravel())
        form = Form(*scales.tolist())
        traits = told(uid, realm, form, used)
        used.update(t.key for t in traits)
        breadth = form.between(WIDE, CLOSE) * (k + 1) ** -SHRINKS
        made.append(Plan(uid, realm, form, traits, breadth * ground.width))
    return made
