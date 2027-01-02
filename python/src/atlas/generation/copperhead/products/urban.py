"""Immutable M5 Urban products and O(1) ground samplers shared across urban phases."""

from __future__ import annotations

from dataclasses import dataclass, replace
from enum import StrEnum
from math import exp, hypot, isfinite
from math import pow as fpow
from typing import override
from uuid import UUID

import numpy as np
from shapely import Point

from atlas.contracts import Record
from atlas.generation.copperhead.arrays import XY, Field, Mask
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.monuments import (
    MonumentImpact,
    MonumentKind,
    MonumentShape,
    MonumentSpec,
    MonumentState,
    monument_spec,
)
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.street.morphology import CityMorphology
from atlas.generation.copperhead.catalogues.urban.controls import CityProgramControls
from atlas.generation.copperhead.catalogues.urban.destinations import (
    CompletionState,
    CompoundFootprint,
    DestinationKind,
)
from atlas.generation.copperhead.catalogues.urban.districts import (
    DemandDelta,
    DistrictTrait,
    EconomicRole,
    MagicTrace,
    SiteGround,
    SocialCharacter,
    district_trait_spec,
    economic_role_spec,
    social_character_spec,
)
from atlas.generation.copperhead.catalogues.urban.encounters import (
    EncounterProfile,
    GlacierRegime,
)
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, OrderPosture
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.spatial import Geometry

# Frontend & local-atlas ground-use labels (must match frontend/src/cityGroundStyle.ts).
USE_CROWDED_HOUSING = "Crowded housing"
USE_GARDEN_HOUSING = "Garden housing"
USE_TRADE_FRONTAGE = "Trade frontage"
USE_WORKING_GROUND = "Working ground"
USE_CIVIC_PRECINCT = "Civic precinct"
USE_COMMON_GROUND = "Common ground"

GARDEN_HOUSING_MAX_DENSITY = 0.50
GARDEN_HOUSING_MIN_GREEN_RATIO = 0.35
SECONDARY_USE_RATIO = 0.78
COLD_COMPACT_BASE_C = 5.0
COLD_COMPACT_SPAN_C = 18.0
ARID_COMPACT_BASE = 0.55
ARID_COMPACT_SPAN = 0.45
MIN_DEMAND_GREEN = 0.02
MIN_DEMAND_DENSITY = 0.08
MIN_DEMAND_PERMEABILITY = 0.05
MIN_WIND_SPEED = 1e-9
APPROACH_DECAY_M = 450.0
SEA_REACH_DECAY_M = 180.0
RIVER_REACH_DECAY_M = 240.0
SPRING_REACH_DECAY_M = 110.0
CASCADE_REACH_DECAY_M = 140.0
FLOW_HALF_SATURATION = 45.0


def _bilinear(grid: Grid, field: Field, xy: XY) -> float:
    """O(1) scalar bilinear sample of a 2D field on a regular cell-centred grid."""
    x0 = float(grid.x.item(0))
    y0 = float(grid.y.item(0))
    rows = len(grid.y)
    cols = len(grid.x)
    fx = min(max((xy[0] - x0) / grid.step, 0.0), float(cols - 1))
    fy = min(max((xy[1] - y0) / grid.step, 0.0), float(rows - 1))
    c0 = int(fx)
    r0 = int(fy)
    c1 = min(c0 + 1, cols - 1)
    r1 = min(r0 + 1, rows - 1)
    tx = fx - c0
    ty = fy - r0
    v00 = float(field.item(r0, c0))
    v01 = float(field.item(r0, c1))
    v10 = float(field.item(r1, c0))
    v11 = float(field.item(r1, c1))
    return (v00 * (1.0 - tx) + v01 * tx) * (1.0 - ty) + (v10 * (1.0 - tx) + v11 * tx) * ty


def _nearest_bool(grid: Grid, mask: Mask, xy: XY) -> bool:
    """O(1) scalar nearest-cell boolean sample on a regular cell-centred grid."""
    x0 = float(grid.x.item(0))
    y0 = float(grid.y.item(0))
    rows = len(grid.y)
    cols = len(grid.x)
    col = min(max(round((xy[0] - x0) / grid.step), 0), cols - 1)
    row = min(max(round((xy[1] - y0) / grid.step), 0), rows - 1)
    return bool(mask.item(row, col))


@dataclass(frozen=True)
class CityCraft:
    """One magical craft institutionalized by a city's guilds, temples or workshops."""

    craft: Craft
    strength: float
    cause: str = ""

    def facts(self) -> Record:
        """Compact inspection record for a practised city craft."""
        return {
            "craft": self.craft.value,
            "strength": round(self.strength, 3),
            "cause": self.cause or None,
        }


@dataclass(frozen=True)
class CityCharter:
    """Orthogonal city-wide civic governance order, posture, morphology and practised crafts."""

    settlement_id: UUID
    civic_order: CivicOrder
    posture: OrderPosture
    practised_crafts: tuple[CityCraft, ...] = ()
    causes: tuple[str, ...] = ()
    morphology: CityMorphology = CityMorphology.ORGANIC_WEB

    def has_craft(self) -> bool:
        """True when the city institutionalizes at least one magical craft."""
        return bool(self.practised_crafts)

    def craft_strength(self, craft: Craft) -> float:
        """Return this city's institutional strength in `craft`, or zero if absent."""
        return next((item.strength for item in self.practised_crafts if item.craft is craft), 0.0)

    def facts(self) -> Record:
        """Compact inspection record for the city charter."""
        return {
            "settlementId": str(self.settlement_id),
            "civicOrder": self.civic_order.value,
            "morphology": self.morphology.value,
            "posture": self.posture.facts(),
            "practisedCrafts": [item.facts() for item in self.practised_crafts],
            "causes": list(self.causes[:6]),
        }


@dataclass(frozen=True)
class DistrictMix:
    """Resolved district economic role, social character and distinguishing traits."""

    role: EconomicRole
    social: SocialCharacter
    traits: tuple[DistrictTrait, ...] = ()

    def total_delta(self) -> DemandDelta:
        """Sum the catalogued demand shifts of role, social character and traits."""
        total = economic_role_spec(self.role).delta.add(social_character_spec(self.social).delta)
        for trait in self.traits:
            total = total.add(district_trait_spec(trait).delta)
        return total


