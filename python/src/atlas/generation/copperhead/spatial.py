"""Planar GEOS operations shared by topology consumers and generation."""

from collections.abc import Iterable
from math import hypot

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
    """Occupied land and real shorelines, including those outside a crop."""

    def __init__(self, land: list[Geometry], shores: Iterable[Geometry] | None = None) -> None:
        self.land = land
        self.index = geo.STRtree(land)
        for g in land:
            geo.prepare(g)
        if shores is None:
            shores = (g.boundary for g in land)
        # Short runs keep nearest queries local even on a continental ring.
        edges: list[Geometry] = []
        for shore in shores:
            for part in parts(geo.get_parts(shore)):
                if part.is_empty:
                    continue
                line = coords(part)
                if len(line) <= 33:
                    edges.append(part)
                else:
                    edges.extend(
                        geo.LineString(line[i : i + 33]) for i in range(0, len(line) - 1, 32)
                    )
        self.boundaries = geo.STRtree(edges)

    def exterior(self, domain: Geometry) -> tuple[Geometry, ...]:
        """Keep parent shores that could be nearest somewhere in the child."""
        edges = self.boundaries.geometries.copy()
        crossing = self.boundaries.query(domain)
        # Difference also removes any real shore running along the cut.
        on_cut = geo.get_parts(geo.intersection(edges[crossing], domain.boundary))
        aligned = [p for p in parts(on_cut) if isinstance(p, geo.LineString)]
        edges[crossing] = geo.difference(edges[crossing], domain)
        outside = geo.get_parts(np.concatenate((edges, np.asarray(aligned, dtype=object))))
        outside = outside[~geo.is_empty(outside)]
        if not len(outside):
            return ()
        # Every point is within half the diagonal of the box centre. A shore
        # farther than the closest exterior one plus a diagonal cannot win.
        x, y, u, v = domain.bounds
        distance = geo.Point((x + u) / 2, (y + v) / 2).distance(outside)
        return tuple(parts(outside[distance <= distance.min() + hypot(u - x, v - y)]))

    def signed(self, points: Field) -> Field:
        """Positive inland, negative offshore. The sign follows local land."""
        sites = np.asarray(geo.points(points))
        result = np.full(len(points), -np.inf)
        indices, distances = self.boundaries.query_nearest(
            sites, return_distance=True, all_matches=False
        )
        result[indices[0]] = -distances
        # Put the prepared polygons on the left of the predicate.
        matches = self.index.query(sites)
        inland = geo.covers(self.index.geometries[matches[1]], sites[matches[0]])
        result[matches[0][inland]] *= -1
        return result

    def distance(self, p: geo.Point) -> float:
        """Distance to occupied ground is zero anywhere on land."""
        candidates = self.index.query(p)
        if any(self.land[int(candidates.item(i))].covers(p) for i in range(len(candidates))):
            return 0.0
        if not len(self.boundaries):
            return float("inf")
        _, distances = self.boundaries.query_nearest(p, return_distance=True, all_matches=False)
        return distances.item(0)


def delaunay(points: geo.MultiPoint) -> Field:
    return coords(geo.delaunay_triangles(points, only_edges=True)).reshape(-1, 2, 2)


def segments(g: Geometry) -> Field:
    paths = [coords(p) for p in parts(geo.get_parts(g)) if not p.is_empty]
    return (
        np.vstack([np.column_stack((p[:-1], p[1:])) for p in paths]) if paths else np.empty((0, 4))
    )
