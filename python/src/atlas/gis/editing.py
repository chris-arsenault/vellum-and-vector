from typing import Annotated

from pydantic import Field, TypeAdapter

from atlas.contracts import Record, decode_cbor
from atlas.gis.authored import NewMap
from atlas.gis.database import Maps
from atlas.gis.floors import Floors
from atlas.gis.painting import Step, Terrain
from atlas.gis.vector import Edit, Replay

CALL = TypeAdapter(
    Annotated[NewMap | Terrain | Step | Edit | Replay | Floors, Field(discriminator="method")]
)


def editing(maps: Maps, body: bytes) -> Record:
    return decode_cbor(body, CALL).answer(maps)