def _site_climate_pulls(site: SiteGround) -> tuple[float, float, float]:
    """Return `(compactness, green_multiplier, verdancy)` derived directly from `SiteGround`."""
    cold = unit((COLD_COMPACT_BASE_C - site.warmth_c) / COLD_COMPACT_SPAN_C)
    arid = unit((site.aridity - ARID_COMPACT_BASE) / ARID_COMPACT_SPAN)
    compactness = max(cold, arid)
    green_mult = min(1.15, max(0.25, 1.0 - 0.55 * arid - 0.35 * cold))
    fertile = unit((site.fertility - 0.50) / 0.40)
    canopy = unit((site.woodland - 0.15) / 0.55)
    humid = unit(1.0 - site.aridity)
    verdancy = fertile * (0.45 + 0.55 * canopy) * humid * green_mult
    return compactness, green_mult, verdancy


@dataclass(frozen=True)
class Demand:
    """Continuous local urban land-use demands driving tract use and street/lot character."""

    housing: float = 0.0
    work: float = 0.0
    trade: float = 0.0
    civic: float = 0.0
    green: float = 0.0
    access: float = 0.0
    density: float = 0.5
    permeability: float = 0.5

    def with_delta(self, delta: DemandDelta) -> Demand:
        """Return a new Demand shifted by `delta`."""
        return Demand(
            housing=self.housing + delta.housing,
            work=self.work + delta.work,
            trade=self.trade + delta.trade,
            civic=self.civic + delta.civic,
            green=self.green + delta.green,
            access=self.access + delta.access,
            density=self.density + delta.density,
            permeability=self.permeability + delta.permeability,
        )

    @classmethod
    def compose(
        cls,
        mix: DistrictMix,
        charter: CityCharter,
        site: SiteGround,
        controls: CityProgramControls,
    ) -> Demand:
        """Compose baseline district demand from role, character, traits, charter and `SiteGround`."""
        effective_mix = unit(0.65 * controls.use_mix + 0.35 * charter.posture.use_mixing)
        compactness, green_mult, verdant = _site_climate_pulls(site)
        base = cls(
            housing=0.25 + 0.25 * effective_mix,
            work=0.10 * effective_mix,
            trade=0.10 * effective_mix,
            civic=0.08,
            green=0.10,
            access=0.35,
            density=(controls.density + 0.08 * compactness - 0.12 * site.wetness - 0.10 * verdant),
            permeability=0.55,
        ).with_delta(mix.total_delta())
        civic_bonus = 0.06 if charter.has_craft() else 0.0
        work_bonus = 0.04 if charter.has_craft() else 0.0
        green_raw = (
            base.green * green_mult * controls.green_share
            + 0.12 * site.woodland * green_mult
            + 0.14 * max(0.0, site.fertility - 0.45) * green_mult
            + 0.24 * verdant * controls.green_share
        )
        return cls(
            housing=max(0.0, base.housing),
            work=max(0.0, base.work + work_bonus),
            trade=max(0.0, base.trade),
            civic=max(0.0, base.civic + civic_bonus),
            green=min(1.0, max(MIN_DEMAND_GREEN, green_raw)),
            access=max(0.0, base.access),
            density=min(1.0, max(MIN_DEMAND_DENSITY, base.density)),
            permeability=min(1.0, max(MIN_DEMAND_PERMEABILITY, base.permeability)),
        )

    def at_site(self, frontage: float, built: float, wet: float, grade: float) -> Demand:
        """Modulate demand at a specific tract by frontage access, built cover, wetness and slope."""
        dry = (1.0 - unit(wet)) / (1.0 + 3.0 * abs(grade))
        access_mod = 0.2 + 0.8 * unit(frontage)
        built_clamped = unit(built)
        return Demand(
            housing=self.housing * dry * (0.55 + 0.45 * built_clamped),
            work=self.work * dry * access_mod,
            trade=self.trade * dry * fpow(access_mod, 1.35),
            civic=self.civic * (0.4 + 0.6 * access_mod) * dry,
            green=self.green * (1.0 - 0.7 * built_clamped) / (1.0 + abs(grade)),
            access=self.access,
            density=self.density,
            permeability=self.permeability,
        )

    def _ranked_uses(self) -> tuple[tuple[str, float], ...]:
        housing_label = (
            USE_GARDEN_HOUSING
            if self.density < GARDEN_HOUSING_MAX_DENSITY
            or self.green >= GARDEN_HOUSING_MIN_GREEN_RATIO * max(self.housing, 1e-6)
            else USE_CROWDED_HOUSING
        )
        pairs = (
            (housing_label, self.housing),
            (USE_WORKING_GROUND, self.work),
            (USE_TRADE_FRONTAGE, self.trade),
            (USE_CIVIC_PRECINCT, self.civic),
            (USE_COMMON_GROUND, self.green),
        )
        return tuple(sorted(pairs, key=lambda item: (-item[1], item[0])))

    def ground_use(self) -> str:
        """Dominant published ground-use label matching frontend styling and local-atlas keys."""
        return self._ranked_uses()[0][0]

    def secondary_use(self) -> str | None:
        """Runner-up ground-use label when close enough to tint mixed tracts."""
        ranked = self._ranked_uses()
        primary_val = ranked[0][1]
        if primary_val <= 0.0:
            return None
        runner_label, runner_val = ranked[1]
        return runner_label if runner_val >= SECONDARY_USE_RATIO * primary_val else None

    def facts(self) -> Record:
        """Compact JSON-safe demand record for district and tract publication."""
        return {
            "housing": round(self.housing, 3),
            "work": round(self.work, 3),
            "trade": round(self.trade, 3),
            "civic": round(self.civic, 3),
            "green": round(self.green, 3),
            "access": round(self.access, 3),
            "density": round(self.density, 3),
            "permeability": round(self.permeability, 3),
            "groundUse": self.ground_use(),
            "secondaryUse": self.secondary_use(),
        }


@dataclass(frozen=True)
class SiteEncounter:
    """One resolved upstream Copperhead feature encountered within a city's ground window."""

    category: str
    kind: str
    geometry: Geometry
    intensity: float
    profile: EncounterProfile

    @property
    def is_hard_exclusion(self) -> bool:
        """True when this encounter bars urban construction over its footprint."""
        return self.profile.is_hard_exclusion

    @property
    def is_preserved_grove(self) -> bool:
        """True when this encounter reserves living canopy or oasis gardens."""
        return self.profile.is_preserved_grove

    @property
    def anchors_walls(self) -> bool:
        """True when this encounter supplies a natural scarp, rim or margin anchor for walls."""
        return self.profile.anchors_walls

    @property
    def cause_label(self) -> str:
        """Canonical short cause label attributed to this encounter."""
        return self.profile.cause_label

    @property
    def alignment_rad(self) -> float | None:
        """Optional street or axis bearing in radians imposed by this encounter."""
        return self.profile.alignment_rad

    def facts(self) -> Record:
        """Compact JSON-safe inspection record for an encountered upstream feature."""
        return {
            "category": self.category,
            "kind": self.kind,
            "intensity": round(self.intensity, 3),
            "cause": self.cause_label or None,
            "hardExclusion": self.is_hard_exclusion,
            "preservedGrove": self.is_preserved_grove,
            "anchorsWalls": self.anchors_walls,
            "summary": self.profile.summary,
        }


