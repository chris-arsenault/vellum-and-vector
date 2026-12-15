"""Publish the same small, generation-free maps in browser and GIS checks."""

import json
from pathlib import Path
from subprocess import run

from pydantic import TypeAdapter

from atlas.contracts import Contract, MapRef
from atlas.gis.batches import Asset, Batch
from atlas.gis.database import Maps, Record
from atlas.gis.layout import Descriptor, Layer
from atlas.gis.library import SaveRequest, save
from atlas.gis.navigation import State
from atlas.gis.publication import Publisher


def export(root: Path, destination: Path) -> None:
    run(
        [
            "cargo",
            "+stable",
            "run",
            "-p",
            "atlas-host",
            "--example",
            "browser_fixture",
            "--",
            destination,
        ],
        cwd=root,
        check=True,
    )


class Fixture(Contract):
    descriptor: Descriptor
    batches: list[Batch]
    additional: list[tuple[list[Layer], Asset]]


SUPPLIED = TypeAdapter(tuple[Record, list[MapRef], list[Fixture]])


def install(maps: Maps, root: Path) -> tuple[bytes, dict[str, Descriptor]]:
    refs, saved, fixtures = SUPPLIED.validate_json((root / "maps.json").read_bytes(), strict=True)
    for item in fixtures:
        publisher = Publisher(maps)
        ref = item.descriptor.reference
        publisher.begin(item.descriptor, None, False)
        for batch in item.batches:
            publisher.append(ref, batch)
        for layers, asset in item.additional:
            publisher.add_layers(ref, layers, asset)
        publisher.finish(ref)
    for ref in saved:
        save(
            maps, SaveRequest(reference=ref, expected_version=None, navigation=State(), settings={})
        )
    return json.dumps(refs).encode(), {item.descriptor.name: item.descriptor for item in fixtures}
