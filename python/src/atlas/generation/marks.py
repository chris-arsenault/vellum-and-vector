"""A generated feature on its way to the published map."""

from dataclasses import dataclass, field
from typing import override
from uuid import UUID

from pydantic import JsonValue

from atlas.contracts import Record
from atlas.generation.copperhead.spatial import Geometry

KINDS = {
    "stratocone": "volcano",
    "cordillera": "range",
    "fold belt": "range",
    "fault block": "range",
    "upland dome": "hill",
    "tableland": "plateau",
    "lava plateau": "plateau",
    "terraced_complex": "plateau",
    "rim scarp": "escarpment",
    "cuesta": "escarpment",
    "inselberg": "mesa",
    "ledge": "outcrop",
    "subduction trench": "trench",
    "rift valley": "valley",
    "structural basin": "basin",
}


def kind(form: str) -> str:
    return KINDS.get(form, form.replace(" ", "-").replace("_", "-"))


@dataclass(frozen=True)
class Mark:
    id: UUID
    layer: str
    kind: str
    group: str
    geometry: Geometry
    attrs: Record = field(default_factory=dict[str, JsonValue])
    causes: tuple[UUID | str, ...] = ()
    links: tuple[tuple[str, UUID], ...] = ()
    name: str = ""
    footprint: Geometry | None = None

    @property
    def title(self) -> str:
        """Its own name, or the name of its kind until it has one."""
        return self.name or self.label

    @property
    def label(self) -> str:
        return self.kind.replace("-", " ").capitalize()

    def type_path(self, original: list[str], layer: str) -> list[str]:
        return [layer, self.group, self.label] if "Other" in original else original


@dataclass(frozen=True)
class GroupedMark(Mark):
    @override
    def type_path(self, original: list[str], layer: str) -> list[str]:
        return [layer, self.group, self.label]
