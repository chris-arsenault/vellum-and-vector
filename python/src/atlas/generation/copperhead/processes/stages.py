"""Every process in the order it runs, with the parts of the world each one reads."""

from collections.abc import Callable
from dataclasses import dataclass, replace
from math import ceil
from time import perf_counter
from uuid import UUID

import atlas_native

from atlas.generation.copperhead.catalogues.magic.veil import coastal
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.climate import Atmosphere, Moisture, Ocean, Thermal
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.landforms import Landforms, Raised
from atlas.generation.copperhead.products.magic import (
    Aurora,
    Dislocation,
    FireLayer,
    GreenwoodLayer,
    Pressure,
    SaltLayer,
    Sanctuaries,
    VeilLayer,
)
from atlas.generation.copperhead.products.provinces import Structure, Substrate
from atlas.generation.copperhead.products.terrain import Elevation
from atlas.generation.copperhead.scale import Bounds, Scale

from . import climate, coherence, continents, landforms, magic, provinces
from .climate import AirInputs, MoistureModel, SeaInputs, ThermalModel
from .coherence import Summits
from .continents import Coast
from .magic.tears import Contacts, dislocate, tears
from .world import Run, World, total

MIN_GRID_CELLS = 2


def lattice(scale: Scale) -> Grid:
    # Fit longitude exactly, including the join of a cylindrical world.
    step = scale.width / ceil(scale.width / scale.detail)
    a, b, _, _ = scale.bounds
    rows = round(scale.height / step)
    if rows < MIN_GRID_CELLS or scale.width / step < MIN_GRID_CELLS:
        raise ValueError("Terrain needs at least two rows and columns")
    bottom = b + (scale.height - rows * step) * 0.5
    return Grid.cover((a, bottom, a + scale.width, bottom + rows * step), step)


def rerolled(run: Run, inherited: int, purpose: str, roll: int) -> int:
    return atlas_native.process_seeds(run.seed, b"", [(purpose, roll)])[0] if roll else inherited


def make_continents(w: World, parent: World | None) -> World:
    run, scale = w.run, w.run.scale
    controls = continents.Controls.model_validate(run.controls.coasts.model_dump(by_alias=False))
    heights = tuple(
        (a.point, a.height) for a in run.constraints.anchors if scale.frame.covers(a.point)
    )
    instructions = replace(run.edits.coasts, heights=heights)
    roll = run.edits.rolls[0]
    if parent is None:
        return w.adding(continents.world(run.seed, scale, controls, instructions, roll=roll))
    seed = rerolled(run, parent.land.seed, "landmass-topology", roll)
    return w.adding(
        continents.region(
            replace(parent.land, seed=seed),
            scale.bounds,
            controls,
            instructions,
            sampling=scale,
            context=continents.CoastContext(
                grain_at=parent.structure.grain, domain=run.edits.footprint
            ),
        )
    )


def make_coast(w: World, parent: World | None) -> World:
    chart = parent.chart if parent else w.scale
    coast = continents.ground(w.land, lattice(w.scale), 0.55 * min(chart.width, chart.height))
    return w.adding(coast.inheriting(parent.coast, wraps=parent.wraps) if parent else coast)


def make_provinces(w: World, parent: World | None) -> World:
    run = w.run
    controls = provinces.Controls.model_validate(run.controls.structure.model_dump(by_alias=False))
    roll, edits = run.edits.rolls[1], run.edits.structure
    if parent is None:
        return w.adding(provinces.world(run.seed, w.land, controls, edits, roll=roll))
    seed = rerolled(run, parent.structure.seed, "geological-structure", roll)
    return w.adding(provinces.region(replace(parent.structure, seed=seed), w.land, controls, edits))


def make_substrate(w: World, parent: World | None) -> World:
    run = w.run
    seed = rerolled(run, w.structure.seed, "elevation", run.edits.rolls[3])
    bare = provinces.substrate(w.coast, w.structure, seed, run.controls.roughness)
    if parent is None:
        return w.adding(bare, Elevation(bare.surface.heights, bare.surface))
    kept = provinces.InheritedGround(
        parent.substrate.surface,
        parent.reference(),
        w.coast.retention(parent.coast, wraps=parent.wraps),
        parent.wraps,
    )
    rock, ground = kept.under(bare.surface, w.coast.distance)
    return w.adding(replace(bare, surface=rock), Elevation(ground.heights, ground))


def make_landforms(w: World, parent: World | None) -> World:
    run = w.run
    roll, pins, controls = run.edits.rolls[2], run.edits.formations, run.controls.landforms
    if parent is None:
        return w.adding(
            landforms.world(run.seed, w.land, w.structure, controls, pins=pins, roll=roll)
        )
    seed = rerolled(run, parent.placed.seed, "landforms", roll)
    prior = replace(parent.placed, seed=seed, controls=controls)
    return w.adding(landforms.region(prior, w.land, w.structure, pins=pins))