@dataclass(frozen=True)
class CityTerrain:
    """Local high-resolution terrain grids around a city with O(1) point sampling."""

    grid: Grid
    height: Field
    slope: Field
    dry_mask: Mask
    water_distance_m: Field
    ocean_distance_m: Field
    ice_thickness_m: Field | None = None
    glacier_regime: GlacierRegime = GlacierRegime.NONE
    storm_exposure: Field | None = None
    river_distance_m: Field | None = None
    navigable_water_distance_m: Field | None = None
    river_power: Field | None = None
    mill_head: Field | None = None
    prominence: Field | None = None
    scarp: Field | None = None
    downstream: Field | None = None

    @property
    def step_m(self) -> float:
        return self.grid.step

    def sample_height(self, xy: XY) -> float:
        """Bilinear terrain elevation (m) at `xy`."""
        return _bilinear(self.grid, self.height, xy)

    def sample_slope(self, xy: XY) -> float:
        """Bilinear terrain grade (rise/run) at `xy`."""
        return _bilinear(self.grid, self.slope, xy)

    def is_dry(self, xy: XY) -> bool:
        """Nearest-cell dry-ground check at `xy`."""
        return _nearest_bool(self.grid, self.dry_mask, xy)

    def water_distance(self, xy: XY) -> float:
        """Bilinear distance (m) to nearest standing or flowing water at `xy`."""
        return _bilinear(self.grid, self.water_distance_m, xy)

    def ocean_distance(self, xy: XY) -> float:
        """Bilinear distance (m) to ocean coast at `xy`."""
        return _bilinear(self.grid, self.ocean_distance_m, xy)

    def sample_ice_thickness(self, xy: XY) -> float:
        """Bilinear glacier or ice-cap thickness (m) at `xy`, or zero when absent."""
        return (
            _bilinear(self.grid, self.ice_thickness_m, xy)
            if self.ice_thickness_m is not None
            else 0.0
        )

    def sample_storm_exposure(self, xy: XY) -> float:
        """Bilinear coastal storm exposure [0, 1] at `xy`, or zero when absent."""
        return (
            _bilinear(self.grid, self.storm_exposure, xy)
            if self.storm_exposure is not None
            else 0.0
        )

    def river_distance(self, xy: XY) -> float:
        """Bilinear distance (m) to nearest perennial river at `xy`."""
        field = (
            self.river_distance_m if self.river_distance_m is not None else self.water_distance_m
        )
        return _bilinear(self.grid, field, xy)

    def navigable_water_distance(self, xy: XY) -> float:
        """Bilinear distance (m) to boat-navigable sea, lake, canal or wide river at `xy`."""
        field = (
            self.navigable_water_distance_m
            if self.navigable_water_distance_m is not None
            else self.ocean_distance_m
        )
        return _bilinear(self.grid, field, xy)

    def sample_river_power(self, xy: XY) -> float:
        """Bilinear perennial river discharge capacity [0, 1] at `xy`."""
        return _bilinear(self.grid, self.river_power, xy) if self.river_power is not None else 0.0

    def sample_mill_head(self, xy: XY) -> float:
        """Bilinear river/cascade waterpower head [0, 1] at `xy`."""
        return _bilinear(self.grid, self.mill_head, xy) if self.mill_head is not None else 0.0

    def sample_prominence(self, xy: XY) -> float:
        """Bilinear relative elevation prominence [-1, 1] within the settlement window."""
        return _bilinear(self.grid, self.prominence, xy) if self.prominence is not None else 0.0

    def sample_scarp(self, xy: XY) -> float:
        """Bilinear bluff/scarp defensive rim exposure [0, 1] at `xy`."""
        return _bilinear(self.grid, self.scarp, xy) if self.scarp is not None else 0.0

    def sample_downstream(self, xy: XY) -> float:
        """Bilinear drainage position [-1, 1] (-1 upstream intake to +1 downstream outfall)."""
        return _bilinear(self.grid, self.downstream, xy) if self.downstream is not None else 0.0

    def with_heights(self, height: Field) -> CityTerrain:
        """Return a copy with graded elevation `height` matching `self.grid`."""
        expected = (len(self.grid.y), len(self.grid.x))
        if height.shape != expected:
            return self
        return replace(self, height=height)

    def with_carved_water(self, in_carved: Mask, carved_distance_m: Field) -> CityTerrain:
        """Return a copy incorporating newly carved navigable canal/harbor basins."""
        expected = (len(self.grid.y), len(self.grid.x))
        if in_carved.shape != expected or carved_distance_m.shape != expected:
            return self
        nav_dist = (
            np.minimum(self.navigable_water_distance_m, carved_distance_m)
            if self.navigable_water_distance_m is not None
            else carved_distance_m
        )
        return replace(
            self,
            dry_mask=np.asarray(self.dry_mask & ~in_carved, dtype=bool),
            water_distance_m=np.asarray(
                np.minimum(self.water_distance_m, carved_distance_m), dtype=np.float64
            ),
            navigable_water_distance_m=np.asarray(nav_dist, dtype=np.float64),
        )


