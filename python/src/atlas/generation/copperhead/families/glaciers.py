"""Resolve connected ice from its supply, including parts cut by the map frame."""

from dataclasses import dataclass
from uuid import UUID

import numpy as np
import shapely as geo
from shapely.affinity import translate

from atlas.generation.copperhead.arrays import Field, Mask, identity
from atlas.generation.copperhead.catalogues.glaciers import CAP, TONGUE, Form
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.ice import Pin
from atlas.generation.copperhead.spatial import Geometry, polygons, union
from atlas.generation.copperhead.subjects import Family, Radii, Subject

from .resolution import View, resolve


def outline(grid: Grid, mask: Mask) -> Geometry:
    """Extend half a sample to the edge so a crossing reaches the frame."""

    def axis(a: Field) -> Field:
        return np.concatenate(([a[0] - grid.step / 2], a, [a[-1] + grid.step / 2]))

    padded = Grid(axis(grid.x), axis(grid.y), grid.step)
    return padded.above(np.pad(mask.astype(float), 1, mode="edge"), 0.5)


def connected(body: Geometry, view: View) -> list[Geometry]:
    """The two sides of the longitude cut may belong to one body."""
    parts = polygons(body)
    if not view.scale.cylindrical:
        return list(parts)
    west, _, east, _ = view.scale.bounds
    index = geo.STRtree(parts)
    groups = list(range(len(parts)))
    for i, p in enumerate(parts):
        if p.bounds[0] > west:
            continue
        across = translate(p, xoff=east - west)
        for j in map(int, index.query(across, predicate="intersects")):
            old = groups[j]
            groups = [groups[i] if k == old else k for k in groups]
    members: dict[int, list[Geometry]] = {}
    for group, part in zip(groups, parts, strict=True):
        members.setdefault(group, []).append(part)
    return [union(pieces) for pieces in members.values()]


def subject(uid: UUID, form: Form, body: Geometry, *, pinned: bool = False) -> Subject[Form]:
    parts = polygons(body)
    span = max(
        (max(x1 - x0, y1 - y0) for x0, y0, x1, y1 in (part.bounds for part in parts)),
        default=body.length,
    )
    return Subject(
        uid, body.representative_point(), Radii(span, span), form, pinned=pinned, body=body
    )


@dataclass(frozen=True)
class Bodies:
    seed: int
    grid: Grid
    cap: Mask
    covered: Mask
    pins: tuple[Pin, ...]

    def resolve(self, view: View, parent: Family[Form]) -> Family[Form]:
        carried = tuple(
            image
            for s in parent.resolved
            for dx in view.offsets
            if (image := s.shifted(dx)).reaches(view.frame)
        )
        previous = geo.STRtree([s.geometry for s in carried])
        known: list[Subject[Form]] = []
        reserved: list[Geometry] = []
        for pin in self.pins:
            if pin.geometry.intersects(view.frame):
                line = isinstance(pin.geometry, geo.LineString)
                known.append(subject(pin.id, TONGUE if line else CAP, pin.geometry, pinned=True))
                reserved.append(pin.geometry.buffer(self.grid.step) if line else pin.geometry)
        held = union(reserved)
        for form, mask in ((CAP, self.cap), (TONGUE, ~self.cap)):
            body = outline(self.grid, self.covered & mask).difference(held)
            pieces: dict[UUID, list[Geometry]] = {}
            for p in connected(body, view):
                matches = [
                    carried[i]
                    for i in map(int, previous.query(p))
                    if carried[i].domain == form and not carried[i].pinned
                ]
                overlap, old = max(
                    ((p.intersection(s.geometry).area, s.id) for s in matches), default=(0.0, None)
                )
                if old is not None and overlap > 0:
                    uid = old
                else:
                    centre = p.representative_point()
                    uid = identity(self.seed, f"{form.key}/{centre.x}/{centre.y}")
                pieces.setdefault(uid, []).append(p)
            known.extend(subject(uid, form, union(parts)) for uid, parts in pieces.items())
        # A receding margin can leave an inherited body outside active ice.
        active = {s.id for s in known}
        living = Family[Form](subjects=tuple(s for s in carried if s.id in active))
        result: tuple[Family[Form], list[object]] = resolve(view, living, known=tuple(known))
        return result[0]
