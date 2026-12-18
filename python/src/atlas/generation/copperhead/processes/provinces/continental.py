from dataclasses import dataclass
from math import ceil, pi, sqrt

import numpy as np
import shapely as geo
from shapely import LineString

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues import tectonics as settings
from atlas.generation.copperhead.chance import draws, fields
from atlas.generation.copperhead.contacts import band, carve, site, trace
from atlas.generation.copperhead.families.provinces import province
from atlas.generation.copperhead.families.systems import PathSystem, route
from atlas.generation.copperhead.products.continents import Landmass
from atlas.generation.copperhead.products.provinces import Block, Trace
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, polygons
from atlas.generation.materials.crust import Crust

from .controls import Controls
from .terranes import partition


def compose(m: Landmass, seed: int, s: Scale, c: Controls) -> tuple[list[Block], list[Trace]]:
    blocks: list[Block] = []
    paths: list[Trace] = []
    source = key(m.id, str(seed))
    roll = draws(source, "setting", 3, 5)
    bearing = c.orientation + (roll.item(0, 0) - 0.5) * pi
    span = sqrt(m.geometry.area)
    if not m.origin.continental:
        crust = settings.OCEANIC.crust if m.origin.kind == "oceanic" else Crust.SHIELD
        blocks.append(province(identity(m.id, "island"), m.id, m.geometry, crust, bearing))
        return blocks, paths
    width = span * (0.028 + 0.062 * roll.item(0, 1))
    detail = 0.0 if s.adaptive == 1 else s.detail
    world = Continent(m, seed, c, bearing, detail)
    rest = world.margins(width, roll, blocks, paths)
    samples = draws(source, "interior", ceil(2.1 / c.spacing), 5)
    for i in range(len(samples)):
        r = samples[i, :]
        if rest.is_empty:
            return blocks, paths
        uid = identity(m.id, f"interior/{i}")
        local = key(uid, str(seed))
        start = site(rest, local)
        strain = fields(
            "strain", [source], np.array([[start.x, start.y]]), span * 0.65, 2
        ).item() + 1.3 * (r.item(0) - 0.5)
        setting = settings.deform(strain)
        axis = bearing + 1.8 * strain
        reach = span * sqrt(c.spacing) * (0.038 + 0.034 * r.item(1))
        arms = trace(rest, start, axis, reach, setting.steps, local)
        if not arms:
            continue
        breadth = setting.width(reach, r.item(2))
        shape, rest = carve(rest, band(geo.MultiLineString(arms), breadth, 0.65, local, detail))
        if shape.is_empty:
            continue
        crust = setting.crust if r.item(3) < c.diversity else Crust.SHIELD
        blocks.append(province(uid, m.id, shape, crust, axis, setting))
        if setting.active(c.activity, r.item(4)):
            paths.extend(
                route(
                    PathSystem(identity(uid, "structure"), uid, setting),
                    line,
                    breadth,
                    str(j),
                    breadth_seed=local,
                )
                for j, line in enumerate(arms)
            )
    if rest.is_empty:
        return blocks, paths
    blocks_left = partition(rest, source, bearing, span, 3 + round(4 / c.spacing), s)
    history = draws(source, "history", len(blocks_left), 2)
    for i, (shape, share, strike) in enumerate(blocks_left):
        crust = settings.block(share, c.diversity, history.item(i, 0), history.item(i, 1))
        blocks.append(province(identity(m.id, f"block/{i}"), m.id, shape, crust, strike))

    return blocks, paths


@dataclass(frozen=True)
class Continent:
    mass: Landmass
    seed: int
    controls: Controls
    bearing: float
    detail: float

    def margins(
        self, width: float, roll: Field, blocks: list[Block], paths: list[Trace]
    ) -> Geometry:
        m, seed, c, bearing, detail = self.mass, self.seed, self.controls, self.bearing, self.detail
        source = key(m.id, str(seed))
        margin, rest = carve(m.geometry, band(m.geometry.boundary, width, 0.8, source, detail))
        inset = polygons(m.geometry.buffer(-width * 0.5))
        if inset and not rest.is_empty:
            ring = max(inset, key=lambda p: p.exterior.length).exterior
            setting = settings.SUBDUCTION
            for i in range(2):
                fraction = 0.12 + 0.31 * roll.item(i + 1, 0)
                stations = max(20, ceil(fraction * ring.length / width))
                u = (roll.item(0, 2) + i * 0.5 + np.linspace(0, fraction, stations + 1)) % 1
                arc = LineString(
                    [ring.interpolate(u.item(j), normalized=True) for j in range(len(u))]
                )
                uid = identity(m.id, f"margin/{i}")
                zone = band(
                    arc,
                    setting.width(width, roll.item(i + 1, 1)),
                    0.55,
                    key(uid, str(seed)),
                    detail,
                )
                shape, margin = carve(margin, zone)
                if shape.is_empty:
                    continue
                active = setting.active(c.activity, roll.item(i + 1, 2), 0.58 * i)
                crust = setting.crust if active else Crust.SEDIMENTARY
                p = province(uid, m.id, shape, crust, bearing, setting if active else None)
                blocks.append(p)
                if active:
                    paths.append(
                        route(
                            PathSystem(identity(uid, "margin"), uid, setting),
                            arc,
                            p.domain.length * 0.23 / setting.companion_width,
                            "arc",
                        )
                    )
        if not margin.is_empty:
            blocks.append(
                province(identity(m.id, "margin"), m.id, margin, Crust.SEDIMENTARY, bearing)
            )
        return rest
