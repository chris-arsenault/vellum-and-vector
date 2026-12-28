"""Immutable world-heritage Wonder-Scale Monument products inherited across scales into M5."""

from __future__ import annotations

from dataclasses import dataclass, field
from uuid import UUID

from atlas.contracts import Record
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.monuments import (
    MonumentFamily,
    MonumentKind,
    MonumentShape,
    MonumentSpec,
    MonumentState,
    monument_spec,
)
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.subjects import Family, Subject


@dataclass(frozen=True)
class Monument:
    """One world-famous wonder-scale monument anchored at world scale and inherited into cities."""

    id: UUID
    kind: MonumentKind
    name: str
    state: MonumentState
    radius_m: float
    settlement_id: UUID | None = None
    realm_id: UUID | None = None
    craft: Craft | None = None
    origin_culture: str = ""
    causes: tuple[str, ...] = ()

    @property
    def spec(self) -> MonumentSpec:
        """Catalogue specification governing this wonder's precinct shape and urban revolution."""
        return monument_spec(self.kind)

    @property
    def family(self) -> MonumentFamily:
        return self.spec.family

    @property
    def shape(self) -> MonumentShape:
        return self.spec.shape

    def facts(self) -> Record:
        """Compact structured inspection record for world, regional and city GIS publication."""
        spec = self.spec
        return {
            "monumentKind": self.kind.value,
            "monumentFamily": spec.family.value,
            "monumentShape": spec.shape.value,
            "monumentState": self.state.value,
            "scale": "wonder",
            "radiusM": round(self.radius_m, 1),
            "settlement": str(self.settlement_id) if self.settlement_id is not None else None,
            "realm": str(self.realm_id) if self.realm_id is not None else None,
            "craft": self.craft.value if self.craft is not None else None,
            "originCulture": self.origin_culture or None,
            "about": spec.about,
            "causes": list(self.causes[:6]),
        }


@dataclass(frozen=True)
class Monuments:
    """Scale-persistent world-heritage wonder-scale monuments."""

    places: Family[Monument] = field(default_factory=Family)

    def for_settlement(self, settlement_id: UUID) -> tuple[Subject[Monument], ...]:
        """Return all resolved wonder-scale monuments hosted by `settlement_id`."""
        return tuple(
            subj for subj in self.places.resolved if subj.domain.settlement_id == settlement_id
        )

    def within_bounds(self, bounds: Bounds, margin_m: float = 0.0) -> tuple[Subject[Monument], ...]:
        """Return resolved monuments whose centres fall inside `bounds` expanded by `margin_m`."""
        west, south, east, north = bounds
        found: list[Subject[Monument]] = []
        for subj in self.places.resolved:
            cx, cy = float(subj.centre.x), float(subj.centre.y)
            if (
                west - margin_m <= cx <= east + margin_m
                and south - margin_m <= cy <= north + margin_m
            ):
                found.append(subj)
        found.sort(key=lambda item: (-item.domain.radius_m, str(item.id)))
        return tuple(found)


__all__ = ["Monument", "Monuments"]