def make_fire(w: World, parent: World | None) -> World:
    return w.adding(magic.fire_layer(w.structure, w.placed, parent.fire if parent else None))


def make_hallowed(w: World, parent: World | None) -> World:
    prior = parent.hallowed if parent else None
    return w.adding(magic.hallowed_layer(w.structure, w.placed, w.terrain, w.coast.distance, prior))


def make_relief(w: World, parent: World | None) -> World:
    inherited = None
    if parent:
        known = frozenset(s.id for s in parent.placed.formations)
        inherited = landforms.InheritedRelief(known, parent.terrain.step)
    inputs = landforms.ReliefInputs(
        w.coast.distance,
        w.period,
        w.fire.sample(w.terrain.grid, "hardening"),
        inherited,
    )
    raised = Raised({})
    for batch in landforms.batches(w.placed.formations):
        proposal = landforms.propose(inputs, w.terrain, batch)
        for change in (proposal.refinement, proposal.uplift):
            rise = change(w.terrain)
            if rise is None:
                continue
            if batch.pinned:
                w = w.settle("relief", w.terrain.raised(rise.metres))
            else:
                w = w.deform("relief", rise)
        raised = raised.including(proposal.cells)
    return w.adding(raised)


def make_aurora(w: World, parent: World | None) -> World:
    layer, change = magic.crystallize(
        w.seed,
        w.chart,
        w.substrate.samples,
        w.terrain,
        w.coast.distance,
        parent.aurora if parent else None,
    )
    return w.adding(layer).deform("aurora", change)


def make_greenwood(w: World, parent: World | None) -> World:
    prior = parent.greenwood if parent else None
    layer = magic.greenwood_layer(w.structure, w.placed, w.terrain, prior)
    return displace(w.adding(layer), "greenwood", layer, parent)


def make_salt(w: World, parent: World | None) -> World:
    prior = parent.salt if parent else None
    layer = magic.salt_layer(w.structure, w.placed, w.terrain, prior)
    return displace(w.adding(layer), "salt", layer, parent)


def displace(
    w: World, stage: str, layer: GreenwoodLayer | SaltLayer, parent: World | None
) -> World:
    """New deposits act in full. Inherited ones act again only in finer detail."""
    held = layer.keys() & parent.read(type(layer)).keys() if parent else set[UUID]()
    shore = w.coast.distance
    if fresh := layer.keys() - held:
        w = w.deform(stage, magic.displacement(layer, fresh, w.terrain, shore))
    if held and parent:
        change = magic.displacement(layer, held, w.terrain, shore, parent.terrain.step)
        w = w.deform(stage, change)
    return w


def make_pressure(w: World, parent: World | None) -> World:
    terrain = w.terrain
    rock = w.substrate.samples.rock.reshape(terrain.heights.shape)
    prior = parent.pressure if parent else None
    layer, change = magic.crush(w.land, w.chart, rock, terrain, w.coast.distance, prior)
    return w.adding(layer).deform("pressure", change)


def make_veil(w: World, parent: World | None) -> World:
    shore = w.coast.distance
    contacts = Contacts(
        w.terrain.grid,
        {"energy": w.fire, "vitality": w.greenwood, "deposit": w.salt},
        {"retained": w.aurora.retained, "pressure": coastal(w.pressure.intensity, shore)},
        w.hallowed,
    )
    layer = tears(w.seed, w.run.scale, contacts, parent.veil if parent else None)
    shift, surface = dislocate(layer, w.terrain, shore, w.placed)
    return w.adding(layer, shift).settle("veil", surface)


def make_coherence(w: World, parent: World | None) -> World:
    edge, weight = None, 1.0
    if parent:
        points = w.terrain.grid.points()
        edge = parent.terrain.sample(*points, wraps=parent.wraps)
        weight = w.coast.retention(parent.coast, wraps=parent.wraps)
    finished = coherence.finish(
        w.terrain,
        w.coast.distance,
        w.run.constraints,
        parent=edge,
        parent_weight=weight,
        period=w.period,
    )
    raised = coherence.moved(w.raised.cells, w.dislocation.movement)
    summits = coherence.measure(finished, wraps=w.wraps, raised=raised)
    return w.settle("coherence", finished).adding(summits)


def air(w: World, parent: World | None) -> AirInputs:
    pressure = total(w.pressure_changes())
    settled = pressure
    if parent:
        grid, broad = parent.stations.grid, total(parent.pressure_changes())
        settled = grid.linear(broad, *w.stations.grid.points(), wraps=parent.wraps)
    return AirInputs(
        w.stations,
        w.chart,
        pressure,
        settled,
        w.canopy,
        w.wind_mobility,
        w.parting(parent),
    )


def make_wind(w: World, parent: World | None) -> World:
    prior = parent.atmosphere if parent else None
    return w.adding(climate.atmosphere(air(w, parent), w.seed, w.run.wind, prior))


