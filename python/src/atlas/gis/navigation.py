"""Map-owned presentation changes. Polygon topology uses the shared precision kernel."""

import json
from typing import Annotated, Literal

import atlas_native
from pydantic import BeforeValidator, Field

from atlas.contracts import Contract, MapRef, arguments
from atlas.gis.database import Maps, Record, first
from atlas.gis.description import describe
from atlas.gis.queries import Identity, MultiPolygon, Polygon


class Region(Contract):
    id: str
    name: str
    space_id: Identity
    parent_id: str | None
    geometry: Annotated[Polygon | MultiPolygon, Field(discriminator="type")]
    child: MapRef | None


class View(Contract):
    id: str
    name: str
    region_id: str | None
    settings: Record


class State(Contract):
    version: int = Field(default=0, ge=0, le=2**32 - 1)
    regions: list[Region] = Field(default_factory=list[Region])
    views: list[View] = Field(default_factory=list[View])


class Attachment(Contract):
    region_id: str = Field(alias="region_id")
    child: MapRef


class Attach(Contract):
    kind: Literal["attachChild"]
    data: Attachment


class PutRegion(Contract):
    kind: Literal["putRegion"]
    data: Region


class PutView(Contract):
    kind: Literal["putView"]
    data: View


class Remove(Contract):
    kind: Literal["removeRegion", "removeView"]
    data: str


type Change = Annotated[Attach | PutRegion | PutView | Remove, Field(discriminator="kind")]


class Commit(Contract):
    method: Literal["commit"]
    args: Annotated[tuple[MapRef, State, Change], BeforeValidator(arguments)]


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


def change_state(descriptor: str, state: State, change: Change) -> State:
    regions = list(state.regions)
    views = list(state.views)
    match change:
        case PutRegion(data=region):
            return State.model_validate_json(
                atlas_native.put_region(
                    descriptor, state.model_dump_json(), region.model_dump_json()
                )
            )
        case Attach(data=link):
            for index, current in enumerate(regions):
                if current.id == link.region_id:
                    if current.child and current.child.map_id != link.child.map_id:
                        raise ValueError("Open the existing finer map")
                    regions[index] = current.model_copy(update={"child": link.child})
                    break
            else:
                raise ValueError("Unknown region")
        case PutView(data=view):
            views = [v for v in views if v.id != view.id] + [view]
        case Remove(kind="removeRegion", data=identity):
            chosen = next((r for r in regions if r.id == identity), None)
            if (
                not chosen
                or chosen.child
                or any(r.parent_id == identity for r in regions)
                or any(v.region_id == identity for v in views)
            ):
                raise ValueError("Choose an existing unreferenced region")
            regions.remove(chosen)
        case Remove(data=identity):
            views = [v for v in views if v.id != identity]
            if len(views) == len(state.views):
                raise ValueError("Unknown view")
    return State(version=state.version + 1, regions=regions, views=views)


def commit(maps: Maps, ref: MapRef, state: State, change: Change) -> Record:
    descriptor = json.dumps(describe(maps, ref))
    validate(maps, ref, state, descriptor)
    result = change_state(descriptor, state, change)
    validate(maps, ref, result, descriptor)
    return result.model_dump(mode="json")
