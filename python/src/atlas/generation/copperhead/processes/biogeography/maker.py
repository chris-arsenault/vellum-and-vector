"""What every kind of population needs in order to be placed."""

from dataclasses import dataclass
from functools import cached_property
from math import ceil, sqrt
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask, identity, key
from atlas.generation.copperhead.catalogues.wildlife import DETAILS
from atlas.generation.copperhead.chance import keyed, noise, smooth
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.products.biogeography import Population, Site
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Radii, Subject

from .animals import Bestiary
from .ground import Ground
from .traffic import traffic

# Cells over which a way forgets the squares it was found on, and how far it strays from them.
ROUNDING, WANDER = 5, 7.0


@dataclass(frozen=True)
class Maker:
    ground: Ground
    bestiary: Bestiary

    @property
    def view(self) -> View:
        return self.ground.view

    @cached_property
    def traffic(self) -> Field:
        return traffic(self.ground)

    def uid(self, role: str, *cells: int) -> UUID:
        spots = "/".join(f"{x:.0f}/{y:.0f}" for x, y in map(self.xy, cells))
        return identity(self.ground.inputs.seed, f"animals/{role}/{spots}")

    def draw(self, uid: UUID, count: int = 1) -> list[float]:
        return keyed(0, "animal population", [key(uid, "draw")], count).ravel().tolist()

    def xy(self, cell: int) -> XY:
        point = self.ground.point(cell)
        return point.x, point.y

    def seats(self, uid: UUID, role: str, held: Mask, where: Field) -> tuple[XY, ...]:
        """Where dens, colonies and the like lie, on the better half of the ground they need."""
        cells = np.flatnonzero(held)
        if not cells.size:
            return ()
        best = cells[where[cells] >= np.median(where[cells])]
        count = ceil(cells.size * self.ground.cell_m2 / DETAILS[role].spacing_m ** 2)
        draws = keyed(0, "animal details", [key(uid, "seats")], count).ravel()
        return tuple(self.xy(best.item(int(u * best.size))) for u in draws.tolist())

    def line(self, uid: UUID, cells: Indices) -> Geometry:
        """A way across the map without the squares it was found on."""
        x, y = self.ground.level.points
        path = np.column_stack((x[cells], y[cells]))
        step, chart = self.ground.level.step, self.ground.inputs.chart
        if self.ground.inputs.wraps:
            path[:, 0] = np.unwrap(path[:, 0], period=chart.width)
        if len(path) == 1:
            return geo.Point(path[0])
        reach = np.arange(-2 * ROUNDING, 2 * ROUNDING + 1)
        weight = np.exp(-0.5 * (reach / ROUNDING) ** 2)
        padded = np.pad(
            path, ((2 * ROUNDING, 2 * ROUNDING), (0, 0)), mode="reflect", reflect_type="odd"
        )
        smoothed = ndi.convolve1d(padded, weight / weight.sum(), axis=0)[
            reach.size // 2 : -(reach.size // 2)
        ]
        bends = [
            noise(key(uid, "way"), axis, smoothed, smooth(12 * step), step)
            for axis in ("east", "north")
        ]
        return geo.LineString(smoothed + WANDER * step * np.column_stack(bends))

    @staticmethod
    def site(owner: UUID, site: Site, body: Geometry, part: str = "") -> Subject[Site]:
        span = sqrt(body.area) or body.length
        uid = identity(owner, f"site/{site.kind}/{part}")
        centre = body.representative_point()
        return Subject(uid, centre, Radii(span, span), site, parent=owner, body=body)

    @staticmethod
    def subject(uid: UUID, population: Population, body: Geometry) -> Subject[Population]:
        span = sqrt(body.area) or body.length
        centre = geo.Point(population.moment)
        radii = Radii(span, span)
        return Subject(uid, centre, radii, population, parent=population.kin, body=body)


def runs(flags: Mask) -> list[tuple[int, int]]:
    """Unbroken stretches, as where each begins and where it has ended."""
    edges = np.flatnonzero(np.diff(np.concatenate(([0], flags.astype(np.int64), [0]))))
    return list(zip(edges[::2].tolist(), edges[1::2].tolist(), strict=True))
