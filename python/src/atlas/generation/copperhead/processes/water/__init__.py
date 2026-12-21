"""Drain the worked bed into connected rivers and standing water."""

from dataclasses import dataclass, field, replace

import numpy as np

from atlas.generation.copperhead.catalogues.river_work import Geology
from atlas.generation.copperhead.catalogues.water import Controls, RiverWork, Shore
from atlas.generation.copperhead.families.cascades import (
    Stretches,
    develop,
    inherit_head,
    inherited_hosts,
    resolve_falls,
)
from atlas.generation.copperhead.families.resolution import View, addressable
from atlas.generation.copperhead.families.water import Waters
from atlas.generation.copperhead.products.climate import Ocean, WorldPast
from atlas.generation.copperhead.products.continents import Water as Sea
from atlas.generation.copperhead.products.water import Cascade, Lake, Water
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.subjects import Family

from . import history, shores
from .balance import Balance, Supply
from .channels import Channels, flowing, hollows, shoreland
from .courses import author
from .earthwork import allowed, amendment, carve, validate
from .profiles import anchors, measure
from .routing import Boundary, Ground, drain
from .saddles import gather
from .sections import Carver

__all__ = ["Ground", "Inputs", "Supply", "amendment", "solve", "validate"]


@dataclass(frozen=True)
class Inputs:
    seed: int
    scale: Scale
    controls: Controls
    seas: tuple[Sea, ...] = ()
    work: RiverWork = field(default_factory=RiverWork)
    ocean: Ocean | None = None
    past: WorldPast | None = None


def solve(inputs: Inputs, bed: Ground, supply: Supply, parent: Water | None = None) -> Water:
    receiver_bed = bed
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
    mask = bed.protected
    keep = mask.astype(float) if mask is not None and np.any(mask) else None
    waters = Waters(inputs.seed, view, bed.grid, land, boundary.anchors, keep)
    prior = parent.lakes if parent else Family[Lake]()
    lakes = waters.lakes(hollows(pools, paths), prior)
    index = {s.domain.basin: s for s in addressable(lakes)}
    channels = Channels(bed, pools.graph, index, inputs.seas, boundary, inputs.controls)
    rivers = channels.reaches(waters, active)
    prior_falls = parent.cascades if parent else Family[Cascade]()
    rivers, reserved = inherited_hosts(rivers, prior_falls, view)
    work = inputs.work
    rivers = measure(rivers, bed, anchors(bed, boundary, pools, reserved), work)
    material = Geology(bed.rock, bed.crust, bed.hardening)
    budget = inherit_head(rivers, parent.rivers) if parent else {}
    model = Stretches({r.id: r for r in rivers.resolved}, material, {}, bed.grid.step, budget)
    falls = resolve_falls(view, model, prior_falls, work.falls)
    rivers = develop(rivers, falls, model)
    springs = channels.springs(waters, rivers, parent)
    conditioned = np.where(
        bed.land & ~bed.inland().reshape(receiver_bed.marine.shape),
        bed.surface.heights - receiver_bed.surface.heights,
        0.0,
    )
    network = Water(bed.grid, bed.wraps, pools.graph, rivers, lakes, springs, conditioned, falls)
    model_ground = Carver(inputs.seed, bed, work, allowed(bed, network), material)
    network = carve(network, model_ground, boundary)
    network = shores.finish(
        network,
        receiver_bed,
        shores.Forcing(inputs.seas, inputs.ocean, inputs.work.deltas, supply),
        view,
        parent,
    )
    if inputs.past:
        network = replace(
            network,
            history=history.comparison(
                network, (bed, paths), (balance, pools), (inputs.seed, inputs.past), parent
            ),
        )
    return network
