from typing import Annotated

from pydantic import Field, TypeAdapter

from atlas.contracts import decode_cbor
from atlas.gis.authored import NewMap, create
from atlas.gis.database import Maps, Record
from atlas.gis.painting import Step, Terrain, paint

CALL = TypeAdapter(Annotated[NewMap | Terrain | Step, Field(discriminator="method")])


def editing(maps: Maps, body: bytes) -> Record:
    command = decode_cbor(body, CALL)
    match command:
        case NewMap():
            return create(maps, command.args[0])
        case Terrain():
            return paint(maps, *command.args)
        case Step():
            return paint(maps, command.args[0], command.method)
