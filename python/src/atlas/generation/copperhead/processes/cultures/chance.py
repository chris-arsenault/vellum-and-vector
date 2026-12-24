"""Deterministic chance helper and deduplicated NameForge naming via atlas_native."""

from collections.abc import Sequence
from dataclasses import dataclass
from uuid import UUID

import atlas_native

from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.products.cultures.people import Ending, People
from atlas.generation.copperhead.products.cultures.traits import Faith

DRIFTS: tuple[str, ...] = ("lenition", "fortition", "raise", "open", "palatalize", "apocope")
MAX_NAME_RETRIES = 12


@dataclass(frozen=True)
class Luck:
    """Scoped deterministic draws and correlated multi-octave cultural noise."""

    seed: int
    era: int
    scope: str
    root: str = ""

    def unit(self, key: str) -> float:
        return float(draws(self.seed, f"cultures.{self.era}.{self.scope}.{key}", 1).item(0))

    def signed(self, key: str) -> float:
        """Zero-centered draw on [-1, 1]."""
        return 2.0 * self.unit(key) - 1.0

    def wave(self, key: str, *, scale: float = 0.20) -> float:
        """Three-octave correlated cultural noise: ancestral drift + branch bias + era shock.

        Related branches share the slow ancestral octave so lineages stay recognizable,
        while local branch and era octaves create genuine divergence on comparable ground.
        """
        ancestral_scope = self.root or self.scope
        slow = (
            2.0 * float(draws(self.seed, f"cultures.anc.{ancestral_scope}.{key}", 1).item(0)) - 1.0
        )
        branch = 2.0 * float(draws(self.seed, f"cultures.br.{self.scope}.{key}", 1).item(0)) - 1.0
        era_bucket = self.era // 3
        era_drift = (
            2.0
            * float(draws(self.seed, f"cultures.era.{era_bucket}.{self.scope}.{key}", 1).item(0))
            - 1.0
        )
        return scale * (0.45 * slow + 0.35 * branch + 0.20 * era_drift)

    def pick_index(self, key: str, weights: Sequence[float]) -> int:
        total = sum(max(0.0, w) for w in weights)
        if total <= 0.0:
            return 0
        target = self.unit(key) * total
        acc = 0.0
        for idx, weight in enumerate(weights):
            acc += max(0.0, weight)
            if target <= acc:
                return idx
        return len(weights) - 1


def naming_profiles() -> tuple[str, ...]:
    profiles = tuple(atlas_native.naming_profiles())
    return profiles or ("nordic",)


def unique_names(
    peoples: Sequence[People],
    seed: int,
    pinned: dict[UUID, str],
) -> dict[UUID, str]:
    """Assign each people a guaranteed-unique NameForge name using drift, substrate and blend."""
    taken: set[str] = set(pinned.values())
    result: dict[UUID, str] = dict(pinned)
    ordered = sorted(
        (person for person in peoples if person.id not in result),
        key=lambda person: (person.birth.era, str(person.id)),
    )
    if not ordered:
        return result

    batch: list[tuple[str, str, str | None, str | None, list[tuple[str, float]]]] = [
        (
            f"{seed}/{person.id}/0",
            person.language.profile,
            person.language.drift,
            person.language.substrate,
            list(person.language.blend),
        )
        for person in ordered
    ]
    initial = atlas_native.culture_names(batch)

    for person, candidate in zip(ordered, initial, strict=True):
        chosen = _deduplicate(person, candidate, seed, taken)
        taken.add(chosen)
        result[person.id] = chosen
    return result


def unique_ending_names(
    gone: Sequence[Ending],
    taken_names: set[str],
    seed: int,
) -> dict[UUID, str]:
    """Assign absorbed/ended substrate peoples unique NameForge names using their voice profile."""
    if not gone:
        return {}
    taken = set(taken_names)
    fallback = naming_profiles()[0]
    no_blend: list[tuple[str, float]] = []
    batch: list[tuple[str, str, str | None, str | None, list[tuple[str, float]]]] = [
        (f"{seed}/end/{item.people_id}/0", item.profile or fallback, None, None, no_blend)
        for item in gone
    ]
    initial = atlas_native.culture_names(batch)
    result: dict[UUID, str] = {}
    for item, candidate in zip(gone, initial, strict=True):
        chosen = candidate
        if chosen in taken:
            for attempt in range(1, MAX_NAME_RETRIES + 1):
                retry_batch: list[
                    tuple[str, str, str | None, str | None, list[tuple[str, float]]]
                ] = [
                    (
                        f"{seed}/end/{item.people_id}/{attempt}",
                        item.profile or fallback,
                        None,
                        None,
                        no_blend,
                    )
                ]
                retry = atlas_native.culture_names(retry_batch)[0]
                if retry not in taken:
                    chosen = retry
                    break
            else:
                chosen = f"{candidate}-{str(item.people_id)[:4]}"
        taken.add(chosen)
        result[item.people_id] = chosen
    return result


def _deduplicate(person: People, candidate: str, seed: int, taken: set[str]) -> str:
    if candidate not in taken:
        return candidate
    lang = person.language
    blend = list(lang.blend)
    for attempt in range(1, MAX_NAME_RETRIES + 1):
        retry = atlas_native.culture_names(
            [(f"{seed}/{person.id}/{attempt}", lang.profile, lang.drift, lang.substrate, blend)]
        )[0]
        if retry not in taken:
            return retry
    return f"{candidate}-{str(person.id)[:4]}"


def unique_faith_names(
    faiths: Sequence[Faith],
    peoples: dict[UUID, People],
    seed: int,
) -> dict[UUID, str]:
    """Assign every independent faith a unique NameForge name using its origin/seat voice."""
    if not faiths:
        return {}
    ordered = sorted(faiths, key=lambda f: (f.era, str(f.id)))
    fallback = naming_profiles()[0]
    no_blend: list[tuple[str, float]] = []
    batch: list[tuple[str, str, str | None, str | None, list[tuple[str, float]]]] = []
    for faith in ordered:
        host = peoples.get(faith.origin) or peoples.get(faith.seat)
        prof = host.language.profile if host else fallback
        drift = host.language.drift if host else None
        batch.append((f"{seed}/faith/{faith.id}/0", prof, drift, None, no_blend))

    initial = atlas_native.culture_names(batch)
    taken: set[str] = set()
    result: dict[UUID, str] = {}
    for faith, cand in zip(ordered, initial, strict=True):
        chosen = cand
        attempt = 1
        while chosen in taken and attempt <= MAX_NAME_RETRIES:
            host = peoples.get(faith.origin) or peoples.get(faith.seat)
            prof = host.language.profile if host else fallback
            chosen = atlas_native.culture_names(
                [(f"{seed}/faith/{faith.id}/{attempt}", prof, None, None, no_blend)]
            )[0]
            attempt += 1
        if chosen in taken:
            chosen = f"{cand}-{str(faith.id)[:4]}"
        taken.add(chosen)
        result[faith.id] = chosen
    return result
