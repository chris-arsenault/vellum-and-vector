"""Read retained roots and children, checking every selected post-geology product."""

import sys
from pathlib import Path
from uuid import UUID

from pydantic import TypeAdapter

from atlas.contracts import MapRef
from atlas.generation.geography import LATER, Inputs, Keep, Run, Setting, select
from atlas.generation.manifest import Manifest, live_head, read
from atlas.generation.packs import Disk
from atlas.generation.processes import Owner
from atlas.gis.database import RECORD

SETTINGS = TypeAdapter(dict[str, Setting])


def verify(state: Manifest, parent: Manifest | None) -> set[Owner]:
    s = state.settings
    data = Inputs(
        seed=s.seed,
        area=UUID(int=1),
        local=s.local.kind if s.local else None,
        through=s.through,
        district=any(p.origin.strategy == "district-streets" for p in state.products.values()),
        adopted_region=s.instructions.adopted_region,
        processes={Owner(k): v for k, v in SETTINGS.validate_python(s.processes).items()},
        parent={Owner(k): str(product.id) for k, product in parent.products.items()}
        if parent
        else None,
        instructions={
            p.owner: state.products[p.owner].origin.instructions
            if p.owner in state.products
            else ""
            for p in LATER
        },
    )
    seen: set[Owner] = set()
    for op in select(data).operations:
        key = op.owner
        if isinstance(op, Keep):
            assert parent and state.products[key].id == parent.products[key].id, key
        elif isinstance(op, Run):
            origin = state.products[key].origin
            assert origin.strategy == op.origin.strategy, (key, origin.strategy, op.origin.strategy)
            if not origin.base:
                for source in op.origin.inputs:
                    assert source in origin.inputs, (key, source)
                for upstream in op.reads:
                    if upstream == Owner.ELEVATION or upstream not in state.products:
                        continue
                    revision = state.products[upstream]
                    if not revision.origin.base:
                        assert str(revision.id) in origin.inputs, (key, upstream)
            seen.add(key)
        else:
            assert key not in state.products, key
    return seen


def retained(root: Path, folders: list[str]) -> None:
    packs = Disk(root / "generation-resources/.geology")
    seen: set[Owner] = set()
    for folder in folders:
        descriptor = RECORD.validate_json((root / "maps" / folder / "map.json").read_bytes())
        state = read(packs, MapRef.model_validate(descriptor["reference"]))
        parent = read(packs, live_head(packs, state.parent)) if state.parent else None
        owners = verify(state, parent)
        seen.update(owners)
        print(folder, len(owners), "local products", len(state.products), "total", flush=True)
    print("Remaining owners", sorted({p.owner for p in LATER} - seen))


if __name__ == "__main__":
    retained(Path(sys.argv[1]), sys.argv[2:])
