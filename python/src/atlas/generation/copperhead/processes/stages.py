"""Every process in the order it runs, with the parts of the world each one reads."""

from collections import Counter, defaultdict
from collections.abc import Callable
from dataclasses import dataclass, replace
from math import ceil
from time import perf_counter
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import Mask
from atlas.generation.copperhead.catalogues.cultures.land import Craft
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
from atlas.generation.copperhead.families import (
    peoples,
    resources,
)
from atlas.generation.copperhead.families import (
    realms as realm_family,
)
from atlas.generation.copperhead.families import (
    settlements as settlement_family,
)
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.patches import Deformation
from atlas.generation.copperhead.products.biogeography import Biogeography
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
from atlas.generation.copperhead.products.provinces import Structure, Substrate
from atlas.generation.copperhead.products.realms import Realms, Ways
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.copperhead.products.settlements import Settlements
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.products.water import Water
from atlas.generation.copperhead.products.wonders import NaturalWonders
from atlas.generation.copperhead.scale import Bounds, Scale
from atlas.generation.copperhead.spatial import union

from . import (
    biogeography,
    climate,
    coherence,
    continents,
    cultures,
    ecosystems,
    ice,
    landforms,
    magic,
    provinces,
    realms,
    settlements,
    water,
    wonders,
)
from .climate import AirInputs, MoistureInputs, SeaInputs, ThermalInputs
from .coherence import Summits
from .continents import Coast
from .cultures.sampling import Atlas, touched
from .magic.tears import Contacts, dislocate, tears
from .realms.ground import HazardZone, RealmGround, ResourceDeposit, VeilLink
from .settlements.ground import EcosystemRegion, LocusKind, PhysicalLocus, SettlementGround
from .world import Run, World, total

MIN_GRID_CELLS = 2
MM = 1000.0
# Air so cold it takes almost no water still takes this much in a year.
LEAST_DEMAND_M = 0.05
# Boldness at which animals trouble the people who live beside them.
BOLD = 0.9
# Flow of a river that is halfway to feeding and carrying everyone beside it.
GREAT_M3S = 800.0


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
    felt = {Craft[k.upper()]: v for k, v in life.felt._asdict().items()}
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
    view = View(w.scale, w.domain, parent.period if parent else w.period)
    if parent and (prior := parent.find(Cultures)):
        return w.adding(peoples.refine(view, prior))
    survey = cultural_atlas(w).survey(w.seed)
    return w.adding(cultures.settle(view, survey, w.seed, w.run.cultures))


MIN_LAKE_KM2 = 80.0
MIN_ARID_LAKE_KM2 = 18.0
ARID_OASIS_MIN = 0.48
EXOTIC_RIVER_M3S = 18.0
MIN_RESOURCE_RICHNESS = 0.20


def _centroid_xy(geom: BaseGeometry) -> tuple[float, float]:
    pt = geom.centroid
    return (float(pt.x), float(pt.y))


def _endpoint_xy(geom: BaseGeometry) -> tuple[float, float] | None:
    coords = geo.get_coordinates(geom)
    if len(coords) == 0:
        return None
    end = coords[-1]
    return (float(end[0]), float(end[1]))


def _aridity_at(atlas: Atlas, point: tuple[float, float]) -> float:
    grid = atlas.grid
    col = int(np.clip(round((point[0] - float(grid.x[0])) / grid.step), 0, len(grid.x) - 1))
    row = int(np.clip(round((point[1] - float(grid.y[0])) / grid.step), 0, len(grid.y) - 1))
    return float(atlas.weather["aridity"][row, col])


