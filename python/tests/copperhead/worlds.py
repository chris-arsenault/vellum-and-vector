"""Small worlds on supplied ground, so a test can run one real stage."""

import numpy as np

from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import landforms
from atlas.generation.copperhead.processes.climate import AirInputs, Stations
from atlas.generation.copperhead.processes.continents import Coast
from atlas.generation.copperhead.processes.stages import make_relief
from atlas.generation.copperhead.processes.world import Run, World
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.landforms import Feature, Landforms
from atlas.generation.copperhead.products.magic import FireLayer, Occurrence, Sanctuaries
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.scale import Scale


def chart(grid: Grid) -> Scale:
    half = grid.step / 2
    a, b, c, d = grid.centres
    bounds = (a - half, b - half, c + half, d + half)
    return Scale(bounds=bounds, latitudes=None, cylindrical=False)


def stand(ground: Surface, shore: Field | None = None, sites: tuple[Feature, ...] = ()) -> World:
    """A world whose ground, shore and landforms are already chosen."""
    scale = chart(ground.grid)
    distance = ground.heights if shore is None else shore
    return World(Run(7, scale)).adding(
        Continents(7, scale, (Landmass(identity(7, "land"), scale.frame),)),
        Coast(ground, distance, np.zeros_like(distance)),
        Landforms(7, scale, landforms.Controls(density=0.0), {}, sections=sites),
        FireLayer(Family(), {}, None, ()),
        Elevation(ground.heights, ground),
    )


def relief(
    ground: Surface,
    shore: Field | None,
    sites: tuple[Feature, ...],
    *wards: Sanctuaries,
    parent: World | None = None,
) -> World:
    return make_relief(stand(ground, shore, sites).adding(*wards), parent)


def sanctuaries(ground: Surface, *items: Occurrence, established: bool = False) -> Sanctuaries:
    return Sanctuaries(
        Family(subjects=tuple(o.subject for o in items)),
        {o.subject.id: o for o in items},
        None,
        ground.grid,
        np.greater(ground.heights, 0),
        frozenset(o.subject.id for o in items) if established else frozenset(),
    )


def calm(s: Stations, scale: Scale) -> AirInputs:
    """Air over ground that holds no magic."""
    zero = np.zeros_like(s.coast)
    return AirInputs(s, scale, zero, zero, zero, zero + 1, lambda flow, _: flow)