@dataclass(frozen=True)
class CityEnvironment:
    """Local ecological and climatic grids around a city with O(1) point sampling."""

    grid: Grid
    fertility: Field
    wetness: Field
    woodland: Field
    hazard: Field
    aridity: Field
    mean_temp_c: Field
    wind_xy: XY
    fungal: Field | None = None
    stone: Field | None = None
    clay: Field | None = None
    metal: Field | None = None

    def sample_fertility(self, xy: XY) -> float:
        """Bilinear soil fertility [0, 1] at `xy`."""
        return _bilinear(self.grid, self.fertility, xy)

    def sample_wetness(self, xy: XY) -> float:
        """Bilinear flood and wetland exposure [0, 1] at `xy`."""
        return _bilinear(self.grid, self.wetness, xy)

    def sample_woodland(self, xy: XY) -> float:
        """Bilinear woody canopy closure [0, 1] at `xy`."""
        return _bilinear(self.grid, self.woodland, xy)

    def sample_hazard(self, xy: XY) -> float:
        """Bilinear geological, beast or raw-magic hazard [0, 1] at `xy`."""
        return _bilinear(self.grid, self.hazard, xy)

    def sample_aridity(self, xy: XY) -> float:
        """Bilinear aridity [0, 1] at `xy`."""
        return _bilinear(self.grid, self.aridity, xy)

    def sample_temp_c(self, xy: XY) -> float:
        """Bilinear mean annual temperature (C) at `xy`."""
        return _bilinear(self.grid, self.mean_temp_c, xy)

    def sample_fungal(self, xy: XY) -> float:
        """Bilinear giant-mushroom canopy strength [0, 1] at `xy`, or zero when absent."""
        return _bilinear(self.grid, self.fungal, xy) if self.fungal is not None else 0.0

    def sample_stone(self, xy: XY) -> float:
        """Bilinear workable building stone and durable bedrock [0, 1] at `xy`."""
        return _bilinear(self.grid, self.stone, xy) if self.stone is not None else 0.30

    def sample_clay(self, xy: XY) -> float:
        """Bilinear brick and pottery clay availability [0, 1] at `xy`."""
        return _bilinear(self.grid, self.clay, xy) if self.clay is not None else 0.25

    def sample_metal(self, xy: XY) -> float:
        """Bilinear exposed metal/mineral ore proximity [0, 1] at `xy`."""
        return _bilinear(self.grid, self.metal, xy) if self.metal is not None else 0.0

    def wind_alignment(self, origin: XY, point: XY) -> float:
        """Cosine alignment [-1, 1] of `point - origin` along prevailing wind (`+1` downwind)."""
        wx, wy = self.wind_xy
        w_len = hypot(wx, wy)
        dx, dy = point[0] - origin[0], point[1] - origin[1]
        d_len = hypot(dx, dy)
        if w_len <= MIN_WIND_SPEED or d_len <= self.grid.step * 1e-6:
            return 0.0
        return max(-1.0, min(1.0, (dx * wx + dy * wy) / (d_len * w_len)))


@dataclass(frozen=True)
class CityCivicFields:
    """Local M4 civilization, sanctity and magical craft grids with O(1) point sampling."""

    grid: Grid
    road_distance_m: Field
    flow: Field
    law: Field
    danger: Field
    sanctity: Field
    craft_fields: tuple[tuple[Craft, Field], ...] = ()
    ley_axis_rad: Field | None = None
    pressure_flux_xy: tuple[Field, Field] | None = None
    contact: Field | None = None
    bazaar_industrial: Field | None = None
    bazaar_food: Field | None = None

    def road_distance(self, xy: XY) -> float:
        """Bilinear distance (m) to nearest incoming regional road at `xy`."""
        return _bilinear(self.grid, self.road_distance_m, xy)

    def flow_at(self, xy: XY) -> float:
        """Bilinear civilization travel flow intensity at `xy`."""
        return _bilinear(self.grid, self.flow, xy)

    def law_at(self, xy: XY) -> float:
        """Bilinear realm law enforcement strength [0, 1] at `xy`."""
        return _bilinear(self.grid, self.law, xy)

    def danger_at(self, xy: XY) -> float:
        """Bilinear frontier and security danger [0, 1] at `xy`."""
        return _bilinear(self.grid, self.danger, xy)

    def sanctity_at(self, xy: XY) -> float:
        """Bilinear Hallowed ground sanctity [0, 1] at `xy`."""
        return _bilinear(self.grid, self.sanctity, xy)

    def craft_strength(self, craft: Craft, xy: XY) -> float:
        """Bilinear intensity [0, 1] of `craft` at `xy`, or zero if absent."""
        field = next((arr for item, arr in self.craft_fields if item is craft), None)
        return _bilinear(self.grid, field, xy) if field is not None else 0.0

    def craft_strengths_at(self, xy: XY) -> tuple[tuple[Craft, float], ...]:
        """Sample all present magical craft media at `xy`."""
        return tuple((craft, _bilinear(self.grid, field, xy)) for craft, field in self.craft_fields)

    def ley_axis_at(self, xy: XY) -> float | None:
        """Bilinear Aurora ley bearing (rad) at `xy`, or None when absent or non-finite."""
        if self.ley_axis_rad is None:
            return None
        value = _bilinear(self.grid, self.ley_axis_rad, xy)
        return value if isfinite(value) else None

    def pressure_flux_at(self, xy: XY) -> XY:
        """Bilinear Pressure flux vector (fx, fy) at `xy`, or (0.0, 0.0) when absent."""
        if self.pressure_flux_xy is None:
            return (0.0, 0.0)
        fx, fy = self.pressure_flux_xy
        return (_bilinear(self.grid, fx, xy), _bilinear(self.grid, fy, xy))

    def contact_at(self, xy: XY) -> float:
        """Bilinear Civilization traveller contact and roadside custom [0, 1] at `xy`."""
        return _bilinear(self.grid, self.contact, xy) if self.contact is not None else 0.25

    def bazaar_industrial_at(self, xy: XY) -> float:
        """Bilinear merchant demand [0, 1] for ore, timber, stone and craft goods at `xy`."""
        return (
            _bilinear(self.grid, self.bazaar_industrial, xy)
            if self.bazaar_industrial is not None
            else 0.30
        )

    def bazaar_food_at(self, xy: XY) -> float:
        """Bilinear merchant demand [0, 1] for grain, fish, salt and provisions at `xy`."""
        return _bilinear(self.grid, self.bazaar_food, xy) if self.bazaar_food is not None else 0.35


@dataclass(frozen=True)
class CityApproach:
    """One regional road, riverway or sea lane arriving at the city boundary."""

    way_id: UUID
    way_kind: WayKind
    geometry: Geometry
    entry_point: XY
    anchor_point: XY
    traffic: float
    quality: float
    goods: tuple[str, ...] = ()

    def facts(self) -> Record:
        """Compact structured record of a regional arrival."""
        return {
            "wayId": str(self.way_id),
            "wayKind": self.way_kind.value,
            "entryPoint": [round(self.entry_point[0], 1), round(self.entry_point[1], 1)],
            "anchorPoint": [round(self.anchor_point[0], 1), round(self.anchor_point[1], 1)],
            "traffic": round(self.traffic, 3),
            "quality": round(self.quality, 3),
            "goods": list(self.goods),
        }


