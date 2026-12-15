"""Inspect a retained map's lineage offline, loading no complete generation products."""

import sys
from dataclasses import dataclass
from pathlib import Path
from time import perf_counter

from atlas.contracts import MapRef
from atlas.generation.manifest import read
from atlas.generation.packs import Disk, Pack
from atlas.gis.database import RECORD


@dataclass
class Measure:
    store: Disk
    size: int = 0
    reads: int = 0

    def read(self, key: str, offset: int, length: int) -> bytes:
        result = self.store.read(key, offset, length)
        self.reads += 1
        self.size += len(result)
        return result


def inspect(home: Path, folder: str) -> None:
    info = RECORD.validate_json((home / "maps" / folder / "map.json").read_bytes())
    ref: MapRef | None = MapRef.model_validate(info["reference"])
    store = Measure(Disk(home / "generation-resources" / ".geology"))
    seen: set[MapRef] = set()
    while ref:
        if ref in seen:
            raise ValueError("Recursive map ancestry")
        seen.add(ref)
        start = perf_counter()
        count = store.size
        manifest = read(store, ref)
        elapsed = perf_counter() - start
        length = store.size - count
        for product in manifest.products.values():
            Pack.open(store, product.pack.key, product.pack.kind)
        if manifest.surface:
            tiles = Pack.open(store, manifest.surface, 4)
            if tiles.spans:
                tiles.chunk(0)
        print(
            ref.map_id,
            manifest.settings.through,
            len(manifest.products),
            f"{elapsed * 1000:.2f}ms",
            length,
            "manifest bytes",
        )
        ref = manifest.parent
    print(
        store.reads, "reads", store.size, "bytes including indices and a surface chunk per revision"
    )


if __name__ == "__main__":
    inspect(Path(sys.argv[1]), sys.argv[2])
