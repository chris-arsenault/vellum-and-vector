"""Facts a stored map revision holds about itself. Reading them needs no generation code."""

from dataclasses import dataclass
from enum import StrEnum, auto
from typing import NamedTuple
from uuid import UUID

from pydantic import TypeAdapter

from atlas.contracts import GENERATOR_VERSION, GeneratorVersion, MapRef
from atlas.gis.database import PAGE, Maps
from atlas.gis.queries import Bounds

MISSING = "Map revision was not found"


class Profile(StrEnum):
    """The kind of ground a map shows."""

    WORLD = auto()
    REGION = auto()
    LOCAL = auto()
    SITE = auto()
    INTERIOR = auto()

    @property
    def continental(self) -> bool:
        """Whether its coasts are those of whole landmasses."""
        return self is Profile.WORLD or self is Profile.REGION


class Frame(NamedTuple):
    """The ground a revision covers, in the order native drafts read it."""

    space: bytes
    precision: float
    periodic_width: float | None
    bounds: Bounds
    domain: Bounds
    shape: bytes
    level: int
    profile: Profile


@dataclass(frozen=True)
class Ground:
    frame: Frame
    authored: bool
    edits: int

    @property
    def adoptable(self) -> bool:
        """Whether an author drew coasts here that can start a generated map."""
        return self.authored and self.frame.profile.continental


ROW = TypeAdapter(tuple[bytes, float, float | None, Bounds, Bounds, bytes, int, str, bool, int])
COASTS = TypeAdapter(list[tuple[bytes, bytes]])


def ground(maps: Maps, ref: MapRef) -> Ground:
    maps.require(ref.map_id)
    row = maps.db.execute(
        """SELECT uuid_send(s.id),s.precision,s.periodic_width,r.bounds,s.bounds,
        ST_AsBinary(r.footprint),r.region_level,r.profile,
        coalesce(r.real_scale->>'kind'='authored',false),coalesce((r.real_scale->>'edits')::int,0)
        FROM map.revisions r JOIN map.spaces s ON
        (s.map_id,s.revision,s.id)=(r.map_id,r.revision,r.primary_space_id)
        WHERE r.map_id=%s AND r.revision=%s""",
        (ref.map_id, ref.revision),
        binary=True,
    ).fetchone()
    if row is None:
        raise LookupError(MISSING)
    space, precision, width, bounds, domain, shape, level, profile, authored, edits = (
        ROW.validate_python(row, strict=True)
    )
    frame = Frame(space, precision, width, bounds, domain, shape, level, Profile(profile))
    return Ground(frame, authored, edits)


def authored_coasts(maps: Maps, ref: MapRef, after: UUID) -> list[tuple[bytes, bytes]]:
    """One page of the landmasses an author drew, in identity order."""
    maps.require(ref.map_id)
    rows = maps.db.execute(
        """SELECT uuid_send(f.id),ST_AsBinary(f.geometry)
        FROM map.features f JOIN map.revisions r USING(map_id,revision)
        JOIN map.spaces s ON (s.map_id,s.revision,s.id)=(r.map_id,r.revision,r.primary_space_id)
        WHERE r.map_id=%s AND r.revision=%s AND f.space_id=s.id
        AND r.real_scale->>'kind'='authored' AND f.layer_id='vector:landmasses'
        AND f.geometry && ST_MakeEnvelope(s.bounds[1],s.bounds[2],s.bounds[3],s.bounds[4],0)
        AND f.id>%s ORDER BY f.id LIMIT %s""",
        (ref.map_id, ref.revision, after, PAGE),
        binary=True,
    ).fetchall()
    return COASTS.validate_python(rows, strict=True)


def generator_version(maps: Maps, ref: MapRef) -> GeneratorVersion | None:
    maps.require(ref.map_id)
    row = maps.db.execute(
        "SELECT generator_version FROM map.revisions WHERE map_id=%s AND revision=%s",
        (ref.map_id, ref.revision),
    ).fetchone()
    if row is None:
        raise LookupError(MISSING)
    return GENERATOR_VERSION.validate_python(row[0], strict=True)


def living_version(maps: Maps, ref: MapRef) -> GeneratorVersion | None:
    """The generator of the map's current revision, even when this one has been pruned."""
    maps.require(ref.map_id)
    row = maps.db.execute(
        """SELECT generator_version FROM map.heads JOIN map.revisions USING(map_id,revision)
        WHERE map_id=%s""",
        (ref.map_id,),
    ).fetchone()
    if row is None:
        raise LookupError(MISSING)
    return GENERATOR_VERSION.validate_python(row[0], strict=True)