@dataclass(frozen=True)
class CityWonder:
    """One world-heritage wonder-scale monument inherited into a city's local ground."""

    id: UUID
    kind: MonumentKind
    name: str
    state: MonumentState
    point: XY
    radius_m: float
    craft: Craft | None = None
    origin_culture: str = ""
    causes: tuple[str, ...] = ()

    @property
    def spec(self) -> MonumentSpec:
        return monument_spec(self.kind)

    @property
    def impact(self) -> MonumentImpact:
        return self.spec.impact

    @property
    def influence_m(self) -> float:
        return max(self.radius_m * self.impact.influence_radius_mult, 220.0)

    def proximity(self, xy: XY) -> float:
        """Smooth Gaussian orbital influence [0, 1] exerted by this wonder at `xy`."""
        dist = hypot(xy[0] - self.point[0], xy[1] - self.point[1])
        return exp(-((dist / self.influence_m) ** 2))


def _field_eq(left: Field | None, right: Field | None) -> bool:
    if left is None or right is None:
        return left is right
    return left.shape == right.shape and np.array_equal(left, right, equal_nan=True)


def _grid_eq(left: Grid, right: Grid) -> bool:
    return left.step == right.step and _field_eq(left.x, right.x) and _field_eq(left.y, right.y)


def _terrain_eq(left: CityTerrain, right: CityTerrain) -> bool:
    if not _grid_eq(left.grid, right.grid) or left.glacier_regime is not right.glacier_regime:
        return False
    if left.dry_mask.shape != right.dry_mask.shape or not np.array_equal(
        left.dry_mask, right.dry_mask
    ):
        return False
    pairs: tuple[tuple[Field | None, Field | None], ...] = (
        (left.height, right.height),
        (left.slope, right.slope),
        (left.water_distance_m, right.water_distance_m),
        (left.ocean_distance_m, right.ocean_distance_m),
        (left.ice_thickness_m, right.ice_thickness_m),
        (left.storm_exposure, right.storm_exposure),
        (left.river_distance_m, right.river_distance_m),
        (left.navigable_water_distance_m, right.navigable_water_distance_m),
        (left.river_power, right.river_power),
        (left.mill_head, right.mill_head),
        (left.prominence, right.prominence),
        (left.scarp, right.scarp),
        (left.downstream, right.downstream),
    )
    return all(_field_eq(a, b) for a, b in pairs)


def _env_eq(left: CityEnvironment, right: CityEnvironment) -> bool:
    if not _grid_eq(left.grid, right.grid) or left.wind_xy != right.wind_xy:
        return False
    pairs: tuple[tuple[Field | None, Field | None], ...] = (
        (left.fertility, right.fertility),
        (left.wetness, right.wetness),
        (left.woodland, right.woodland),
        (left.hazard, right.hazard),
        (left.aridity, right.aridity),
        (left.mean_temp_c, right.mean_temp_c),
        (left.fungal, right.fungal),
        (left.stone, right.stone),
        (left.clay, right.clay),
        (left.metal, right.metal),
    )
    return all(_field_eq(a, b) for a, b in pairs)


def _civic_eq(left: CityCivicFields, right: CityCivicFields) -> bool:
    if not _grid_eq(left.grid, right.grid) or len(left.craft_fields) != len(right.craft_fields):
        return False
    if any(
        ca is not cb or not _field_eq(fa, fb)
        for (ca, fa), (cb, fb) in zip(left.craft_fields, right.craft_fields, strict=True)
    ):
        return False
    if (left.pressure_flux_xy is None) != (right.pressure_flux_xy is None):
        return False
    if (
        left.pressure_flux_xy is not None
        and right.pressure_flux_xy is not None
        and (
            not _field_eq(left.pressure_flux_xy[0], right.pressure_flux_xy[0])
            or not _field_eq(left.pressure_flux_xy[1], right.pressure_flux_xy[1])
        )
    ):
        return False
    pairs: tuple[tuple[Field | None, Field | None], ...] = (
        (left.road_distance_m, right.road_distance_m),
        (left.flow, right.flow),
        (left.law, right.law),
        (left.danger, right.danger),
        (left.sanctity, right.sanctity),
        (left.ley_axis_rad, right.ley_axis_rad),
        (left.contact, right.contact),
        (left.bazaar_industrial, right.bazaar_industrial),
        (left.bazaar_food, right.bazaar_food),
    )
    return all(_field_eq(a, b) for a, b in pairs)


