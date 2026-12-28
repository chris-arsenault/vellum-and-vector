"""Publish Copperhead M5 city bodies, districts, tracts, works and urban programs."""

from __future__ import annotations

from collections.abc import Callable, Iterator
from dataclasses import dataclass
from uuid import UUID

import shapely as geo

from atlas.contracts import Record
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.urban.destinations import DestinationKind
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.settlements import Settlements
from atlas.generation.copperhead.products.urban import (
    CityBody,
    CityCharter,
    CityDestination,
    CityLayout,
    CityProgram,
    CityTract,
    CityWork,
    District,
    DistrictProgram,
    WorkKind,
)
from atlas.maps.features import Entity

from .marks import Mark

type _WorkExtra = Callable[
    [CityWork, dict[UUID, CityDestination]],
    tuple[Record, tuple[tuple[str, UUID], ...]],
]

_ENTITY_WORK_KINDS: frozenset[WorkKind] = frozenset({WorkKind.RESERVATION})
_HOTSPOT_DEST_KINDS: frozenset[DestinationKind] = frozenset({DestinationKind.HOTSPOT})


def _settlement_names(w: World) -> dict[UUID, str]:
    settlements = w.find(Settlements)
    if settlements is None:
        return {}
    return {subj.id: subj.domain.name for subj in settlements.places.resolved}


def _body_mark(body: CityBody, charter: CityCharter | None, title: str) -> Mark:
    attrs: Record = body.facts()
    attrs.update(
        {
            "settlement": str(body.settlement_id),
            "groundUse": "Settled ground",
        }
    )
    if charter is not None:
        attrs["civicOrder"] = charter.civic_order.value
        attrs["posture"] = charter.posture.facts()
        attrs["practisedCrafts"] = [craft.facts() for craft in charter.practised_crafts]
    return Mark(
        identity(body.settlement_id, "urban.ground"),
        "plots",
        "urbanGround",
        "City ground",
        body.geometry,
        attrs,
        causes=body.causes[:6],
        links=(("Settlement", body.settlement_id),),
        name=title,
    )


def _district_mark(district: District) -> Mark:
    demand = district.demand
    attrs: Record = {
        "entityId": str(district.id),
        "settlement": str(district.settlement_id),
        "district": str(district.id),
        "population": district.population,
        "demand": demand.facts(),
        "role": district.role.value,
        "social": district.social.value,
        "traits": [trait.value for trait in district.traits],
        "areaM2": round(district.area_m2, 1),
        "groundUse": demand.ground_use(),
        "secondaryUse": demand.secondary_use(),
    }
    return Mark(
        district.id,
        "settlements",
        "district",
        "City quarters",
        district.geometry,
        attrs,
        causes=district.causes[:6],
        links=(("Settlement", district.settlement_id),),
        name=district.name,
    )


def _tract_mark(tract: CityTract) -> Mark:
    attrs: Record = {
        "settlement": str(tract.settlement_id),
        "district": str(tract.district_id),
        "population": tract.population,
        "demand": tract.demand.facts(),
        "groundUse": tract.ground_use,
        "secondaryUse": tract.secondary_use,
        "sheltered": tract.sheltered,
        "areaM2": round(tract.area_m2, 1),
    }
    return Mark(
        tract.id,
        "plots",
        "city-tract",
        "City ground",
        tract.geometry,
        attrs,
        links=(("District", tract.district_id), ("Settlement", tract.settlement_id)),
        name=tract.ground_use,
    )


_CANONICAL_WAY_CLASSES: dict[str, str] = {
    "civic approach": "Civic approach",
    "approach": "Approach",
    "avenue": "Avenue",
    "collector": "Collector",
}
_WAY_CAUSE_RULES: tuple[tuple[tuple[str, ...], str], ...] = (
    (("civic approach",), "Civic approach"),
    (("approach", "regional ", "arrival"), "Approach"),
    (("avenue",), "Avenue"),
    (("collector",), "Collector"),
)
_ARTERIAL_STRENGTH_FLOOR = 0.60


def _thoroughfare_class(work: CityWork) -> str:
    """Resolve canonical thoroughfare class from causes so cultural names keep arterial styling."""
    for cause in work.causes:
        lower = cause.lower()
        for tokens, label in _WAY_CAUSE_RULES:
            if any(token in lower for token in tokens):
                return label
    if canonical := _CANONICAL_WAY_CLASSES.get(work.name.lower()):
        return canonical
    return "Avenue" if work.strength >= _ARTERIAL_STRENGTH_FLOOR else "Collector"