def _water_loci(water: Water, atlas: Atlas) -> list[PhysicalLocus]:
    loci: list[PhysicalLocus] = []
    for mouth_subj in water.mouths.resolved:
        m = mouth_subj.domain
        shelter = max(0.0, 1.0 - float(m.exposure))
        flow = min(1.0, float(m.discharge) / (float(m.discharge) + GREAT_M3S))
        strength = min(1.0, 0.28 + 0.42 * shelter + 0.30 * flow)
        loci.append(
            PhysicalLocus(_centroid_xy(mouth_subj.geometry), LocusKind.MOUTH, strength, m.form)
        )

    for riv_subj in water.rivers.resolved:
        r = riv_subj.domain
        discharge = float(r.discharge)
        end = _endpoint_xy(riv_subj.geometry)
        if end is None:
            continue
        is_arid = _aridity_at(atlas, end) >= ARID_OASIS_MIN
        min_flow = EXOTIC_RIVER_M3S if is_arid else GREAT_M3S * 0.12
        if (r.downstream is None and not is_arid) or discharge < min_flow:
            continue
        flow = min(1.0, discharge / (discharge + GREAT_M3S * 0.6))
        strength = min(1.0, (0.58 if is_arid else 0.35) + 0.50 * flow)
        loci.append(PhysicalLocus(end, LocusKind.CONFLUENCE, strength))

    for lake_subj in water.lakes.resolved:
        pt = lake_subj.geometry.representative_point()
        xy = (float(pt.x), float(pt.y))
        area_km2 = float(lake_subj.geometry.area) / 1e6
        is_arid = _aridity_at(atlas, xy) >= ARID_OASIS_MIN
        min_area = MIN_ARID_LAKE_KM2 if is_arid else MIN_LAKE_KM2
        if area_km2 >= min_area:
            base = 0.56 if is_arid else 0.40
            strength = min(1.0, base + 0.44 * min(1.0, area_km2 / 2500.0))
            loci.append(PhysicalLocus(xy, LocusKind.LAKE_OUTLET, strength))

    loci.extend(
        PhysicalLocus(_centroid_xy(sp.geometry), LocusKind.SPRING, 0.78)
        for sp in water.springs.resolved
    )
    return loci


def _feature_loci(w: World) -> list[PhysicalLocus]:
    loci: list[PhysicalLocus] = []
    res = w.read(Resources)
    for src in res.sources:
        occ = res.details[src.id]
        rich = float(occ.yield_.richness)
        if rich >= MIN_RESOURCE_RICHNESS:
            loci.append(
                PhysicalLocus(
                    _centroid_xy(src.geometry),
                    LocusKind.RESOURCE,
                    min(1.0, 0.40 + 0.60 * rich),
                    src.domain.material,
                )
            )

    hallowed_layer = w.hallowed
    sancs = hallowed_layer.family.resolved
    max_sanc_area = max((float(s.geometry.area) for s in sancs), default=1.0) or 1.0
    loci.extend(
        PhysicalLocus(
            _centroid_xy(sanc.geometry),
            LocusKind.SANCTUARY,
            0.66 + 0.30 * min(1.0, (float(sanc.geometry.area) / max_sanc_area) ** 0.65),
        )
        for sanc in sancs
    )

    loci.extend(
        PhysicalLocus((float(pt[0]), float(pt[1])), LocusKind.VEIL_DOOR, 0.96)
        for door in w.doors()
        for pt in (door.entry, door.exit)
    )
    return loci


VEIL_PEAK_MIN = 0.45


def _veil_field_loci(atlas: Atlas) -> list[PhysicalLocus]:
    veil = atlas.magic.get(Craft.VEIL)
    if veil is None:
        return []
    hits = np.argwhere(atlas.dry & (veil >= VEIL_PEAK_MIN))
    if len(hits) == 0:
        return []
    grid = atlas.grid
    xs, ys = grid.x, grid.y
    return [
        PhysicalLocus(
            (float(xs[int(c)]), float(ys[int(r)])),
            LocusKind.VEIL_DOOR,
            min(1.0, 0.72 + 0.28 * float(veil[int(r), int(c)])),
        )
        for r, c in hits
    ]


def settlement_ground(w: World) -> SettlementGround:
    """Assemble high-resolution physical rasters, ecosystems and discrete loci for M2 Settlements."""
    atlas = cultural_atlas(w)
    loci = [*_water_loci(w.water, atlas), *_feature_loci(w), *_veil_field_loci(atlas)]
    eco = w.read(Ecosystems)
    eco_places = eco.places
    regions = tuple(EcosystemRegion(p.geometry, p.domain.kind) for p in eco_places.resolved)
    area_km2 = float(atlas.dry.sum()) * (atlas.grid.step / 1000.0) ** 2
    return SettlementGround(atlas=atlas, loci=tuple(loci), area_km2=area_km2, ecosystems=regions)


