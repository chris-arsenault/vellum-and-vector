"""Currents narrower than a basin station and storms carried inland by the wind."""

from collections.abc import Iterator
from dataclasses import dataclass, replace
from math import exp, tanh

import numpy as np
import shapely as geo
from shapely.affinity import translate
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, Field, identity
from atlas.generation.copperhead.catalogues.fields import BeamOrigin, StormGround
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.climate import (
    CurrentControls,
    Drift,
    Ocean,
    Passage,
    Storm,
    Wind,
)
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

from .vectors import unit

CALM = 0.08
# A climb of this height costs a storm most of its power.
BARRIER_M = 1800
STORM_OVER_LAND_M = 1_500_000.0
STORM_AT_SEA_M = 4_000_000.0
# Fire feeds a storm and Aurora pins it over about this distance.
STORM_RESPONSE_M = 400_000.0
SPENT = 0.2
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
    height_m: Field

    def exchange(self, a: Geometry, b: Geometry) -> Geometry | None:
        """Test the short crossing and lateral deflections, favouring deep open water."""
        first, last = nearest_points(a, b)
        start = np.array([first.x, first.y])
        end = np.array([last.x, last.y])
        dx, dy = last.x - first.x, last.y - first.y
        mid = (start + end) * 0.5
        options = mid + np.array([0.0, -0.12, 0.12, -0.3, 0.3, -0.6, 0.6])[:, None] * [-dy, dx]
        x, y = options[:, 0], options[:, 1]
        depth = -self.wind.grid.linear(self.height_m, x, y, wraps=self.wind.wraps)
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

    def beam(self, origin: BeamOrigin) -> Iterator[Passage]:
        if origin.power < MIN_BEAM:
            return
        step = self.wind.grid.step
        line = geo.LineString(
            np.array(origin.launch) + np.arange(-3, 13)[:, None] * step * np.array(origin.direction)
        )
        route = Passage(identity(origin.id, "marine"), line, 1.4 * step, origin.power, origin.id)
        yield from cut(route, self.domain, self.ground)

    def refine(self, passage: Passage) -> Passage:
        points = coords(passage.path)
        a, b = points[:-1], points[1:]
        mid = (a + b) * 0.5
        delta = b - a
        u, v = unit(delta[:, 0], delta[:, 1])
        offset = np.column_stack((-v, u)) * min(passage.width_m, self.wind.grid.step) * 0.3
        options = np.stack((mid, mid + offset, mid - offset))
        z = self.wind.grid.linear(self.height_m, options[:, :, 0], options[:, :, 1])
        best = options[z.argmin(axis=0), np.arange(len(a))]
        path = geo.LineString(np.vstack((np.stack((a, best), axis=1).reshape(-1, 2), points[-1])))
        return (
            replace(passage, path=path)
            if self.domain.covers(path) and not self.ground.crosses_land(path)
            else passage
        )

    def routes(
        self,
        controls: CurrentControls,
        origins: tuple[BeamOrigin, ...],
        parent: Ocean | None,
        chart: Scale,
    ) -> tuple[Passage, ...]:
        proposed = (route for origin in origins for route in self.beam(origin))
        found: list[Passage] = []
        if parent is None:
            found.extend(proposed)
        else:
            inherited = (
                local_routes(parent.passages, chart, self.scale)
                if parent.wraps
                else parent.passages
            )
            # A newly resolved source has its own local beam. Preserve inherited
            # routes from outside the crop even when the source itself is absent.
            local = {s.id for s in origins if self.domain.covers(geo.Point(s.centre))}
            found.extend(route for route in proposed if route.source in local)
            for route in inherited:
                if route.source in local:
                    continue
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

    def births(
        self, origins: tuple[BeamOrigin, ...], brewing: Field
    ) -> Iterator[tuple[BeamOrigin, XY]]:
        """Each source raises its storm where the waters nearest to it brew most."""
        if not origins:
            return
        x, y = self.wind.grid.points()
        centres = np.array([o.centre for o in origins])
        dx = x[..., None] - centres[:, 0]
        if self.scale.cylindrical:
            dx -= self.scale.width * np.rint(dx / self.scale.width)
        owner = np.hypot(dx, y[..., None] - centres[:, 1]).argmin(axis=2)
        for i, origin in enumerate(origins):
            own = np.where(np.equal(owner, i), brewing, 0.0)
            best = int(own.argmax())
            yield origin, (x.item(best), y.item(best))

    def storm(
        self, origin: BeamOrigin, birth: XY, brewing: Field, ground: StormGround
    ) -> Storm | None:
        """Follow the wind from a storm's birthplace until it is spent.

        A storm takes up the heat it crosses, so one that circles back finds the ground cold.
        """
        wind = self.wind
        step = wind.grid.step
        frame = self.scale.frame
        ground_m = np.maximum(self.height_m, 0.0)
        heat = ground.heat.copy()

        def read(field: Field, at: XY) -> float:
            px, py = np.array([at[0]]), np.array([at[1]])
            return wind.grid.linear(field, px, py, wraps=wind.wraps).item()

        x, y = birth
        power = read(brewing, birth)
        points, powers = [birth], [power]
        travelled, chilled = [0.0], 0
        while power > SPENT:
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
            here, last = (x, y), points[-1]
            climb = max(0.0, read(ground_m, here) - read(ground_m, last))
            reach = STORM_OVER_LAND_M if read(self.coast, here) > 0 else STORM_AT_SEA_M
            pinned = read(ground.curtains, here) / STORM_RESPONSE_M
            travelled.append(travelled[-1] + ds * speed)
            # The ground still under the storm is warm. What lies behind it is not.
            while travelled[-1] - travelled[chilled] > 2 * step:
                self.chill(heat, points[chilled])
                chilled += 1
            fed = tanh(read(heat, here)) / STORM_RESPONSE_M
            power *= exp(-ds * speed * (1 / reach + pinned) - climb / BARRIER_M)
            power += (1 - power) * (1 - exp(-ds * speed * fed))
            points.append(here)
            powers.append(power)
        if len(points) <= 1:
            return None
        return Storm(
            identity(origin.id, "storm"),
            geo.LineString(points),
            2 * step,
            max(powers),
            origin.id,
            tuple(powers),
        )

    def chill(self, heat: Field, at: XY) -> None:
        """Take the heat from the stations round a point."""
        grid = self.wind.grid
        i = int(np.floor((at[0] - grid.x.item(0)) / grid.step))
        j = int(np.floor((at[1] - grid.y.item(0)) / grid.step))
        rows = np.clip([j, j + 1], 0, heat.shape[0] - 1)
        columns = np.array([i, i + 1])
        columns = columns % heat.shape[1] if self.wind.wraps else columns.clip(0, heat.shape[1] - 1)
        heat[np.ix_(rows, columns)] = 0.0

    def storminess(self, storms: tuple[Storm, ...]) -> Field:
        """The strongest storm passing each station, fading away from its track."""
        x, y = self.wind.grid.points()
        samples = np.asarray(geo.points(x.ravel(), y.ravel()))
        result = np.zeros_like(x)
        for storm in storms:
            # Ocean tracks keep their original physical width as stations get finer.
            for image in copies(storm.path, self.scale):
                points = np.asarray(geo.points(coords(image)))
                near, distance = geo.STRtree(points).query_nearest(
                    samples, return_distance=True, all_matches=False
                )
                order = np.argsort(near[0, :])
                power = np.array(storm.powers)[near[1, order]]
                fade = np.exp(-distance[order] / storm.width_m)
                np.maximum(result, (power * fade).reshape(x.shape), out=result)
        return result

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


def local_routes[P: Passage](routes: tuple[P, ...], chart: Scale, scale: Scale) -> tuple[P, ...]:
    """Bring source paths into a child's metre chart, including seam-crossing crops."""
    if not chart.cylindrical:
        return routes
    centre = scale.bounds[0] + scale.width / 2
    result: list[P] = []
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
