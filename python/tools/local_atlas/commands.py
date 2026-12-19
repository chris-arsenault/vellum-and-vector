"""Create and vary LAN candidates, then keep their published maps."""

import argparse
import re
from contextlib import suppress
from time import perf_counter
from typing import Literal
from uuid import uuid4

from pydantic import Field, JsonValue, TypeAdapter

from atlas.contracts import RECORD, Contract, MapRef, Record
from atlas.maps.geometry import Geometry

from .client import (
    EMPTY_NAVIGATION,
    ENGINE,
    ROWS,
    Atlas,
    Descriptor,
    Generator,
    compact,
    wire,
    write,
)
from .inspect_map import compare, history, raster
from .picture import extent
from .report import report
from .supplied import reports

GEOMETRY = TypeAdapter(Geometry)


class Options(Contract):
    command: str
    args: list[str] = Field(default_factory=list[str])
    name: str | None = None
    width: float | None = Field(default=None, gt=0)
    height: float | None = Field(default=None, gt=0)
    quality: Literal["draft", "standard", "fine"] | None = None
    seed: int | None = Field(default=None, ge=-(2**31), lt=2**31)
    adaptive: int | None = Field(default=None, ge=0, le=255)
    through: str | None = None
    fresh: bool = False
    at: tuple[float, float] | None = None
    outline: bool = False
    choice: int | None = Field(default=None, ge=0)
    parent: str | None = None
    level: Literal["region", "city", "street", "ground"] = "region"
    hex_size: Literal["1.5m", "3m", "10m", "30m", "100m", "300m"] | None = None
    start_from: str | None = None
    reroll: bool = False


def coordinates(value: str) -> tuple[float, float]:
    x, y = value.split(",")
    return float(x), float(y)


def parse(argv: list[str]) -> Options:
    parser = argparse.ArgumentParser(prog="local_atlas", allow_abbrev=False)
    parser.add_argument("--version", action="version", version=f"local_atlas {ENGINE}")
    sub = parser.add_subparsers(dest="command", required=True)
    supplied = sub.add_parser("supplied", help="Inspect published test maps in disposable PostGIS")
    supplied.add_argument(
        "args", nargs="*", metavar="SCENE", help="island, coast, glen, village (default all)"
    )
    world = sub.add_parser("world", allow_abbrev=False, help="Create or open a kept world")
    region = sub.add_parser("region", allow_abbrev=False, help="Refine part of a parent map")
    rerun = sub.add_parser("rerun", allow_abbrev=False, help="Recompute from a stage or process")
    for cmd in (world, region, rerun):
        cmd.add_argument("--name", required=cmd is region)
        cmd.add_argument("--through")
    for cmd in (world, region):
        cmd.add_argument("--fresh", action="store_true")
        cmd.add_argument("--width", type=float)
        cmd.add_argument("--height", type=float)
        cmd.add_argument("--quality", choices=["draft", "standard", "fine"])
        cmd.add_argument("--adaptive", type=int)
        cmd.add_argument("--seed", type=int)
    region.add_argument("--at", required=True, type=coordinates, metavar="X,Y")
    region.add_argument("--outline", action="store_true")
    region.add_argument("--choice", type=int)
    region.add_argument("--level", default="region", choices=["region", "city", "street", "ground"])
    region.add_argument("--hex-size")
    for cmd in (region, rerun):
        cmd.add_argument("--parent")
    rerun.add_argument("args", nargs=1, metavar="MAP_FOLDER")
    rerun.add_argument("--from", dest="start_from", required=True)
    rerun.add_argument("--reroll", action="store_true")
    for command in ["geology", "summary", "history", "check-map", "compare", "raster"]:
        cmd = sub.add_parser(command, allow_abbrev=False)
        cmd.add_argument(
            "args",
            metavar="ACTION_JSON" if command == "geology" else "MAP_FOLDER",
            nargs="+" if command == "raster" else 2 if command == "compare" else 1,
        )
    # argparse treats a negative X,Y pair as a flag.
    argv = argv.copy()
    if "--at" in argv:
        i = argv.index("--at")
        if i + 1 < len(argv) and "," in argv[i + 1]:
            argv[i : i + 2] = ["--at=" + argv[i + 1]]
    return Options.model_validate(vars(parser.parse_args(argv)))


