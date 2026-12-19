from typing import Annotated

from pydantic import Field, TypeAdapter

from atlas.contracts import Record, decode_cbor
from atlas.gis.authored import NewMap, create
from atlas.gis.commands import Edit, Replay
from atlas.gis.database import Maps
from atlas.gis.floors import Floors, open_floors
from atlas.gis.painting import Step, Terrain, paint
from atlas.gis.vector import apply

CALL = TypeAdapter(
    Annotated[NewMap | Terrain | Step | Edit | Replay | Floors, Field(discriminator="method")]
)


def editing(maps: Maps, body: bytes) -> Record:
    command = decode_cbor(body, CALL)
    match command:
        case NewMap():
            return create(maps, command.args[0])
        case Terrain():
            return paint(maps, *command.args)
        case Step():
            return paint(maps, command.args[0], command.method)
        case Edit():
            return apply(maps, *command.args)
        case Replay():
            return apply(maps, command.args[0], command.method)
        case Floors():
            return open_floors(maps, *command.args)
