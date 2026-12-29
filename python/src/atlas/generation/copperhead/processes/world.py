"""The current state of a map. Processes add products to it and magic bends its rules.

Each product is stored whole, as the process that made it left it. Ground,
temperature and pressure are questions, answered from the products present now.
"""

from collections.abc import Mapping
from dataclasses import dataclass, field, replace
from functools import cached_property
from typing import Literal, Self
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import XY, Field, Mask, identity
from atlas.generation.copperhead.catalogues import glaciers
from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls
from atlas.generation.copperhead.catalogues.ecosystems import Controls as EcosystemControls
from atlas.generation.copperhead.catalogues.fields import WAKE_C, Door, MarineForce, StormGround
from atlas.generation.copperhead.catalogues.magic import (
    aurora,
    fire,
    greenwood,
    hallowed,
    pressure,
    salt,
    veil,
)
from atlas.generation.copperhead.catalogues.magic.hallowed import Diversion, Parting
from atlas.generation.copperhead.catalogues.realms import RealmsControls
from atlas.generation.copperhead.catalogues.settlements import SettlementControls
from atlas.generation.copperhead.catalogues.street.controls import (
    LocalHoldingsControls,
    LocalWorksControls,
    PremisesControls,
    StreetLayoutControls,
)
from atlas.generation.copperhead.catalogues.urban.controls import (
    CityLayoutControls,
    CityProgramControls,
)
from atlas.generation.copperhead.catalogues.water import Controls as WaterControls
from atlas.generation.copperhead.controls import Controls
from atlas.generation.copperhead.patches import Deformation
from atlas.generation.copperhead.products.climate import (
    FREEZING_C,
    Atmosphere,
    CurrentControls,
    Flow,
    Moisture,
    MoistureControls,
    Ocean,
    Rainfall,
    Temperature,
    Thermal,
    ThermalControls,
    WindControls,
)
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.ecosystems import Earth, Ecosystems, LivedIn
from atlas.generation.copperhead.products.ice import Ice
from atlas.generation.copperhead.products.ice import Instructions as IceInstructions
from atlas.generation.copperhead.products.landforms import Feature, Landforms, Raised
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
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.products.water import Shaping, Water
from atlas.generation.copperhead.scale import Bounds, Scale
from atlas.generation.copperhead.spatial import Geometry, area

from . import continents, provinces
from .climate import Stations, regional_pressure, survey
from .coherence import Constraints, Summits
from .continents import Coast
from .ice import Laws


@dataclass(frozen=True)
class Instructions:
    coasts: continents.Instructions = field(default_factory=continents.Instructions)
    structure: provinces.Instructions = field(default_factory=provinces.Instructions)
    formations: tuple[Feature, ...] = ()
    rolls: tuple[int, int, int, int] = (0, 0, 0, 0)
    footprint: Geometry | None = None


