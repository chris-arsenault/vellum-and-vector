"""Private Copperhead checkpoint. Preserve shared family objects, grids and exterior support.

The wire data contains only values and references. Product types and catalogue
functions must already exist in the running engine. No imports from stored data.
"""

import sys
import zlib
from collections.abc import Callable, Iterable
from dataclasses import dataclass, fields, is_dataclass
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
from atlas.generation.packs import Store, manifest_key

LEGACY_CREST_FIELDS = 2
LEGACY_SETTING_FIELDS = 13
HEADER_BYTES = 12

MAGIC = b"CHG1"


# Stable names of records already stored in CHG1 parent checkpoints.
RELOCATIONS = {
    "requests": ("copperhead.controls", ("Coasts", "Controls", "Structure", "Landforms")),
    "copperhead.forms": ("copperhead.catalogues.forms", ("Reach", "Chain", "Body", "Course")),
    "copperhead.families.provinces": ("copperhead.products.provinces", ("Province",)),
    "copperhead.families.systems": ("copperhead.products.provinces", ("Route", "Edge")),
    "copperhead.families.magic": ("copperhead.products.magic", ("Source", "Occurrence")),
    "copperhead.products.magic": ("copperhead.products.fields", ("Aurora", "Locus", "Pressure")),
}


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
    for previous, (current, names) in RELOCATIONS.items():
        for record in names:
            if (target := result.get(f"atlas.generation.{current}.{record}")) is not None:
                result[f"atlas.generation.{previous}.{record}"] = target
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


def encode_node(x: object, visit: Callable[[object], object]) -> object:
    kind = type(x)
    tag = kind.__module__ + "." + kind.__qualname__
    node: object
    if array(x):
        if x.dtype.hasobject:
            raise ValueError("Expected a numeric product")
        node = ["array", x.dtype.str, x.shape, x.tobytes()]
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
    return node


def encode(root: object) -> bytes:
    nodes: list[object] = []
    indices: dict[int, int] = {}

    def visit(x: object) -> object:
        if x is None or type(x) in (str, int, float, bool, bytes, UUID):
            return x
        if id(x) in indices:
            return [indices[id(x)]]
        if scalar(x) and not array(x):
            return x.item()
        node = encode_node(x, visit)
        indices[id(x)] = len(nodes)
        nodes.append(node)
        return [len(nodes) - 1]

    visit(root)
    body = zlib.compress(cbor2.dumps(nodes), 1)
    return MAGIC + len(body).to_bytes(8, "little") + body


@dataclass
class Decoder:
    known: dict[str, object]
    objects: list[object]

    def value(self, x: object) -> object:
        if reference(x):
            return self.objects[x[0]]
        return x

    def mapping_node(self, key: object, _args: list[object]) -> object:
        pairs = (items(pair) for pair in items(key))
        return {self.value(k): self.value(v) for k, v in pairs}

    def sequence_node(self, key: object, args: list[object]) -> object:
        factories: dict[str, Callable[[Iterable[object]], object]] = {
            "builtins.tuple": tuple,
            "builtins.frozenset": frozenset,
            "builtins.list": list,
        }
        if isinstance(key, str) and key in factories:
            return factories[key](map(self.value, items(args[0])))
        return self.product_node(key, args)

    def product_node(self, key: object, args: list[object]) -> object:
        factory = self.known[str(key)]
        if not product(factory):
            raise ValueError("Unknown geology product")
        fields = list(map(self.value, items(args[0])))
        # Earlier CHG1 records stored the root network separately from refined windows.
        if (
            key == "atlas.generation.copperhead.catalogues.landforms.mountains.Crests"
            and len(fields) == LEGACY_CREST_FIELDS
        ):
            root, windows = fields
            if not mapping(windows):
                raise ValueError("Invalid crest windows")
            if root is not None:
                windows[(-0.5, -0.5, 0.5, 0.5)] = root
            fields = [windows]
        if (
            key == "atlas.generation.copperhead.catalogues.tectonics.Setting"
            and len(fields) == LEGACY_SETTING_FIELDS
        ):
            # CHG1 used consecutive scalars for activation and a pair for breadth.
            gain, saturation, strain, span, steps = fields[8:]
            active = self.known["atlas.generation.copperhead.catalogues.tectonics.Activation"]
            width = self.known["atlas.generation.copperhead.catalogues.tectonics.Breadth"]
            if not product(active) or not product(width):
                raise ValueError("Unknown tectonic controls")
            fields = [*fields[:8], active(*[gain, saturation]), strain, width(*items(span)), steps]
        return factory(*fields)

    def recipe_node(self, key: object, _args: list[object]) -> object:
        recipe = self.known[str(key)]
        if not isinstance(recipe, FunctionType):
            raise TypeError("Unknown geology recipe")
        return recipe

    def model_node(self, key: object, args: list[object]) -> object:
        cls = self.known[str(key)]
        if not isinstance(cls, type) or not issubclass(cls, BaseModel):
            raise TypeError("Unknown geology model")
        return cls.model_validate_json(str(args[0]))

    def enum_node(self, key: object, args: list[object]) -> object:
        cls = self.known[str(key)]
        if not isinstance(cls, type) or not issubclass(cls, Enum):
            raise TypeError("Unknown geology enum")
        return cls[str(args[0])]


def decode(body: bytes) -> object:
    if not body.startswith(MAGIC):
        raise ValueError("Expected a Copperhead geology checkpoint")
    payload = TypeAdapter(list[list[object]]).validate_python(
        cbor2.loads(zlib.decompress(body[HEADER_BYTES:])), strict=True
    )
    reader = Decoder(registry(), [])
    readers: dict[str, Callable[[object, list[object]], object]] = {
        "array": array_node,
        "shape": shape_node,
        "mapping": reader.mapping_node,
        "sequence": reader.sequence_node,
        "product": reader.product_node,
        "recipe": reader.recipe_node,
        "model": reader.model_node,
        "enum": reader.enum_node,
    }
    for tag, key, *args in payload:
        if not isinstance(tag, str) or tag not in readers:
            raise ValueError("Unknown geology product")
        reader.objects.append(readers[tag](key, args))
    return reader.objects[-1]


def array_node(key: object, args: list[object]) -> object:
    dtype: np.dtype[np.generic] = np.dtype(str(key))
    if dtype.hasobject:
        raise ValueError("Expected a numeric product")
    raw = args[1]
    dims = tuple(n for n in items(args[0]) if isinstance(n, int))
    if not isinstance(raw, bytes) or len(dims) != len(items(args[0])):
        raise ValueError("Invalid checkpoint array")
    return np.frombuffer(raw, dtype=dtype).reshape(dims)


def shape_node(key: object, _args: list[object]) -> object:
    if not isinstance(key, bytes):
        raise TypeError("Expected a WKB geometry")
    return shapely.from_wkb(key)


def load(store: Store, ref: MapRef) -> object:
    key = manifest_key(ref)
    if not store.exists(key):
        raise LookupError("Generation resources are missing for this revision")
    prefix = store.read(key, 0, HEADER_BYTES)
    if len(prefix) != HEADER_BYTES or not prefix.startswith(MAGIC):
        raise ValueError("Invalid Copperhead checkpoint")
    return decode(prefix + store.read(key, HEADER_BYTES, int.from_bytes(prefix[4:], "little")))