def _wall_era(work: CityWork) -> str:
    """Resolve wall era from causes before name so cultural renaming preserves inner circuits."""
    for cause in work.causes:
        lower = cause.lower()
        if "era 2" in lower or "inner" in lower:
            return "inner"
        if "era 1" in lower or "outer" in lower:
            return "outer"
    return "inner" if "inner" in work.name.lower() else "outer"


def _thoroughfare_extra(
    work: CityWork, _destinations: dict[UUID, CityDestination]
) -> tuple[Record, tuple[tuple[str, UUID], ...]]:
    width = round(work.width_m, 2)
    return (
        {
            "class": _thoroughfare_class(work),
            "width": width,
            "widthM": width,
            "arterialStrength": round(work.strength, 3),
        },
        (),
    )


def _linear_extra(
    work: CityWork, _destinations: dict[UUID, CityDestination]
) -> tuple[Record, tuple[tuple[str, UUID], ...]]:
    width = round(work.width_m, 2)
    return ({"width": width, "widthM": width, "strength": round(work.strength, 3)}, ())


def _wall_extra(
    work: CityWork, _destinations: dict[UUID, CityDestination]
) -> tuple[Record, tuple[tuple[str, UUID], ...]]:
    width = round(work.width_m, 2)
    return (
        {
            "era": _wall_era(work),
            "width": width,
            "widthM": width,
            "strength": round(work.strength, 3),
        },
        (),
    )


def _destination_links(
    work: CityWork, destinations: dict[UUID, CityDestination]
) -> tuple[CityDestination | None, Record, list[tuple[str, UUID]]]:
    attrs: Record = {"strength": round(work.strength, 3), "areaM2": round(work.geometry.area, 1)}
    links: list[tuple[str, UUID]] = []
    dest: CityDestination | None = None
    if work.destination_id is not None:
        attrs["destination"] = str(work.destination_id)
        links.append(("Planned destination", work.destination_id))
        dest = destinations.get(work.destination_id)
        if dest is not None and dest.district_id is not None:
            attrs["district"] = str(dest.district_id)
            links.append(("District", dest.district_id))
    return dest, attrs, links


def _park_extra(
    work: CityWork, destinations: dict[UUID, CityDestination]
) -> tuple[Record, tuple[tuple[str, UUID], ...]]:
    _, attrs, links = _destination_links(work, destinations)
    return attrs, tuple(links)


def _reservation_extra(
    work: CityWork, destinations: dict[UUID, CityDestination]
) -> tuple[Record, tuple[tuple[str, UUID], ...]]:
    dest, attrs, links = _destination_links(work, destinations)
    if work.name:
        attrs["entityId"] = str(work.id)
    if dest is not None:
        attrs["destinationKind"] = dest.kind.value
        attrs["label"] = dest.label
        attrs["completion"] = dest.completion.value
        if dest.footprint is not None:
            attrs["footprint"] = dest.footprint.value
    return attrs, tuple(links)


@dataclass(frozen=True)
class _WorkSpec:
    """Declarative publication target and attribute hook for one urban work kind."""

    layer: str
    kind: str
    group: str
    describe: _WorkExtra

    def build(self, work: CityWork, destinations: dict[UUID, CityDestination]) -> Mark:
        extra_attrs, extra_links = self.describe(work, destinations)
        attrs: Record = {"settlement": str(work.settlement_id), **extra_attrs}
        links = (("Settlement", work.settlement_id), *extra_links)
        return Mark(
            work.id,
            self.layer,
            self.kind,
            self.group,
            work.geometry,
            attrs,
            causes=work.causes[:6],
            links=links,
            name=work.name,
        )


_WORK_SPECS: dict[WorkKind, _WorkSpec] = {
    WorkKind.PRINCIPAL_WAY: _WorkSpec("roads", "thoroughfare", "Streets", _thoroughfare_extra),
    WorkKind.BRIDGE: _WorkSpec("roads", "bridge", "Crossings", _linear_extra),
    WorkKind.WALL: _WorkSpec("structures", "cityWall", "Fortifications", _wall_extra),
    WorkKind.GATE: _WorkSpec("structures", "cityGate", "Fortifications", _linear_extra),
    WorkKind.PARK: _WorkSpec("plots", "park", "Open spaces", _park_extra),
    WorkKind.RESERVATION: _WorkSpec(
        "settlements", "cityPlace", "City quarters", _reservation_extra
    ),
}


