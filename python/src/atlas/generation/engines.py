"""Choose the generator before touching any engine's private checkpoints."""

from typing import Final

from atlas.contracts import GENERATOR_VERSION, Contract, GeneratorVersion, MapRef
from atlas.generation import copperhead
from atlas.generation.requests import Ground, Source
from atlas.gis.database import Maps


class Generator(Contract):
    version: GeneratorVersion
    name: str
    unavailable_reason: str | None = None


V2 = Generator(version=2, name="V2")
COPPERHEAD = Generator(
    version=copperhead.VERSION,
    name=copperhead.NAME,
    unavailable_reason="Copperhead cannot generate worlds yet. Continental geology is not available.",
)
GENERATORS: Final = {engine.version: engine for engine in (V2, COPPERHEAD)}


def stored_version(maps: Maps, ref: MapRef, *, current: bool = False) -> GeneratorVersion | None:
    """A selection follows the living parent even after its old revision is pruned."""
    maps.require(ref.map_id)
    if current:
        row = maps.db.execute(
            """SELECT generator_version FROM map.heads JOIN map.revisions USING(map_id,revision)
            WHERE map_id=%s""",
            (ref.map_id,),
        ).fetchone()
    else:
        row = maps.db.execute(
            "SELECT generator_version FROM map.revisions WHERE map_id=%s AND revision=%s",
            (ref.map_id, ref.revision),
        ).fetchone()
    if row is None:
        raise LookupError("Map revision was not found")
    return GENERATOR_VERSION.validate_python(row[0], strict=True)


def choose(maps: Maps, source: Ground) -> Generator:
    requested = source.generator_version
    target = source.map if isinstance(source, Source) else None
    if target or source.selection:
        if target:
            version = stored_version(maps, target)
        else:
            assert source.selection
            version = stored_version(maps, source.selection.parent, current=True)
        if version is None:
            raise ValueError("This map has no generator. Adopt authored coasts to start a new map.")
        if requested is not None and requested != version:
            raise ValueError("The generator must match the existing map or parent")
    else:
        version = requested if requested is not None else V2.version
    engine = GENERATORS[version]
    if engine.unavailable_reason:
        raise NotImplementedError(engine.unavailable_reason)
    return engine