@dataclass(frozen=True, eq=False)
class CityGround:
    """Pre-sampled physical, ecological, civic and approach context for one city.

    Exposes Tell-Don't-Ask queries so downstream urban modules never chain through sub-grids.
    """

    settlement_id: UUID
    terrain: CityTerrain
    environment: CityEnvironment
    civic: CityCivicFields
    approaches: tuple[CityApproach, ...] = ()
    water_polygons: tuple[Geometry, ...] = ()
    neighbor_exclusions: tuple[Geometry, ...] = ()
    selection_bounds: Bounds = (0.0, 0.0, 0.0, 0.0)
    encounters: tuple[SiteEncounter, ...] = ()
    hard_exclusions: tuple[Geometry, ...] = ()
    preserved_groves: tuple[Geometry, ...] = ()
    spring_points: tuple[XY, ...] = ()
    cascade_points: tuple[XY, ...] = ()
    meltwater_points: tuple[XY, ...] = ()
    wonders: tuple[CityWonder, ...] = ()

    @override
    def __hash__(self) -> int:
        msg = "unhashable type: 'CityGround'"
        raise TypeError(msg)

    @override
    def __eq__(self, other: object) -> bool:
        if not isinstance(other, CityGround):
            return NotImplemented
        scalar_left = (
            self.settlement_id,
            self.approaches,
            self.water_polygons,
            self.neighbor_exclusions,
            self.selection_bounds,
            self.encounters,
            self.hard_exclusions,
            self.preserved_groves,
            self.spring_points,
            self.cascade_points,
            self.meltwater_points,
            self.wonders,
        )
        scalar_right = (
            other.settlement_id,
            other.approaches,
            other.water_polygons,
            other.neighbor_exclusions,
            other.selection_bounds,
            other.encounters,
            other.hard_exclusions,
            other.preserved_groves,
            other.spring_points,
            other.cascade_points,
            other.meltwater_points,
            other.wonders,
        )
        return (
            scalar_left == scalar_right
            and _terrain_eq(self.terrain, other.terrain)
            and _env_eq(self.environment, other.environment)
            and _civic_eq(self.civic, other.civic)
        )

    @property
    def grid(self) -> Grid:
        return self.terrain.grid

    @property
    def step_m(self) -> float:
        return self.terrain.step_m

    @property
    def wind_xy(self) -> XY:
        return self.environment.wind_xy

    def glacier_regime(self) -> GlacierRegime:
        """Return the active glacier settlement regime for this city."""
        return self.terrain.glacier_regime

    def sample_height(self, xy: XY) -> float:
        return self.terrain.sample_height(xy)

    def sample_slope(self, xy: XY) -> float:
        return self.terrain.sample_slope(xy)

    def is_dry(self, xy: XY) -> bool:
        return self.terrain.is_dry(xy)

    def water_distance(self, xy: XY) -> float:
        return self.terrain.water_distance(xy)

    def ocean_distance(self, xy: XY) -> float:
        return self.terrain.ocean_distance(xy)

    def river_distance(self, xy: XY) -> float:
        return self.terrain.river_distance(xy)

    def navigable_water_distance(self, xy: XY) -> float:
        return self.terrain.navigable_water_distance(xy)

    def sample_prominence(self, xy: XY) -> float:
        return self.terrain.sample_prominence(xy)

    def sample_mill_head(self, xy: XY) -> float:
        return self.terrain.sample_mill_head(xy)

    def sample_ice_thickness(self, xy: XY) -> float:
        return self.terrain.sample_ice_thickness(xy)

    def sample_storm_exposure(self, xy: XY) -> float:
        return self.terrain.sample_storm_exposure(xy)

    def sample_fertility(self, xy: XY) -> float:
        return self.environment.sample_fertility(xy)

    def sample_wetness(self, xy: XY) -> float:
        return self.environment.sample_wetness(xy)

    def sample_woodland(self, xy: XY) -> float:
        return self.environment.sample_woodland(xy)

    def sample_hazard(self, xy: XY) -> float:
        return self.environment.sample_hazard(xy)

    def sample_aridity(self, xy: XY) -> float:
        return self.environment.sample_aridity(xy)

    def sample_temp_c(self, xy: XY) -> float:
        return self.environment.sample_temp_c(xy)

    def sample_fungal(self, xy: XY) -> float:
        return self.environment.sample_fungal(xy)

    def road_distance(self, xy: XY) -> float:
        return self.civic.road_distance(xy)

    def flow_at(self, xy: XY) -> float:
        return self.civic.flow_at(xy)

    def law_at(self, xy: XY) -> float:
        return self.civic.law_at(xy)

    def sanctity_at(self, xy: XY) -> float:
        return self.civic.sanctity_at(xy)

    def danger_at(self, xy: XY) -> float:
        return self.civic.danger_at(xy)

    def craft_strength(self, craft: Craft, xy: XY) -> float:
        return self.civic.craft_strength(craft, xy)

    def craft_strengths_at(self, xy: XY) -> tuple[tuple[Craft, float], ...]:
        return self.civic.craft_strengths_at(xy)

    def ley_axis_at(self, xy: XY) -> float | None:
        return self.civic.ley_axis_at(xy)

    def pressure_flux_at(self, xy: XY) -> XY:
        return self.civic.pressure_flux_at(xy)

    def encounters_in(self, category: str) -> tuple[SiteEncounter, ...]:
        """Return all site encounters belonging to `category`."""
        return tuple(item for item in self.encounters if item.category == category)

    def encounter_causes(self) -> tuple[str, ...]:
        """Return unique ordered non-empty cause labels across all site encounters."""
        seen: dict[str, None] = {}
        for item in self.encounters:
            if item.cause_label:
                seen[item.cause_label] = None
        return tuple(seen)

    def has_wall_anchor_encounter(self) -> bool:
        """True when at least one site encounter anchors city walls naturally."""
        return any(item.anchors_walls for item in self.encounters)

    def wind_alignment(self, origin: XY, point: XY) -> float:
        return self.environment.wind_alignment(origin, point)

    def with_heights(self, height: Field) -> CityGround:
        """Return a copy with updated feathered-graded terrain elevations."""
        return replace(self, terrain=self.terrain.with_heights(height))

    def with_carved_water(self, in_carved: Mask, carved_distance_m: Field) -> CityGround:
        """Return a copy incorporating newly carved navigable canal/harbor basins."""
        return replace(self, terrain=self.terrain.with_carved_water(in_carved, carved_distance_m))

    def site_ground(self, point: XY, core: XY | None = None) -> SiteGround:
        """Assemble unified M1-M4 terrain, hydrology, earth, magic and civilization ground at `point`."""
        ref_core: XY = (
            core
            if core is not None
            else (
                0.5 * (float(self.grid.x.item(0)) + float(self.grid.x.item(-1))),
                0.5 * (float(self.grid.y.item(0)) + float(self.grid.y.item(-1))),
            )
        )
        road_dist = self.road_distance(point)
        road_pull = 1.0 / (1.0 + max(0.0, road_dist) / APPROACH_DECAY_M)
        raw_flow = max(0.0, self.flow_at(point))
        flow_norm = raw_flow / (raw_flow + FLOW_HALF_SATURATION)
        arrivals = unit(max(road_pull, 0.75 * flow_norm))

        point_geom = Point(point[0], point[1])
        encounter_hazard = max(
            (
                item.intensity
                for item in self.encounters
                if item.is_hard_exclusion and item.geometry.covers(point_geom)
            ),
            default=0.0,
        )
        danger = unit(self.danger_at(point))
        hazard = unit(max(self.environment.sample_hazard(point), danger, encounter_hazard))
        dry_bonus = 0.0 if self.is_dry(point) else 0.5
        wetness = unit(max(self.environment.sample_wetness(point), dry_bonus))

        ocean_d = max(0.0, self.ocean_distance(point))
        storm = unit(self.sample_storm_exposure(point))
        sea = unit(exp(-ocean_d / SEA_REACH_DECAY_M) * (1.0 - 0.35 * storm))

        river_d = max(0.0, self.river_distance(point))
        river_reach = exp(-river_d / RIVER_REACH_DECAY_M)
        river = (
            unit((0.45 + 0.55 * self.terrain.sample_river_power(point)) * river_reach)
            if self.terrain.river_power is not None
            else unit(river_reach)
        )

        spring = (
            unit(
                max(
                    exp(-hypot(point[0] - sx, point[1] - sy) / SPRING_REACH_DECAY_M)
                    for sx, sy in self.spring_points
                )
            )
            if self.spring_points
            else 0.0
        )
        cascade_head = (
            max(
                exp(-hypot(point[0] - cx, point[1] - cy) / CASCADE_REACH_DECAY_M)
                for cx, cy in self.cascade_points
            )
            if self.cascade_points
            else 0.0
        )
        mill_head = unit(max(self.sample_mill_head(point), 0.85 * cascade_head))

        sanctity = unit(self.sanctity_at(point))
        craft_pairs = self.craft_strengths_at(point)
        magic = MagicTrace.from_pairs((*craft_pairs, (Craft.HALLOWED, sanctity)))

        return SiteGround(
            prominence=max(-1.0, min(1.0, self.sample_prominence(point))),
            slope=max(0.0, self.sample_slope(point)),
            scarp=unit(self.terrain.sample_scarp(point)),
            wind_alignment=self.wind_alignment(ref_core, point),
            sea=sea,
            river=river,
            mill_head=mill_head,
            downstream=max(-1.0, min(1.0, self.terrain.sample_downstream(point))),
            spring=spring,
            wetness=wetness,
            fertility=unit(self.environment.sample_fertility(point)),
            woodland=unit(self.environment.sample_woodland(point)),
            fungal=unit(self.sample_fungal(point)),
            stone=unit(self.environment.sample_stone(point)),
            clay=unit(self.environment.sample_clay(point)),
            metal=unit(self.environment.sample_metal(point)),
            aridity=unit(self.sample_aridity(point)),
            warmth_c=self.sample_temp_c(point),
            sanctity=sanctity,
            magic=magic,
            hazard=hazard,
            arrivals=arrivals,
            flow=unit(flow_norm),
            law=unit(self.law_at(point)),
            danger=danger,
            contact=unit(self.civic.contact_at(point)),
            bazaar_industrial=unit(self.civic.bazaar_industrial_at(point)),
            bazaar_food=unit(self.civic.bazaar_food_at(point)),
        )


