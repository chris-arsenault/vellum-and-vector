"""Planar GEOS operations shared by topology consumers and generation."""

from collections.abc import Iterable
from dataclasses import dataclass
from math import ceil, hypot

import numpy as np
import shapely as geo
from scipy.spatial import cKDTree
from shapely import LineString, MultiPolygon, Polygon
from shapely.affinity import translate
from shapely.geometry.base import BaseGeometry as Geometry

from .arrays import XY, Field
from .scale import Scale

DIRECT_PATH_POINTS = 33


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


def on_chart(shape: Geometry, domain: Geometry, scale: Scale) -> Geometry:
    """The same visible footprint for final geographic queries and GIS export."""
    if domain.covers(shape):
        return shape
    return union(
        part.intersection(domain) for part in copies(shape, scale) if part.intersects(domain)
    )


def copies(g: Geometry, scale: Scale) -> list[Geometry]:
    if not scale.cylindrical:
        return [g]
    return [translate(g, xoff=-scale.width), g, translate(g, xoff=scale.width)]


def cut_at_seam(points: Field, west: float, period: float) -> list[Field]:
    """A course round a cylindrical world, cut where it crosses the seam and kept on the map."""
    x, y = np.unwrap(points[:, 0], period=period), points[:, 1]
    sheet = np.floor((x - west) / period)
    pieces: list[Field] = []
    start = [np.empty((0, 2))]
    for i in range(len(x)):
        start.append(np.array([[x[i], y[i]]]))
        if i + 1 < len(x) and sheet[i] != sheet[i + 1]:
            seam = west + max(sheet.item(i), sheet.item(i + 1)) * period
            share = (seam - x[i]) / (x[i + 1] - x[i])
            meets = np.array([[seam, y[i] + share * (y[i + 1] - y[i])]])
            pieces.append(np.vstack([*start, meets]) - (sheet.item(i) * period, 0.0))
            start = [meets]
        elif i + 1 == len(x):
            pieces.append(np.vstack(start) - (sheet.item(i) * period, 0.0))
    # A town standing on the seam itself needs no line of no length.
    return [p for p in pieces if len(p) > 1 and np.ptp(p, axis=0).any()]


def crop(g: Geometry, scale: Scale) -> Geometry:
    return area(
        union(c.intersection(scale.frame) for c in copies(g, scale) if scale.frame.intersects(c))
    )


@dataclass(frozen=True)
class Refinement:
    """Ground inside a parent map that a child is drawing again, more finely."""

    domain: Geometry
    chart: Scale
    parent: Scale

    @property
    def detail(self) -> float:
        return self.chart.detail

    @property
    def previous(self) -> float:
        return self.parent.detail

    @property
    def sharper(self) -> bool:
        return self.detail < self.previous

    @property
    def period(self) -> float | None:
        return self.parent.width if self.parent.cylindrical else None

    @property
    def offsets(self) -> tuple[float, ...]:
        """How far to carry something of the parent's to find each of its images."""
        return (0.0,) if self.period is None else (0.0, -self.period, self.period)


def coords(g: Geometry) -> Field:
    return np.asarray(geo.get_coordinates(g), dtype=np.float64)


def centroid_xy(g: Geometry) -> XY:
    """Return the planar centroid `(x, y)` coordinates of `g`."""
    pt = g.centroid
    return (float(pt.x), float(pt.y))


def parts(items: Iterable[object]) -> list[Geometry]:
    return [item for item in items if isinstance(item, Geometry)]


