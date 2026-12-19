"""Choose the generator before touching any engine's private checkpoints."""

from typing import Final

import atlas_native

from atlas.contracts import Contract, GeneratorVersion
from atlas.generation import copperhead
from atlas.generation.requests import Ground, Source
from atlas.gis.database import Maps
from atlas.gis.revisions import generator_version, living_version


class Generator(Contract):
    version: GeneratorVersion
    name: str
    unavailable_reason: str | None = None


V2 = Generator(
    version=2,
    name="V2",
    unavailable_reason=None
    if hasattr(atlas_native, "NativeDraft")
    else "Start the V2 host to use this generator.",
)
COPPERHEAD = Generator(
    version=copperhead.VERSION,
    name=copperhead.NAME,
)
GENERATORS: Final = {engine.version: engine for engine in (V2, COPPERHEAD)}


def choose(maps: Maps, source: Ground) -> Generator:
    requested = source.generator_version
    target = source.map if isinstance(source, Source) else None
    if target or source.selection:
        if target:
            version = generator_version(maps, target)
        else:
            if not source.selection:
                raise ValueError("Parent selection is required")
            # A selection follows the living parent even after its old revision is pruned.
            version = living_version(maps, source.selection.parent)
        if version is None:
            raise ValueError("This map has no generator. Adopt authored coasts to start a new map.")
        if requested is not None and requested != version:
            raise ValueError("The generator must match the existing map or parent")
    else:
        version = (
            requested
            if requested is not None
            else (V2.version if source.adopt else COPPERHEAD.version)
        )
    engine = GENERATORS[version]
    if engine.unavailable_reason:
        raise NotImplementedError(engine.unavailable_reason)
    if version == copperhead.VERSION and (source.adopt or source.local):
        raise ValueError("Copperhead supports world and regional geology only")
    return engine