@dataclass(frozen=True)
class CityBody:
    """Realized physical built footprint of one urban settlement."""

    settlement_id: UUID
    geometry: Geometry
    area_m2: float
    characteristic_radius_m: float
    dry_banks: tuple[Geometry, ...] = ()
    sheltered_water: tuple[Geometry, ...] = ()
    causes: tuple[str, ...] = ()

    def covers(self, point: XY) -> bool:
        """True when `point` lies inside or on the boundary of the city body."""
        return bool(self.geometry.covers(Point(point[0], point[1])))

    def perimeter_intersection(self, zone: Geometry) -> Geometry:
        """Return the portion of the city body's outer boundary intersecting `zone`."""
        return self.geometry.boundary.intersection(zone)

    def facts(self) -> Record:
        """Compact inspection record for a city body."""
        return {
            "settlementId": str(self.settlement_id),
            "areaM2": round(self.area_m2, 1),
            "perimeterM": round(self.geometry.length, 1),
            "characteristicRadiusM": round(self.characteristic_radius_m, 1),
            "dryBankCount": len(self.dry_banks),
            "shelteredWaterCount": len(self.sheltered_water),
            "causes": list(self.causes[:6]),
        }


@dataclass(frozen=True)
class DistrictProgram:
    """Planned ward identity, anchor point, character and composed demand before partitioning."""

    id: UUID
    settlement_id: UUID
    name: str
    center: XY
    role: EconomicRole
    social: SocialCharacter
    traits: tuple[DistrictTrait, ...] = ()
    demand: Demand = Demand()
    causes: tuple[str, ...] = ()

    def facts(self) -> Record:
        """Compact inspection record for a planned district."""
        return {
            "id": str(self.id),
            "settlementId": str(self.settlement_id),
            "name": self.name,
            "center": [round(self.center[0], 1), round(self.center[1], 1)],
            "role": self.role.value,
            "social": self.social.value,
            "traits": [item.value for item in self.traits],
            "demand": self.demand.facts(),
            "causes": list(self.causes[:6]),
        }


@dataclass(frozen=True)
class CityDestination:
    """Planned major work, park or district hotspot destination anchored inside a city."""

    id: UUID
    settlement_id: UUID
    district_id: UUID | None
    name: str
    kind: DestinationKind
    label: str
    point: XY
    area_m2: float
    influence_m: float
    footprint: CompoundFootprint | None = None
    completion: CompletionState = CompletionState.STANDING
    monument_kind: MonumentKind | None = None
    monument_shape: MonumentShape | None = None
    causes: tuple[str, ...] = ()

    def facts(self) -> Record:
        """Compact inspection record for a city destination."""
        return {
            "id": str(self.id),
            "settlementId": str(self.settlement_id),
            "districtId": str(self.district_id) if self.district_id is not None else None,
            "name": self.name,
            "kind": self.kind.value,
            "label": self.label,
            "point": [round(self.point[0], 1), round(self.point[1], 1)],
            "areaM2": round(self.area_m2, 1),
            "influenceM": round(self.influence_m, 1),
            "footprint": self.footprint.value if self.footprint is not None else None,
            "monumentKind": self.monument_kind.value if self.monument_kind is not None else None,
            "monumentShape": self.monument_shape.value if self.monument_shape is not None else None,
            "completion": self.completion.value,
            "causes": list(self.causes[:6]),
        }


@dataclass(frozen=True)
class CityProgram:
    """Complete pre-layout urban program across all urban settlements in a map."""

    bodies: tuple[CityBody, ...] = ()
    charters: tuple[CityCharter, ...] = ()
    districts: tuple[DistrictProgram, ...] = ()
    destinations: tuple[CityDestination, ...] = ()

    def body_of(self, settlement_id: UUID) -> CityBody | None:
        return next((item for item in self.bodies if item.settlement_id == settlement_id), None)

    def charter_of(self, settlement_id: UUID) -> CityCharter | None:
        return next((item for item in self.charters if item.settlement_id == settlement_id), None)

    def districts_of(self, settlement_id: UUID) -> tuple[DistrictProgram, ...]:
        return tuple(item for item in self.districts if item.settlement_id == settlement_id)

    def destinations_of(self, settlement_id: UUID) -> tuple[CityDestination, ...]:
        return tuple(item for item in self.destinations if item.settlement_id == settlement_id)

    def has_content(self) -> bool:
        """True when this program carries any bodies, districts or destinations."""
        return bool(self.bodies or self.districts or self.destinations)

    def summary_of(self, settlement_id: UUID) -> Record:
        """Inspectable summary of one settlement's urban program."""
        body = self.body_of(settlement_id)
        charter = self.charter_of(settlement_id)
        return {
            "settlementId": str(settlement_id),
            "areaM2": round(body.area_m2, 1) if body is not None else 0.0,
            "civicOrder": charter.civic_order.value if charter is not None else None,
            "districtCount": len(self.districts_of(settlement_id)),
            "destinationCount": len(self.destinations_of(settlement_id)),
        }


