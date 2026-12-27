"""Explicit DAG cultural development chain with correlated noise and memetic diffusion.

Defined era order (acyclic within each era, building downstream on upstream):
  1. Livelihood (Land + prior Affinity + Trade pull)
  2. Magic Practice (Land + Livelihood + prior Affinity + War foes)
  3. Relations: Trade & War (Livelihood + Magic + prior Authority/Faith/Homeland + Neighbors)
  4. Authority & Labor (Livelihood + Trade + War + prior Faith/Built)
  5. Faith (Livelihood + Magic + Trade + War + Authority + Neighbors)
  6. Society: Kinship, Built Form, Homeland & Language (Livelihood + Trade + War + Authority + Faith)
  7. Affinity Shaping (Authority + War + Trade + Faith + Magic -> habitat & resource biases)
  8. Anisotropic Memetic Diffusion (graph Laplacian flow + frontier polarization + borrowing)
  9. Lineage (splits, conquest/union merges, tie refresh)
"""

from dataclasses import dataclass, replace
from uuid import UUID

from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls
from atlas.generation.copperhead.catalogues.cultures.domains import LIVINGS, MAGIC_TRADITIONS
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.products.cultures.people import Ending, People, Tie
from atlas.generation.copperhead.products.cultures.survey import Survey
from atlas.generation.copperhead.products.cultures.traits import Faith

from .authority import step_authority
from .chance import LuckSpec, preload_lucks
from .diffusion import diffuse_memes, shape_affinity
from .faith import step_faiths
from .lineage import LineageStep, found_world, step_lineage
from .livelihood import step_livelihood
from .magic import step_magic
from .relations import step_relations
from .society import step_society

ERAS = 10
MAX_CAUSES = 16


@dataclass(frozen=True)
class Society:
    """Developed peoples, their contact ties, independent faiths and ended lineages."""

    people: dict[UUID, People]
    ties: tuple[Tie, ...]
    faiths: dict[UUID, Faith]
    gone: tuple[Ending, ...]


def develop(survey: Survey, seed: int, options: CultureControls) -> Society:
    """Develop a world's peoples and independent faiths across bounded eras."""
    peoples, faiths, ties = found_world(survey, seed, options)
    protected = frozenset(origin.id for origin in options.origins)
    gone: list[Ending] = []

    for era in range(1, ERAS + 1):
        peoples, faiths = _advance_era(peoples, faiths, ties, era, seed)
        peoples, ties = step_lineage(peoples, ties, gone, LineageStep(survey, era, seed, protected))

    # Drop any faith orphaned by a final-era lineage ending/merge so downstream stages see only living faiths.
    living_faiths = {fid for person in peoples.values() for fid, _ in person.faith.shares}
    faiths = {fid: faith for fid, faith in faiths.items() if fid in living_faiths}
    return Society(people=peoples, ties=ties, faiths=faiths, gone=tuple(gone))


