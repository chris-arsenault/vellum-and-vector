"""Compact agent views over published editor records."""

from pydantic import JsonValue, TypeAdapter

from atlas.gis.database import RECORD, Record

CAP = 200
ROWS = TypeAdapter(list[Record])


def rows(item: Record, key: str) -> list[Record]:
    return ROWS.validate_python(item.get(key, []), strict=True)


def saved(page: Record) -> Record:
    items = rows(page, "items")
    return {
        "maps": [
            {
                "name": row["name"],
                "map": row["reference"],
                "savedAt": row["savedAt"],
                "generatorVersion": row.get("generatorVersion"),
            }
            for row in items[:CAP]
        ],
        "next": page["next"],
        "truncated": len(items) > CAP,
    }


def describe(item: Record) -> Record:
    terrain: Record | None = None
    layers: list[JsonValue] = []
    for layer in rows(item, "layers"):
        source = RECORD.validate_python(layer["source"])
        catalog = RECORD.validate_python(layer["catalog"])
        types = rows(catalog, "featureTypes")
        count = sum(n for t in types if isinstance(n := t.get("count"), int))
        if layer["id"] == "terrain":
            raster = RECORD.validate_python(source["data"])
            terrain = {k: raster.get(k) for k in ("width", "height", "cellSpan")}
            terrain["bands"] = len(rows(raster, "bands"))
        layers.append(
            {
                "id": layer["id"],
                "name": layer["name"],
                "source": source["kind"],
                "geometries": catalog["geometries"],
                "kinds": len(types),
                "featureCount": count,
            }
        )
    return {
        "map": item["reference"],
        "name": item["name"],
        "profile": item["profile"],
        "generatorVersion": item.get("generatorVersion"),
        "boundsMetres": item["bounds"],
        "terrainRaster": terrain,
        "layers": layers,
    }


def layer_id(item: Record, layer: JsonValue) -> str | None:
    if layer is None:
        return None
    ids = [str(row["id"]) for row in rows(item, "layers")]
    for identity in ids:
        if identity in (layer, f"vector:{layer}"):
            return identity
    raise ValueError(f'No layer "{layer}" on this map. Layers: {", ".join(ids)}')


def kinds(item: Record, only: str | None) -> Record:
    summary: list[JsonValue] = []
    kinds: list[JsonValue] = []
    for layer in rows(item, "layers"):
        if RECORD.validate_python(layer["source"])["kind"] != "vector":
            continue
        identity = layer["id"]
        types = rows(RECORD.validate_python(layer["catalog"]), "featureTypes")
        summary.append({"layer": identity, "kinds": len(types)})
        if only is not None and only != identity:
            continue
        for t in types:
            path = t.get("path")
            kinds.append(
                {
                    "layer": identity,
                    "id": t["id"],
                    "kind": t["kind"],
                    "label": t["label"],
                    "geometry": t["geometries"],
                    "path": " / ".join(map(str, path)) if isinstance(path, list) else "",
                }
            )
    return {"layers": summary, "kinds": kinds[:CAP], "truncated": len(kinds) > CAP}


def features(page: Record, limit: JsonValue) -> Record:
    size = max(1, min(CAP, limit)) if type(limit) is int and limit >= 0 else 50
    items = rows(page, "items")
    shown = items[:size]
    more = len(items) > size
    fields = ("id", "kind", "name", "geometry", "attributes")
    return {
        "features": [{"layer": row["layerId"], **{k: row.get(k) for k in fields}} for row in shown],
        "next": shown[-1]["id"] if more else page["next"],
        "truncated": more,
    }


def history(item: Record) -> Record:
    steps = rows(item, "steps")
    return {"steps": [*steps[-CAP:]], "truncated": len(steps) > CAP}


def outcome(item: Record) -> Record:
    return {
        "map": RECORD.validate_python(item["map"])["reference"],
        "changed": item["changed"],
        "created": item["created"],
        "history": history(RECORD.validate_python(item["history"])),
    }