def outline(
    atlas: Atlas, parent: Descriptor, point: tuple[float, float], choice: int | None
) -> Record:
    response = RECORD.validate_python(
        atlas.call(
            "navigation",
            "choices",
            wire(parent.reference),
            EMPTY_NAVIGATION,
            {
                "spaceId": parent.primary_space_id,
                "parentId": None,
                "editingId": None,
                "position": point,
                "viewport": parent.bounds,
                "cuts": [],
            },
        )
    )
    choices = ROWS.validate_python(response["candidates"])
    if not choices:
        raise ValueError("The parent map offers no region at that point")
    for i, item in enumerate(choices):
        w, s, e, n = extent(GEOMETRY.validate_python(item["geometry"]))
        print(f"  choice {i}: {item['name']} ({e - w:.0f} \N{MULTIPLICATION SIGN} {n - s:.0f} m)")
    if choice is None or choice >= len(choices):
        raise ValueError("Choose one of these regions with --choice n")
    selected = choices[choice]
    print(f"Refining choice {choice}, {selected['name']}")
    return {
        "id": str(uuid4()),
        "name": selected["name"],
        "spaceId": parent.primary_space_id,
        "parentId": None,
        "geometry": selected["geometry"],
        "child": None,
    }


def region_selection(atlas: Atlas, o: Options) -> Record:
    if not o.name or not o.at:
        raise ValueError("Region requires --name and --at X,Y")
    if o.outline:
        if o.width or o.height:
            raise ValueError("Choose --outline or --width")
    elif not o.width or o.choice is not None:
        raise ValueError("Choose --width or --outline with --choice")
    if o.hex_size and o.level not in ("street", "ground"):
        raise ValueError("Street and ground accept --hex-size")
    if not o.fresh:
        try:
            atlas.reference(o.name)
        except FileNotFoundError:
            pass
        else:
            raise ValueError(f"Map '{o.name}' already exists. Use rerun or pass --fresh.")
    parent = Descriptor.model_validate(atlas.open(atlas.reference(o.parent)))
    path: list[JsonValue] = []
    if o.outline:
        region = outline(atlas, parent, o.at, o.choice)
        path.append(region)
        geometry = region["geometry"]
    else:
        x, y = o.at
        assert o.width is not None
        w = o.width / 2
        d = (o.height or 1.5 * w) / 2
        geometry = RECORD.validate_python(
            {
                "type": "Polygon",
                "coordinates": [
                    [[x - w, y - d], [x + w, y - d], [x + w, y + d], [x - w, y + d], [x - w, y - d]]
                ],
            }
        )
    return {
        "parent": wire(parent.reference),
        "spaceId": parent.primary_space_id,
        "geometry": geometry,
        "regionPath": path,
        "featureIds": [],
    }


def rerun_start(atlas: Atlas, o: Options, name: str) -> Record:
    source = o.args[0]
    ref = atlas.reference(source)
    action: Record = {
        "action": "start",
        "map": wire(ref),
        "copy": name != source,
        "allStages": False,
    }
    descriptor = Descriptor.model_validate(atlas.open(ref))
    if descriptor.generator_version == Generator.COPPERHEAD:
        if o.parent:
            raise ValueError("Copperhead uses the retained parent")
        return action
    if o.parent:
        action["parent"] = wire(atlas.reference(o.parent))
    else:
        pinned = descriptor.parent
        if pinned and (latest := atlas.latest(pinned)) != pinned:
            print(
                f"Refreshing parent {pinned.map_id} from revision {pinned.revision} to {latest.revision}"
            )
            action["parent"] = wire(latest)
    return action


def start(atlas: Atlas, o: Options, name: str) -> Record:
    if o.command == "rerun":
        return rerun_start(atlas, o, name)
    action: Record = {
        "action": "start",
        "seed": o.seed,
        "allStages": o.through is None,
        "quality": o.quality,
        "adaptive": o.adaptive,
    }
    if o.command == "world":
        action["generatorVersion"] = (
            Generator.V2 if ENGINE == "V2" else Generator.COPPERHEAD
        ).value
        action["frame"] = [0, 0, o.width or 6000000, o.height or 3000000]
    else:
        action["selection"] = region_selection(atlas, o)
        if o.level == "city":
            action["local"] = {"kind": "city"}
        elif o.level != "region":
            action["local"] = {"kind": o.level, "hexSize": o.hex_size or "3m"}
    return action


