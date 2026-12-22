"""Carry a parent's populations into a finer map and show what only that map can."""

from collections.abc import Iterable
from dataclasses import dataclass, replace

import shapely as geo

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.families.places import strays
from atlas.generation.copperhead.families.resolution import View, refine
from atlas.generation.copperhead.products.biogeography import Population, Silence, Site
from atlas.generation.copperhead.products.ecosystems import Place
from atlas.generation.copperhead.spatial import Geometry, area, coords
from atlas.generation.copperhead.subjects import Family, Radii, Subject

from .ground import Ground
from .homes import YOUNG

# A detail shows once those of its kind lie this many of a map's smallest features apart.
SHOWN = 10.0


@dataclass(frozen=True)
class Finer:
    ground: Ground
    parent_step: float

    @property
    def view(self) -> View:
        return self.ground.view

    def bend(self, s: Subject[object], body: Geometry) -> Geometry:
        """The bends this map can show in what its parent drew. A spot stays where it was."""
        step = self.ground.step
        # Keep enough beyond the edge that a cut never shows as a border.
        near = body.intersection(self.view.frame.buffer(4 * self.parent_step))
        near = area(near) if body.area else near
        if near.is_empty or step >= self.parent_step or not near.length:
            return near
        points = coords(line := geo.segmentize(near, step))
        moved = strays(key(s.id, "border"), points, self.parent_step, step)
        bent = geo.set_coordinates(line, points + moved)
        return area(bent) if body.area else bent

    def redrawn[D](self, family: Family[D]) -> Family[D]:
        return refine(family, self.view, self.bend, lambda s: (s.geometry, []))

    def silences(self, parent: Family[Silence], places: Family[Place]) -> Family[Silence]:
        """A silent landscape ends exactly where the landscape does on this map."""
        bodies = {s.id: s.body for s in places.resolved}
        return replace(
            parent,
            subjects=tuple(
                replace(s, body=bodies.get(s.domain.place, s.body))
                for s in self.redrawn(parent).subjects
            ),
        )


def details(ground: Ground, made: Iterable[Subject[Population]]) -> list[Subject[Site]]:
    """Birthing grounds, colonies and spawning water, on the first map able to show them."""
    found: list[Subject[Site]] = []
    frame = ground.view.frame
    for s in made:
        p = s.domain
        spacing = YOUNG * p.home_m
        if spacing < SHOWN * ground.scale.resolve_m:
            continue
        for i, at in enumerate(p.seats):
            point = geo.Point(at)
            # A finer map can find ice where its parent saw open ground.
            if frame.covers(point) and not ground.icy.item(ground.cell(point)):
                site = Site("young", p.realm.young, 0.0)
                uid = identity(s.id, f"site/young/{i}")
                radii = Radii(spacing, spacing)
                found.append(Subject(uid, point, radii, site, parent=s.id, body=point))
    return found
