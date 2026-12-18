"""Private Copperhead checkpoint. Preserve shared family objects, grids and exterior support.

The wire data contains only values and references. Product types and catalogue
functions must already exist in the running engine. No imports from stored data.
"""

import sys
import zlib
from collections.abc import Callable
from dataclasses import fields, is_dataclass
from enum import Enum
from types import FunctionType
from typing import Protocol, TypeGuard
from uuid import UUID

import cbor2
import numpy as np
import shapely
from pydantic import BaseModel, TypeAdapter
from shapely.geometry.base import BaseGeometry

from atlas.contracts import MapRef
from atlas.generation.manifest import manifest_key
from atlas.generation.packs import Store

MAGIC = b"CHG1"


def registry() -> dict[str, object]:
    result: dict[str, object] = {}
    for name, module in tuple(sys.modules.items()):
        if not (
            name.startswith(("atlas.generation.copperhead.", "atlas.generation.materials."))
            or name
            in ("atlas.generation.requests", "atlas.generation.candidates", "atlas.contracts")
        ):
            continue
        namespace: dict[str, object] = vars(module)
        for value in namespace.values():
            if isinstance(value, (type, FunctionType)) and value.__module__ == name:
                result[name + "." + value.__qualname__] = value
    return result


class Scalar(Protocol):
    def item(self) -> object: ...


def scalar(x: object) -> TypeGuard[Scalar]:
    return isinstance(x, np.generic)


def array(x: object) -> TypeGuard[np.typing.NDArray[np.generic]]:
    return isinstance(x, np.ndarray)


def mapping(x: object) -> TypeGuard[dict[object, object]]:
    return isinstance(x, dict)


def sequence(x: object) -> TypeGuard[tuple[object, ...] | list[object] | frozenset[object]]:
    return isinstance(x, (tuple, list, frozenset))


def items(x: object) -> tuple[object, ...] | list[object]:
    if sequence(x) and not isinstance(x, frozenset):
        return x
    raise ValueError("Expected a checkpoint sequence")


attribute: Callable[[object, str], object] = getattr


def reference(x: object) -> TypeGuard[list[int]]:
    return isinstance(x, list) and isinstance(x[0], int)


def product(cls: object) -> TypeGuard[type[object]]:
    return isinstance(cls, type) and (
        (hasattr(cls, "_fields") and issubclass(cls, tuple)) or is_dataclass(cls)
    )


def encode(root: object) -> bytes:
    nodes: list[object] = []
    indices: dict[int, int] = {}

    def visit(x: object) -> object:
        if x is None or type(x) in (str, int, float, bool, bytes, UUID):
            return x
        if id(x) in indices:
            return [indices[id(x)]]
        kind = type(x)
        tag = kind.__module__ + "." + kind.__qualname__
        node: object
        if array(x):
            if x.dtype.hasobject:
                raise ValueError("Expected a numeric product")
            node = ["array", x.dtype.str, x.shape, x.tobytes()]
        elif scalar(x):
            return x.item()
        elif isinstance(x, BaseGeometry):
            node = ["shape", x.wkb]
        elif isinstance(x, BaseModel):
            node = ["model", tag, x.model_dump_json()]
        elif isinstance(x, Enum):
            node = ["enum", tag, x.name]
        elif isinstance(x, FunctionType):
            node = ["recipe", x.__module__ + "." + x.__qualname__]
        elif is_dataclass(x) and not isinstance(x, type):
            node = ["product", tag, [visit(attribute(x, f.name)) for f in fields(x) if f.init]]
        elif mapping(x):
            node = ["mapping", [[visit(k), visit(v)] for k, v in x.items()]]
        elif sequence(x):
            node = ["sequence", tag, [visit(v) for v in x]]
        else:
            raise ValueError(f"Unsupported geology product {tag}")
        indices[id(x)] = len(nodes)
        nodes.append(node)
        return [len(nodes) - 1]

    visit(root)
    body = zlib.compress(cbor2.dumps(nodes), 1)
    return MAGIC + len(body).to_bytes(8, "little") + body


def decode(body: bytes) -> object:
    if not body.startswith(MAGIC):
        raise ValueError("Expected a Copperhead geology checkpoint")
    known = registry()
    objects: list[object] = []

    def value(x: object) -> object:
        if reference(x):
            return objects[x[0]]
        return x

    payload = TypeAdapter(list[list[object]]).validate_python(
        cbor2.loads(zlib.decompress(body[12:])), strict=True
    )
    for tag, key, *args in payload:
        item: object
        if tag == "array":
            dtype: np.dtype[np.generic] = np.dtype(str(key))
            if dtype.hasobject:
                raise ValueError("Expected a numeric product")
            raw = args[1]
            dims = tuple(n for n in items(args[0]) if isinstance(n, int))
            if not isinstance(raw, bytes) or len(dims) != len(items(args[0])):
                raise ValueError("Invalid checkpoint array")
            item = np.frombuffer(raw, dtype=dtype).reshape(dims)
        elif tag == "shape":
            if not isinstance(key, bytes):
                raise ValueError("Expected a WKB geometry")
            item = shapely.from_wkb(key)
        elif tag == "mapping":
            pairs = (items(pair) for pair in items(key))
            item = {value(k): value(v) for k, v in pairs}
        elif not isinstance(key, str):
            raise ValueError("Expected a product name")
        elif tag == "sequence" and key.startswith("builtins."):
            values = map(value, items(args[0]))
            item = {
                "builtins.tuple": tuple,
                "builtins.frozenset": frozenset,
                "builtins.list": list,
            }[key](values)
        else:
            cls = known[key]
            if tag == "recipe" and isinstance(cls, FunctionType):
                item = cls
            elif tag == "model" and isinstance(cls, type) and issubclass(cls, BaseModel):
                item = cls.model_validate_json(str(args[0]))
            elif tag == "enum" and isinstance(cls, type) and issubclass(cls, Enum):
                item = cls[str(args[0])]
            elif tag in ("product", "sequence") and product(factory := known[key]):
                item = factory(*map(value, items(args[0])))
            else:
                raise ValueError("Unknown geology product")
        objects.append(item)
    return objects[-1]


def load(store: Store, ref: MapRef) -> object:
    key = manifest_key(ref)
    if not store.exists(key):
        raise LookupError("Generation resources are missing for this revision")
    prefix = store.read(key, 0, 12)
    if len(prefix) != 12 or not prefix.startswith(MAGIC):
        raise ValueError("Invalid Copperhead checkpoint")
    return decode(prefix + store.read(key, 12, int.from_bytes(prefix[4:], "little")))
