"""Read-only commands for kept maps."""

from collections import Counter

from atlas.contracts import MapRef

from .client import Atlas, Descriptor, Layer, slug, wire, write


def raster(atlas: Atlas, name: str, ref: MapRef, layers: list[str]) -> None:
    folder = atlas.folder(name)
    folder.mkdir(parents=True, exist_ok=True)
    descriptor = Descriptor.model_validate(atlas.open(ref))
    rasters = [layer for layer in descriptor.layers if layer.source["kind"] == "raster"]
    # Prefer exact IDs, then case-insensitive IDs, names and suffixes.
    exact = {layer.id: layer for layer in rasters}
    aliases: dict[str, Layer] = {}
    for layer in rasters:
        aliases.setdefault(layer.id.lower(), layer)
    for layer in rasters:
        aliases.setdefault(layer.name.lower(), layer)
    for layer in rasters:
        aliases.setdefault(layer.id.rsplit(":", 1)[-1].lower(), layer)
    for query in layers:
        match = exact.get(query) or aliases.get(query.lower())
        if match is None:
            available = ", ".join(f"{layer.id} ({layer.name})" for layer in rasters)
            raise ValueError(f"No raster layer '{query}'. Available: {available}")
        path = folder / f"{slug(match.id)}.tif"
        path.write_bytes(atlas.asset(ref, match))
        print(path)


def history(atlas: Atlas, name: str, ref: MapRef) -> None:
    path = atlas.folder(name) / "history.json"
    write(path, atlas.call("read", "history", wire(ref), None))
    print(path)


def inventory(atlas: Atlas, name: str) -> tuple[dict[str, str], Counter[tuple[str, str]]]:
    ref = atlas.reference(name)
    space = Descriptor.model_validate(atlas.open(ref)).primary_space_id
    revisions = {str(r["title"]): str(r["id"]) for r in atlas.pages(ref)}
    kinds = Counter((str(f["layerId"]), str(f["kind"])) for f in atlas.pages(ref, space))
    return revisions, kinds


def compare(atlas: Atlas, first: str, second: str) -> None:
    a, left = inventory(atlas, first)
    b, right = inventory(atlas, second)
    print(f"{first} against {second}")
    for owner in sorted(a.keys() | b.keys()):
        before, after = a.get(owner, "absent"), b.get(owner, "absent")
        print(f"  {owner}: " + (f"shared {before}" if before == after else f"{before} -> {after}"))
    print(f"layer / feature kind\t{first}\t{second}")
    for key in sorted(left.keys() | right.keys()):
        print(f"{key[0]} / {key[1]}\t{left[key]}\t{right[key]}")
