"""Inspect a retained map's lineage offline, loading no complete generation products."""

import sys
from dataclasses import dataclass
from pathlib import Path
from time import perf_counter

from atlas.contracts import MapRef
from atlas.generation.geology import (
    GEOLOGY,
    Controls,
    GeologyFrame,
    Lineage,
    Request,
    SeedSchedule,
)
from atlas.generation.manifest import Manifest, live_head, read
from atlas.generation.packs import Disk, Pack
from atlas.generation.processes import Owner
from atlas.gis.database import RECORD


@dataclass
class Measure:
    store: Disk
    size: int = 0
    reads: int = 0

    def exists(self, key: str) -> bool:
        return self.store.exists(key)

    def read(self, key: str, offset: int, length: int) -> bytes:
        result = self.store.read(key, offset, length)
        self.reads += 1
        self.size += len(result)
        return result


def verify_geology(manifest: Manifest, parent: Manifest | None, world: Manifest) -> None:
    settings = manifest.settings
    current = {p.owner: manifest.products[p.owner] for p in GEOLOGY}
    coasts = settings.instructions.adopted_coasts
    plan = Request(
        ground=GeologyFrame(
            frame=manifest.frame,
            world_frame=world.frame,
            local=settings.local.kind if settings.local else None,
        ),
        draws=SeedSchedule(seed=settings.seed, rolls=settings.rolls, old_seed=None, old_rolls=None),
        lineage=Lineage(
            parent={Owner(k): str(v.id) for k, v in parent.products.items()} if parent else None,
            adopted_region=settings.instructions.adopted_region,
            adopted_revision=str(coasts.revision) if coasts else None,
        ),
        controls=Controls(
            instructions={owner: product.origin.instructions for owner, product in current.items()},
            base={},
        ),
    ).plan()
    for owner in plan.inherit:
        assert parent and current[owner].id == parent.products[owner].id
    for operation in plan.operations:
        actual = current[operation.owner].origin
        assert actual.strategy == operation.origin.strategy
        if not actual.base:
            assert actual.inputs == operation.origin.inputs + [
                str(current[key].id) for key in operation.reads
            ]
    print(
        "Inherited",
        [str(key) for key in plan.inherit],
        "selected",
        [op.origin.strategy for op in plan.operations],
    )


def inspect(home: Path, folder: str) -> None:
    info = RECORD.validate_json((home / "maps" / folder / "map.json").read_bytes())
    ref: MapRef | None = MapRef.model_validate(info["reference"])
    store = Measure(Disk(home / "generation-resources" / ".geology"))
    seen: set[MapRef] = set()
    chain: list[Manifest] = []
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
        chain.append(manifest)
        ref = live_head(store, manifest.parent) if manifest.parent else None
    for i, child in enumerate(chain):
        verify_geology(child, chain[i + 1] if i + 1 < len(chain) else None, chain[-1])
    print(
        store.reads, "reads", store.size, "bytes including indices and a surface chunk per revision"
    )


if __name__ == "__main__":
    inspect(Path(sys.argv[1]), sys.argv[2])