def _hotspot_mark(dest: CityDestination) -> Mark:
    attrs: Record = {
        "settlement": str(dest.settlement_id),
        "destination": str(dest.id),
        "destinationKind": dest.kind.value,
        "label": dest.label,
        "influenceM": round(dest.influence_m, 1),
        "completion": dest.completion.value,
    }
    links: list[tuple[str, UUID]] = [
        ("Settlement", dest.settlement_id),
        ("Planned destination", dest.id),
    ]
    if dest.district_id is not None:
        attrs["district"] = str(dest.district_id)
        links.append(("District", dest.district_id))
    return Mark(
        identity(dest.id, "urban.place"),
        "settlements",
        "cityPlace",
        "City quarters",
        geo.Point(dest.point),
        attrs,
        causes=dest.causes[:6],
        links=tuple(links),
        name=dest.name,
    )


def _district_program_mark(dp: DistrictProgram) -> Mark:
    attrs: Record = dp.facts()
    attrs.update({"settlement": str(dp.settlement_id), "district": str(dp.id)})
    return Mark(
        identity(dp.id, "urban.program"),
        "settlements",
        "district-program",
        "City quarters",
        geo.Point(dp.center),
        attrs,
        causes=dp.causes[:6],
        links=(("District", dp.id), ("Settlement", dp.settlement_id)),
        name=dp.name,
    )


def _planned_destination_mark(dest: CityDestination) -> Mark:
    attrs: Record = dest.facts()
    attrs["settlement"] = str(dest.settlement_id)
    links: list[tuple[str, UUID]] = [("Settlement", dest.settlement_id)]
    if dest.district_id is not None:
        attrs["district"] = str(dest.district_id)
        links.append(("District", dest.district_id))
    return Mark(
        dest.id,
        "settlements",
        "planned-destination",
        "City quarters",
        geo.Point(dest.point),
        attrs,
        causes=dest.causes[:6],
        links=tuple(links),
        name=dest.name,
    )


def _has_urban_content(program: CityProgram | None, layout: CityLayout | None) -> bool:
    if layout is not None and any((layout.bodies, layout.districts, layout.tracts, layout.works)):
        return True
    return program is not None and any((program.bodies, program.districts, program.destinations))


def _layout_marks(
    layout: CityLayout, destinations_by_id: dict[UUID, CityDestination]
) -> Iterator[Mark]:
    for district in layout.districts:
        yield _district_mark(district)
    for tract in layout.tracts:
        yield _tract_mark(tract)
    for work in layout.works:
        yield _WORK_SPECS[work.kind].build(work, destinations_by_id)


def _program_marks(program: CityProgram, materialized_dests: set[UUID]) -> Iterator[Mark]:
    for dp in program.districts:
        yield _district_program_mark(dp)
    for dest in program.destinations:
        yield _planned_destination_mark(dest)
        if dest.kind in _HOTSPOT_DEST_KINDS and dest.id not in materialized_dests:
            yield _hotspot_mark(dest)


def urban_marks(w: World) -> Iterator[Mark]:
    """Emit published city marks only when urban bodies, districts, works or programs exist."""
    program = w.find(CityProgram)
    layout = w.find(CityLayout)
    if not _has_urban_content(program, layout):
        return

    names = _settlement_names(w)
    destinations_by_id = (
        {dest.id: dest for dest in program.destinations} if program is not None else {}
    )
    bodies = (
        layout.bodies
        if layout is not None and layout.bodies
        else (program.bodies if program is not None else ())
    )
    for body in bodies:
        charter = program.charter_of(body.settlement_id) if program is not None else None
        yield _body_mark(body, charter, names.get(body.settlement_id, ""))

    materialized_dests: set[UUID] = set()
    if layout is not None:
        materialized_dests = {
            work.destination_id for work in layout.works if work.destination_id is not None
        }
        yield from _layout_marks(layout, destinations_by_id)

    if program is not None:
        yield from _program_marks(program, materialized_dests)


def urban_entities(w: World) -> list[Entity]:
    """Emit Entity records for realized city districts and named major work reservations."""
    layout = w.find(CityLayout)
    if layout is None:
        return []
    entities: list[Entity] = [
        Entity(
            id=district.id,
            name=district.name,
            kind="district",
            people=float(district.population),
            places=1.0,
        )
        for district in layout.districts
    ]
    entities.extend(
        Entity(
            id=work.id,
            name=work.name,
            kind="cityPlace",
            people=0.0,
            places=1.0,
        )
        for work in layout.works
        if work.kind in _ENTITY_WORK_KINDS and work.name
    )
    return entities
