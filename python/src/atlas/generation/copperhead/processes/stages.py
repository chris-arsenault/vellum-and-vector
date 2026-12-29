"""Every process in the order it runs, with the parts of the world each one reads."""

from collections import defaultdict
from collections.abc import Callable
from dataclasses import dataclass, replace
from math import ceil
from time import perf_counter
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import XY, Field, Mask
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.ecosystems import EVERY
from atlas.generation.copperhead.catalogues.glaciers import ERODIBILITY
from atlas.generation.copperhead.catalogues.magic import greenwood, hallowed
from atlas.generation.copperhead.catalogues.magic.pressure import Seabed
from atlas.generation.copperhead.catalogues.magic.veil import coastal
from atlas.generation.copperhead.catalogues.resources.common import COMBINATIONS, GOODS
from atlas.generation.copperhead.catalogues.resources.sources import SOURCES
from atlas.generation.copperhead.catalogues.water import (
    FISH_ENTER,
    HARDNESS,
    PERMEABILITY,
    conductivity,
)
from atlas.generation.copperhead.families import realms as realm_family
from atlas.generation.copperhead.families import resources
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.patches import Deformation
from atlas.generation.copperhead.products.biogeography import Biogeography
from atlas.generation.copperhead.products.civilization import Civilization
from atlas.generation.copperhead.products.climate import Atmosphere, Moisture, Ocean, Thermal
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.ecosystems import Ecosystems, LivedIn
from atlas.generation.copperhead.products.ice import Ice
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
from atlas.generation.copperhead.products.monuments import Monuments
from atlas.generation.copperhead.products.provinces import Structure, Substrate
from atlas.generation.copperhead.products.realms import Realms, Ways
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.copperhead.products.settlements import Settlements
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Holdings,
    LocalWorks,
    Premises,
)
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.products.urban import (
    CityLayout,
    CityProgram,
    CityWonder,
    WorkKind,
)
from atlas.generation.copperhead.products.water import Water
from atlas.generation.copperhead.products.wonders import NaturalWonders
from atlas.generation.copperhead.scale import Bounds, Scale
from atlas.generation.copperhead.spatial import Geometry, parts, union

from . import (
    biogeography,
    civilization,
    climate,
    coherence,
    continents,
    cultures,
    ecosystems,
    ice,
    landforms,
    magic,
    markets,
    monuments,
    provinces,
    realms,
    settlements,
    street,
    urban,
    water,
    wonders,
)
from .climate import AirInputs, MoistureInputs, SeaInputs, ThermalInputs
from .coherence import Summits
from .continents import Coast
from .cultures.sampling import Atlas, touched
from .magic.tears import Contacts, dislocate, tears
from .realms.ground import RealmGround, RealmGroundInputs, build_realm_ground
from .roads import Roads, carriage, reaches
from .settlements.ground import (
    SettlementGround,
    SettlementGroundInputs,
)
from .settlements.land import Land
from .world import Run, World, total

MIN_GRID_CELLS = 2
MM = 1000.0
# Air so cold it takes almost no water still takes this much in a year.
LEAST_DEMAND_M = 0.05
# Boldness at which animals trouble the people who live beside them.
BOLD = 0.9
# Flow of a river that is halfway to feeding and carrying everyone beside it.
GREAT_M3S = 800.0
STREET_CONTEXT_MARGIN_M = 180.0
_WOODLAND_BY_COVER: Field = np.array(
    [
        min(1.0, max(0.35, m.traits.shade))
        if m.dominant == "trees"
        else min(0.40, 0.40 * m.traits.shade)
        if m.dominant == "shrubs"
        else 0.0
        for m in EVERY.members
    ],
    dtype=np.float64,
)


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
    controls = run.controls.coasts
    heights = tuple(
        (a.point, a.height) for a in run.constraints.anchors if scale.frame.covers(a.point)
    )
    roll = run.edits.rolls[0]
    instructions = replace(run.edits.coasts, heights=heights, roll=roll)
    if parent is None:
        return w.adding(continents.world(run.seed, scale, controls, instructions))
    seed = rerolled(run, parent.land.seed, "landmass-topology", roll)
    context = continents.CoastContext(grain_at=parent.structure.grain, domain=run.edits.footprint)
    return w.adding(
        continents.region(replace(parent.land, seed=seed), scale, controls, instructions, context)
    )


def make_coast(w: World, parent: World | None) -> World:
    chart = parent.chart if parent else w.scale
    coast = continents.ground(w.land, lattice(w.scale), 0.55 * min(chart.width, chart.height))
    return w.adding(coast.inheriting(parent.coast, wraps=parent.wraps) if parent else coast)


def make_provinces(w: World, parent: World | None) -> World:
    run = w.run
    controls = run.controls.structure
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
    if (
        w.is_real_scale
        and parent is not None
        and (prior_placed := parent.find(Landforms)) is not None
    ):
        return w.adding(prior_placed)
    run = w.run
    roll, pins, controls = run.edits.rolls[2], run.edits.formations, run.controls.landforms
    if parent is None:
        prior = landforms.unplaced(run.seed, w.scale, controls, roll)
    else:
        seed = rerolled(run, parent.placed.seed, "landforms", roll)
        prior = replace(parent.placed, seed=seed, controls=controls)
    return w.adding(landforms.place(prior, w.land, w.structure, pins))


