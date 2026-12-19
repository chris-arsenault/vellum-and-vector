"""Develop only the ground and connections available in the immediate parent."""

from dataclasses import replace

import shapely as geo

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.contacts import carve
from atlas.generation.copperhead.families.provinces import Suite, province, subdivide
from atlas.generation.copperhead.families.resolution import View, refine
from atlas.generation.copperhead.families.systems import branch
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.origins import Mainland
from atlas.generation.copperhead.products.provinces import Block, Structure, Trace
from atlas.generation.copperhead.spatial import Geometry, area, polygons, union
from atlas.generation.materials.crust import CRUSTS, Crust

from .controls import Controls


def develop(parent: Structure, land: Continents, c: Controls) -> tuple[list[Block], list[Trace]]:
    s = land.scale
    period = parent.scale.width if parent.scale.cylindrical else None
    view = View(s, land.domain, period)
    wet = area(land.domain.difference(land.surface))
    paths: list[Trace] = []
    gained: list[Geometry] = []
    flooded: list[Block] = []

    def local(p: Block, g: Geometry) -> Geometry:
        host = area(g.intersection(land.domain))
        marine = CRUSTS[p.domain.crust].marine
        kept, changed = carve(host, wet if marine else land.surface)
        if changed.area > 0:
            if marine:
                gained.append(changed)
            else:
                flooded.append(
                    province(
                        identity(p.id, f"inlet/{s.bounds}"),
                        p.id,
                        changed,
                        Suite(Crust.SHELF_SEDIMENT, p.domain.strike),
                    )
                )
        return kept

    family = refine(
        parent.provinces,
        view,
        local,
        lambda p: subdivide(p, land, parent.seed, paths, c),
    )
    blocks = list(family.resolved)
    # Reuse the nearest surviving onshore layout on new headlands. Newly
    # established islands bring their own origins even within a parent basin.
    emerged = union(gained)
    existing = {p.parent for p in blocks}
    dry = [p for p in blocks if not p.pinned and not CRUSTS[p.domain.crust].marine]
    tracks = {t.domain.system for t in parent.paths}
    water = land.domain.difference(land.surface)
    extensions: dict[int, list[Geometry]] = {}
    tree = geo.STRtree([p.geometry for p in dry])
    for m in land.land:
        if not emerged.intersects(m.geometry):
            continue
        ground = area(emerged.intersection(m.geometry))
        if ground.is_empty:
            continue
        origin = m.origin
        if dry and (m.id in existing or isinstance(origin, Mainland)):
            pieces = polygons(ground)
            nearest = tree.nearest(pieces)
            for i, part in enumerate(pieces):
                extensions.setdefault(nearest.item(i), []).append(part)
            continue
        uid = identity(m.id, f"emergence/{s.bounds}")
        blocks.append(province(uid, m.id, ground, Suite(origin.crust, c.orientation)))
        courses = [t for t in origin.seafloor(m.id, water) if t.domain.system not in tracks]
        paths.extend(courses)
        tracks.update(t.domain.system for t in courses)
    additions = {dry[i].id: pieces for i, pieces in extensions.items()}
    blocks = [
        replace(p, body=area(union([p.geometry, *additions[p.id]]))) if p.id in additions else p
        for p in blocks
    ]
    blocks.extend(flooded)
    free = land.surface.difference(union(p.geometry for p in blocks if p.pinned))
    network = refine(
        parent.systems,
        view,
        lambda _t, g: g,
        lambda t: branch(t, free, land, parent.seed, c),
    )
    paths.extend(network.resolved)
    return blocks, paths