def reached(preview: Record, through: str) -> bool:
    def token(text: str) -> str:
        return re.sub("[-_ ]", "", text.lower())

    stages = ROWS.validate_python(preview["stages"])
    for stage in stages:
        name = str(stage["name"])
        if token(name) == token(through) or (
            token(through) == "geology" and name in ("Continental geology", "Local geology")
        ):
            return stage["run"] is True
    names = ", ".join(str(s["name"]) for s in stages)
    raise ValueError(f"No stage named '{through}'. Available stages: {names}")


def generate(atlas: Atlas, o: Options) -> None:
    if (
        o.command == "world"
        and not o.model_dump(exclude_defaults=True, exclude={"command"})
        and atlas.world.exists()
    ):
        print(f"Kept {ENGINE} world", compact(wire(atlas.reference(None))))
        return
    name = o.name or (o.args[0] if o.command == "rerun" else f"{ENGINE} world")
    directory = atlas.folder(name)
    action = start(atlas, o, name)
    began = perf_counter()
    preview = RECORD.validate_python(atlas.geology(action))
    opened = perf_counter()
    try:
        if o.command == "rerun":
            preview = RECORD.validate_python(
                atlas.geology(
                    {
                        "action": "vary",
                        "candidate": preview["candidate"],
                        "change": {
                            "kind": "rerun",
                            "from": o.start_from,
                            "reroll": o.reroll,
                            "through": o.through,
                        },
                    }
                )
            )
        elif o.through:
            while not reached(preview, o.through):
                preview = RECORD.validate_python(
                    atlas.geology(
                        {
                            "action": "vary",
                            "candidate": preview["candidate"],
                            "change": {"kind": "advance"},
                        }
                    )
                )
        computed = perf_counter()
        ref = MapRef.model_validate(
            atlas.geology({"action": "accept", "candidate": preview["candidate"], "name": name})
        )
    except (OSError, ValueError, KeyError):
        with suppress(OSError, ValueError, KeyError):
            atlas.geology({"action": "discard", "candidates": [preview["candidate"]]})
        raise
    published = perf_counter()
    atlas.save(ref)
    report(atlas, ref, directory)
    if o.command == "world" and o.name is None:
        write(atlas.world, {"reference": wire(ref)})
    if o.command == "rerun":
        end = perf_counter()
        phases = {
            "open": opened - began,
            "compute": computed - opened,
            "publish": published - computed,
            "report": end - published,
        }
        spent = ", ".join(f"{phase} {seconds:.1f}s" for phase, seconds in phases.items())
        print(f"Reran {o.args[0]} from '{o.start_from}' -> {name} in {end - began:.1f}s ({spent})")


def geology(atlas: Atlas, action: Record) -> None:
    """Send one editor action. An accepted candidate is kept under the name it was given."""
    match action:
        case {"action": "accept", "name": str(name)}:
            folder = atlas.folder(name)
            ref = MapRef.model_validate(atlas.geology(action))
            atlas.save(ref)
            write(folder / "map.json", atlas.open(ref))
            print(compact(wire(ref)))
        case {"action": "accept"}:
            raise ValueError("Accept requires a map name")
        case _:
            print(compact(atlas.geology(action)))


def inspect(atlas: Atlas, o: Options) -> None:
    """Read one kept map. Opening it is the whole of check-map."""
    name, *layers = o.args
    if o.command == "raster" and not layers:
        raise ValueError("raster MAP_FOLDER LAYER...")
    ref = atlas.reference(name)
    match o.command:
        case "summary":
            report(atlas, ref, atlas.folder(name))
        case "history":
            history(atlas, name, ref)
        case "raster":
            raster(atlas, name, ref, layers)
        case _:
            pass


def run(atlas: Atlas, o: Options) -> None:
    match o.command:
        case "supplied":
            reports(atlas.reports / "supplied", o.args)
        case "world" | "region" | "rerun":
            generate(atlas, o)
        case "geology":
            geology(atlas, RECORD.validate_json(o.args[0]))
        case "compare":
            compare(atlas, o.args[0], o.args[1])
        case _:
            inspect(atlas, o)
