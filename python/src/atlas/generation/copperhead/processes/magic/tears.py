"""Delineate the strained contacts of realized fields, then resolve their tears."""

from dataclasses import dataclass, replace
from math import ceil
from uuid import UUID

import numpy as np
from scipy import ndimage as ndi
from shapely import LineString, Point
from shapely.affinity import translate

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues.magic import veil
from atlas.generation.copperhead.catalogues.magic.medium import Influence
from atlas.generation.copperhead.displacement import Displacement, Flow, flow
from atlas.generation.copperhead.families.magic import Occurrence, Source, compose
from atlas.generation.copperhead.families.resolution import (
    Articulation,
    Family,
    Radii,
    Realization,
    Subject,
    resolve,
)
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.landforms import Support
from atlas.generation.copperhead.products.landforms import Feature, Landforms
from atlas.generation.copperhead.products.magic import Layer, Opening, VeilLayer
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import area

from . import square


@dataclass(frozen=True)
class Contacts:
    grid: Grid
    layers: dict[str, Layer]
    fields: dict[str, Field]
    wards: Layer

    def sample(self, grid: Grid, active: Field, *, wraps: bool) -> tuple[Influence, ...]:
        """Keep the owners of contributions at this contact, including remote bodies."""
        x, y = grid.points()
        signals: list[Influence] = []
        for name, layer in self.layers.items():
            for uid, rows, cols, values in layer.patches(grid, name):
                if not np.any((active[rows, cols] > 0) & (values > 0)):
                    continue
                amount = np.zeros_like(x)
                amount[rows, cols] = values
                signals.append(Influence(uid, amount, name))
        for name, values in self.fields.items():
            amount = self.grid.linear(values, x, y, wraps=wraps)
            signals.append(Influence(veil.FIELD_IDS[name], amount, name))
        return veil.contributors(signals, active)