def make_fire(w: World, parent: World | None) -> World:
    return w.adding(magic.fire_layer(w.structure, w.placed, parent.fire if parent else None))


def shoreland(w: World) -> magic.Shoreland:
    return magic.Shoreland(w.terrain, w.coast.distance)


def make_hallowed(w: World, parent: World | None) -> World:
    prior = parent.hallowed if parent else None
    return w.adding(magic.hallowed_layer(w.structure, w.placed, shoreland(w), prior))


def make_relief(w: World, parent: World | None) -> World:
    inherited = landforms.FRESH
    if parent:
        inherited = landforms.InheritedRelief.carried(
            w.placed.formations, parent.placed, parent.raised, parent.terrain.step
        )
    inputs = landforms.ReliefInputs(
        w.coast.distance,
        w.period,
        w.fire.sample(w.terrain.grid, "hardening"),
        inherited,
    )
    raised = Raised({}, inherited.crests)
    for batch in landforms.batches(w.placed.formations):
        proposal = landforms.propose(inputs, w.terrain, batch)
        for change in proposal.changes:
            rise = change.on(w.terrain)
            if batch.pinned:
                w = w.settle("relief", w.terrain.raised(rise.metres))
            else:
                w = w.deform("relief", rise)
        raised = raised.including(proposal.raised)
    return w.adding(raised)


