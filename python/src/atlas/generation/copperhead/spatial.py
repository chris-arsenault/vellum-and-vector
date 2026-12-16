"""Planar GEOS operations shared by topology consumers and generation."""

from collections.abc import Iterable

import numpy as np
import shapely as geo
from shapely import MultiPolygon, Polygon
from shapely.affinity import translate
from shapely.geometry.base import BaseGeometry as Geometry

from .arrays import Field
from .scale import Scale


def polygons(g: Geometry) -> list[Polygon]:
    if g.is_empty:
        return []
    if isinstance(g, Polygon):
        return [g]
    if g.geom_type in ("MultiPolygon", "GeometryCollection"):
        return [p for part in parts(geo.get_parts(g)) for p in polygons(part)]
    return []


def union(items: Iterable[Geometry]) -> Geometry:
    return geo.union_all(list(items))


def area(g: Geometry) -> Geometry:
    if not g.is_valid:
        g = geo.make_valid(g)
    if isinstance(g, (Polygon, MultiPolygon)):
        return g
    return union(polygons(g))


def copies(g: Geometry, scale: Scale) -> list[Geometry]:
    if not scale.cylindrical:
        return [g]
    return [translate(g, xoff=-scale.width), g, translate(g, xoff=scale.width)]


def crop(g: Geometry, scale: Scale) -> Geometry:
    return area(
        union(c.intersection(scale.frame) for c in copies(g, scale) if scale.frame.intersects(c))
    )


def coords(g: Geometry) -> Field:
    return np.asarray(geo.get_coordinates(g), dtype=np.float64)


def parts(items: Iterable[object]) -> list[Geometry]:
    return [item for item in items if isinstance(item, Geometry)]


class GroundIndex:
    """Containment and distance to occupied polygons, including interior rings."""

    def __init__(self, land: list[Geometry]) -> None:
        self.land = land
        self.index = geo.STRtree(land)
        self.edges: list[geo.LineString] = []
        for g in land:
            geo.prepare(g)
            for polygon in polygons(g):
                for ring in (polygon.exterior, *polygon.interiors):
                    line = coords(ring)
                    # Index short runs instead of asking GEOS to measure a whole
                    # continent at every site. Adjacent runs share one endpoint.
                    self.edges.extend(
                        geo.LineString(line[i : i + 33]) for i in range(0, len(line) - 1, 32)
                    )
        self.boundaries = geo.STRtree(self.edges)

    def distance(self, p: geo.Point) -> float:
        if not self.edges:
            return float("inf")
        candidates = self.index.query(p)
        if any(self.land[int(candidates.item(i))].covers(p) for i in range(len(candidates))):
            return 0.0
        return self.edges[int(self.boundaries.nearest(p))].distance(p)