@dataclass(frozen=True)
class Run:
    """Everything the author chose for one map."""

    seed: int
    scale: Scale
    controls: Controls = field(default_factory=Controls.standard)
    constraints: Constraints = field(default_factory=Constraints)
    edits: Instructions = field(default_factory=Instructions)
    wind: WindControls = field(default_factory=WindControls)
    currents: CurrentControls = field(default_factory=CurrentControls)
    thermal: ThermalControls = field(default_factory=ThermalControls)
    moisture: MoistureControls = field(default_factory=MoistureControls)

    ice: glaciers.Controls = field(default_factory=glaciers.Controls)
    ice_instructions: IceInstructions = field(default_factory=IceInstructions)
    water: WaterControls = field(default_factory=WaterControls)
    water_shaping: Shaping = field(default_factory=Shaping)
    ecosystems: EcosystemControls = field(default_factory=EcosystemControls)
    cultures: CultureControls = field(default_factory=CultureControls)
    settlements: SettlementControls = field(default_factory=SettlementControls)
    realms: RealmsControls = field(default_factory=RealmsControls)
    local: Literal["city", "street", "ground"] | None = None
    city_program: CityProgramControls = field(default_factory=CityProgramControls)
    city_layout: CityLayoutControls = field(default_factory=CityLayoutControls)
    street_layout: StreetLayoutControls = field(default_factory=StreetLayoutControls)
    local_holdings: LocalHoldingsControls = field(default_factory=LocalHoldingsControls)
    premises: PremisesControls = field(default_factory=PremisesControls)
    local_works: LocalWorksControls = field(default_factory=LocalWorksControls)

    def selection_geometry(self, scale: Scale) -> Geometry:
        """Return explicit author footprint or the bounding rectangle of `scale`."""
        if self.edits.footprint is not None:
            return self.edits.footprint
        return scale.frame

    def within(
        self,
        bounds: Bounds,
        sampling: Scale | None = None,
        local: Literal["city", "street", "ground"] | None = None,
    ) -> Self:
        """The same choices for a map inside this one, drawn to its own limits."""
        scale = self.scale.window(bounds, sampling)
        return replace(self, scale=scale, local=local, edits=replace(self.edits, footprint=None))

    def throw(self, process: str, i: int) -> UUID:
        """Which throw of a geological process the author settled on."""
        return identity(self.seed, f"{process}/{self.edits.rolls[i]}")


def total(causes: Mapping[str, Field]) -> Field:
    return np.sum(list(causes.values()), axis=0)