class BoundaryIndex:
    """Real boundary segments, including those outside a child footprint."""

    def __init__(self, boundaries: Iterable[Geometry]) -> None:
        # Short runs keep nearest queries local even on a continental ring.
        edges: list[Geometry] = []
        for boundary in boundaries:
            for part in parts(geo.get_parts(boundary)):
                if part.is_empty:
                    continue
                line = coords(part)
                if len(line) <= DIRECT_PATH_POINTS:
                    edges.append(part)
                else:
                    edges.extend(
                        geo.LineString(line[i : i + 33]) for i in range(0, len(line) - 1, 32)
                    )
        self.boundaries = geo.STRtree(edges)

    def exterior(self, domain: Geometry) -> tuple[Geometry, ...]:
        """Keep parent segments that could be nearest somewhere in the child."""
        edges = self.boundaries.geometries.copy()
        crossing = self.boundaries.query(domain)
        # Difference also removes any real segment running along the cut.
        on_cut = geo.get_parts(geo.intersection(edges[crossing], domain.boundary))
        aligned = [p for p in parts(on_cut) if isinstance(p, geo.LineString)]
        edges[crossing] = geo.difference(edges[crossing], domain)
        outside = geo.get_parts(np.concatenate((edges, np.asarray(aligned, dtype=object))))
        outside = outside[~geo.is_empty(outside)]
        if not len(outside):
            return ()
        # Every point is within half the diagonal of the box centre. A segment
        # farther than the closest exterior one plus a diagonal cannot win.
        x, y, u, v = domain.bounds
        distance = geo.Point((x + u) / 2, (y + v) / 2).distance(outside)
        return tuple(parts(outside[distance <= distance.min() + hypot(u - x, v - y)]))

    def distances(self, points: Field) -> Field:
        """Unsigned distance in metres, infinite when there is no boundary."""
        return self._distances(np.asarray(geo.points(points)))

    def _distances(self, sites: np.typing.NDArray[np.object_]) -> Field:
        result = np.full(len(sites), np.inf)
        indices, distances = self.boundaries.query_nearest(
            sites, return_distance=True, all_matches=False
        )
        result[indices[0]] = distances
        return result


class GroundIndex(BoundaryIndex):
    """Occupied land and real shorelines, including those outside a crop."""

    def __init__(self, land: list[Geometry], shores: Iterable[Geometry] | None = None) -> None:
        self.land = land
        self.index = geo.STRtree(land)
        for g in land:
            geo.prepare(g)
        if shores is None:
            shores = (g.boundary for g in land)
        super().__init__(shores)

    def signed(self, points: Field) -> Field:
        """Positive inland, negative offshore. The sign follows local land."""
        sites = np.asarray(geo.points(points))
        result = -self._distances(sites)
        # Put the prepared polygons on the left of the predicate.
        matches = self.index.query(sites)
        inland = geo.covers(self.index.geometries[matches[1]], sites[matches[0]])
        result[matches[0][inland]] *= -1
        return result

    def offshore(self, path: Geometry) -> Geometry:
        """Remove occupied stretches, including islands narrower than a solver cell."""
        crossings = self.index.query(path, predicate="intersects")
        for i in range(len(crossings)):
            path = path.difference(self.land[int(crossings.item(i))])
        return path

    def crosses_land(self, path: Geometry) -> bool:
        return bool(len(self.index.query(path, predicate="intersects")))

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


def path_frame(line: LineString, x: Field, y: Field, span: float) -> tuple[Field, Field]:
    """Blend local tangent projections so crossing a bend never switches frames abruptly.

    Sample the axis every half smoothing length. Six samples on either side
    cover three standard deviations. Projection continues beyond both tips.
    """
    stations = np.linspace(0, line.length, 1 + ceil(2 * line.length / span))
    points = np.asarray(geo.get_coordinates(line.interpolate(stations)), dtype=np.float64)
    tangent = np.asarray(np.gradient(points, axis=0), dtype=np.float64)
    lengths = np.hypot(tangent[:, 0], tangent[:, 1])
    tangent /= np.where(lengths > 0, lengths, 1)[:, None]
    tree = cKDTree(points)
    sites = np.column_stack((x.ravel(), y.ravel()))
    uv = np.empty_like(sites)
    for start in range(0, len(sites), 16384):
        chunk = sites[start : start + 16384]
        distances, i = tree.query(chunk, k=min(12, len(points)))
        offsets = distances**2 - distances[:, :1] ** 2
        weights = np.exp(-offsets / (2 * span**2))
        weights /= weights.sum(axis=1, keepdims=True)
        dx = chunk[:, :1] - points[:, 0].take(i)
        dy = chunk[:, 1:] - points[:, 1].take(i)
        tx = tangent[:, 0].take(i)
        ty = tangent[:, 1].take(i)
        out = uv[start : start + len(chunk)]
        out[:, 0] = np.sum(weights * (stations.take(i) + dx * tx + dy * ty), axis=1)
        out[:, 1] = np.sum(weights * (dy * tx - dx * ty), axis=1)
    return uv[:, 0].reshape(x.shape), uv[:, 1].reshape(y.shape)
