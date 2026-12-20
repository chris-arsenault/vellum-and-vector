"""Inspect finished lake polygons for islands without changing their shores or flow."""

from collections.abc import Iterator
from dataclasses import dataclass, replace
from math import sqrt
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Mask, identity, key
from atlas.generation.copperhead.catalogues.magic import salt
from atlas.generation.copperhead.families.resolution import View, addressable
from atlas.generation.copperhead.families.water import family
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.products.water import Lake, Water
from atlas.generation.copperhead.products.wonders import LakeIsland, NaturalWonders
from atlas.generation.copperhead.spatial import Geometry, on_chart, polygons
from atlas.generation.copperhead.subjects import Radii, Subject


def interiors(shape: Geometry, frame: Geometry) -> Iterator[geo.Polygon]:
    """A cutout in the map footprint must never become an island."""
    for part in polygons(shape):
        for ring in part.interiors:
            body = geo.Polygon(ring)
            if frame.contains_properly(body):
                yield body


@dataclass(frozen=True)
class Survey:
    view: View
    ground: Surface
    protected: Mask

    def island(self, lake: Subject[Lake], body: geo.Polygon) -> Subject[LakeIsland] | None:
        # The shoreline can leave a hole over submerged ground. Require a dry
        # terrain sample above the lake, and locate the site on its highest one.
        patch = self.ground.window(body.bounds)
        if patch is None:
            return None
        x, y = patch.grid.points()
        z = patch.read(self.ground.heights)
        dry = geo.contains_xy(body, x, y) & (z > lake.domain.stage_m)
        if not dry.any():
            return None
        i = int(np.argmax(np.where(dry, z, -np.inf)))
        peak = geo.Point(x.item(i), y.item(i))
        uid = identity(lake.id, f"island/{peak.x}/{peak.y}")
        site = LakeIsland(lake.id, z.item(i), z.item(i) - lake.domain.stage_m)
        return Subject(uid, peak, Radii(body.length, sqrt(body.area)), site, body=body)

    def find(self, water: Water, prior: NaturalWonders | None = None) -> NaturalWonders:
        view = self.view
        lakes = {s.id: s for s in addressable(water.lakes) if s.geometry.intersects(view.frame)}
        shapes = [on_chart(s.geometry, view.frame, view.scale) for s in lakes.values()]
        # Subtract the whole shell of each enclosed lake. Its own islands
        # belong to that inner lake alone.
        index = geo.STRtree([geo.Polygon(p.exterior) for shape in shapes for p in polygons(shape)])
        sites: list[Subject[LakeIsland]] = []
        rings = perforated = 0
        for lake, shape in zip(lakes.values(), shapes, strict=True):
            holes = list(interiors(shape, view.frame))
            rings += len(holes)
            perforated += bool(holes)
            for hole in holes:
                peers = index.query(hole, predicate="contains")
                land = hole.difference(geo.union_all(index.geometries.take(peers)))
                sites.extend(site for piece in polygons(land) if (site := self.island(lake, piece)))
        if prior:
            inherit(view, sites, prior)
        islands = family(view, sites)
        visible = addressable(islands)
        count = len({s.domain.lake for s in visible})
        survey = NaturalWonders(len(lakes), rings, perforated, islands, count, frozenset())
        mirages = frozenset(
            s.id
            for s in visible
            if self.enchanted(s, lakes[s.domain.lake].domain, survey.frequency, prior)
        )
        return replace(survey, mirages=mirages)

    def enchanted(
        self, site: Subject[LakeIsland], lake: Lake, frequency: float, prior: NaturalWonders | None
    ) -> bool:
        if not lake.saline or lake.outflow > 0:
            return False
        p = site.centre
        grid = self.ground.grid
        if self.protected[int(grid.y.searchsorted(p.y)), int(grid.x.searchsorted(p.x))]:
            return False
        if prior and any(s.id == site.id for s in addressable(prior.islands)):
            return site.id in prior.mirages
        return salt.mirage(key(site.id, "salt mirage"), frequency)


def inherit(view: View, sites: list[Subject[LakeIsland]], prior: NaturalWonders) -> None:
    """Only carry an identity when the child still has an island in that lake."""
    carried = prior.islands.within(view.frame, view.period).resolved
    matches = [
        (overlap, old.id, i)
        for i, site in enumerate(sites)
        for old in carried
        if old.domain.lake == site.domain.lake
        and (overlap := site.geometry.intersection(old.geometry).area) > 0
    ]
    claimed: set[UUID] = set()
    assigned: set[int] = set()
    for _, uid, i in sorted(matches, reverse=True):
        if uid not in claimed and i not in assigned:
            sites[i] = replace(sites[i], id=uid)
            claimed.add(uid)
            assigned.add(i)