@dataclass(frozen=True)
class World:
    run: Run
    products: tuple[object, ...] = ()

    def find[T](self, kind: type[T]) -> T | None:
        return next((p for p in self.products if isinstance(p, kind)), None)

    def read[T](self, kind: type[T]) -> T:
        product = self.find(kind)
        if product is None:
            raise ValueError(f"{kind.__name__} has not been generated yet")
        return product

    def adding(self, *products: object) -> "World":
        """The next state. A new product replaces the earlier one of its type."""
        fresh = {type(p) for p in products}
        kept = tuple(p for p in self.products if type(p) not in fresh)
        return replace(self, products=(*kept, *products))

    # What each process made.

    @property
    def water(self) -> Water:
        return self.read(Water)

    @property
    def ice(self) -> Ice:
        return self.read(Ice)

    @property
    def living(self) -> Ecosystems:
        """Living cover and soil as they are now, with whatever animals have done to them."""
        trodden = self.find(LivedIn)
        return trodden.ecosystems if trodden else self.read(Ecosystems)

    @property
    def earth(self) -> Earth:
        return self.living.earth

    @property
    def marine(self) -> Mask:
        water = self.find(Water)
        return water.shores.marine if water and water.shores else self.ice.marine

    @cached_property
    def land(self) -> Continents:
        base = self.ice_coast()
        water = self.find(Water)
        if water and water.shores:
            return base.amended(water.shores.gain, water.shores.loss)
        return base

    def ice_coast(self) -> Continents:
        original = self.read(Continents)
        sheet = self.find(Ice)
        if not sheet or sheet.drowned.is_empty:
            return original
        kept: list[Landmass] = []
        for m in original.land:
            if not m.geometry.intersects(sheet.drowned):
                kept.append(m)
                continue
            body = area(m.geometry.difference(sheet.drowned))
            if not body.is_empty:
                kept.append(replace(m, geometry=body))
        return replace(original, land=tuple(kept))

    @cached_property
    def coast(self) -> Coast:
        original = self.read(Coast)
        if self.land is self.read(Continents):
            return original
        x, y = self.terrain.grid.points()
        distance = self.land.distance(np.column_stack((x.ravel(), y.ravel()))).reshape(x.shape)
        return replace(original, distance=distance, surface=self.terrain)

    def snow_temperature(self) -> Temperature:
        """Temperature at the snow surface, resolved below the weather stations."""
        terrain = self.climate_ground
        x, y = terrain.grid.points()
        stations = self.stations
        rise = terrain.heights - stations.read(stations.ground, x, y)
        frost = aurora.summit_frost_c(
            terrain.heights,
            self.dislocation.material(self.aurora.retained),
            self.dislocation.material(self.aurora.crystal),
        )
        controls = self.run.thermal
        local = np.where(
            self.read(Coast).distance >= 0, -rise * controls.lapse_c_per_km / 1000 - frost, 0.0
        )
        swing = salt.seasonal_swing(self.crust, self.brine)
        return self.thermal.sample(x, y, self.air_change_c, swing, local_c=local)

    def ice_laws(self) -> Laws:
        grid = self.terrain.grid
        return Laws(
            hallowed.ice_barrier(self.hallowed.sample(grid, "sanctity")),
            fire.basal_melt(
                self.dislocation.material(self.fire.active(grid)),
                self.dislocation.material(self.fire.active(grid, "veins")),
            ),
            self.dislocation.material(self.aurora.retained),
            aurora.ice_retention,
            aurora.sliding,
            aurora.ice_memory,
        )

    @property
    def structure(self) -> Structure:
        return self.read(Structure)

    @property
    def substrate(self) -> Substrate:
        return self.read(Substrate)

    @property
    def placed(self) -> Landforms:
        """Landforms where they formed, before Veil moved any ground."""
        return self.read(Landforms)

    @property
    def forms(self) -> Landforms:
        """Landforms where they lie now."""
        shift = self.find(Dislocation)
        return shift.forms if shift else self.placed

    @property
    def raised(self) -> Raised:
        return self.read(Raised)

    @property
    def fire(self) -> FireLayer:
        return self.read(FireLayer)

    @property
    def hallowed(self) -> Sanctuaries:
        return self.read(Sanctuaries)

    @property
    def aurora(self) -> Aurora:
        return self.read(Aurora)

    @property
    def greenwood(self) -> GreenwoodLayer:
        return self.read(GreenwoodLayer)

    @property
    def salt(self) -> SaltLayer:
        return self.read(SaltLayer)

    @property
    def pressure(self) -> Pressure:
        return self.read(Pressure)

    @property
    def veil(self) -> VeilLayer:
        return self.read(VeilLayer)

    @property
    def dislocation(self) -> Dislocation:
        return self.read(Dislocation)

    @property
    def summits(self) -> Summits:
        return self.read(Summits)

    @property
    def atmosphere(self) -> Atmosphere:
        return self.read(Atmosphere)

    @property
    def ocean(self) -> Ocean:
        return self.read(Ocean)

    @property
    def thermal(self) -> Thermal:
        return self.read(Thermal)

    @property
    def moisture(self) -> Moisture:
        return self.read(Moisture)

    # Where the map is.

    @property
    def seed(self) -> int:
        return self.run.seed

    @property
    def is_city(self) -> bool:
        """True when this world composes city-scale urban bodies and districts."""
        return self.run.local == "city"

    @property
    def is_real_scale(self) -> bool:
        """True when this world resolves real-scale street or ground geography."""
        return self.run.local is not None and not self.is_city

    @property
    def scale(self) -> Scale:
        # Shore amendments change land bodies only. Asking for the map frame
        # must not rebuild the coast after each stage or checkpoint reload.
        return self.read(Continents).scale

    @property
    def chart(self) -> Scale:
        """The whole world's chart, also on a regional map."""
        return self.structure.chart

    @property
    def domain(self) -> Geometry:
        return self.read(Continents).domain

    @property
    def selection_geometry(self) -> Geometry:
        """Explicit selection footprint or bounding rectangle of this map's scale."""
        return self.run.selection_geometry(self.scale)

    @property
    def wraps(self) -> bool:
        return self.scale.cylindrical

    @property
    def period(self) -> float | None:
        return self.scale.width if self.wraps else None

    # Ground.

    @property
    def elevation(self) -> Elevation:
        return self.read(Elevation)

    @property
    def terrain(self) -> Surface:
        return self.elevation.surface

    def reference(self) -> Surface:
        """The ground as it lay before Veil tore it, with later corrections carried back."""
        elevation = self.elevation
        shift = self.find(Dislocation)
        if shift is None or shift.movement is None:
            return elevation.surface
        before = elevation.before(frozenset({"veil"})).surface
        return before.raised(shift.unmoved(elevation.change("coherence")))

    def deform(self, stage: str, change: Deformation) -> "World":
        """Move the ground. Hallowed ground stays still and piles the change on its rim."""
        surface = self.terrain
        moved = surface.raised(change.metres)
        elevation = self.elevation.to(stage, stage, moved)
        if wards := self.find(Sanctuaries):
            turned = wards.shell.turn(moved.heights, surface.step, change)
            if turned is not None:
                elevation = elevation.to(stage, "hallowed", moved.raised(turned))
        return self.adding(elevation)

    def settle(self, stage: str, surface: Surface) -> "World":
        """Record ground an author placed or a correction finished. No magic turns it."""
        return self.adding(self.elevation.to(stage, stage, surface))

    # Magic on the climate stations.

    @cached_property
    def climate_ground(self) -> Surface:
        return self.elevation.before(frozenset({"ice", "rivers-lakes", "biogeography"})).surface

    @cached_property
    def stations(self) -> Stations:
        return survey(self.climate_ground, self.read(Coast).distance, self.scale, self.chart)

    def strongest(self, values: Field) -> Field:
        """The strongest value of a terrain field around each climate station."""
        return self.stations.grid.strongest(self.terrain.grid, values, wraps=self.wraps)

    @cached_property
    def heat_at_surface(self) -> Field:
        """Geothermal Fire reaching the air. Water smothers it."""
        active = self.fire.active(self.terrain.grid)
        return self.strongest(np.where(self.climate_ground.heights >= 0, active, 0.0))

    @cached_property
    def curtains(self) -> Field:
        return self.strongest(self.aurora.incident)

    @cached_property
    def barrier(self) -> Diversion:
        sanctity = self.hallowed.sample(self.terrain.grid, "sanctity")
        return hallowed.barrier(self.strongest(sanctity), wraps=self.wraps)

    def carry(self, incident: Field) -> Field:
        """Move warmth or cold across the stations. It piles up on the rim of a sanctuary."""
        return self.barrier(incident)

    def parting(self, parent: "World | None") -> Parting:
        """How wind and water go around the sanctuaries on this map and just outside it."""
        ward = self.barrier.protected
        if parent is None:
            return Parting(ward, 0, self.wraps)
        margin = max(len(self.stations.grid.x), len(self.stations.grid.y)) // 2
        points = self.stations.beyond(margin).points()
        around = parent.stations.read(parent.barrier.protected, *points)
        around[margin:-margin, margin:-margin] = ward
        return Parting(around, margin, wraps=False)

    @cached_property
    def marine_force(self) -> MarineForce:
        s = self.stations
        shore = self.coast.distance
        return pressure.marine_force(self.pressure, self.terrain.grid, shore, s.grid, s.coast)

    @cached_property
    def vitality(self) -> Field:
        return self.strongest(self.greenwood.sample(self.terrain.grid, "vitality"))

    @property
    def canopy(self) -> Field:
        return greenwood.canopy_drag(self.vitality)

    @property
    def breath(self) -> Field:
        return greenwood.breath(self.vitality)

    @property
    def thirst(self) -> Field:
        return salt.thirst(self.crust)

    @cached_property
    def charge(self) -> Field:
        """Aurora held in dry ground and its ice."""
        return self.strongest(np.where(self.climate_ground.heights >= 0, self.aurora.retained, 0.0))

    @cached_property
    def crust(self) -> Field:
        return self.strongest(self.salt.sample(self.terrain.grid, "deposit"))

    @cached_property
    def brine(self) -> Field:
        return self.strongest(self.salt.sample(self.terrain.grid, "dissolved"))

    @cached_property
    def wind_mobility(self) -> Field:
        """How freely wind blows. Pressure and Aurora hold it back and Salt flats let it run."""
        standing = pressure.resistance(self.strongest(self.pressure.intensity))
        return standing * aurora.stillness(self.curtains) * salt.smoothness(self.crust)

    @property
    def storm_ground(self) -> StormGround:
        """Storms rise under cold air, grow over Fire and are pinned by Aurora."""
        air = self.stations.sea_level_air() + total(self.local_air_changes())
        return StormGround(air, self.heat_at_surface, self.curtains)

    @property
    def storminess(self) -> Field:
        """Storms as they reach the ground. A sanctuary lies calm behind a battered rim."""
        return np.clip(self.carry(self.ocean.storminess), 0.0, 1.0)

    def local_pressure_changes(self) -> dict[str, Field]:
        """Ground forcing on this map, before the broad atmosphere responds."""
        return {
            "fire": fire.pressure_change(self.heat_at_surface),
            "aurora": aurora.pressure_change(self.curtains),
        }

    def pressure_changes(self) -> dict[str, Field]:
        """The world establishes the outer circulation once. Crops inherit it."""
        changes = self.local_pressure_changes()
        changes["fire"] += regional_pressure(
            self.stations, self.seed, fire.regional_pressure(self.heat_at_surface)
        )
        changes["aurora"] += regional_pressure(
            self.stations, self.seed, aurora.regional_pressure(self.curtains)
        )
        return changes

    def doors(self) -> tuple[Door, ...]:
        wind = self.atmosphere.wind

        def pressure_at(point: XY) -> float:
            x, y = (np.array([v], dtype=np.float64) for v in point)
            deep = wind.circulation.deep_pressure
            return wind.grid.linear(deep, x, y, wraps=wind.wraps).item()

        return veil.doors(self.veil.openings, pressure_at)

    # Weather.

    def wind(self, x: Field, y: Field) -> Flow:
        return self.atmosphere.wind.sample(x, y)

    def local_air_changes(self) -> dict[str, Field]:
        """Degrees each magic adds to the air, as turned aside by any sanctuary."""
        return {
            "fire": self.carry(fire.warming_c(self.heat_at_surface)),
            "aurora": self.carry(-aurora.cooling_c(self.curtains, self.charge)),
            "salt": self.carry(salt.albedo_c(self.crust)),
        }

    def air_changes(self) -> dict[str, Field]:
        """An arriving plume carries its source's heat only where it beats local forcing."""
        changes = self.local_air_changes()
        if thermal := self.find(Thermal):
            for name, plume in thermal.plumes:
                local = changes[name]
                changes[name] = np.where(np.abs(plume) > np.abs(local), plume, local)
        return changes

    def sea_changes(self) -> dict[str, Field]:
        return {
            "salt": self.carry(salt.brine_c(self.brine)),
            "pressure": self.carry(WAKE_C * self.marine_force.wake(self.stations.height_m)),
        }

    @cached_property
    def sea_c(self) -> Field:
        """Sea temperature on the stations. Salt water freezes before it gets colder."""
        return np.maximum(FREEZING_C, self.ocean.temperature_c + total(self.sea_changes()))

    @cached_property
    def air_change_c(self) -> Field:
        return total(self.air_changes())

    def air_temperature(self, x: Field, y: Field) -> Temperature:
        swing = salt.seasonal_swing(self.crust, self.brine)
        return self.thermal.sample(x, y, self.air_change_c, swing)

    def sea_temperature(self, x: Field, y: Field) -> Field:
        return self.ocean.read(self.sea_c, x, y)

    def rainfall(self, x: Field, y: Field) -> Rainfall:
        """Rain and how dry it leaves the ground. Magic acted while the air gathered it."""
        return self.moisture.sample(x, y)
