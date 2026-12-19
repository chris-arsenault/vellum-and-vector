"""LAN candidate lifetime and stage scheduling. Native drafts own the packed buffers."""

from __future__ import annotations

from pathlib import Path
from threading import Lock
from typing import Annotated, Literal
from uuid import UUID, uuid4

from pydantic import BeforeValidator, Field, JsonValue, TypeAdapter

from atlas.contracts import Contract, MapRef, Record, identifier
from atlas.generation.drafts import CandidateDraft, Session
from atlas.generation.packs import Disk, manifest_key
from atlas.generation.ports import PublishedMaps
from atlas.generation.requests import Ground, Source

type Candidate = Annotated[UUID, BeforeValidator(identifier)]


class Available(Contract):
    action: Literal["available"]
    map: MapRef


class Estimate(Ground):
    action: Literal["estimate"]


class Start(Source):
    action: Literal["start"]
    parent: MapRef | None = None
    viewer: bool = False
    publish_as: str | None = None
    independent: bool = Field(default=False, alias="copy")
    all_stages: bool = False


class Vary(Contract):
    action: Literal["vary"]
    candidate: Candidate
    change: Record
    publish_as: str | None = None


class Earlier(Contract):
    action: Literal["earlier"]
    candidate: Candidate
    checkpoint: Candidate
    publish_as: str | None = None


class Discard(Contract):
    action: Literal["discard"]
    candidates: list[Candidate]


class Accept(Contract):
    action: Literal["accept"]
    candidate: Candidate
    name: str


ACTION = TypeAdapter(
    Annotated[
        Available | Start | Estimate | Vary | Earlier | Discard | Accept,
        Field(discriminator="action"),
    ]
)


class Workspace:
    def __init__(self, resources: Path) -> None:
        self.store = Disk(resources / ".geology")
        self.active: dict[UUID, CandidateDraft] = {}
        self.lock = Lock()

    def execute(self, maps: PublishedMaps, payload: Record) -> JsonValue:
        with self.lock:
            return self._execute(Session(maps, self.store), payload)

    def _execute(self, session: Session, payload: Record) -> JsonValue:
        action = ACTION.validate_python(payload)
        if isinstance(action, Available):
            session.maps.require(action.map.map_id)
            return self.store.exists(manifest_key(action.map))
        if isinstance(action, Estimate):
            return session.estimate(action)
        if isinstance(action, Discard):
            for key in action.candidates:
                self.active.pop(key, None)
            return None

        return self._candidate(session, action)

    def _candidate(self, session: Session, action: Start | Accept | Vary | Earlier) -> JsonValue:
        published = None
        if isinstance(action, Start):
            draft = session.open(
                action, parent=action.parent, independent=action.independent, viewer=action.viewer
            )
            draft.compute(draft.target(all_stages=action.all_stages))
            if action.map and not action.independent:
                published = action.map
        else:
            previous = self.active.get(action.candidate)
            if not previous:
                raise ValueError("This geology candidate has closed")
            if isinstance(action, Accept):
                ref = session.publish(previous, action.name)
                del self.active[action.candidate]
                return ref.model_dump(mode="json")
            draft = (
                session.vary(previous, action.change)
                if isinstance(action, Vary)
                else session.earlier(previous, action.checkpoint)
            )
        if action.publish_as is not None:
            published = session.publish(draft, action.publish_as)
            if isinstance(action, Start):
                return published.model_dump(mode="json")
        preview = draft.preview(published)
        candidate = uuid4()
        self.active[candidate] = draft
        preview["candidate"] = str(candidate)
        if not isinstance(action, Start) and published:
            del self.active[action.candidate]
        return preview
