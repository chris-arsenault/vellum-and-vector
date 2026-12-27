"""Deterministic chance helper and deduplicated NameForge naming via atlas_native."""

from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from types import MappingProxyType
from uuid import UUID

import atlas_native

from atlas.generation.copperhead.arrays import key as make_key
from atlas.generation.copperhead.chance import keyed, ranked
from atlas.generation.copperhead.products.cultures.people import Ending, People
from atlas.generation.copperhead.products.cultures.traits import Faith

DRIFTS: tuple[str, ...] = ("lenition", "fortition", "raise", "open", "palatalize", "apocope")
MAX_NAME_RETRIES = 12
_EMPTY_MAP: Mapping[str, float] = MappingProxyType({})

type _VoiceReq = tuple[str, str, str | None, str | None, list[tuple[str, float]]]
type _NamedItem = tuple[UUID, str, str, str | None, str | None, list[tuple[str, float]]]


def _unit_key(seed: int, era: int, scope: str, label: str) -> int:
    return make_key(seed, f"cultures.u/{era}/{scope}/{label}")


def _wave_keys(seed: int, era: int, scope: str, root: str, label: str) -> tuple[int, int, int]:
    ancestral_scope = root or scope
    return (
        make_key(seed, f"cultures.anc/{ancestral_scope}/{label}"),
        make_key(seed, f"cultures.br/{scope}/{label}"),
        make_key(seed, f"cultures.era/{era // 3}/{scope}/{label}"),
    )


def _combine_wave(slow: float, branch: float, era_drift: float) -> float:
    return 0.45 * (2.0 * slow - 1.0) + 0.35 * (2.0 * branch - 1.0) + 0.20 * (2.0 * era_drift - 1.0)


@dataclass(frozen=True)
class LuckSpec:
    """Pre-fetch specification for one scoped Luck handle."""

    scope: str
    root: str = ""
    unit_keys: tuple[str, ...] = ()
    wave_keys: tuple[str, ...] = ()


@dataclass(frozen=True)
class Luck:
    """Scoped deterministic draws and correlated multi-octave cultural noise."""

    seed: int
    era: int
    scope: str
    root: str = ""
    _units: Mapping[str, float] = field(default=_EMPTY_MAP, compare=False, repr=False)
    _waves: Mapping[str, float] = field(default=_EMPTY_MAP, compare=False, repr=False)

    def unit(self, label: str) -> float:
        cached = self._units.get(label)
        if cached is not None:
            return cached
        k = _unit_key(self.seed, self.era, self.scope, label)
        return float(keyed(0, "cultures.unit", [k], 1).item(0))

    def signed(self, label: str) -> float:
        """Zero-centered draw on [-1, 1]."""
        return 2.0 * self.unit(label) - 1.0

    def wave(self, label: str, *, scale: float = 0.20) -> float:
        """Three-octave correlated cultural noise: ancestral drift + branch bias + era shock.

        Related branches share the slow ancestral octave so lineages stay recognizable,
        while local branch and era octaves create genuine divergence on comparable ground.
        """
        cached = self._waves.get(label)
        if cached is not None:
            return scale * cached
        keys = list(_wave_keys(self.seed, self.era, self.scope, self.root, label))
        vals = keyed(0, "cultures.wave", keys, 1).ravel()
        return scale * _combine_wave(float(vals[0]), float(vals[1]), float(vals[2]))

    def pick_index(self, label: str, weights: Sequence[float]) -> int:
        options = {idx: (idx, float(w)) for idx, w in enumerate(weights) if w > 0.0}
        if not options:
            return 0
        row_key = make_key(self.seed, f"cultures.pick/{self.era}/{self.scope}/{label}")
        order = ranked(0, "cultures.pick", [(row_key, options)])[0]
        return order[0] if order else 0