def sea(w: World, parent: World | None) -> SeaInputs:
    return SeaInputs(
        w.land,
        w.chart,
        w.terrain.grid,
        w.coast.distance,
        w.stations,
        w.atmosphere.wind,
        w.marine_force,
        w.parting(parent),
        w.storm_ground,
    )


def make_ocean(w: World, parent: World | None) -> World:
    return w.adding(climate.ocean(sea(w, parent), w.run.currents, parent.ocean if parent else None))


def thermal_model(w: World) -> ThermalModel:
    mouths = tuple(o.point for o in w.veil.openings if o.partner)
    return ThermalModel(
        w.stations,
        w.chart,
        w.atmosphere.wind,
        w.sea_c,
        w.run.thermal,
        climate.Links(w.doors(), mouths),
        w.carry,
    )


def make_temperature(w: World, parent: World | None) -> World:
    model = thermal_model(w)
    if parent is None:
        return w.adding(model.solve(w.seed))
    return w.adding(model.solve(w.seed, parent.thermal, parent.atmosphere.wind))


def moisture_model(w: World) -> MoistureModel:
    air = w.air_temperature(*w.stations.grid.points())
    return MoistureModel(
        w.stations,
        w.chart,
        w.atmosphere.wind,
        w.sea_c,
        air.mean_c,
        w.storminess,
        w.ocean.upwelling,
        w.breath,
        w.thirst,
        w.doors(),
        w.run.moisture,
    )


def make_moisture(w: World, parent: World | None) -> World:
    model = moisture_model(w)
    if parent is None:
        return w.adding(model.solve(w.seed))
    return w.adding(model.solve(w.seed, parent.moisture, parent.atmosphere.wind))


@dataclass(frozen=True)
class Stage:
    name: str
    produces: tuple[type, ...]
    run: Callable[[World, World | None], World]

    def finished(self, w: World) -> bool:
        return all(w.find(kind) is not None for kind in self.produces)


STAGES = (
    Stage("continents", (Continents,), make_continents),
    Stage("coast", (Coast,), make_coast),
    Stage("provinces", (Structure,), make_provinces),
    Stage("substrate", (Substrate, Elevation), make_substrate),
    Stage("landforms", (Landforms,), make_landforms),
    Stage("fire", (FireLayer,), make_fire),
    Stage("hallowed", (Sanctuaries,), make_hallowed),
    Stage("relief", (Raised,), make_relief),
    Stage("aurora", (Aurora,), make_aurora),
    Stage("greenwood", (GreenwoodLayer,), make_greenwood),
    Stage("salt", (SaltLayer,), make_salt),
    Stage("pressure", (Pressure,), make_pressure),
    Stage("veil", (VeilLayer, Dislocation), make_veil),
    Stage("coherence", (Summits,), make_coherence),
    Stage("wind", (Atmosphere,), make_wind),
    Stage("ocean-circulation", (Ocean,), make_ocean),
    Stage("temperature", (Thermal,), make_temperature),
    Stage("moisture", (Moisture,), make_moisture),
)
NAMES = tuple(stage.name for stage in STAGES)


def complete(w: World) -> bool:
    return all(stage.finished(w) for stage in STAGES)


def rewind(w: World, name: str) -> World:
    """The world as it stood before this stage, ready to run from there again."""
    later = STAGES[NAMES.index(name) :]
    dropped = {kind for stage in later for kind in stage.produces}
    kept = tuple(p for p in w.products if type(p) not in dropped)
    rewound = replace(w, products=kept)
    if elevation := rewound.find(Elevation):
        rewound = rewound.adding(elevation.before(frozenset(s.name for s in later)))
    return rewound


def advance(
    w: World,
    parent: World | None = None,
    *,
    through: str = NAMES[-1],
    timings: dict[str, float] | None = None,
) -> World:
    """Run every unfinished stage in order, up to and including this one."""
    for stage in STAGES[: NAMES.index(through) + 1]:
        if stage.finished(w):
            continue
        start = perf_counter()
        w = stage.run(w, parent)
        if timings is not None:
            timings[stage.name] = perf_counter() - start
    return w


def generate(
    run: Run,
    parent: World | None = None,
    *,
    through: str = NAMES[-1],
    timings: dict[str, float] | None = None,
) -> World:
    return advance(World(run), parent, through=through, timings=timings)


def region(
    parent: World,
    bounds: Bounds,
    *,
    through: str = NAMES[-1],
    timings: dict[str, float] | None = None,
) -> World:
    """Refine part of a map with the author's choices unchanged."""
    scale = parent.scale.model_copy(update={"bounds": bounds, "cylindrical": False})
    run = replace(parent.run, scale=scale, edits=replace(parent.run.edits, footprint=None))
    return generate(run, parent, through=through, timings=timings)