class WorkKind(StrEnum):
    """Physical urban infrastructure or civic reservation emitted during city layout."""

    PRINCIPAL_WAY = "principal-way"
    BRIDGE = "bridge"
    WALL = "wall"
    GATE = "gate"
    PARK = "park"
    CANAL = "canal"
    RESERVATION = "reservation"
    MONUMENT = "monument"


@dataclass(frozen=True)
class CityWork:
    """One realized thoroughfare, bridge, wall, gate, park or monument reservation."""

    id: UUID
    settlement_id: UUID
    kind: WorkKind
    name: str
    geometry: Geometry
    width_m: float = 0.0
    strength: float = 0.0
    destination_id: UUID | None = None
    causes: tuple[str, ...] = ()

    def facts(self) -> Record:
        """Compact inspection record for a civic work."""
        return {
            "id": str(self.id),
            "settlementId": str(self.settlement_id),
            "kind": self.kind.value,
            "name": self.name,
            "widthM": round(self.width_m, 2),
            "strength": round(self.strength, 3),
            "destinationId": str(self.destination_id) if self.destination_id is not None else None,
            "causes": list(self.causes[:6]),
        }


@dataclass(frozen=True)
class ReservePlan:
    """Reserved civic compounds and parks together with the combined avoidance footprint."""

    works: tuple[CityWork, ...]
    avoid_geometry: Geometry


@dataclass(frozen=True)
class WaysResult:
    """Principal thoroughfares, bridges and resolved interior road junctions."""

    works: tuple[CityWork, ...]
    junctions: tuple[XY, ...]


@dataclass(frozen=True)
class WallsResult:
    """Defensive city walls, gates and the sheltered enclosures they protect."""

    works: tuple[CityWork, ...]
    sheltered: tuple[Geometry, ...]


@dataclass(frozen=True)
class District:
    """One realized polygonal city ward with its geometry, character and composed demand."""

    id: UUID
    settlement_id: UUID
    name: str
    geometry: Geometry
    center: XY
    role: EconomicRole
    social: SocialCharacter
    traits: tuple[DistrictTrait, ...] = ()
    demand: Demand = Demand()
    area_m2: float = 0.0
    population: int = 0
    causes: tuple[str, ...] = ()

    def facts(self) -> Record:
        """Compact inspection record for a realized city district."""
        return {
            "id": str(self.id),
            "settlementId": str(self.settlement_id),
            "name": self.name,
            "center": [round(self.center[0], 1), round(self.center[1], 1)],
            "role": self.role.value,
            "social": self.social.value,
            "traits": [item.value for item in self.traits],
            "areaM2": round(self.area_m2, 1),
            "population": self.population,
            "demand": self.demand.facts(),
            "causes": list(self.causes[:6]),
        }


@dataclass(frozen=True)
class CityTract:
    """One intra-district land-use tract carrying site-modulated demand and published use labels."""

    id: UUID
    settlement_id: UUID
    district_id: UUID
    geometry: Geometry
    demand: Demand
    ground_use: str
    secondary_use: str | None = None
    area_m2: float = 0.0
    population: int = 0
    sheltered: bool = False

    def facts(self) -> Record:
        """Compact inspection record for a city tract."""
        return {
            "id": str(self.id),
            "settlementId": str(self.settlement_id),
            "districtId": str(self.district_id),
            "groundUse": self.ground_use,
            "secondaryUse": self.secondary_use,
            "areaM2": round(self.area_m2, 1),
            "population": self.population,
            "sheltered": self.sheltered,
            "demand": self.demand.facts(),
        }


def _geometry_primarily_within(
    geom: Geometry,
    shape: Geometry,
    *,
    area_share: float = 0.55,
) -> bool:
    """True when `geom` lies primarily within `shape` by enclosed area."""
    if geom.is_empty or not geom.intersects(shape):
        return False
    total_area = max(float(geom.area), 1.0)
    shared_area = float(geom.intersection(shape).area)
    return shared_area / total_area >= area_share


@dataclass(frozen=True)
class CityLayout:
    """Realized urban layout across all urban settlements: bodies, districts, tracts and works."""

    bodies: tuple[CityBody, ...] = ()
    districts: tuple[District, ...] = ()
    tracts: tuple[CityTract, ...] = ()
    works: tuple[CityWork, ...] = ()

    def has_content(self) -> bool:
        """True when this layout carries any bodies, districts, tracts or works."""
        return bool(self.bodies or self.districts or self.tracts or self.works)

    def works_of_kind(self, kind: WorkKind) -> tuple[CityWork, ...]:
        """Return all works matching `kind` across every settlement."""
        return tuple(item for item in self.works if item.kind is kind)

    def body_of(self, settlement_id: UUID) -> CityBody | None:
        return next((item for item in self.bodies if item.settlement_id == settlement_id), None)

    def districts_of(self, settlement_id: UUID) -> tuple[District, ...]:
        return tuple(item for item in self.districts if item.settlement_id == settlement_id)

    def tracts_of(self, settlement_id: UUID) -> tuple[CityTract, ...]:
        return tuple(item for item in self.tracts if item.settlement_id == settlement_id)

    def works_of(self, settlement_id: UUID, kind: WorkKind | None = None) -> tuple[CityWork, ...]:
        return tuple(
            item
            for item in self.works
            if item.settlement_id == settlement_id and (kind is None or item.kind is kind)
        )

    def parks_enclosed_by(self, shape: Geometry) -> tuple[Geometry, ...]:
        """Return whole park geometries that sit primarily within or wrapped by `shape`."""
        return tuple(
            work.geometry
            for work in self.works
            if work.kind is WorkKind.PARK
            and _geometry_primarily_within(work.geometry, shape, area_share=0.85)
        )

    def summary_of(self, settlement_id: UUID) -> Record:
        """Inspectable summary of one settlement's realized city layout."""
        body = self.body_of(settlement_id)
        return {
            "settlementId": str(settlement_id),
            "areaM2": round(body.area_m2, 1) if body is not None else 0.0,
            "districtCount": len(self.districts_of(settlement_id)),
            "tractCount": len(self.tracts_of(settlement_id)),
            "workCount": len(self.works_of(settlement_id)),
        }