def preload_lucks(seed: int, era: int, specs: Sequence[LuckSpec]) -> dict[str, Luck]:
    """Batch-fetch unit and 3-octave wave draws for many scopes in at most two FFI calls."""
    if not specs:
        return {}

    unit_keys_set: dict[int, None] = {}
    wave_keys_set: dict[int, None] = {}
    for spec in specs:
        for label in spec.unit_keys:
            unit_keys_set[_unit_key(seed, era, spec.scope, label)] = None
        for label in spec.wave_keys:
            for wk in _wave_keys(seed, era, spec.scope, spec.root, label):
                wave_keys_set[wk] = None

    unit_list = list(unit_keys_set)
    unit_vals: dict[int, float] = {}
    if unit_list:
        drawn = keyed(0, "cultures.unit", unit_list, 1).ravel()
        unit_vals = dict(zip(unit_list, drawn.tolist(), strict=True))

    wave_list = list(wave_keys_set)
    wave_vals: dict[int, float] = {}
    if wave_list:
        drawn = keyed(0, "cultures.wave", wave_list, 1).ravel()
        wave_vals = dict(zip(wave_list, drawn.tolist(), strict=True))

    result: dict[str, Luck] = {}
    for spec in specs:
        u_map = {
            label: unit_vals[_unit_key(seed, era, spec.scope, label)] for label in spec.unit_keys
        }
        w_map: dict[str, float] = {}
        for label in spec.wave_keys:
            k_anc, k_br, k_era = _wave_keys(seed, era, spec.scope, spec.root, label)
            w_map[label] = _combine_wave(wave_vals[k_anc], wave_vals[k_br], wave_vals[k_era])
        result[spec.scope] = Luck(
            seed,
            era,
            spec.scope,
            spec.root,
            _units=MappingProxyType(u_map),
            _waves=MappingProxyType(w_map),
        )
    return result


def naming_profiles() -> tuple[str, ...]:
    profiles = tuple(atlas_native.naming_profiles())
    return profiles or ("nordic",)


def _resolve_unique_names(
    items: Sequence[_NamedItem],
    taken: set[str],
) -> dict[UUID, str]:
    """Generate unique NameForge names with at most one batched retry call for collisions."""
    if not items:
        return {}
    initial_batch: list[_VoiceReq] = [
        (f"{prefix}/0", prof, drift, sub, blend) for _, prefix, prof, drift, sub, blend in items
    ]
    initial = atlas_native.culture_names(initial_batch)
    result: dict[UUID, str] = {}
    collisions: list[tuple[_NamedItem, str]] = []

    for item, candidate in zip(items, initial, strict=True):
        uid = item[0]
        if candidate not in taken:
            taken.add(candidate)
            result[uid] = candidate
        else:
            collisions.append((item, candidate))

    if not collisions:
        return result

    retry_batch: list[_VoiceReq] = [
        (f"{prefix}/{attempt}", prof, drift, sub, blend)
        for (_, prefix, prof, drift, sub, blend), _ in collisions
        for attempt in range(1, MAX_NAME_RETRIES + 1)
    ]
    retry_names = atlas_native.culture_names(retry_batch)

    for idx, (item, candidate) in enumerate(collisions):
        uid = item[0]
        start = idx * MAX_NAME_RETRIES
        attempts = retry_names[start : start + MAX_NAME_RETRIES]
        chosen = next(
            (name for name in attempts if name not in taken),
            f"{candidate}-{str(uid)[:4]}",
        )
        taken.add(chosen)
        result[uid] = chosen
    return result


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
    items: list[_NamedItem] = [
        (
            person.id,
            f"{seed}/{person.id}",
            person.language.profile,
            person.language.drift,
            person.language.substrate,
            list(person.language.blend),
        )
        for person in ordered
    ]
    result.update(_resolve_unique_names(items, taken))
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
    items: list[_NamedItem] = [
        (
            item.people_id,
            f"{seed}/end/{item.people_id}",
            item.profile or fallback,
            None,
            None,
            no_blend,
        )
        for item in gone
    ]
    return _resolve_unique_names(items, taken)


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
    items: list[_NamedItem] = []
    for faith in ordered:
        host = peoples.get(faith.origin) or peoples.get(faith.seat)
        prof = host.language.profile if host else fallback
        drift = host.language.drift if host else None
        items.append((faith.id, f"{seed}/faith/{faith.id}", prof, drift, None, no_blend))
    return _resolve_unique_names(items, set())
