"""Currents narrower than a basin station and storms carried inland by the wind."""

from collections.abc import Iterator
from dataclasses import dataclass, replace

import numpy as np
import shapely as geo
from shapely.affinity import translate
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.climate import (
    CurrentControls,
    Drift,
    Ocean,
    Passage,
    Wind,
)
from atlas.generation.copperhead.products.fields import Pressure
from atlas.generation.copperhead.products.provinces import Indices
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import (
    Geometry,
    GroundIndex,
    coords,
    copies,
    parts,
    polygons,
    segments,
)

from .planetary import unit

CALM = 0.08
BARRIER_M = 1800
MIN_BEAM = 0.03


def cut(route: Passage, domain: Geometry, ground: GroundIndex) -> Iterator[Passage]:
    for i, p in enumerate(parts(geo.get_parts(ground.offshore(route.path.intersection(domain))))):
        if isinstance(p, geo.LineString) and p.length:
            yield replace(route, path=p, id=identity(route.id, f"part/{i}") if i else route.id)


@dataclass(frozen=True)
class MarineChart:
    scale: Scale
    wind: Wind
    domain: Geometry
    ground: GroundIndex
    seed: int
    interiors: Geometry
    coast: Field

    def exchange(self, a: Geometry, b: Geometry) -> Geometry | None:
        """Test the short crossing and lateral deflections, favouring deep open water."""
        first, last = nearest_points(a, b)
        start = np.array([first.x, first.y])
        end = np.array([last.x, last.y])
        dx, dy = last.x - first.x, last.y - first.y
        mid = (start + end) * 0.5
        options = mid + np.array([0.0, -0.12, 0.12, -0.3, 0.3, -0.6, 0.6])[:, None] * [-dy, dx]
        x, y = options[:, 0], options[:, 1]
        depth = -self.wind.grid.linear(self.wind.height_m, x, y, wraps=self.wind.wraps)
        clearance = -self.wind.grid.linear(self.coast, x, y, wraps=self.wind.wraps)
        scores = np.minimum(3500, depth) + 0.005 * np.minimum(clearance, 9.45 * self.wind.grid.step)
        order = np.argsort(-scores)
        for k in range(len(order)):
            i = int(order.item(k))
            path = geo.LineString([start, options[i], end])
            if self.domain.covers(path) and not self.ground.crosses_land(path):
                return path
        return None

    def straits(self, vigor: float) -> Iterator[Passage]:
        # An inset separates interiors where a channel falls below three stations.
        step = self.wind.grid.step
        width = 1.5 * step * 0.7
        loops = [p.exterior for p in polygons(self.interiors)]
        geo.prepare(self.domain)
        index = geo.STRtree(loops)
        for i, a in enumerate(loops):
            hits = index.query(a, predicate="dwithin", distance=9 * width)
            for k in range(len(hits)):
                j = int(hits.item(k))
                if j <= i:
                    continue
                path = self.exchange(a, loops[j])
                if path is not None and self.scale.frame.covers(path.centroid):
                    uid = identity(self.seed, f"strait/{self.scale.bounds}/{i}/{j}")
                    yield Passage(uid, path, min(width, path.length * 0.28), vigor * 0.6 * 0.86)

    def beams(self, layer: Pressure) -> Iterator[Passage]:
        """Follow the dominant travelling arrival of each actual Pressure source."""
        grid, rows = layer.arrivals.grid, layer.arrivals.rows
        for i, site in enumerate(layer.sources):
            lanes = rows[rows[:, 1] == i]
            if not len(lanes):
                continue
            lanes = np.asarray(lanes, dtype=np.float64)
            strength: Field = np.hypot(lanes[:, 3], lanes[:, 4])
            peak = int(strength.argmax())
            r, c = divmod(int(lanes.item(peak, 0)), len(grid.x))
            power = layer.intensity.item(r, c)
            if power < MIN_BEAM or strength[peak] <= 0:
                continue
            direction: Field = lanes[peak, 3:5] / strength.item(peak)
            centre = np.array([grid.x[c], grid.y[r]])
            step = self.wind.grid.step
            line = geo.LineString(centre + np.arange(-3, 13)[:, None] * step * direction)
            yield from cut(
                Passage(identity(site.id, "marine"), line, 1.4 * step, power, site.id),
                self.domain,
                self.ground,
            )

    def refine(self, passage: Passage) -> Passage:
        points = coords(passage.path)
        a, b = points[:-1], points[1:]
        mid = (a + b) * 0.5
        delta = b - a
        u, v = unit(delta[:, 0], delta[:, 1])
        offset = np.column_stack((-v, u)) * min(passage.width_m, self.wind.grid.step) * 0.3
        options = np.stack((mid, mid + offset, mid - offset))
        z = self.wind.grid.linear(self.wind.height_m, options[:, :, 0], options[:, :, 1])
        best = options[z.argmin(axis=0), np.arange(len(a))]
        path = geo.LineString(np.vstack((np.stack((a, best), axis=1).reshape(-1, 2), points[-1])))
        return (
            replace(passage, path=path)
            if self.domain.covers(path) and not self.ground.crosses_land(path)
            else passage
        )

    def routes(
        self, controls: CurrentControls, layer: Pressure, parent: Ocean | None, chart: Scale
    ) -> tuple[Passage, ...]:
        found: list[Passage] = []
        if parent is None:
            found.extend(self.beams(layer))
        else:
            inherited = (
                local_routes(parent.passages, chart, self.scale)
                if parent.wraps
                else parent.passages
            )
            for route in inherited:
                if not self.domain.intersects(route.path):
                    found.append(route)
                    continue
                found.extend(self.refine(p) for p in cut(route, self.domain, self.ground))
        for route in self.straits(controls.vigor):
            if not any(
                p.path.distance(route.path.centroid) < 2.5 * self.wind.grid.step
                for p in found
                if p.source is None
            ):
                found.append(route)
        by_id = {p.id: p for p in found}
        if parent is None:
            for pin in controls.pinned_routes:
                line = geo.LineString(pin.points)
                if (
                    not line.is_simple
                    or not line.length
                    or not self.scale.frame.covers(line)
                    or self.ground.crosses_land(line)
                ):
                    raise ValueError("Pinned currents need connected water")
                by_id[pin.id] = Passage(pin.id, line, pin.width_metres, pin.strength)
        return tuple(by_id.values())

    def storm(self, route: Passage, frequency: float) -> Passage | None:
        if draws(key(route.id, "storm"), "climate.pressure.storms", 1).item() > frequency:
            return None
        vertices = coords(route.path)
        x, y = vertices.item(-1, 0), vertices.item(-1, 1)
        points = [(x, y)]
        wind = self.wind
        step = wind.grid.step
        frame = self.scale.frame
        for _ in range(18):
            flow = wind.sample(np.array([x]), np.array([y]))
            speed = flow.speed.item()
            if speed < CALM:
                break
            ds = step * min(1.0, max(0.35, speed)) / speed
            x, y = x + ds * flow.east.item(), y + ds * flow.north.item()
            if not self.scale.cylindrical and not frame.covers(geo.Point(x, y)):
                break
            if not self.scale.bounds[1] <= y <= self.scale.bounds[3]:
                break
            height = wind.grid.linear(wind.height_m, np.array([x]), np.array([y]), wraps=wind.wraps)
            if height.item() > BARRIER_M:
                break
            points.append((x, y))
        if len(points) <= 1:
            return None
        return Passage(
            identity(route.id, "storm"), geo.LineString(points), 2 * step, 1.0, route.source
        )

    def apply(self, base: Drift, routes: tuple[Passage, ...]) -> Drift:
        if not routes:
            return base
        images = [
            (i, segments(part)) for i, p in enumerate(routes) for part in copies(p.path, self.scale)
        ]
        edges = np.vstack([line for _, line in images])
        index = geo.STRtree(np.asarray(geo.linestrings(edges.reshape(-1, 2, 2))))
        x, y = self.wind.grid.points()
        samples = np.asarray(geo.points(x.ravel(), y.ravel()))
        positions, d = index.query_nearest(samples, return_distance=True, all_matches=False)
        order: Indices = np.argsort(positions[0, :])
        near = np.take(positions[1, :], order).reshape(x.shape)
        distance = d[order].reshape(x.shape)
        route_id = np.repeat([i for i, _ in images], [len(line) for _, line in images])[near]
        width = np.array([p.width_m for p in routes])[route_id]
        strength = np.array([p.strength for p in routes])[route_id]
        east, north = unit(edges[:, 2] - edges[:, 0], edges[:, 3] - edges[:, 1])
        power = strength * np.exp(-distance / width)
        return Drift(base.east + east[near] * power, base.north + north[near] * power)


def local_routes(routes: tuple[Passage, ...], chart: Scale, scale: Scale) -> tuple[Passage, ...]:
    """Bring source paths into a child's metre chart, including seam-crossing crops."""
    if not chart.cylindrical:
        return routes
    centre = scale.bounds[0] + scale.width / 2
    result: list[Passage] = []
    for route in routes:
        mid = route.path.centroid
        shift = chart.width * round((centre - mid.x) / chart.width)
        for i, path in enumerate(copies(translate(route.path, xoff=shift), chart)):
            if i == 1 or path.intersects(scale.frame):
                uid = route.id if i == 1 else identity(route.id, f"image/{i}")
                result.append(replace(route, id=uid, path=path))
    return tuple(result)


def interiors(grid: Grid, distance: Field, step: float, scale: Scale) -> Geometry:
    """Inset using realized shore distance. Join the interior across the longitude cut."""
    if scale.cylindrical:
        x = np.concatenate((grid.x - scale.width, grid.x, grid.x + scale.width))
        grid = Grid(x, grid.y, grid.step)
        distance = np.tile(distance, (1, 3))
    return grid.above(-distance, 1.5 * step)