def _advance_era(
    peoples: dict[UUID, People],
    faiths: dict[UUID, Faith],
    ties: tuple[Tie, ...],
    era: int,
    seed: int,
) -> tuple[dict[UUID, People], dict[UUID, Faith]]:
    adj = _neighbors_of(peoples, ties)

    # Stages 1-4: Livelihood -> Magic -> Trade/War -> Authority (simultaneous across peoples).
    stage4_units = (
        *(f"magic.{t.craft.value}" for t in MAGIC_TRADITIONS),
        "war.riding",
        "war.riding.copy",
    )
    base_stage4_waves = (
        *(f"live.{w.key}" for w in LIVINGS),
        *(f"mag.{t.craft.value}" for t in MAGIC_TRADITIONS),
        *(f"taboo.{t.craft.value}" for t in MAGIC_TRADITIONS),
        "war.posture",
        "war.fort.doc",
        "auth.power",
        "auth.civic",
        "auth.ineq",
    )
    stage4_lucks = preload_lucks(
        seed,
        era,
        [
            LuckSpec(
                scope=str(uid),
                root=str(person.root),
                unit_keys=stage4_units,
                wave_keys=(
                    *base_stage4_waves,
                    *(f"tr.{nb.id}" for nb in adj.get(uid, ())),
                    *(f"host.{nb.id}" for nb in adj.get(uid, ())),
                ),
            )
            for uid, person in peoples.items()
        ],
    )
    stage4: dict[UUID, People] = {}
    for uid, person in peoples.items():
        nbs = adj.get(uid, ())
        luck = stage4_lucks[str(uid)]
        trade_pull = sum(link.trade for link in person.trade.links) / max(1, len(nbs))

        livelihood, _, c1 = step_livelihood(person, era, luck, trade_pull)
        p1 = replace(person, livelihood=livelihood)

        magic, c2 = step_magic(p1, era, luck, _foe_crafts(p1, nbs))
        p2 = replace(p1, magic=magic)

        trade, war, c3 = step_relations(p2, nbs, era, luck)
        p3 = replace(p2, trade=trade, war=war)

        authority, c4 = step_authority(p3, faiths[p3.faith.primary], era, luck)
        stage4[uid] = replace(
            p3,
            authority=authority,
            causes=(*person.causes, *c1, *c2, *c3, *c4)[-MAX_CAUSES:],
        )

    # Stage 5: Independent Faith spread, reforms, schisms and sacred seats.
    faith_profiles, next_faiths, faith_causes = step_faiths(stage4, faiths, ties, era, seed)
    stage5 = {
        uid: replace(
            person,
            faith=faith_profiles[uid],
            causes=(*person.causes, *faith_causes[uid])[-MAX_CAUSES:],
        )
        for uid, person in stage4.items()
    }

    # Stages 6-7: Society (kinship, built form, homeland, language) -> Affinity shaping.
    adj5 = _neighbors_of(stage5, ties)
    stage7_units = ("lang.drift",)
    stage7_waves = (
        "soc.corp",
        "soc.close",
        "aff.defend",
        "aff.el",
        "aff.wa",
        "aff.t",
        "aff.ar",
        "tr.metal",
        "tr.salt",
        "tr.timber",
        "tr.stone",
        "tr.sea",
    )
    stage7_lucks = preload_lucks(
        seed,
        era,
        [
            LuckSpec(
                scope=str(uid),
                root=str(person.root),
                unit_keys=stage7_units,
                wave_keys=stage7_waves,
            )
            for uid, person in stage5.items()
        ],
    )
    stage7: dict[UUID, People] = {}
    for uid, person in stage5.items():
        nbs = adj5.get(uid, ())
        luck = stage7_lucks[str(uid)]
        primary_faith = next_faiths[person.faith.primary]
        faith_host = stage5.get(primary_faith.origin) or stage5.get(primary_faith.seat)
        liturgical = faith_host.language.profile if faith_host else None

        built, homeland, language, c6 = step_society(person, nbs, liturgical, era, luck)
        p6 = replace(person, built=built, homeland=homeland, language=language)

        affinity, c7 = shape_affinity(p6, primary_faith, era, luck)
        stage7[uid] = replace(
            p6,
            affinity=affinity,
            causes=(*person.causes, *c6, *c7)[-MAX_CAUSES:],
        )

    # Stage 8: Anisotropic graph-Laplacian memetic diffusion across the contact network.
    diffused = diffuse_memes(stage7, ties, era, seed)
    return diffused, next_faiths


def _neighbors_of(
    peoples: dict[UUID, People],
    ties: tuple[Tie, ...],
) -> dict[UUID, tuple[People, ...]]:
    lists: dict[UUID, list[People]] = {uid: [] for uid in peoples}
    for tie in ties:
        if tie.first in peoples and tie.second in peoples:
            lists[tie.first].append(peoples[tie.second])
            lists[tie.second].append(peoples[tie.first])
    return {uid: tuple(items) for uid, items in lists.items()}


RIVAL_HOSTILITY = 0.26


def _foe_crafts(person: People, neighbors: tuple[People, ...]) -> frozenset[Craft]:
    rivals = set(person.war.foes) | {
        link.other for link in person.trade.links if link.hostility >= RIVAL_HOSTILITY
    }
    crafts: set[Craft] = set()
    for nb in neighbors:
        if nb.id in rivals:
            crafts.update(nb.active_crafts)
    return frozenset(crafts)