def zones(
    data: Contacts, scale: Scale, held: Family[Source], seed: int
) -> dict[UUID, tuple[Subject[Source], Grid, Field]]:
    """Find touching fronts cheaply. Only the local solver may nucleate a tear."""
    grid = data.grid
    values = {k: layer.sample(grid, k) for k, layer in data.layers.items()}
    *_, load = veil.fronts(values | data.fields, grid.step, 0.78)
    labels = np.zeros_like(load, dtype=np.int32)
    ndi.label(ndi.maximum_filter(load, 5) > veil.VEIL.reach, output=labels)
    regions = ndi.find_objects(labels)
    sites: dict[UUID, Subject[Source]] = {s.id: s for s in held.subjects}
    ownership: dict[UUID, list[int]] = {s.id: [] for s in held.subjects}
    for i, box in enumerate(regions, 1):
        if box is None:
            continue
        row, col = box
        mask = np.equal(labels[row, col], i)
        r, c = np.unravel_index(np.argmax(load[box] * mask), mask.shape)
        x, y = grid.x.item(col.start + int(c)), grid.y.item(row.start + int(r))
        centre = Point(x, y)
        span = max(len(mask), len(mask.T)) * grid.step
        prior = min(held.subjects, key=lambda s: s.geometry.distance(centre), default=None)
        if prior and prior.geometry.distance(centre) < span / 2 + 3 * grid.step:
            uid = prior.id
        else:
            uid = identity(seed, f"contact/{x}/{y}")
            source = Source(veil.VEIL, key(uid, "strain"), veil.style(load[box], grid.step), ())
            sites[uid] = Subject(uid, centre, Radii(span, span), source)
            ownership[uid] = []
        ownership[uid].append(i)
    result: dict[UUID, tuple[Subject[Source], Grid, Field]] = {}
    for uid, site in sites.items():
        ids = ownership[uid]
        bounds = [regions[i - 1] for i in ids]
        xs = [grid.x.item(j) for b in bounds if b for j in (b[1].start, b[1].stop - 1)]
        ys = [grid.y.item(j) for b in bounds if b for j in (b[0].start, b[0].stop - 1)]
        if site.body is not None:
            for e in site.effects:
                if e.footprint is not None and e.footprint.intersects(scale.frame):
                    a, b, c, d = e.footprint.intersection(scale.frame).bounds
                    xs.extend((a, c))
                    ys.extend((b, d))
        if not xs:
            continue
        step = veil.spacing(grid.step)
        n = ceil((max(max(xs) - min(xs), max(ys) - min(ys)) + grid.step) / step) + 32
        local = square((min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2, n, step)
        x, y = local.points()
        mask = grid.linear(np.isin(labels, ids).astype(float), x, y, wraps=scale.cylindrical)
        west, south, east, north = scale.bounds
        mask[(y < south) | (y > north)] = 0.0
        if not scale.cylindrical:
            mask[(x < west) | (x > east)] = 0.0
        result[uid] = site, local, mask
    return result


def tears(seed: int, scale: Scale, data: Contacts, parent: VeilLayer | None) -> VeilLayer:
    period = parent.period if parent else (scale.width if scale.cylindrical else None)
    existing = parent.family if parent else Family[Source]()
    held = existing.within(scale.frame, period)
    windows = zones(data, scale, held, seed)

    def articulate(sites: list[Subject[Source]]) -> list[Articulation[Source, Occurrence]]:
        results: list[Articulation[Source, Occurrence]] = []
        for site in sites:
            _, grid, active = windows[site.id]
            prior = parent.get(site.id) if parent else None
            inputs = data.sample(grid, active, wraps=scale.cylindrical)
            if prior:
                prior = prior.shifted(site)
            elif not inputs:
                continue
            causes = tuple(dict.fromkeys((*site.domain.causes, *(a.source for a in inputs))))
            domain = replace(site.domain, causes=causes)
            item = compose(replace(site, domain=domain), grid, inputs, prior, footprint=active)
            if item.pattern.paths or (prior and item.pattern.fields["distortion"].any()):
                results.append(Articulation(item.subject, item))
        return results

    known = tuple(site for site, _, _ in windows.values() if site.body is None)
    _, made = resolve(
        scale,
        scale.frame,
        existing,
        known=known,
        period=period,
        realization=Realization(articulate=articulate),
    )
    made.extend(r.ground for r in articulate([s for s in held.subjects if s.id in windows]))
    family = Family(subjects=tuple(item.subject for item in made), resolve_m=scale.resolve_m)
    mouths = openings(data, scale, made, parent)
    return VeilLayer(family, {item.subject.id: item for item in made}, period, mouths)


def openings(
    data: Contacts, scale: Scale, made: list[Occurrence], parent: VeilLayer | None
) -> tuple[Opening, ...]:
    if parent is not None:
        live = {item.subject.id for item in made}
        return tuple(
            o for o in parent.openings if o.tear in live and scale.frame.covers(Point(o.point))
        )
    stable: list[Opening] = []
    for item in made:
        grid = item.grid
        raw = item.pattern.fields["openings"]
        charge = data.grid.linear(data.fields["retained"], *grid.points(), wraps=scale.cylindrical)
        power = veil.stability(raw, charge, data.wards.sample(grid, "sanctity"))
        if power.max() < veil.VEIL.boundary:
            continue
        i, j = np.unravel_index(power.argmax(), power.shape)
        uid = item.subject.id
        stable.append(
            Opening(identity(uid, "opening"), uid, (grid.x.item(int(j)), grid.y.item(int(i))))
        )
    return veil.pair(stable, scale)


def move_forms(forms: Landforms, shift: Displacement) -> Landforms:
    """Keep the generator's reference geometry separate from the realized map."""

    extent = shift.grid.above(np.hypot(shift.east, shift.north), 0.01).buffer(2 * shift.grid.step)

    def move(site: Feature) -> Feature:
        if site.body is None or not site.body.intersects(extent):
            return site
        centre = shift.geometry(site.centre)
        if not isinstance(centre, Point):
            raise TypeError("Expected a tear centre")
        body = shift.geometry(site.body)
        if not body.is_valid:
            body = area(body)
        d = site.domain
        if d.axis is not None:
            absolute = translate(d.axis, site.centre.x, site.centre.y)
            line = translate(shift.geometry(absolute), -centre.x, -centre.y)
            if not isinstance(line, LineString):
                raise ValueError("Expected a tear course")
            d = replace(d, axis=line)
        return replace(site, body=body, centre=centre, domain=d)

    families = {
        k: replace(v, subjects=tuple(map(move, v.subjects))) for k, v in forms.families.items()
    }
    return replace(forms, families=families, sections=tuple(map(move, forms.sections)))


def dislocate(
    layer: VeilLayer, surface: Surface, shore: Field, forms: Landforms, support: Support
) -> tuple[Surface, Landforms, Flow | None]:
    grid = surface.grid
    if not layer:
        return surface, forms, None
    east, north = layer.signed(grid, "east"), layer.signed(grid, "north")
    weight = veil.mobility(shore, grid.step)
    motion = flow(grid, east * weight, north * weight, wraps=forms.scale.cylindrical)
    forward, reverse = motion
    # Keep the two sides of the established shoreline independent.
    z = surface.heights
    warped = reverse.sample(z)
    fixed = warped * z <= 0
    warped[fixed] = z[fixed]
    # Material and summit queries must use the same source cell as the grade.
    reverse.east[fixed] = 0
    reverse.north[fixed] = 0
    if support:
        cells = reverse.indices().ravel()
        changed = np.flatnonzero(np.not_equal(cells, np.arange(len(cells))))
        for uid, parts in support.items():
            original = np.concatenate(parts)
            moved = changed[np.isin(cells[changed], original)]
            support[uid] = [np.concatenate((original[cells[original] == original], moved))]
    return Surface(grid, warped), move_forms(forms, forward), motion
