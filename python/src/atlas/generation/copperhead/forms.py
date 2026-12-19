"""Shape batches using caller-supplied profiles, stream keys and constraints."""

from dataclasses import dataclass, field

import atlas_native as native

from .arrays import Field, buffer, unpack
from .shapes import Profile

type Run = tuple[float, float, int, int, float | None]
type Outline = tuple[Field, bool, list[Run]]


@dataclass(frozen=True)
class Batch:
    """Courses drawn together so none of them crosses another, or any fence."""

    courses: list[Outline]
    profiles: list[Profile]
    # How many courses in turn share each range of wavelengths.
    bands: list[tuple[int, float, float]]
    fences: list[Field] = field(default_factory=list[Field])

    def draw(
        self, seed: int, streams: tuple[str, str]
    ) -> tuple[list[Field], list[tuple[int, Field]]]:
        """Each redrawn course, and any bodies it shed with the course they came from."""
        lines, bodies = native.shape_courses(
            seed,
            streams,
            self.profiles,
            self.bands,
            [(buffer(points), closed, runs) for points, closed, runs in self.courses],
            [(buffer(fence), True) for fence in self.fences],
        )
        return [unpack(line, 2) for line in lines], [(i, unpack(b, 2)) for i, b in bodies]
