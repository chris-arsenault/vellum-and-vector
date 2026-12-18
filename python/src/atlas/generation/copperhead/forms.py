"""Shape batches using caller-supplied profiles, stream keys and constraints."""

import atlas_native as native

from .arrays import Field, buffer, unpack
from .shapes import Profile

type Run = tuple[float, float, int, int, float | None]
type Outline = tuple[Field, bool, list[Run]]


def shape(
    seed: int,
    streams: tuple[str, str],
    profiles: list[Profile],
    bands: list[tuple[int, float, float]],
    courses: list[Outline],
    fences: list[Field],
) -> tuple[list[Field], list[tuple[int, Field]]]:
    lines, bodies = native.shape_courses(
        seed,
        streams,
        profiles,
        bands,
        [(buffer(points), closed, runs) for points, closed, runs in courses],
        [(buffer(f), True) for f in fences],
    )
    return [unpack(line, 2) for line in lines], [(i, unpack(b, 2)) for i, b in bodies]
