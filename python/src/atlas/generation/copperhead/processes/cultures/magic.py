"""Polymorphic seven-craft magic practice evolution."""

from dataclasses import dataclass

from atlas.generation.copperhead.catalogues.cultures.domains import (
    MAGIC_TRADITIONS,
    MagicSignals,
    MagicTradition,
)
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.products.cultures.people import People
from atlas.generation.copperhead.products.cultures.traits import (
    Cause,
    CraftPractice,
    Domain,
    MagicProfile,
    MagicStance,
)

from .chance import Luck
from .livelihood import habitat_bias

ADOPT_THRESHOLD = 0.24
KEEP_THRESHOLD = 0.14
REFUSE_THRESHOLD = 0.55
REFUSE_CLOSURE_MIN = 0.32
REFUSE_AFFINITY_MIN = 0.06
TABOO_WAVE_MIN = 0.20
PERVASIVE_MIN = 0.34
MAX_WORKERS = 0.032
MAX_UNIT = 1.0


def empty_magic() -> MagicProfile:
    return MagicProfile(crafts=(), pervasive=None)


@dataclass(frozen=True)
class _MagicStep:
    person: People
    signals: MagicSignals
    foe_crafts: frozenset[Craft]
    era: int
    luck: Luck

    def evaluate(
        self,
        tradition: MagicTradition,
        prev: CraftPractice | None,
    ) -> tuple[CraftPractice | None, Cause | None]:
        bias = habitat_bias(self.person.affinity, self.person.land)
        base_aff = tradition.affinity(self.person.land, bias, self.signals)
        affinity = (
            max(
                0.0,
                min(
                    MAX_UNIT, base_aff + self.luck.wave(f"mag.{tradition.craft.value}", scale=0.12)
                ),
            )
            if base_aff > 0.0
            else 0.0
        )
        roll = self.luck.unit(f"magic.{tradition.craft.value}")
        if self._refuses(tradition.craft, affinity, prev, roll):
            return self._refusal(tradition.craft, affinity, prev)
        if affinity <= 0.0 and prev is None:
            return None, None
        return self._practice_or_fade(tradition, affinity, prev, roll)

    def _refuses(
        self,
        craft: Craft,
        affinity: float,
        prev: CraftPractice | None,
        roll: float,
    ) -> bool:
        was_refused = prev is not None and prev.stance is MagicStance.REFUSED
        strict = self.person.faith.jealous or self.person.homeland.closure >= REFUSE_CLOSURE_MIN
        if not strict:
            return False
        if was_refused and (craft in self.foe_crafts or affinity >= REFUSE_AFFINITY_MIN):
            return True
        if craft in self.foe_crafts and roll < REFUSE_THRESHOLD:
            return True
        taboo = self.luck.wave(f"taboo.{craft.value}", scale=0.35)
        return (
            self.person.faith.jealous
            and affinity >= ADOPT_THRESHOLD
            and taboo >= TABOO_WAVE_MIN
            and roll < REFUSE_THRESHOLD
        )

    def _refusal(
        self,
        craft: Craft,
        affinity: float,
        prev: CraftPractice | None,
    ) -> tuple[CraftPractice, Cause | None]:
        entry = CraftPractice(craft, MagicStance.REFUSED, 0.0, "taboo", affinity)
        changed = prev is None or prev.stance is not MagicStance.REFUSED
        cause = (
            Cause(self.era, Domain.MAGIC, f"refused_{craft.value}", "foe_craft_taboo")
            if changed
            else None
        )
        return entry, cause

    def _practice_or_fade(
        self,
        tradition: MagicTradition,
        affinity: float,
        prev: CraftPractice | None,
        roll: float,
    ) -> tuple[CraftPractice | None, Cause | None]:
        was_active = prev is not None and prev.stance is MagicStance.PRACTISED
        threshold = KEEP_THRESHOLD if was_active else ADOPT_THRESHOLD
        if affinity >= threshold and (was_active or roll < 0.30 + 0.70 * affinity):
            intensity = min(MAX_UNIT, 0.6 * affinity + 0.4 * (prev.intensity if prev else affinity))
            workers = min(MAX_WORKERS, 0.004 + 0.024 * intensity)
            entry = CraftPractice(
                tradition.craft,
                MagicStance.PRACTISED,
                workers,
                tradition.keeper(self.signals),
                intensity,
            )
            cause = (
                Cause(self.era, Domain.MAGIC, f"adopted_{tradition.craft.value}", "local_media_fit")
                if not was_active
                else None
            )
            return entry, cause
        if was_active:
            return (
                CraftPractice(tradition.craft, MagicStance.TOLERATED, 0.0, "remnant", affinity),
                Cause(
                    self.era,
                    Domain.MAGIC,
                    f"faded_{tradition.craft.value}",
                    "media_or_support_lost",
                ),
            )
        return None, None


def step_magic(
    person: People,
    era: int,
    luck: Luck,
    foe_crafts: frozenset[Craft],
) -> tuple[MagicProfile, tuple[Cause, ...]]:
    """Advance magic adoption, refusal and pervasive urban craft using polymorphic laws."""
    step = _MagicStep(person, _signals(person), foe_crafts, era, luck)
    prev_map = {item.craft: item for item in person.magic.crafts}
    updated: list[CraftPractice] = []
    causes: list[Cause] = []

    for tradition in MAGIC_TRADITIONS:
        entry, cause = step.evaluate(tradition, prev_map.get(tradition.craft))
        if entry is not None:
            updated.append(entry)
        if cause is not None:
            causes.append(cause)

    practised = [item for item in updated if item.stance is MagicStance.PRACTISED]
    return MagicProfile(crafts=tuple(updated), pervasive=_pick_pervasive(practised)), tuple(causes)


def _signals(person: People) -> MagicSignals:
    live = person.livelihood
    return MagicSignals(
        density_km2=live.density_km2,
        mobility=live.mobility,
        openness=person.trade.openness,
        rule_levels=person.authority.levels,
        war_freq=person.war.frequency,
        clergy_share=person.faith.clergy_share,
        smelts="smelting" in live.techniques,
        seafaring="seafaring" in live.techniques,
    )


def _pick_pervasive(practised: list[CraftPractice]) -> Craft | None:
    if not practised:
        return None
    strongest = max(practised, key=lambda item: item.intensity)
    return strongest.craft if strongest.intensity >= PERVASIVE_MIN else None
