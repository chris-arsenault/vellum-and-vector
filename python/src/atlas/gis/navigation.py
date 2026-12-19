"""Map-owned presentation changes. Polygon topology uses the shared precision kernel."""

from __future__ import annotations

import json
from abc import ABC, abstractmethod
from typing import Annotated, Literal, override

import atlas_native
from pydantic import BeforeValidator, Field

from atlas.contracts import Contract, MapRef, Record, arguments
from atlas.gis.database import Maps, first
from atlas.gis.description import describe
from atlas.maps.revisions import Region


class View(Contract):
    id: str
    name: str
    region_id: str | None
    settings: Record


class State(Contract):
    version: int = Field(default=0, ge=0, le=2**32 - 1)
    regions: list[Region] = Field(default_factory=list[Region])
    views: list[View] = Field(default_factory=list[View])

    def revised(
        self, *, regions: list[Region] | None = None, views: list[View] | None = None
    ) -> State:
        return State(
            version=self.version + 1,
            regions=self.regions if regions is None else regions,
            views=self.views if views is None else views,
        )


class Change(Contract, ABC):
    """One change to how a map is presented. The descriptor is the map it belongs to."""

    @abstractmethod
    def change(self, state: State, descriptor: str) -> State: ...


class Attachment(Contract):
    region_id: str = Field(alias="region_id")
    child: MapRef


class Attach(Change):
    kind: Literal["attachChild"]
    data: Attachment

    @override
    def change(self, state: State, descriptor: str) -> State:
        link = self.data
        current = next((r for r in state.regions if r.id == link.region_id), None)
        if current is None:
            raise ValueError("Unknown region")
        if current.child and current.child.map_id != link.child.map_id:
            raise ValueError("Open the existing finer map")
        attached = current.model_copy(update={"child": link.child})
        return state.revised(regions=[attached if r is current else r for r in state.regions])


class PutRegion(Change):
    kind: Literal["putRegion"]
    data: Region

    @override
    def change(self, state: State, descriptor: str) -> State:
        return State.model_validate_json(
            atlas_native.put_region(
                descriptor, state.model_dump_json(), self.data.model_dump_json()
            )
        )


class PutView(Change):
    kind: Literal["putView"]
    data: View

    @override
    def change(self, state: State, descriptor: str) -> State:
        return state.revised(views=[*(v for v in state.views if v.id != self.data.id), self.data])


class RemoveRegion(Change):
    kind: Literal["removeRegion"]
    data: str

    @override
    def change(self, state: State, descriptor: str) -> State:
        chosen = next((r for r in state.regions if r.id == self.data), None)
        if (
            not chosen
            or chosen.child
            or any(r.parent_id == self.data for r in state.regions)
            or any(v.region_id == self.data for v in state.views)
        ):
            raise ValueError("Choose an existing unreferenced region")
        return state.revised(regions=[r for r in state.regions if r is not chosen])


class RemoveView(Change):
    kind: Literal["removeView"]
    data: str

    @override
    def change(self, state: State, descriptor: str) -> State:
        views = [v for v in state.views if v.id != self.data]
        if len(views) == len(state.views):
            raise ValueError("Unknown view")
        return state.revised(views=views)


type AnyChange = Annotated[
    Attach | PutRegion | PutView | RemoveRegion | RemoveView, Field(discriminator="kind")
]


class Commit(Contract):
    method: Literal["commit"]
    args: Annotated[tuple[MapRef, State, AnyChange], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> object:
        return commit(maps, *self.args)


def validate(maps: Maps, ref: MapRef, state: State, descriptor: str) -> None:
    atlas_native.check_regions(descriptor, state.model_dump_json())
    for region in state.regions:
        if child := region.child:
            maps.require(child.map_id)
            parent = first(
                maps.records(
                    """SELECT jsonb_build_object('parentMapId',r.parent_map_id)
                    FROM map.revisions r LEFT JOIN map.heads h ON h.map_id=r.map_id
                    WHERE r.map_id=%s AND r.revision=coalesce(h.revision,%s)""",
                    child.map_id,
                    child.revision,
                )
            )
            if parent["parentMapId"] != str(ref.map_id):
                raise ValueError("The finer map belongs to another parent")


def commit(maps: Maps, ref: MapRef, state: State, change: Change) -> Record:
    descriptor = json.dumps(describe(maps, ref))
    validate(maps, ref, state, descriptor)
    result = change.change(state, descriptor)
    validate(maps, ref, result, descriptor)
    return result.model_dump(mode="json")
