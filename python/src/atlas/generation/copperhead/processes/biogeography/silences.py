"""Find the country no animal lives in: what none ever reached, and a few places they left."""

from dataclasses import dataclass
from math import sqrt

import numpy as np

from atlas.generation.copperhead.arrays import Mask, identity, key
from atlas.generation.copperhead.catalogues.ecosystems import LANDSCAPES
from atlas.generation.copperhead.catalogues.wildlife import REASONS, UNREACHED, Reason
from atlas.generation.copperhead.chance import Stream, ranked
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.products.biogeography import Silence
from atlas.generation.copperhead.products.ecosystems import Place
from atlas.generation.copperhead.subjects import Family, Radii, Subject

from .habitat import Habitat

# Landscapes that fell silent, from the fewest to the most.
SILENT = (1, 3)
# The least width of unreached country worth remarking on, against the smallest feature of a map.
REMARKED = 2.5


def possible(place: Place) -> list[Reason]:
    magical = bool(LANDSCAPES[place.kind].magic)
    return [
        r
        for r in REASONS
        if (not r.families or place.family in r.families) and (magical or not r.magical)
    ]


@dataclass(frozen=True)
class Silencing:
    habitat: Habitat
    # Ground some family of animals has reached.
    reached: Mask

    def unreached(self) -> list[Subject[Silence]]:
        habitat = self.habitat
        least = (REMARKED * habitat.resolve_m) ** 2
        made: list[Subject[Silence]] = []
        for i, held in enumerate(habitat.patches(habitat.open & ~self.reached, least)):
            body = habitat.outline(held)
            if body.is_empty:
                continue
            span = sqrt(np.count_nonzero(held) * habitat.cell_m2)
            uid = identity(habitat.inputs.seed, f"silence/{UNREACHED.key}/{i}")
            centre = body.representative_point()
            made.append(Subject(uid, centre, Radii(span, span), Silence(UNREACHED.key), body=body))
        return made

    def fallen(self) -> list[Subject[Silence]]:
        """Any landscape can fall silent, great or small, and each for a reason of its own."""
        source = identity(self.habitat.inputs.seed, "silent places")
        chance = Stream(key(source, "count"))
        places = [
            s for s in addressable(self.habitat.places) if self.reached[self.habitat.cell(s.centre)]
        ]
        options = {key(s.id, "silence"): (s, 1.0) for s in places}
        order = ranked(0, "silent places", [(key(source, "which"), options)])[0]
        told: set[str] = set()
        made: list[Subject[Silence]] = []
        for s in order[: chance.integers(SILENT[0], SILENT[1] + 1)]:
            fresh = [r for r in possible(s.domain) if r.key not in told]
            reason = chance.choice(fresh)
            told.add(reason.key)
            uid = identity(s.id, "silence")
            silence = Silence(reason.key, s.id)
            made.append(Subject(uid, s.centre, s.radii, silence, body=s.geometry))
        return made

    def found(self) -> Family[Silence]:
        return Family(subjects=(*self.unreached(), *self.fallen()))
