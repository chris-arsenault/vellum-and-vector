"""Read and edit the shared LAN atlas through its public CBOR protocol."""

import json
import os
import re
from abc import ABC, abstractmethod
from collections.abc import Iterator
from contextlib import closing
from dataclasses import dataclass
from enum import IntEnum
from http import HTTPStatus
from http.client import HTTPConnection
from pathlib import Path
from subprocess import check_output
from typing import override

import cbor2
from pydantic import BaseModel, ConfigDict, Field, JsonValue, TypeAdapter
from pydantic.alias_generators import to_camel

from atlas.contracts import RECORD, MapRef, Record, decode_cbor
from atlas.maps.geometry import Bounds, Geometry


class Generator(IntEnum):
    """The generator versions a map can record."""

    V2 = 2
    COPPERHEAD = 3


ENGINE = "V2" if os.environ.get("ATLAS_LOCAL_ENGINE") == "v2" else "Copperhead"
ROOT = Path(__file__).resolve().parents[3]
VALUE = TypeAdapter(JsonValue)
ROWS = TypeAdapter(list[Record])
EMPTY_NAVIGATION: Record = {"version": 0, "regions": [], "views": []}


class View(BaseModel):
    """A projection of the response fields used by the harness."""

    model_config = ConfigDict(strict=True, alias_generator=to_camel, allow_inf_nan=False)


class Layer(View):
    id: str
    name: str
    space_id: str
    source: Record
    bounds: Bounds
    attribution: list[str] = Field(default_factory=list[str])

    @property
    def data(self) -> Record:
        return RECORD.validate_python(self.source["data"])


class Space(View):
    id: str
    frame: Record


class Descriptor(View):
    reference: MapRef
    name: str
    primary_space_id: str
    profile: str
    generator_version: int | None = None
    parent: MapRef | None = None
    real_scale: Record | None = None
    bounds: Bounds
    footprint: Geometry
    layers: list[Layer]
    spaces: list[Space]

    @property
    def aspect(self) -> float:
        w, s, e, n = self.bounds
        return (e - w) / (n - s)

    @property
    def geological(self) -> bool:
        """Whether a generator made this map's terrain, by its version or its layers' credits."""
        return self.generator_version == Generator.COPPERHEAD or any(
            credit in ("Continental geology V2", "Local geology V2")
            for layer in self.layers
            for credit in layer.attribution
        )

    @property
    def land_cover(self) -> Layer | None:
        """The first raster listed that shows the ground of the primary space."""
        return next(
            (
                layer
                for layer in self.layers
                if layer.id in ("raster:finalSurface", "terrain")
                and layer.space_id == self.primary_space_id
            ),
            None,
        )


class Feature(View):
    id: str
    layer_id: str
    kind: str
    name: str | None = None
    attributes: Record
    geometry: Geometry
    footprint: Geometry | None = None

    def text(self, key: str, default: str = "") -> str:
        value = self.attributes.get(key)
        return value if isinstance(value, str) else default

    def number(self, key: str, default: float = 0) -> float:
        value = self.attributes.get(key)
        return value if isinstance(value, (int, float)) else default


def wire(ref: MapRef) -> Record:
    return RECORD.validate_json(ref.model_dump_json())


def compact(value: object) -> str:
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"))


def write(path: Path, data: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False))


def slug(text: str) -> str:
    return re.sub(r"[^a-zA-Z0-9_.-]+", "-", text)