def make_aurora(w: World, parent: World | None) -> World:
    layer, change = magic.crystallize(
        w.seed,
        w.chart,
        shoreland(w),
        w.substrate.samples,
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
    if fresh := layer.keys() - held:
        w = w.deform(stage, magic.displacement(layer, fresh, shoreland(w)))
    if held and parent:
        change = magic.displacement(layer, held, shoreland(w), parent.terrain.step)
        w = w.deform(stage, change)
    return w


def make_pressure(w: World, parent: World | None) -> World:
    bed = Seabed(w.land, w.terrain, w.substrate.rock, w.coast.distance)
    layer, change = magic.crush(bed, w.chart, parent.pressure if parent else None)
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
    collar = None
    if parent:
        collar = coherence.Collar(
            parent.terrain.heights_on(w.terrain.grid, wraps=parent.wraps),
            w.coast.retention(parent.coast, wraps=parent.wraps),
        )
    finished = coherence.finish(w.terrain, w.coast.distance, w.run.constraints, collar, w.period)
    raised = coherence.moved(w.raised.cells, w.dislocation.movement)
    summits = coherence.measure(finished, wraps=w.wraps, raised=raised)
    return w.settle("coherence", finished).adding(summits)


def air_inputs(w: World, parent: World | None) -> AirInputs:
    pressure = total(w.local_pressure_changes() if parent else w.pressure_changes())
    settled = pressure
    if parent:
        settled = parent.stations.read(total(parent.local_pressure_changes()), *w.stations.points())
    return AirInputs(
        w.stations,
        pressure,
        settled,
        w.canopy,
        w.wind_mobility,
        w.parting(parent),
    )


def make_wind(w: World, parent: World | None) -> World:
    prior = parent.atmosphere if parent else None
    return w.adding(climate.atmosphere(air_inputs(w, parent), w.seed, w.run.wind, prior))


def sea_inputs(w: World, parent: World | None) -> SeaInputs:
    return SeaInputs(
        w.land,
        w.terrain.grid,
        w.coast.distance,
        w.stations,
        w.atmosphere.wind,
        w.marine_force,
        w.parting(parent),
        w.storm_ground,
    )


def make_ocean(w: World, parent: World | None) -> World:
    prior = parent.ocean if parent else None
    return w.adding(climate.ocean(sea_inputs(w, parent), w.run.currents, prior))


def thermal_inputs(w: World, parent: World | None) -> ThermalInputs:
    mouths = tuple(o.point for o in w.veil.openings if o.partner)
    return ThermalInputs(
        w.stations,
        w.atmosphere.wind,
        w.sea_c,
        climate.Links(w.doors(), mouths),
        w.carry,
        parent.atmosphere.wind if parent else None,
        tuple(w.local_air_changes().items()),
    )


def make_temperature(w: World, parent: World | None) -> World:
    prior = parent.thermal if parent else None
    return w.adding(climate.temperature(thermal_inputs(w, parent), w.seed, w.run.thermal, prior))


def moisture_inputs(w: World, parent: World | None) -> MoistureInputs:
    air = w.air_temperature(*w.stations.points())
    return MoistureInputs(
        w.stations,
        w.atmosphere.wind,
        w.sea_c,
        air.mean_c,
        w.storminess,
        w.ocean.upwelling,
        climate.Exchange(w.breath, w.thirst),
        w.doors(),
        parent.atmosphere.wind if parent else None,
    )


def make_moisture(w: World, parent: World | None) -> World:
    prior = parent.moisture if parent else None
    return w.adding(climate.moisture(moisture_inputs(w, parent), w.seed, w.run.moisture, prior))


def make_ice(w: World, parent: World | None) -> World:
    terrain = w.terrain
    run = w.run
    points = terrain.grid.points()
    climate = ice.Climate(
        w.snow_temperature(),
        w.rainfall(*points).annual_mm,
        w.ocean.read(w.ocean.exposure, *points),
        w.atmosphere.past,
    )
    rock = w.dislocation.kinds(w.substrate.rock)
    bed = ice.Ground(
        terrain, w.coast.distance < 0, ERODIBILITY[rock], w.ice_laws(), w.wraps, w.seed
    )
    edits = run.ice_instructions
    protected = (
        *edits.protected,
        *(a.point.buffer(max(terrain.step, a.radius)) for a in run.constraints.anchors),
        *(g.footprint for g in run.constraints.grades),
        *(s.geometry for s in w.forms.formations if s.pinned),
    )
    prior = parent.find(Ice) if parent else None
    inputs = ice.Inputs(w.seed, w.scale, bed, replace(edits, protected=protected), prior)
    work = ice.work(bed, climate, run.ice, inputs.edits, prior)
    if prior:
        w = w.settle("ice", terrain.raised(work.inherited))
    w = w.deform("ice", work.change)
    return w.adding(ice.finish(inputs, work, w.terrain))


def protected_ground(w: World) -> Mask:
    grid = w.terrain.grid
    run = w.run
    edits = run.water_shaping
    constraints = run.constraints
    keep = (
        *edits.protected,
        *(a.point.buffer(max(grid.step, a.radius)) for a in constraints.anchors),
        *(g.footprint for g in constraints.grades),
        *(s.geometry for s in w.forms.formations if s.pinned),
    )
    x, y = grid.points()
    locked = np.zeros_like(x, dtype=bool)
    if keep:
        locked |= geo.intersects_xy(union(keep), x, y)
    if edits.footprint is not None:
        locked |= ~geo.intersects_xy(edits.footprint, x, y)
    return locked


def make_water(w: World, parent: World | None) -> World:
    run = w.run
    sheet = w.ice
    grid = w.terrain.grid
    rock = w.dislocation.kinds(w.substrate.rock)
    roots = greenwood.conduits(
        w.greenwood.sample(grid, "connections"),
        w.greenwood.sample(grid, "reservoirs"),
        w.greenwood.sample(grid, "dormant"),
    )
    x, y = grid.points()
    rain = w.rainfall(x, y)
    wind = w.wind(x, y)
    ground = water.Ground(
        w.terrain.raised(sheet.thickness),
        sheet.marine,
        w.ice_laws().barrier,
        PERMEABILITY[rock],
        w.wraps,
        0.48 + HARDNESS[rock] + np.tanh(sheet.relict / 100),
        frozen=sheet.thickness > 0,
        conduits=conductivity(
            w.seed, np.column_stack((x.ravel(), y.ravel())), grid.step, rock, roots
        ),
        roots=roots,
        rock=rock,
        crust=w.dislocation.kinds(w.substrate.crust),
        hardening=w.dislocation.material(w.fire.sample(grid, "hardening")),
        protected=protected_ground(w),
        wind=(wind.east, wind.north),
    )
    supply = water.Supply(
        rain.annual_mm,
        w.snow_temperature().mean_c,
        sheet.retained_snow_m,
        sheet.meltwater,
        w.salt.sample(grid, "dissolved"),
        rain.aridity,
    )
    inputs = water.Inputs(
        w.seed,
        w.scale,
        run.water,
        w.land.waters,
        run.water_shaping.work,
        w.ocean,
        w.atmosphere.past,
    )
    prior_water = parent.find(Water) if parent else None
    network = water.solve(inputs, ground, supply, prior_water)
    change = water.amendment(ground, network, prior_water)
    moved = w.deform("rivers-lakes", Deformation(change))
    applied = water.validate(ground, network, change, moved.terrain.heights - w.terrain.heights)
    final = moved.settle("rivers-lakes", w.terrain.raised(applied))
    return final.adding(replace(network, change=applied))


def survey_life(w: World, parent: World | None) -> ecosystems.Inputs:
    """What living things find on the ground, in the air and in the magic of a map."""
    grid, period = w.terrain.grid, parent.water.period if parent else None
    x, y = grid.points()
    air, wet = w.snow_temperature(), w.moisture
    weather = ecosystems.Air(
        air.mean_c,
        air.seasonal_range_c,
        w.rainfall(x, y).annual_mm / MM,
        np.maximum(wet.read(wet.demand_mm, x, y) / MM, LEAST_DEMAND_M),
        wet.read(wet.seasonal_contrast, x, y),
        wet.read(wet.fog, x, y),
        wet.read(w.storminess, x, y),
        w.wind(x, y),
    )
    spells = ecosystems.Spells(
        w.aurora.incident,
        w.dislocation.material(w.aurora.crystal),
        w.greenwood.sample(grid, "vitality"),
        w.salt.sample(grid, "deposit"),
        w.fire.sample(grid, "energy"),
        w.dislocation.material(w.fire.sample(grid, "hardening")),
        w.hallowed.sample(grid, "sanctity"),
        w.pressure.intensity,
    )
    return ecosystems.Inputs(
        w.seed,
        View(w.scale, w.domain, period),
        w.chart,
        w.terrain,
        w.marine,
        w.dislocation.kinds(w.substrate.rock),
        w.water,
        w.ice,
        weather,
        spells,
        w.veil.openings,
        w.run.ecosystems,
    )


def make_ecosystems(w: World, parent: World | None) -> World:
    known = parent.find(Ecosystems) if parent else None
    if w.is_real_scale and known is not None:
        return w.adding(known)
    return w.adding(ecosystems.develop(survey_life(w, parent), known))


def streams(w: World) -> tuple[biogeography.Stream, ...]:
    """The rivers as fish find them: reaches that keep their water, and the falls on them."""
    water = w.water
    falls: dict[UUID, list[tuple[float, float]]] = defaultdict(list)
    for s in water.cascades.subjects:
        falls[s.domain.host].append((s.domain.station, s.domain.drop_m))
    return tuple(
        biogeography.Stream(
            s.id,
            s.geometry,
            s.domain.downstream,
            FISH_ENTER[s.domain.outlet],
            s.domain.discharge,
            s.domain.gradient,
            tuple(falls[s.id]),
        )
        for s in water.rivers.resolved
        if s.domain.regime == "perennial"
    )


def make_biogeography(w: World, parent: World | None) -> World:
    if (
        w.is_real_scale
        and parent is not None
        and (prior_bio := parent.find(Biogeography)) is not None
        and (prior_lived := parent.find(LivedIn)) is not None
    ):
        return w.adding(prior_bio, prior_lived)
    grid = w.terrain.grid
    x, y = grid.points()
    air, sea = w.snow_temperature(), w.ocean
    swing = air.seasonal_range_c / 2
    shores = w.water.shores
    marsh = shores.wetland if shores else np.zeros(x.shape)
    fresh = w.water.submerged() & ~w.marine
    inputs = biogeography.Inputs(
        w.seed,
        View(w.scale, w.domain, parent.water.period if parent else None),
        w.chart,
        w.terrain,
        w.marine,
        w.ice.thickness,
        air.mean_c + swing,
        air.mean_c - swing,
        w.rainfall(x, y).aridity,
        np.maximum(marsh, fresh).reshape(x.shape),
        np.clip(sea.read(sea.upwelling, x, y), 0.0, 1.0),
        streams(w),
        w.wraps,
        w.read(Ecosystems),
    )
    known = parent.find(Biogeography) if parent else None
    made = biogeography.develop(inputs, known)
    worn, brought = biogeography.worn(inputs, made)
    lived = ecosystems.lived_in(
        survey_life(w, parent),
        w.read(Ecosystems),
        (worn, brought),
        parent.find(Ecosystems) if parent else None,
        parent.find(LivedIn) if parent else None,
    )
    raised = w.terrain.raised(worn.height_m.reshape(x.shape))
    return w.settle("biogeography", raised).adding(made, lived)


def make_resources(w: World, parent: World | None) -> World:
    if w.is_real_scale and parent is not None and (prior := parent.find(Resources)) is not None:
        return w.adding(prior)
    view = View(w.scale, w.domain, parent.water.period if parent else None)
    grid = w.terrain.grid
    x, y = grid.points()
    ocean = w.ocean
    speed = ocean.sample(x, y).speed
    exposure = (ocean.read(ocean.exposure, x, y) + speed / (1 + speed)) / 2
    country = resources.Country(
        w.terrain,
        w.living,
        w.marine,
        w.dislocation.kinds(w.substrate.rock),
        np.where(w.marine, w.sea_temperature(x, y), w.air_temperature(x, y).mean_c),
        exposure,
        w.wraps,
    )
    survey = resources.Survey(view, country, w.structure)
    return w.adding(survey.develop(parent.find(Resources) if parent else None))


def cultural_atlas(w: World) -> Atlas:
    """The finished map as the culture processes read it."""
    grid, life, resources = w.terrain.grid, w.living, w.read(Resources)
    x, y = grid.points()
    air = w.air_temperature(x, y)
    goods = np.array([[g in c for g in GOODS] for c in COMBINATIONS])[
        resources.ordinary.astype(int)
    ]
    water = w.water
    rivers = [r for r in water.rivers.resolved if r.domain.regime == "perennial"]
    greatness = [r.domain.discharge / (r.domain.discharge + GREAT_M3S) for r in rivers]
    ores = [
        resources.details[s.id].exposed
        for s in resources.sources
        if SOURCES[s.domain.material].group == "Metals"
    ]
    bold = [s.geometry for s in w.read(Biogeography).populations.resolved if s.domain.bold > BOLD]
    doors = [geo.Point(o.point) for o in w.veil.openings]
    f = life.felt
    felt = {
        Craft.FIRE: f.fire,
        Craft.AURORA: f.aurora,
        Craft.PRESSURE: f.pressure,
        Craft.SALT: f.salt,
        Craft.GREENWOOD: f.greenwood,
        Craft.HALLOWED: f.hallowed,
    }
    dry = life.exposed & ~w.marine & ~water.submerged()
    return Atlas(
        grid,
        life.wraps,
        dry,
        w.marine,
        np.maximum(0.0, w.terrain.heights),
        {
            "warmth_c": air.mean_c,
            "season_c": air.seasonal_range_c,
            "rain_m": life.earth.rain_m,
            "aridity": w.rainfall(x, y).aridity,
        },
        {
            "fertility": life.earth.fertility,
            "wooded": goods[..., GOODS.index("Timber")].astype(float),
            "stone": goods[..., GOODS.index("Building stone")].astype(float),
            "clay": goods[..., GOODS.index("Clay")].astype(float),
            "metal": touched(grid, ores),
        },
        {
            "coast": w.marine.astype(float),
            "river": touched(grid, [r.geometry for r in rivers], greatness),
            "beasts": touched(grid, bold),
        },
        {**felt, Craft.VEIL: touched(grid, doors)},
    )


def make_cultures(w: World, parent: World | None) -> World:
    if w.is_real_scale and parent is not None and (prior := parent.find(Cultures)) is not None:
        return w.adding(prior)
    view = View(w.scale, w.domain, parent.period if parent else None)
    if parent and (prior := parent.find(Cultures)):
        return w.adding(cultures.refine(view, prior, cultural_atlas(w), w.seed, w.run.cultures))
    survey = cultural_atlas(w).survey(w.seed)
    return w.adding(cultures.settle(view, survey, w.seed, w.run.cultures))


def settlement_inputs(w: World) -> SettlementGroundInputs:
    return SettlementGroundInputs(
        atlas=cultural_atlas(w),
        chart=w.chart,
        water=w.water,
        resources=w.read(Resources),
        hallowed=w.hallowed,
        doors=w.doors(),
        ecosystems=w.read(Ecosystems),
        ice=w.ice,
        coast=w.land.coast,
        biogeography=w.read(Biogeography),
    )


def civilization_survey(
    w: World, society: civilization.Society, parent: World | None
) -> civilization.Survey:
    old = parent.read(Civilization) if parent else None
    return civilization.Survey(
        w.seed,
        Land(settlement_inputs(w).country()),
        realm_ground(w),
        society,
        old,
        carriage(w.water, w.terrain.grid),
    )


def make_civilization(w: World, parent: World | None) -> World:
    """The field over the towns, roads and realms this map finally has."""
    if w.is_real_scale and parent is not None and (prior := parent.find(Civilization)) is not None:
        return w.adding(prior)
    society = civilization.Society(
        w.read(Settlements), w.read(Ways), w.read(Realms), w.read(Cultures)
    )
    return w.adding(civilization_survey(w, society, parent).field())


def settlement_ground(w: World) -> SettlementGround:
    return settlement_inputs(w).ground()


def make_settlements(w: World, parent: World | None) -> World:
    if w.is_real_scale and parent is not None and (prior := parent.find(Settlements)) is not None:
        return w.adding(prior)
    view = View(w.scale, w.domain, parent.period if parent else None)
    ground = settlement_ground(w)
    if parent and (prior := parent.find(Settlements)):
        # The parent's towns and roads, felt over this map's finer ground before anyone settles it.
        ways, polities = realm_family.around(view, parent.read(Ways), parent.read(Realms))
        society = civilization.Society(prior, ways, polities, w.read(Cultures))
        ctx = settlements.RegionalSettlementContext(
            seed=w.seed,
            controls=w.run.settlements,
            civil=civilization_survey(w, society, parent).field(),
            parent_ways=ways,
            parent_realms=polities,
        )
        return w.adding(settlements.refine(view, prior, ground, w.read(Cultures), ctx))
    return w.adding(
        markets.settle(
            view,
            markets.WorldCountry(ground, realm_ground(w), carriage(w.water, w.terrain.grid)),
            w.read(Cultures),
            w.seed,
            w.run.settlements,
        )
    )


def realm_ground(w: World) -> RealmGround:
    """Assemble weather, ocean, ecosystem, wildlife/magic hazard and resource fields for M3."""
    return build_realm_ground(
        RealmGroundInputs(
            atlas=cultural_atlas(w),
            chart=w.chart,
            period=w.period,
            wraps=w.wraps,
            ocean=w.ocean,
            atmosphere=w.atmosphere,
            ice=w.ice,
            ecosystems=w.read(Ecosystems),
            earth=w.earth,
            biogeography=w.read(Biogeography),
            resources=w.read(Resources),
            doors=w.doors(),
        )
    )


def make_realms(w: World, parent: World | None) -> World:
    view = View(w.scale, w.domain, parent.period if parent else None)
    if (
        w.is_real_scale
        and parent is not None
        and (prior_ways := parent.find(Ways)) is not None
        and (prior_realms := parent.find(Realms)) is not None
    ):
        ways_around, realms_around = realm_family.around(view, prior_ways, prior_realms)
        return w.adding(ways_around, realms_around)
    ground = realm_ground(w)
    if parent and (prior_ways := parent.find(Ways)) and (prior_realms := parent.find(Realms)):
        # Roads are laid over the inherited field, before any of this map's own roads exist.
        around = realm_family.around(view, prior_ways, prior_realms)
        society = civilization.Society(w.read(Settlements), None, around[1], w.read(Cultures))
        step = lattice(parent.scale).step
        survey = civilization_survey(w, society, parent)
        ctx = realms.RegionalRealmsContext(
            seed=w.seed,
            roads=Roads(survey, w.read(Settlements).places.resolved, step, reaches(w.water)),
            controls=w.run.realms,
            parent_step_m=step,
        )
        ways_out, realms_out = realms.refine(
            view,
            (prior_ways, prior_realms),
            ground,
            (w.read(Settlements), w.read(Cultures)),
            ctx,
        )
        return w.adding(ways_out, realms_out)
    ways_out, realms_out = realms.build(
        view,
        ground,
        w.read(Settlements),
        w.read(Cultures),
        realms.RealmsRun(w.seed, w.run.realms),
    )
    society = civilization.Society(w.read(Settlements), None, realms_out, w.read(Cultures))
    survey = civilization_survey(w, society, None)
    roads = Roads(survey, w.read(Settlements).places.resolved, rivers=reaches(w.water))
    laid = roads.relay(ways_out.routes.resolved)
    return w.adding(
        realm_family.relaid(ways_out, laid.courses, laid.ashore, laid.calls, laid.kinds),
        realms_out,
    )


def make_monuments(w: World, parent: World | None) -> World:
    view = View(w.scale, w.domain, None)
    if parent is not None and (parent_monuments := parent.find(Monuments)) is not None:
        return w.adding(monuments.refine(view, parent_monuments))
    magic_inputs = monuments.MonumentMagicInputs(
        fire=w.find(FireLayer),
        veil=w.find(VeilLayer),
        greenwood=w.find(GreenwoodLayer),
        salt=w.find(SaltLayer),
        hallowed=w.find(Sanctuaries),
        aurora=w.find(Aurora),
        pressure=w.find(Pressure),
    )
    inputs = monuments.MonumentInputs(
        terrain=w.terrain,
        water=w.water,
        settlements=w.read(Settlements),
        realms=w.find(Realms),
        ways=w.find(Ways),
        cultures=w.find(Cultures),
        ice=w.find(Ice),
        magic=magic_inputs,
    )
    return w.adding(monuments.world(view, inputs, w.seed))


def city_inputs(w: World) -> urban.CityInputs:
    """Assemble M1-M4 products and magic layers for city-scale urban composition."""
    climate_inputs = urban.CityClimateInputs(
        thermal=w.thermal,
        moisture=w.moisture,
        atmosphere=w.atmosphere,
        air_change_c=w.air_change_c,
    )
    physical = urban.CityPhysicalInputs(
        elevation=w.elevation,
        continents=w.land,
        water=w.water,
        ecosystems=w.living,
        climate=climate_inputs,
        biogeography=w.find(Biogeography),
        ice=w.find(Ice),
        landforms=w.find(Landforms),
        raised=w.find(Raised),
        summits=w.find(Summits),
        structure=w.find(Structure),
        substrate=w.find(Substrate),
        ocean=w.find(Ocean),
        resources=w.find(Resources),
        dislocation=w.find(Dislocation),
    )
    realms_product = w.find(Realms)
    cultures_product = w.find(Cultures)
    monuments_product = w.find(Monuments)
    social = urban.CitySocialInputs(
        settlements=w.read(Settlements),
        ways=w.read(Ways),
        civilization=w.read(Civilization),
        realms=realms_product,
        cultures=cultures_product,
        monuments=monuments_product,
    )
    magic_inputs = urban.CityMagicInputs(
        fire=w.find(FireLayer),
        veil=w.find(VeilLayer),
        greenwood=w.find(GreenwoodLayer),
        salt=w.find(SaltLayer),
        hallowed=w.find(Sanctuaries),
        aurora=w.find(Aurora),
        pressure=w.find(Pressure),
    )
    return urban.CityInputs(
        physical=physical,
        social=social,
        magic=magic_inputs,
        cultures=cultures_product,
        realms=realms_product,
    )


def _city_controls(w: World) -> urban.CityRunControls:
    return urban.CityRunControls(
        seed=w.seed,
        program=w.run.city_program,
        layout=w.run.city_layout,
    )


def _non_empty_city_program(program: CityProgram | None) -> CityProgram | None:
    return program if program is not None and program.has_content() else None


def _non_empty_city_layout(layout: CityLayout | None) -> CityLayout | None:
    return layout if layout is not None and layout.has_content() else None


def make_city_program(w: World, parent: World | None) -> World:
    if w.is_real_scale:
        inherited = _non_empty_city_program(parent.find(CityProgram) if parent else None)
        return w.adding(inherited if inherited is not None else CityProgram())
    if not w.is_city:
        return w.adding(CityProgram())
    return w.adding(urban.run_city_program(w.scale.bounds, city_inputs(w), _city_controls(w)))


def make_city_layout(w: World, parent: World | None) -> World:
    if w.is_real_scale:
        inherited = _non_empty_city_layout(parent.find(CityLayout) if parent else None)
        return w.adding(inherited if inherited is not None else CityLayout())
    if not w.is_city:
        return w.adding(CityLayout())
    program = w.read(CityProgram)
    if not program.bodies:
        return w.adding(CityLayout())
    return w.adding(
        urban.run_city_layout(w.scale.bounds, program, city_inputs(w), _city_controls(w))
    )


def _height_sampler(w: World) -> Callable[[XY], float]:
    terrain = w.terrain
    grid, heights = terrain.grid, terrain.heights

    def sample(xy: XY) -> float:
        x_arr = np.array([xy[0]], dtype=np.float64)
        y_arr = np.array([xy[1]], dtype=np.float64)
        return float(grid.linear(heights, x_arr, y_arr).item(0))

    return sample


def _woodland_sampler(w: World) -> Callable[[XY], float]:
    eco = w.living
    grid = eco.grid
    cover = eco.cover
    safe = np.clip(cover, 0, len(_WOODLAND_BY_COVER) - 1)
    wood = np.where(cover >= 0, _WOODLAND_BY_COVER[safe], 0.0)

    def sample(xy: XY) -> float:
        x_arr = np.array([xy[0]], dtype=np.float64)
        y_arr = np.array([xy[1]], dtype=np.float64)
        return min(1.0, max(0.0, float(grid.linear(wood, x_arr, y_arr).item(0))))

    return sample


def street_wonders(
    w: World,
    layout: CityLayout | None = None,
    selection_geom: Geometry | None = None,
) -> tuple[CityWonder, ...]:
    """Collect world-heritage Wonders intersecting the street window or its M5 monument works."""
    monuments_product = w.find(Monuments)
    if monuments_product is None:
        return ()
    sel = selection_geom if selection_geom is not None else w.selection_geometry
    mapped_ids: set[UUID] = set()
    mapped_settlement_ids: set[UUID] = set()
    if layout is not None:
        for work in layout.works_of_kind(WorkKind.MONUMENT):
            if work.geometry.is_empty or not work.geometry.intersects(sel):
                continue
            mapped_ids.add(work.id)
            if work.destination_id is not None:
                mapped_ids.add(work.destination_id)
            mapped_settlement_ids.add(work.settlement_id)
    hits = list(monuments_product.within_bounds(w.scale.bounds, margin_m=STREET_CONTEXT_MARGIN_M))
    seen: set[UUID] = {subj.domain.id for subj in hits}
    for subj in monuments_product.places.resolved:
        mon = subj.domain
        if mon.id in seen:
            continue
        if mon.id in mapped_ids or (
            mon.settlement_id is not None and mon.settlement_id in mapped_settlement_ids
        ):
            seen.add(mon.id)
            hits.append(subj)
    return tuple(
        CityWonder(
            id=subj.domain.id,
            kind=subj.domain.kind,
            name=subj.domain.name,
            state=subj.domain.state,
            point=(float(subj.centre.x), float(subj.centre.y)),
            radius_m=subj.domain.radius_m,
            craft=subj.domain.craft,
            origin_culture=subj.domain.origin_culture,
            causes=subj.domain.causes,
        )
        for subj in hits
    )


def _geometry_center(geom: Geometry) -> XY:
    pt = geom.centroid
    return (float(pt.x), float(pt.y))


def _longest_line(geom: Geometry) -> geo.LineString | None:
    if isinstance(geom, geo.LineString):
        return geom
    lines = [item for item in parts(geo.get_parts(geom)) if isinstance(item, geo.LineString)]
    return max(lines, key=lambda item: float(item.length)) if lines else None


def _street_river_reaches(
    w: World, height_fn: Callable[[XY], float]
) -> tuple[street.MillRiverReach, ...]:
    west, south, east, north = w.scale.bounds
    pad = STREET_CONTEXT_MARGIN_M
    scope = geo.box(west - pad, south - pad, east + pad, north + pad)
    water_net = w.water
    reaches_out: list[street.MillRiverReach] = []
    for subj in water_net.rivers.resolved:
        line = _longest_line(subj.geometry)
        if line is None or line.is_empty or not line.intersects(scope):
            continue
        river = subj.domain
        width_m, _ = river.dimensions
        survey = river.survey
        if survey is not None and survey.level.size >= MIN_GRID_CELLS:
            stages_m = (float(survey.level.item(0)), float(survey.level.item(-1)))
        else:
            start_pt = (float(line.coords[0][0]), float(line.coords[0][1]))
            end_pt = (float(line.coords[-1][0]), float(line.coords[-1][1]))
            stages_m = (height_fn(start_pt), height_fn(end_pt))
        reaches_out.append(
            street.MillRiverReach(
                id=subj.id,
                geometry=line,
                discharge_m3s=river.discharge,
                width_m=width_m,
                stages_m=stages_m,
                downstream_id=river.downstream,
                perennial=river.regime == "perennial",
                pinned=subj.pinned,
            )
        )
    return tuple(reaches_out)


def _apply_local_grades(
    w: World, stage_name: str, grading: AccessNetwork | Premises | LocalWorks
) -> World:
    ops = grading.grade_operations()
    if not ops.operations:
        return w
    terrain = w.terrain
    graded = street.apply_feathered_grading(terrain.grid, terrain.heights, ops)
    return w.settle(stage_name, Surface(terrain.grid, graded))


def make_street_layout(w: World, parent: World | None) -> World:
    if not w.is_real_scale:
        return w.adding(AccessNetwork())
    ci = city_inputs(w)
    edits = w.run.edits
    prog = _non_empty_city_program(w.find(CityProgram)) or _non_empty_city_program(
        parent.find(CityProgram) if parent else None
    )
    layout = _non_empty_city_layout(w.find(CityLayout)) or _non_empty_city_layout(
        parent.find(CityLayout) if parent else None
    )
    inputs = street.StreetInputs(
        physical=ci.physical,
        social=ci.resolved_social(),
        magic=ci.magic,
        selection_bounds=w.scale.bounds,
        selection_geometry=edits.footprint,
        city_program=prog,
        city_layout=layout,
        controls=w.run.street_layout,
    )
    network = street.run_street_layout(inputs, w.seed)
    return _apply_local_grades(w.adding(network), "street-layout", network)


def make_local_holdings(w: World, parent: World | None) -> World:
    del parent
    if not w.is_real_scale:
        return w.adding(Holdings())
    network = w.read(AccessNetwork)
    holdings = street.run_local_holdings(
        network,
        w.run.local_holdings,
        w.seed,
        height_fn=_height_sampler(w),
    )
    return w.adding(holdings)


def make_premises(w: World, parent: World | None) -> World:
    if not w.is_real_scale:
        return w.adding(Premises())
    network = w.read(AccessNetwork)
    holdings = w.read(Holdings)
    prog = _non_empty_city_program(w.find(CityProgram)) or _non_empty_city_program(
        parent.find(CityProgram) if parent else None
    )
    layout = _non_empty_city_layout(w.find(CityLayout)) or _non_empty_city_layout(
        parent.find(CityLayout) if parent else None
    )
    selection_geom = w.selection_geometry
    monument_works = (
        tuple(
            work
            for work in (
                *layout.works_of_kind(WorkKind.MONUMENT),
                *layout.works_of_kind(WorkKind.RESERVATION),
            )
            if work.geometry.intersects(selection_geom)
        )
        if layout is not None
        else ()
    )
    ctx = street.PremisesContext(
        height_fn=_height_sampler(w),
        woodland_fn=_woodland_sampler(w),
        monument_works=monument_works,
        wonders=street_wonders(w, layout, selection_geom),
        major_destinations=prog.destinations if prog is not None else (),
    )
    premises_out = street.run_premises(network, holdings, w.run.premises, w.seed, context=ctx)
    return _apply_local_grades(w.adding(premises_out), "premises", premises_out)


def make_local_works(w: World, parent: World | None) -> World:
    if not w.is_real_scale:
        return w.adding(LocalWorks())
    fabric = street.StreetFabric(
        network=w.read(AccessNetwork),
        holdings=w.read(Holdings),
        premises=w.read(Premises),
    )
    prog = _non_empty_city_program(w.find(CityProgram)) or _non_empty_city_program(
        parent.find(CityProgram) if parent else None
    )
    layout = _non_empty_city_layout(w.find(CityLayout)) or _non_empty_city_layout(
        parent.find(CityLayout) if parent else None
    )
    height_fn = _height_sampler(w)
    water_net = w.water
    walls = tuple(work.geometry for work in layout.works_of_kind(WorkKind.WALL)) if layout else ()
    gates = (
        tuple(_geometry_center(work.geometry) for work in layout.works_of_kind(WorkKind.GATE))
        if layout
        else ()
    )
    parks = tuple(work.geometry for work in layout.works_of_kind(WorkKind.PARK)) if layout else ()
    selection_geom = w.selection_geometry
    ctx = street.LocalWorksContext(
        springs=tuple((float(s.centre.x), float(s.centre.y)) for s in water_net.springs.resolved),
        cascades=tuple((float(c.centre.x), float(c.centre.y)) for c in water_net.cascades.resolved),
        river_reaches=_street_river_reaches(w, height_fn),
        wall_geometries=walls,
        gate_points=gates,
        parent_destinations=prog.destinations if prog is not None else (),
        wonders=street_wonders(w, layout, selection_geom),
        park_geometries=parks,
        height_fn=height_fn,
    )
    works_out = street.run_local_works(fabric, w.run.local_works, w.seed, context=ctx)
    return _apply_local_grades(w.adding(works_out), "local-works", works_out)


def make_wonders(w: World, parent: World | None) -> World:
    grid = w.terrain.grid
    exposed = ~(w.marine | (w.ice.thickness > 0) | w.water.submerged())
    ground = Surface(grid, np.where(exposed, w.terrain.heights, -np.inf))
    view = View(w.scale, w.domain, parent.water.period if parent else None)
    protected = hallowed.ice_barrier(w.hallowed.sample(grid, "sanctity"))
    survey = wonders.Survey(view, ground, protected)
    return w.adding(survey.find(w.water, parent.find(NaturalWonders) if parent else None))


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
    Stage("ice", (Ice,), make_ice),
    Stage("rivers-lakes", (Water,), make_water),
    Stage("ecosystems", (Ecosystems,), make_ecosystems),
    Stage("biogeography", (Biogeography, LivedIn), make_biogeography),
    Stage("resources", (Resources,), make_resources),
    Stage("cultures", (Cultures,), make_cultures),
    Stage("settlements", (Settlements,), make_settlements),
    Stage("realms", (Ways, Realms), make_realms),
    Stage("civilization", (Civilization,), make_civilization),
    Stage("monuments", (Monuments,), make_monuments),
    Stage("city-program", (CityProgram,), make_city_program),
    Stage("city-layout", (CityLayout,), make_city_layout),
    Stage("street-layout", (AccessNetwork,), make_street_layout),
    Stage("local-holdings", (Holdings,), make_local_holdings),
    Stage("premises", (Premises,), make_premises),
    Stage("local-works", (LocalWorks,), make_local_works),
    # Keep the finder last so it sees the geography that will be published.
    Stage("natural-wonders", (NaturalWonders,), make_wonders),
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
    geology = rewind(parent, "ice") if parent and parent.find(Ice) else parent
    for stage in STAGES[: NAMES.index(through) + 1]:
        if stage.name == "ice":
            geology = parent
        if stage.finished(w):
            continue
        start = perf_counter()
        w = stage.run(w, geology)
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
    return generate(parent.run.within(bounds), parent, through=through, timings=timings)


def city(
    parent: World,
    bounds: Bounds,
    *,
    through: str = NAMES[-1],
    timings: dict[str, float] | None = None,
) -> World:
    """Refine a city sheet inside a parent map with urban composition enabled."""
    return generate(
        parent.run.within(bounds, local="city"), parent, through=through, timings=timings
    )


def street_map(
    parent: World,
    bounds: Bounds,
    *,
    through: str = NAMES[-1],
    timings: dict[str, float] | None = None,
) -> World:
    """Refine a real-scale street sheet inside a parent city or region map."""
    return generate(
        parent.run.within(bounds, local="street"), parent, through=through, timings=timings
    )
