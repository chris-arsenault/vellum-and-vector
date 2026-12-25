"""Immutable M2 Settlement products handed to Roads, Realms, Urban composition and inspection."""

from dataclasses import dataclass
from uuid import UUID

from atlas.contracts import Record
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementRole,
    SettlementTier,
    SiteSupports,
)
from atlas.generation.copperhead.subjects import Family


@dataclass(frozen=True)
class SiteCause:
    """Structured rationale recording why this settlement exists at this site."""

    code: str
    trigger: str
    weight: float


@dataclass(frozen=True)
class CorridorLink:
    """Pre-road potential access connection between two settlements (input for M3 Roads)."""

    first: UUID
    second: UUID
    distance_km: float
    mode: str


@dataclass(frozen=True)
class Settlement:
    """One physically sited settlement with hierarchy, supports, biome character, culture & faith."""

    id: UUID
    name: str
    tier: SettlementTier
    role: SettlementRole
    secondary_roles: tuple[SettlementRole, ...]
    population: int
    density_km2: float
    urban_capable: bool
    catchment_km: float
    supports: SiteSupports
    causes: tuple[SiteCause, ...]
    culture_shares: tuple[tuple[UUID, float], ...] = ()
    faith_shares: tuple[tuple[UUID, float], ...] = ()
    pervasive_craft: Craft | None = None
    resource_focus: str | None = None
    ecosystem: str | None = None
    built_character: str = ""
    isolationist: bool = False
    parent_id: UUID | None = None

    @property
    def primary_culture(self) -> UUID | None:
        return self.culture_shares[0][0] if self.culture_shares else None

    @property
    def primary_faith(self) -> UUID | None:
        return self.faith_shares[0][0] if self.faith_shares else None

    def is_port(self, min_harbor: float = 0.45) -> bool:
        """True when this settlement functions as a harbor or strong coastal anchorage."""
        return (
            self.role is SettlementRole.HARBOR
            or SettlementRole.HARBOR in self.secondary_roles
            or self.supports.harbor >= min_harbor
        )

    def facts(self) -> Record:
        """Compact structured inspection record for maps and downstream readers."""
        return {
            "tier": self.tier.value,
            "role": self.role.value,
            "secondaryRoles": [r.value for r in self.secondary_roles],
            "population": self.population,
            "densityKm2": round(self.density_km2, 1),
            "urbanCapable": self.urban_capable,
            "catchmentKm": round(self.catchment_km, 1),
            "cultureCount": len(self.culture_shares),
            "faithCount": len(self.faith_shares),
            "isolationist": self.isolationist,
            "parentId": str(self.parent_id) if self.parent_id is not None else None,
            "ecosystem": self.ecosystem,
            "builtCharacter": self.built_character,
            "pervasiveCraft": self.pervasive_craft.value if self.pervasive_craft else None,
            "resourceFocus": self.resource_focus,
            "causes": [f"{c.code}<-{c.trigger}" for c in self.causes[:4]],
            "supports": {
                "harbor": round(self.supports.harbor, 2),
                "river": round(self.supports.river, 2),
                "farmland": round(self.supports.farmland, 2),
                "oasis": round(self.supports.oasis, 2),
                "fungal": round(self.supports.fungal, 2),
                "resource": round(self.supports.resource, 2),
                "defense": round(self.supports.defense, 2),
                "magic": round(self.supports.magic, 2),
                "sanctuary": round(self.supports.sanctuary, 2),
                "access": round(self.supports.access, 2),
            },
        }


@dataclass(frozen=True)
class Settlements:
    """Scale-persistent settlements family and pre-road potential corridor links."""

    places: Family[Settlement]
    corridors: tuple[CorridorLink, ...] = ()
