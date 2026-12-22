"""Find the few rich landscapes that have no animals, each for a reason of its own."""

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues.ecosystems import LANDSCAPES
from atlas.generation.copperhead.catalogues.wildlife import REASONS, Reason
from atlas.generation.copperhead.chance import Stream, ranked
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.products.biogeography import Silence
from atlas.generation.copperhead.products.ecosystems import Place
from atlas.generation.copperhead.subjects import Family, Subject

from .ground import Ground

# Landscapes that fell silent, from the fewest to the most.
SILENT = (1, 3)


def possible(place: Place) -> list[Reason]:
    magical = bool(LANDSCAPES[place.kind].magic)
    return [
        r
        for r in REASONS
        if (not r.families or place.family in r.families) and (magical or not r.magical)
    ]


def silenced(ground: Ground, food: Field) -> Family[Silence]:
    """Silence is only strange where there is plenty to eat, so richer places are likelier."""
    source = identity(ground.inputs.seed, "silent places")
    chance = Stream(key(source, "count"))
    places = addressable(ground.living.places)
    options = {key(s.id, "silence"): (s, 0.05 + food.item(ground.cell(s.centre))) for s in places}
    order = ranked(0, "silent places", [(key(source, "which"), options)])[0]
    told: set[str] = set()
    made: list[Subject[Silence]] = []
    for s in order[: chance.integers(SILENT[0], SILENT[1] + 1)]:
        reason = chance.choice([r for r in possible(s.domain) if r.key not in told])
        told.add(reason.key)
        silence = Silence(reason.key, s.id)
        made.append(Subject(identity(s.id, "silence"), s.centre, s.radii, silence, body=s.geometry))
    return Family(subjects=tuple(made))
