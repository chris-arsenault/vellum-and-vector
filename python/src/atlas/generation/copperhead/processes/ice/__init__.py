"""Ice on land and sea, worked ground and annual meltwater."""

from dataclasses import dataclass

import numpy as np
import shapely as geo
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, Mask
from atlas.generation.copperhead.catalogues.glaciers import CAP, Controls, Form, free_surface
from atlas.generation.copperhead.families.glaciers import Bodies, outline
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.grid import Grid, finer, smoothstep
from atlas.generation.copperhead.products.ice import Ice, Instructions, Meltwater
from atlas.generation.copperhead.products.terrain import LAND_MAJORITY, Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Family

from .flow import Laws
from .ground import FIRN_BALANCE_M, Climate, Ground, Work, components, work

__all__ = ["Climate", "Controls", "Ground", "Inputs", "Laws", "finish", "work"]


@dataclass(frozen=True)
class Inputs:
    seed: int
    scale: Scale
    ground: Ground
    edits: Instructions
    parent: Ice | None


def rim(grid: Grid, *, wraps: bool) -> Mask:
    edge = np.zeros((len(grid.y), len(grid.x)), dtype=bool)
    edge[[0, -1], :] = True
    if not wraps:
        edge[:, [0, -1]] = True
    return edge


def flood(inputs: Inputs, surface: Surface) -> tuple[Mask, Geometry]:
    grid = surface.grid
    sea = inputs.ground.marine
    low = surface.heights < 0
    sources = sea.copy()
    if parent := inputs.parent:
        inherited = parent.read(parent.marine.astype(float), grid) > LAND_MAJORITY
        sources |= inherited & rim(grid, wraps=False) & low
    labels = components(low | sea, wraps=inputs.ground.wraps)
    marine = np.isin(labels, np.unique(labels[sources])) & (low | sea)
    new = marine & ~sea
    if not new.any():
        return marine, geo.Polygon()
    # Join the fresh opening to the existing shoreline even between sampled centres.
    return marine, outline(grid, new).buffer(grid.step * 0.25)


def outlets(grid: Grid, release: Field, family: Family[Form]) -> tuple[Meltwater, ...]:
    members = family.resolved
    if not members:
        return ()
    tree = geo.STRtree([s.geometry for s in members])
    j, i = np.nonzero(release > 0)
    x, y = grid.x[i], grid.y[j]
    nearest = tree.query_nearest(geo.points(x, y), max_distance=grid.step, all_matches=False)
    return tuple(
        Meltwater(members[k].id, (x.item(n), y.item(n)), release[j[n], i[n]].item())
        for n, k in ((nearest.item(0, a), nearest.item(1, a)) for a in range(np.size(nearest, 1)))
    )


def finish(inputs: Inputs, work: Work, surface: Surface) -> Ice:
    bed = inputs.ground
    grid = surface.grid
    marine, drowned = flood(inputs, surface)
    dry = ~(marine | bed.laws.barrier)
    cap = work.active.cap.copy()
    fill = work.active.thickness
    thickness = free_surface(surface.heights, fill, (fill > 0).astype(float), 0.7, wraps=bed.wraps)
    relict = work.former
    prior = Family[Form]()
    period = None
    if parent := inputs.parent:
        prior = parent.glaciers
        if parent.wraps:
            period = len(parent.grid.x) * parent.grid.step
        old = parent.read(parent.thickness, grid)
        fine = finer(thickness, grid.step, parent.grid.step, dry.astype(float))
        # Refine the boundary on local supply. Preserve broad thickness inside.
        blend = smoothstep(0.0, 1.0, parent.read((parent.thickness > 0).astype(float), grid))
        thickness = np.maximum(0, blend * (old + fine) + (1 - blend) * thickness)
        margin = ndi.gaussian_filter((fill > 0).astype(float), 1.0)
        thickness *= smoothstep(0.04, 0.55, margin)

        # A newly resolved vein may cut through the parent's continuous sheet.
        # As heat approaches the annual firn balance, only local ice survives.
        thaw = smoothstep(0.0, FIRN_BALANCE_M, bed.laws.basal)
        thickness = np.minimum(thickness, fill + (1 - thaw) * thickness)
        relict = np.maximum(relict, (1 - thaw) * parent.read(parent.relict, grid))
        for body in prior.within(inputs.scale.frame, period).resolved:
            if body.domain == CAP:
                cap |= geo.intersects_xy(body.geometry, *grid.points())
    thickness *= dry
    cap &= thickness > 0
    bodies = Bodies(inputs.seed, grid, cap, thickness > 0, inputs.edits.pins)
    family = bodies.resolve(View(inputs.scale, inputs.scale.frame, period), prior)
    # Enclosed lows under the sheet have no exposed outlet to feed Water.
    interior = ndi.minimum_filter(cap, size=3, mode=("nearest", "wrap" if bed.wraps else "nearest"))
    release = work.stream.release * dry * ~interior
    if inputs.parent:
        release[rim(grid, wraps=bed.wraps)] = 0.0
    meltwater = outlets(grid, release, family)
    return Ice(
        grid,
        bed.wraps,
        family,
        thickness,
        work.sea * marine,
        marine,
        relict,
        work.retained,
        work.deposits,
        surface.heights - bed.surface.heights,
        work.stream.charge * dry,
        work.ground_charge * dry,
        work.stream.edges,
        meltwater,
        drowned,
    )
