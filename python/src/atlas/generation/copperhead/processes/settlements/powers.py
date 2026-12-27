"""The realms, peoples and faiths whose plans reach a country, on the map or far off it."""

from collections.abc import Iterator, Mapping
from dataclasses import dataclass
from functools import cached_property
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.ventures import TRADES
from atlas.generation.copperhead.products.civilization import Civilization
from atlas.generation.copperhead.products.cultures.people import Cultures, People
from atlas.generation.copperhead.products.cultures.traits import (
    Faith,
    MagicStance,
    Refuge,
    WarStance,
)
from atlas.generation.copperhead.products.realms import Realm, Realms
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Subject

# A realm sends its people several weeks for something it badly wants.
CARRIED_M = 800_000.0
# Share of a people's living at which a trade is as common among them as among peoples at large.
USUAL_SHARE = 0.25
# Every people does a little of everything.
ODD_JOBS = 0.05


@dataclass(frozen=True)
class Power:
    """One realm, with the people and faith that decide what it does with its country."""

    realm: Subject[Realm]
    people: People | None
    faith: Faith | None

    @property
    def id(self) -> UUID:
        return self.realm.id

    @property
    def name(self) -> str:
        return self.realm.domain.name

    @property
    def ground(self) -> Geometry:
        return self.realm.geometry

    @property
    def border_m(self) -> float:
        return self.ground.boundary.length

    def border_within(self, country: Geometry) -> Geometry:
        return self.ground.boundary.intersection(country)

    @property
    def rivals(self) -> tuple[UUID, ...]:
        return self.realm.domain.rivals

    @property
    def population(self) -> int:
        return self.realm.domain.population

    @property
    def reach_m(self) -> float:
        """How far an officer's word carries from the seat."""
        return 1_000.0 * self.people.authority.reach_km if self.people else 0.0

    @property
    def refuge(self) -> Refuge:
        return self.people.war.refuge if self.people else Refuge.NONE

    @property
    def aggressive(self) -> bool:
        if self.people is None:
            return False
        return self.people.war.stance in (WarStance.CONQUER, WarStance.RAID)

    @property
    def takes_tolls(self) -> bool:
        return self.people is not None and self.people.trade.tolls

    def stance(self, craft: Craft) -> MagicStance:
        if self.people is None:
            return MagicStance.TOLERATED
        stances = {p.craft: p.stance for p in self.people.magic.crafts}
        return stances.get(craft, MagicStance.TOLERATED)

    def practises(self, craft: Craft) -> bool:
        focus = self.realm.domain.magic_focus
        return focus == craft.value or self.stance(craft) is MagicStance.PRACTISED


@dataclass(frozen=True)
class Powers:
    """Everyone the parent map knows, whether or not they stand inside the new one."""

    realms: tuple[Power, ...]
    faiths: dict[UUID, Faith]
    peoples: dict[UUID, People]

    @classmethod
    def known(
        cls,
        realms: Realms | None,
        cultures: Cultures,
    ) -> "Powers":
        peoples = {p.id: p.people for p in cultures.roster}
        faiths = {f.id: f for f in cultures.faiths}
        held = [r for r in realms.polities.resolved if not r.geometry.is_empty] if realms else []
        powers = tuple(
            Power(
                r,
                peoples.get(r.domain.primary_culture) if r.domain.primary_culture else None,
                faiths.get(r.domain.primary_faith) if r.domain.primary_faith else None,
            )
            for r in held
        )
        return cls(powers, faiths, peoples)

    def holding(self, at: Geometry) -> Power | None:
        return next((p for p in self.realms if p.ground.intersects(at)), None)

    def pairs(self) -> Iterator[tuple[Power, Power]]:
        by_id = {p.id: p for p in self.realms}
        for power in self.realms:
            for rival in power.rivals:
                if rival in by_id:
                    yield power, by_id[rival]


@dataclass(frozen=True)
class Folk:
    """Who lives where, so that two peoples use the same ground differently."""

    peoples: Mapping[UUID, People]
    civil: Civilization

    @cached_property
    def owners(self) -> tuple[People | None, ...]:
        """The people of each town that country looks to."""
        return tuple(self.peoples.get(h.culture) if h.culture else None for h in self.civil.hearths)

    def leaning(self, reason: str) -> Field:
        """How far the local people live by this trade, against peoples in general."""
        trades = TRADES.get(reason)
        if trades is None:
            return np.ones(self.civil.hearth.shape)
        shares = [
            ODD_JOBS + sum(p.livelihood.share(t) for t in trades) if p else USUAL_SHARE
            for p in self.owners
        ]
        known = np.array(shares)
        return self.civil.of_town(2 * known / (known + USUAL_SHARE), 1.0)
