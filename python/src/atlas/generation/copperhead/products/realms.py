"""Immutable M3 Ways, Trade & Realms products handed to inspection, refinement and M4-M6."""

from dataclasses import dataclass
from uuid import UUID

from shapely.geometry.base import BaseGeometry

from atlas.contracts import Record
from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.catalogues.realms import PolityForm, WayKind
from atlas.generation.copperhead.subjects import Family


@dataclass(frozen=True)
class TradeLedger:
    """Per-settlement economic profile derived from nearby resources, ecosystems and trade flows."""

    settlement_id: UUID
    exports: tuple[str, ...]
    imports: tuple[str, ...]
    strategic_resources: tuple[str, ...]
    prosperity: float
    trade_volume: float

    def facts(self) -> Record:
        """Compact structured economic record for map inspection and city composition."""
        return {
            "exports": list(self.exports),
            "imports": list(self.imports),
            "strategicResources": list(self.strategic_resources),
            "prosperity": round(self.prosperity, 2),
            "tradeVolume": round(self.trade_volume, 2),
        }


@dataclass(frozen=True)
class Way:
    """One physical travel or trade corridor linking two settlements."""

    id: UUID
    first: UUID
    second: UUID
    kind: WayKind
    length_km: float
    travel_days: float
    return_days: float
    traffic: float
    goods: tuple[str, ...] = ()
    hazard: float = 0.0
    hazard_note: str = ""
    engineered_by: UUID | None = None
    quality: float = 0.0
    crossings: tuple[str, ...] = ()
    calls: tuple[XY, ...] = ()
    """Where ships on a sea lane put in, other than at the towns it joins."""

    @property
    def asymmetric_ratio(self) -> float:
        """Ratio of slower to faster directional travel time (>1 on currents, winds or rivers)."""
        fast = max(0.05, min(self.travel_days, self.return_days))
        return max(self.travel_days, self.return_days) / fast

    def facts(self) -> Record:
        """Compact structured inspection record for corridor features."""
        return {
            "kind": self.kind.value,
            "first": str(self.first),
            "second": str(self.second),
            "lengthKm": round(self.length_km, 1),
            "travelDays": round(self.travel_days, 2),
            "returnDays": round(self.return_days, 2),
            "traffic": round(self.traffic, 2),
            "goods": list(self.goods),
            "hazard": round(self.hazard, 2),
            "hazardNote": self.hazard_note or None,
            "engineeredBy": str(self.engineered_by) if self.engineered_by is not None else None,
            "quality": round(self.quality, 2),
            "crossings": list(self.crossings),
        }


OVERLAND_WAY_KINDS: frozenset[WayKind] = frozenset(
    {
        WayKind.IMPERIAL_HIGHWAY,
        WayKind.TRADE_ROAD,
        WayKind.COUNTRY_ROAD,
        WayKind.CARAVAN_TRACK,
    }
)


@dataclass(frozen=True)
class Ways:
    """Scale-persistent corridor network and per-settlement economic trade ledgers."""

    routes: Family[Way]
    ledgers: tuple[TradeLedger, ...] = ()

    def ledger_of(self, settlement_id: UUID) -> TradeLedger | None:
        """Return the economic ledger for a settlement, if present."""
        return next((item for item in self.ledgers if item.settlement_id == settlement_id), None)

    def way_geometries(self) -> tuple[BaseGeometry, ...]:
        """Resolved corridor geometries for spatial proximity queries."""
        return tuple(subject.geometry for subject in self.routes.resolved)

    def traffic_values(self) -> tuple[float, ...]:
        """Traffic magnitudes across all resolved ways for cross-scale normalization."""
        return tuple(subject.domain.traffic for subject in self.routes.resolved)

    def overland_way_traffics(self) -> tuple[tuple[BaseGeometry, float], ...]:
        """Overland road geometries paired with traffic (excluding sea/coastal/river lanes)."""
        return tuple(
            (subject.geometry, subject.domain.traffic)
            for subject in self.routes.resolved
            if subject.domain.kind in OVERLAND_WAY_KINDS
        )


@dataclass(frozen=True)
class Realm:
    """One sovereign polity spanning one or more settlements with real geographic reach."""

    id: UUID
    name: str
    form: PolityForm
    capital_id: UUID
    settlement_ids: tuple[UUID, ...]
    contested_ids: tuple[UUID, ...] = ()
    primary_culture: UUID | None = None
    culture_shares: tuple[tuple[UUID, float], ...] = ()
    primary_faith: UUID | None = None
    faith_shares: tuple[tuple[UUID, float], ...] = ()
    population: int = 0
    urban_population: int = 0
    rural_population: int = 0
    wealth: float = 0.0
    reach_days: float = 0.0
    road_quality: float = 0.0
    maritime_share: float = 0.0
    strategic_goods: tuple[str, ...] = ()
    rivals: tuple[UUID, ...] = ()
    allies: tuple[UUID, ...] = ()
    glacier_adapted: bool = False
    magic_focus: str | None = None
    causes: tuple[str, ...] = ()

    @property
    def culture_count(self) -> int:
        return len(self.culture_shares)

    def controls(self, settlement_id: UUID) -> bool:
        return settlement_id in self.settlement_ids

    def facts(self) -> Record:
        """Compact structured inspection record for polity features."""
        return {
            "form": self.form.value,
            "capitalId": str(self.capital_id),
            "settlementCount": len(self.settlement_ids),
            "contestedCount": len(self.contested_ids),
            "population": self.population,
            "urbanPopulation": self.urban_population,
            "ruralPopulation": self.rural_population,
            "wealth": round(self.wealth, 2),
            "reachDays": round(self.reach_days, 2),
            "roadQuality": round(self.road_quality, 2),
            "maritimeShare": round(self.maritime_share, 2),
            "cultureCount": self.culture_count,
            "faithCount": len(self.faith_shares),
            "strategicGoods": list(self.strategic_goods),
            "rivalCount": len(self.rivals),
            "allyCount": len(self.allies),
            "glacierAdapted": self.glacier_adapted,
            "magicFocus": self.magic_focus,
            "causes": list(self.causes[:6]),
        }


@dataclass(frozen=True)
class Realms:
    """Scale-persistent sovereign polities, unclaimed seats and diffused settlement demographics."""

    polities: Family[Realm]
    unclaimed_ids: tuple[UUID, ...] = ()
    local_cultures: tuple[tuple[UUID, tuple[tuple[UUID, float], ...]], ...] = ()
    local_faiths: tuple[tuple[UUID, tuple[tuple[UUID, float], ...]], ...] = ()

    def realm_of(self, settlement_id: UUID) -> Realm | None:
        """Return the sovereign realm controlling a settlement, if any."""
        for subj in self.polities.resolved:
            if subj.domain.controls(settlement_id):
                return subj.domain
        return None

    def local_cultures_of(self, settlement_id: UUID) -> tuple[tuple[UUID, float], ...]:
        """Return post-history diffused cultural shares for a settlement, if recorded."""
        return next((sh for sid, sh in self.local_cultures if sid == settlement_id), ())

    def local_faiths_of(self, settlement_id: UUID) -> tuple[tuple[UUID, float], ...]:
        """Return post-history diffused faith shares for a settlement, if recorded."""
        return next((sh for sid, sh in self.local_faiths if sid == settlement_id), ())

    def polity_geometries(self) -> tuple[BaseGeometry, ...]:
        """Resolved realm territory polygons for regional containment queries."""
        return tuple(subject.geometry for subject in self.polities.resolved)