def make_settlements(w: World, parent: World | None) -> World:
    view = View(w.scale, w.domain, parent.period if parent else w.period)
    if parent and (prior := parent.find(Settlements)):
        return w.adding(settlement_family.refine(view, prior))
    ground = settlement_ground(w)
    return w.adding(settlements.place(view, ground, w.read(Cultures), w.seed, w.run.settlements))


_BIOME_DRAG_KEYWORDS: tuple[tuple[str, float], ...] = (
    ("mire", 2.15),
    ("swamp", 2.10),
    ("ember rainforest", 1.55),
    ("rainforest", 1.75),
    ("mushroom", 1.70),
    ("giant forest", 1.65),
    ("desert", 1.55),
    ("cactus", 1.45),
    ("tundra", 1.38),
    ("greenwood", 1.25),
    ("forest", 1.28),
    ("steppe", 0.84),
    ("savanna", 0.86),
    ("grassland", 0.88),
)


def _biome_drag(kind: str) -> float:
    low = kind.lower()
    for token, drag in _BIOME_DRAG_KEYWORDS:
        if token in low:
            return drag
    return 1.05


RAW_MAGIC_HAZARD_FLOOR = 0.72
RAW_MAGIC_HAZARD_PEAK = 0.76


def _hazard_layers(
    w: World,
    atlas: Atlas,
    x: np.ndarray,
    y: np.ndarray,
) -> tuple[np.ndarray, tuple[HazardZone, ...]]:
    """Build lethal wildlife, silent-country and extreme raw-magic hazard raster + named zones."""
    bio = w.read(Biogeography)
    hazard_field = np.zeros(atlas.dry.shape, dtype=np.float64)
    hazards: list[HazardZone] = []
    min_core_r = max(3.5 * atlas.grid.step, 100_000.0)
    for pop in bio.populations.resolved:
        dom = pop.domain
        if not dom.is_dangerous:
            continue
        sev = min(1.0, dom.bold * (0.68 + 0.32 * dom.form.gathered))
        hx, hy = float(dom.heart[0]), float(dom.heart[1])
        core_r = max(min_core_r, 0.42 * float(dom.home_m))
        dx = x - hx
        if w.wraps and w.period:
            dx = np.minimum(np.abs(dx), np.abs(w.period - np.abs(dx)))
        core_field = sev * np.exp(-((np.hypot(dx, y - hy) / core_r) ** 2.2))
        habitat_mask = touched(atlas.grid, [pop.geometry]) > 0.0
        core_field = np.where(habitat_mask, core_field, 0.0)
        hazard_field = np.maximum(hazard_field, core_field)
        hazards.append(HazardZone((hx, hy), core_r, sev, dom.title, dom.realm_key))

    silence_geoms = [s.geometry for s in bio.silences.resolved]
    if silence_geoms:
        hazard_field = np.maximum(hazard_field, 0.72 * touched(atlas.grid, silence_geoms))
        hazards.extend(
            HazardZone(
                point=_centroid_xy(sil.geometry),
                radius_m=max(min_core_r, float(np.sqrt(max(1.0, sil.geometry.area) / np.pi))),
                severity=0.72,
                label=f"Silent country ({sil.domain.why})",
                realm_key="silence",
            )
            for sil in bio.silences.resolved
        )

    # Extreme raw-magic vents/tears (Fire, Veil, Pressure >= 0.72) create localized escort hazards
    # without banning civilized settlement of moderate magical biomes.
    for craft, label in (
        (Craft.FIRE, "Raw fire rift"),
        (Craft.VEIL, "Unstable Veil tear"),
        (Craft.PRESSURE, "Crushing pressure anomaly"),
    ):
        raw = atlas.magic.get(craft)
        if raw is None:
            continue
        intense = np.clip((raw - RAW_MAGIC_HAZARD_FLOOR) / (1.0 - RAW_MAGIC_HAZARD_FLOOR), 0.0, 1.0)
        if float(intense.max()) > 0.0:
            hazard_field = np.maximum(hazard_field, RAW_MAGIC_HAZARD_PEAK * intense)
            peak_r, peak_c = np.unravel_index(int(np.argmax(intense)), intense.shape)
            hazards.append(
                HazardZone(
                    point=(float(x[peak_r, peak_c]), float(y[peak_r, peak_c])),
                    radius_m=min_core_r * 1.2,
                    severity=RAW_MAGIC_HAZARD_PEAK * float(intense[peak_r, peak_c]),
                    label=label,
                    realm_key="magic",
                )
            )

    return np.clip(hazard_field, 0.0, 1.0), tuple(hazards)


