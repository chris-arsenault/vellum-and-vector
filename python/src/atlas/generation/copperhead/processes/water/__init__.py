"""Drain the worked bed into connected rivers and standing water."""

from dataclasses import dataclass

import numpy as np

from atlas.generation.copperhead.catalogues.water import Controls, Shore
from atlas.generation.copperhead.families.resolution import View, addressable
from atlas.generation.copperhead.families.water import Waters
from atlas.generation.copperhead.products.continents import Water as Sea
from atlas.generation.copperhead.products.water import Lake, Water
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.subjects import Family

from .balance import Balance, Supply
from .channels import Channels, flowing, hollows, shoreland
from .courses import author
from .routing import Boundary, Ground, drain
from .saddles import gather

__all__ = ["Ground", "Inputs", "Supply", "solve"]


@dataclass(frozen=True)
class Inputs:
    seed: int
    scale: Scale
    controls: Controls
    seas: tuple[Sea, ...] = ()


def solve(inputs: Inputs, bed: Ground, supply: Supply, parent: Water | None = None) -> Water:
    bed = bed.connected(inputs.seas)
    boundary = Boundary.read(bed, parent)
    scale = inputs.scale
    rock = bed.resistance if bed.resistance is not None else np.ones_like(bed.permeability)
    surplus = supply.available() - inputs.controls.lake_demand(supply.mean_c, bed.permeability)
    shore = Shore.local(scale.resolve_m, rock, bed.permeability, supply.mean_c, surplus)
    balance = Balance(supply, boundary, inputs.controls, shore)
    paths = drain(bed, boundary, inputs.seed)
    if inputs.controls.courses:
        author(inputs.controls.courses, scale, bed, boundary, paths)
        paths = drain(bed, boundary, inputs.seed)
    pools = balance.solve(bed, paths)
    if joined := gather(bed, boundary, pools, shore, rock):
        bed = joined
        paths = drain(bed, boundary, inputs.seed)
        pools = balance.solve(bed, paths)
    view = View(scale, scale.frame, parent.period if parent else None)
    graph = pools.graph
    grade = np.maximum(0, paths.spill - paths.spill[graph.target]) / paths.distance(bed.grid)
    initiation = inputs.controls.initiation(grade, bed.permeability.ravel())
    significant = inputs.controls.trunks(scale.resolve_m, graph.area, graph.forming * initiation)
    significant[list(boundary.pins)] = True
    active = flowing(graph, bed, significant)
    land = shoreland(bed, graph, active, shore)
    waters = Waters(inputs.seed, view, bed.grid, land, boundary.anchors)
    prior = parent.lakes if parent else Family[Lake]()
    lakes = waters.lakes(hollows(pools, paths), prior)
    index = {s.domain.basin: s for s in addressable(lakes)}
    channels = Channels(bed, pools.graph, index, inputs.seas, boundary, inputs.controls)
    rivers = channels.reaches(waters, active)
    springs = channels.springs(waters, rivers, parent)
    return Water(bed.grid, bed.wraps, pools.graph, rivers, lakes, springs)
