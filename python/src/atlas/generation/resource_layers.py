"""Sources, their visible parts and other places to find the same material."""

from collections import defaultdict
from collections.abc import Iterator
from dataclasses import dataclass
from uuid import UUID

from atlas.contracts import Record
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, copies
from atlas.maps.layout import StyleOverride

from .marks import GroupedMark, kind

OUTCROP, COMPANION, CORE = "#bc5330", "#e7e5f2", "#ffcd36"


@dataclass(frozen=True, kw_only=True)
class ResourceMark(GroupedMark):
    colour: str

    @property
    def style(self) -> StyleOverride:
        return StyleOverride(
            color=self.colour, opacity=None, visible=None, labels=None, footprints=None
        )


def alternatives(stock: Resources, scale: Scale) -> dict[UUID, list[tuple[str, UUID]]]:
    """Link the nearest other occurrence of each material across the map seam."""
    locations: dict[str, list[tuple[UUID, Geometry]]] = defaultdict(list)
    for s in stock.sources:
        source = s.domain.source
        locations[source.name].append((s.id, s.geometry))
        other = stock.details[s.id].associated
        if not other.is_empty:
            locations[source.associated].append((s.id, other))

    links: dict[UUID, list[tuple[str, UUID]]] = defaultdict(list)
    for material, occurrences in locations.items():
        for uid, area in occurrences:
            site = area.representative_point()
            options = [
                (point.distance(geometry), other)
                for point in copies(site, scale)
                for other, geometry in occurrences
                if uid != other
            ]
            if options:
                links[uid].append((f"Other source of {material.lower()}", min(options)[1]))
    return links


def resource_marks(stock: Resources, scale: Scale) -> Iterator[ResourceMark]:
    links = alternatives(stock, scale)
    for s in stock.sources:
        source = s.domain.source
        occurrence = stock.details[s.id]
        facts = occurrence.yield_
        attrs: Record = {
            "material": source.name,
            "use": source.use,
            "renewal": source.renewal,
            "richness": facts.richness,
            "access": source.access.label,
            "depthM": facts.depth_m,
        }
        parts: list[tuple[str, str, Geometry, str]] = []
        if facts.thickness_m > 0:
            attrs.update(thicknessM=facts.thickness_m, exposedShare=facts.exposed_share)
            if facts.exposed_share < 1:
                parts.append(("Outcrop", source.name, occurrence.exposed, OUTCROP))
        if facts.companion_share > 0:
            attrs.update(companion=source.associated, companionShare=facts.companion_share)
            parts.append(("Concentration", source.associated, occurrence.associated, COMPANION))
        parts.append((source.exceptional, source.name, occurrence.core, CORE))
        yield ResourceMark(
            s.id,
            "resources",
            kind(source.name.lower()),
            source.group,
            s.geometry,
            attrs,
            links=tuple(links[s.id]),
            name=source.name,
            colour=source.access.colour,
        )
        for role, material, shape, colour in parts:
            if shape.is_empty:
                continue
            title = f"{material} · {role.lower()}"
            yield ResourceMark(
                identity(s.id, role),
                "resources",
                kind(f"{material} {role}".lower()),
                source.group,
                shape,
                {"material": material, "form": role},
                links=(("Part of", s.id),),
                name=title,
                colour=colour,
            )