def realm_ground(w: World) -> RealmGround:
    """Assemble weather, ocean, ecosystem, wildlife/magic hazard and resource fields for M3."""
    atlas = cultural_atlas(w)
    grid = atlas.grid
    x, y = grid.points()

    ocean_drift = w.ocean.sample(x, y)
    ocean_storm = np.clip(w.ocean.read(w.ocean.storminess, x, y), 0.0, 2.0)
    wind = w.atmosphere.wind
    wind_flow = wind.sample(x, y)
    ice_mask = w.ice.thickness > 0

    eco = w.read(Ecosystems)
    eco_places = eco.places.resolved
    regions = tuple(EcosystemRegion(p.geometry, p.domain.kind) for p in eco_places)
    earth_wet = np.clip(w.earth.wet, 0.0, 1.0)
    base_drag = (
        0.92 + 0.35 * atlas.ground["wooded"] + 0.45 * earth_wet + 0.30 * atlas.weather["aridity"]
    )
    eco_drag = base_drag.copy()
    if eco_places:
        place_geoms = [p.geometry for p in eco_places]
        place_drags = [_biome_drag(p.domain.kind) for p in eco_places]
        biome_field = touched(grid, place_geoms, place_drags)
        eco_drag = np.where(biome_field > 0.0, 0.35 * base_drag + 0.65 * biome_field, base_drag)

    hazard_field, hazards = _hazard_layers(w, atlas, x, y)

    res = w.read(Resources)
    mat_counts = Counter(src.domain.material for src in res.sources)
    deposits = tuple(
        ResourceDeposit(
            point=_centroid_xy(src.geometry),
            material=src.domain.material,
            group=SOURCES[src.domain.material].group,
            use=SOURCES[src.domain.material].use,
            richness=float(res.details[src.id].yield_.richness),
            world_count=mat_counts[src.domain.material],
        )
        for src in res.sources
        if float(res.details[src.id].yield_.richness) >= MIN_RESOURCE_RICHNESS
    )
    veil_links = tuple(
        VeilLink(
            entry=(float(door.entry[0]), float(door.entry[1])),
            exit=(float(door.exit[0]), float(door.exit[1])),
            strength=1.0,
        )
        for door in w.doors()
    )
    return RealmGround(
        atlas=atlas,
        period=w.period,
        ocean_east=ocean_drift.east,
        ocean_north=ocean_drift.north,
        ocean_storminess=ocean_storm,
        wind_east=wind_flow.east,
        wind_north=wind_flow.north,
        ice_mask=ice_mask,
        river_nav=atlas.access["river"],
        eco_drag=eco_drag,
        hazard_field=np.clip(hazard_field, 0.0, 1.0),
        hazards=tuple(hazards),
        resources=deposits,
        veil_links=veil_links,
        ecosystems=regions,
    )


def make_realms(w: World, parent: World | None) -> World:
    view = View(w.scale, w.domain, parent.period if parent else w.period)
    if parent and (prior_ways := parent.find(Ways)) and (prior_realms := parent.find(Realms)):
        return w.adding(
            realm_family.refine_ways(view, prior_ways),
            realm_family.refine_realms(view, prior_realms),
        )
    ground = realm_ground(w)
    ways_out, realms_out = realms.build(
        view,
        ground,
        w.read(Settlements),
        w.read(Cultures),
        realms.RealmsRun(w.seed, w.run.realms),
    )
    return w.adding(ways_out, realms_out)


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