class MapReader(ABC):
    """Published GIS protocol shared by the LAN and disposable atlas."""

    @abstractmethod
    def request(self, path: str, body: bytes | None = None) -> bytes: ...

    def call(self, service: str, method: str, *args: object) -> JsonValue:
        payload = cbor2.dumps({"method": method, "args": list(args)})
        return decode_cbor(self.request(f"/api/maps/{service}", payload), VALUE)

    def open(self, ref: MapRef) -> Record:
        return RECORD.validate_python(self.call("read", "open", wire(ref)))

    def asset(self, ref: MapRef, layer: Layer) -> bytes:
        return self.request(f"/api/maps/{ref.map_id}/{ref.revision}/assets/{layer.data['assetId']}")

    def pages(self, ref: MapRef, space: str | None = None) -> Iterator[Record]:
        cursor: JsonValue = None
        while True:
            if space is None:
                result = self.call("read", "history", wire(ref), cursor)
            else:
                result = self.call(
                    "read",
                    "features",
                    wire(ref),
                    {"spaceId": space, "layerIds": None, "cursor": cursor},
                )
            page = RECORD.validate_python(result)
            yield from ROWS.validate_python(page["items"])
            cursor = page.get("next")
            if cursor is None:
                return


@dataclass(frozen=True)
class Atlas(MapReader):
    home: Path
    reports: Path
    host: str
    port: int

    @classmethod
    def local(cls) -> "Atlas":
        common = check_output(["git", "rev-parse", "--git-common-dir"], cwd=ROOT, text=True).strip()
        home = (ROOT / common).resolve().parent / ".artifacts/local-atlas"
        return cls(
            Path(os.environ.get("ATLAS_LOCAL_HOME", home)),
            ROOT / ".artifacts/local-atlas",
            os.environ.get("ATLAS_LOCAL_HOST", "127.0.0.1"),
            int(os.environ.get("ATLAS_LOCAL_PORT", "44138")),
        )

    @property
    def world(self) -> Path:
        return self.home / f"world-{ENGINE.lower()}.json"

    def folder(self, name: str) -> Path:
        folder = slug(name)
        if folder in ("", ".", "..") or "/" in name or "\\" in name:
            raise ValueError("Choose a map name within the atlas folder")
        return self.reports / "maps" / folder

    @override
    def request(self, path: str, body: bytes | None = None) -> bytes:
        # Stage computation may run longer than the ordinary API timeout.
        with closing(HTTPConnection(self.host, self.port)) as conn:
            try:
                if body is None:
                    conn.request("GET", path)
                else:
                    conn.request("POST", path, body, {"Content-Type": "application/cbor"})
            except ConnectionError as exc:
                raise OSError(
                    f"No local atlas at http://{self.host}:{self.port}, run make local-up"
                ) from exc
            with conn.getresponse() as response:
                reply = response.read()
                if not HTTPStatus.OK <= response.status < HTTPStatus.MULTIPLE_CHOICES:
                    raise OSError(f"HTTP {response.status} {reply.decode(errors='replace')}")
                return reply

    def geology(self, action: Record) -> JsonValue:
        return self.call("editing", "geology", action)

    def saved(self, ref: MapRef) -> Record:
        result = self.call("library", "find", str(ref.map_id))
        return {} if result is None else RECORD.validate_python(result)

    def latest(self, ref: MapRef) -> MapRef:
        saved = self.saved(ref)
        if saved:
            head = MapRef.model_validate(saved["reference"])
            if head.map_id == ref.map_id:
                return head
        return ref

    def reference(self, name: str | None) -> MapRef:
        path = self.world
        if name is not None:
            folder = self.folder(name)
            path = folder / "map.json"
            if not path.exists():
                path = self.home / "maps" / folder.name / "map.json"
        ref = MapRef.model_validate(RECORD.validate_json(path.read_bytes())["reference"])
        ref = self.latest(ref)
        if not self.geology({"action": "available", "map": wire(ref)}):
            raise ValueError("This map has no retained geology checkpoint")
        return ref

    def save(self, ref: MapRef) -> None:
        saved = self.saved(ref)
        if saved and MapRef.model_validate(saved["reference"]) == ref:
            return
        self.call(
            "library",
            "save",
            {
                "reference": wire(ref),
                "expectedVersion": saved.get("version"),
                "navigation": saved.get("navigation") or EMPTY_NAVIGATION,
                "settings": saved.get("settings") or {},
            },
        )
