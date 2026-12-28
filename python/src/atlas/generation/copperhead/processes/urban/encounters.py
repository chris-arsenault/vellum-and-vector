"""Strict pre-city Copperhead encounter detection and glacier settlement regime resolution."""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass, replace
from math import atan2, hypot, isfinite, sqrt
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import Point, Polygon

from atlas.generation.copperhead.arrays import XY, Field, Mask, key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.urban.encounters import (
    GlacierRegime,
    cascade_profile,
    climate_ocean_profile,
    ecosystem_profile,
    glacier_profile,
    landform_profile,
    magic_profile,
    resource_profile,
    spring_profile,
    valley_profile,
    wildlife_profile,
)
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import Grid, gradient
from atlas.generation.copperhead.processes.coherence import Summits
from atlas.generation.copperhead.products.biogeography import Biogeography
from atlas.generation.copperhead.products.climate import Moisture, Ocean, Thermal
from atlas.generation.copperhead.products.cultures.people import Cultures, People
from atlas.generation.copperhead.products.cultures.traits import HouseWalls, Refuge
from atlas.generation.copperhead.products.ecosystems import Ecosystems
from atlas.generation.copperhead.products.ice import Ice
from atlas.generation.copperhead.products.landforms import Landforms
from atlas.generation.copperhead.products.magic import (
    Aurora,
    FireLayer,
    GreenwoodLayer,
    Pressure,
    SaltLayer,
    Sanctuaries,
    VeilLayer,
)
from atlas.generation.copperhead.products.realms import Realms
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.products.urban import (
    CityEnvironment,
    CityTerrain,
    SiteEncounter,
)
from atlas.generation.copperhead.products.water import Water
from atlas.generation.copperhead.spatial import Geometry, area, polygons, union
from atlas.generation.copperhead.subjects import Subject

MIN_ICE_THICKNESS_M = 0.5
ON_ICE_STABLE_THICKNESS_M = 2.0
ON_ICE_CENTER_THICKNESS_M = 5.0
ON_ICE_MAX_CREVASSE_SLOPE = 0.35
SUBGLACIAL_MIN_ICE_M = 2.0
SUBGLACIAL_THICK_ICE_M = 15.0
SUBGLACIAL_FIRE_THRESHOLD = 0.25
SUBGLACIAL_SANCTITY_THRESHOLD = 0.45
SUBGLACIAL_TIE_SPLIT = 0.50
GLACIER_INTENSITY_SCALE_M = 50.0
GLACIER_INTENSITY_FLOOR = 0.25
COLD_AFFINITY_MAX_C = 0.0
SUBTERRANEAN_MINING_SHARE = 0.25

CASCADE_POOL_MULT = 1.5
CASCADE_FRONTAGE_SHARE = 0.5
CASCADE_DROP_NORM_M = 30.0
CASCADE_INTENSITY_FLOOR = 0.30

OASIS_ARIDITY_THRESHOLD = 0.45
OASIS_RADIUS_MAX_SHARE = 0.18
OASIS_RADIUS_MIN_CELLS = 1.5
OASIS_DISCHARGE_SCALE_M = 12.0
SPRING_DISCHARGE_NORM = 5.0
SPRING_INTENSITY_FLOOR = 0.40

VALLEY_DISCHARGE_NORM = 100.0
VALLEY_INTENSITY_FLOOR = 0.35
SALINE_LAKE_INTENSITY = 0.80

LANDFORM_RELIEF_NORM_M = 800.0
LANDFORM_INTENSITY_FLOOR = 0.30
SUMMIT_PROMINENCE_NORM_M = 300.0
SUMMIT_INTENSITY_FLOOR = 0.35
SUMMIT_RADIUS_SHARE = 0.05

FIRE_HOT_THRESHOLD = 0.30
FIRE_VENT_WIDTH_SHARE = 0.50
VEIL_TEAR_THRESHOLD = 0.30
VEIL_EYE_MIN_CELLS = 1.5
VEIL_EYE_RADIUS_SHARE = 0.08
GREENWOOD_VITALITY_THRESHOLD = 0.65
SALT_DEPOSIT_THRESHOLD = 0.55
HALLOWED_SANCTITY_THRESHOLD = 0.45
AURORA_CRYSTAL_THRESHOLD = 0.40
AURORA_LEY_THRESHOLD = 0.30
PRESSURE_FLUX_THRESHOLD = 0.30
PRESSURE_LOCUS_EXCLUDE_STRENGTH = 0.70
PRESSURE_LOCUS_WIDTH_SHARE = 0.50
PRESSURE_LOCUS_MIN_CELLS = 1.5
MIN_VECTOR_NORM = 1e-9

RESOURCE_INTENSITY_FLOOR = 0.30
ECOSYSTEM_GREAT_INTENSITY = 0.85
ECOSYSTEM_NORMAL_INTENSITY = 0.55
FUNGAL_GROVE_THRESHOLD = 0.72
ANCIENT_STAND_YEARS = 400.0
ANCIENT_STAND_NORM_YEARS = 800.0
ANCIENT_WOODLAND_THRESHOLD = 0.50
STRANGE_MASK_THRESHOLD = 0.50
STRANGE_RADIUS_CELLS = 2.0
STRANGE_RADIUS_SHARE = 0.08
STRANGE_INTENSITY_FLOOR = 0.70

WILDLIFE_DEFAULT_INTENSITY = 0.50
WILDLIFE_SILENCE_INTENSITY = 0.75
WILDLIFE_CORE_MIN_CELLS = 1.5

STORM_EXPOSURE_THRESHOLD = 0.55
UPWELLING_THRESHOLD = 0.45
NEAR_COAST_RADIUS_MULT = 2.0
NEAR_COAST_MIN_M = 2_000.0
HEAVY_FOG_THRESHOLD = 0.55
MONSOON_CONTRAST_THRESHOLD = 0.70
EXTREME_WINTER_RANGE_C = 32.0
EXTREME_WINTER_NORM_C = 50.0
WARM_PLUME_THRESHOLD_C = 2.0
WARM_PLUME_NORM_C = 8.0

MAX_EXCLUSION_DRY_SHARE = 0.85
SAFE_CORE_RADIUS_SHARE = 0.65
SAFE_CORE_MIN_CELLS = 3.0
MIN_REMAINING_DRY_SHARE = 0.15
PEAK_COLUMNS = 4
MIN_UNIT = 0.0
MAX_UNIT = 1.0


@dataclass(frozen=True)
class WindowFrame:
    """Spatial frame of one city ground window."""

    settlement: Subject[Settlement]
    center: XY
    char_radius_m: float
    grid: Grid
    grid_box: Polygon


@dataclass(frozen=True)
class WindowSurfaces:
    """Pre-sampled terrain, environment and magic surfaces across a city window."""

    terrain: CityTerrain
    environment: CityEnvironment
    sanctity: Field
    craft_fields: tuple[tuple[Craft, Field], ...]

    def craft_field(self, craft: Craft) -> Field | None:
        """Return the sampled city grid for `craft`, or None when absent."""
        return next((arr for item, arr in self.craft_fields if item is craft), None)


@dataclass(frozen=True)
class EncounterOutcome:
    """Aggregated site encounters, exclusions, groves, water portals and updated terrain."""

    terrain: CityTerrain
    encounters: tuple[SiteEncounter, ...] = ()
    hard_exclusions: tuple[Geometry, ...] = ()
    preserved_groves: tuple[Geometry, ...] = ()
    spring_points: tuple[XY, ...] = ()
    cascade_points: tuple[XY, ...] = ()
    meltwater_points: tuple[XY, ...] = ()
    ley_axis_rad: Field | None = None
    pressure_flux_xy: tuple[Field, Field] | None = None


@dataclass(frozen=True)
class _GlacierOutcome:
    regime: GlacierRegime
    ice_thickness_m: Field | None
    dry_mask: Mask
    terminus_exclusions: tuple[Geometry, ...]
    crevasse_exclusions: tuple[Geometry, ...]
    meltwater_points: tuple[XY, ...]
    encounters: tuple[SiteEncounter, ...]


@dataclass(frozen=True)
class _HydroTerrainOutcome:
    encounters: tuple[SiteEncounter, ...]
    hard_exclusions: tuple[Geometry, ...]
    preserved_groves: tuple[Geometry, ...]
    spring_points: tuple[XY, ...]
    cascade_points: tuple[XY, ...]


@dataclass(frozen=True)
class _LivingClimateOutcome:
    encounters: tuple[SiteEncounter, ...]
    hard_exclusions: tuple[Geometry, ...]
    preserved_groves: tuple[Geometry, ...]
    storm_exposure: Field | None


@dataclass(frozen=True)
class _MagicOutcome:
    encounters: tuple[SiteEncounter, ...]
    hard_exclusions: tuple[Geometry, ...]
    preserved_groves: tuple[Geometry, ...]
    ley_axis_rad: Field | None
    pressure_flux_xy: tuple[Field, Field] | None


@dataclass(frozen=True)
class _GlacierSignals:
    max_ice_m: float
    ice_at_center_m: float
    center_covered: bool
    has_meltwater: bool
    fire_strength: float
    sanctity_strength: float
    realm_glacier_adapted: bool
    cold_people_adapted: bool
    subterranean_people_adapted: bool

    def _is_glacier_adapted(self) -> bool:
        return self.realm_glacier_adapted or self.cold_people_adapted

    def _center_on_thick_ice(self) -> bool:
        return self.ice_at_center_m >= ON_ICE_CENTER_THICKNESS_M

    def _ice_touches_site(self) -> bool:
        return self.ice_at_center_m > MIN_ICE_THICKNESS_M or self.center_covered

    def _has_strong_subglacial_anchor(self) -> bool:
        if self.max_ice_m < ON_ICE_CENTER_THICKNESS_M:
            return False
        if self.fire_strength >= SUBGLACIAL_FIRE_THRESHOLD:
            return True
        return self.has_meltwater and (self._ice_touches_site() or self._is_glacier_adapted())

    def _has_soft_subglacial_pull(self) -> bool:
        if self.max_ice_m < SUBGLACIAL_THICK_ICE_M:
            return False
        site_ready = self._center_on_thick_ice() or self._is_glacier_adapted()
        cultural_pull = (
            self.subterranean_people_adapted
            or self.sanctity_strength >= SUBGLACIAL_SANCTITY_THRESHOLD
        )
        return site_ready and cultural_pull

    def resolve_regime(self, settlement_id: UUID) -> GlacierRegime:
        """Resolve `TERMINUS`, `ON_ICE` or `SUBGLACIAL` from physical, cultural and magic cues."""
        if self._has_strong_subglacial_anchor():
            return GlacierRegime.SUBGLACIAL
        subglacial_soft = self._has_soft_subglacial_pull()
        on_ice_eligible = self._is_glacier_adapted() or self._center_on_thick_ice()
        if subglacial_soft and on_ice_eligible:
            draw = Stream(key(settlement_id, "urban/glacier-regime")).unit()
            return GlacierRegime.SUBGLACIAL if draw < SUBGLACIAL_TIE_SPLIT else GlacierRegime.ON_ICE
        if subglacial_soft:
            return GlacierRegime.SUBGLACIAL
        if on_ice_eligible:
            return GlacierRegime.ON_ICE
        return GlacierRegime.TERMINUS


def _cell_index(grid: Grid, xy: XY) -> tuple[int, int]:
    """Nearest `(row, col)` cell coordinates on `grid` for `xy`."""
    x0 = float(grid.x.item(0))
    y0 = float(grid.y.item(0))
    col = min(max(round((xy[0] - x0) / grid.step), 0), len(grid.x) - 1)
    row = min(max(round((xy[1] - y0) / grid.step), 0), len(grid.y) - 1)
    return row, col


def _sample_nearest(grid: Grid, field: Field, xy: XY) -> float:
    row, col = _cell_index(grid, xy)
    return float(field.item(row, col))


def _rasterize_polys(grid: Grid, geoms: Sequence[Geometry]) -> Mask:
    """Boolean mask of grid cells inside any non-empty polygon in `geoms`."""
    shape = (len(grid.y), len(grid.x))
    areal = [g for g in geoms if not g.is_empty and g.area > 0.0]
    if not areal:
        return np.zeros(shape, dtype=bool)
    merged = union(areal)
    geo.prepare(merged)
    x, y = grid.points()
    return np.asarray(geo.contains_xy(merged, x, y), dtype=bool)


def _contour_polygons(
    grid: Grid,
    field: Field,
    threshold: float,
    grid_box: Polygon,
) -> tuple[Geometry, ...]:
    """Extract non-empty valid polygons where `field >= threshold`, clipped to `grid_box`."""
    active = field >= threshold
    if not bool(np.any(active)):
        return ()
    raw = grid.above(field, threshold)
    if not raw.is_empty:
        clipped = area(raw.intersection(grid_box))
        polys = polygons(clipped)
        if polys:
            return tuple(polys)
    if bool(np.all(active)):
        return (grid_box,)
    x, y = grid.points()
    xs = x[active]
    ys = y[active]
    pts = [Point(xs.item(i), ys.item(i)).buffer(0.75 * grid.step) for i in range(xs.size)]
    merged = area(union(pts).intersection(grid_box))
    return tuple(polygons(merged))


def _people_index(cultures: Cultures | None) -> dict[UUID, People]:
    if cultures is None:
        return {}
    by_id: dict[UUID, People] = {placed.id: placed.people for placed in cultures.roster}
    for subj in cultures.origins.resolved:
        by_id.setdefault(subj.domain.id, subj.domain.people)
    return by_id


def _is_subterranean_adapted(people: People) -> bool:
    """True when a people shows fire-craft, hill-refuge, mining or cold stone-vault affinity."""
    if Craft.FIRE in people.active_crafts:
        return True
    if people.war.refuge is Refuge.HILLS:
        return True
    if people.livelihood.share("mining") >= SUBTERRANEAN_MINING_SHARE:
        return True
    return (
        people.built.walls is HouseWalls.STONE and people.affinity.warmth_c <= COLD_AFFINITY_MAX_C
    )


def _glacier_culture_flags(
    settlement: Settlement,
    realms: Realms | None,
    cultures: Cultures | None,
) -> tuple[bool, bool, bool]:
    """Derive `(realm_glacier_adapted, cold_people_adapted, subterranean_people_adapted)`."""
    realm = realms.realm_of(settlement.id) if realms is not None else None
    realm_adapted = bool(realm is not None and realm.glacier_adapted)

    raw_shares = (
        realms.local_cultures_of(settlement.id) if realms is not None else ()
    ) or settlement.culture_shares
    by_people = _people_index(cultures)
    peoples = [
        (by_people[pid], share) for pid, share in raw_shares if pid in by_people and share > 0.0
    ]
    if not peoples:
        return realm_adapted, False, False

    total_share = sum(share for _, share in peoples)
    avg_warmth = sum(p.affinity.warmth_c * share for p, share in peoples) / max(
        total_share, MIN_VECTOR_NORM
    )
    cold_adapted = avg_warmth <= COLD_AFFINITY_MAX_C
    subterranean = any(_is_subterranean_adapted(p) for p, _ in peoples)
    return realm_adapted, cold_adapted, subterranean


def _glacier_dry_mask(
    frame: WindowFrame,
    surfaces: WindowSurfaces,
    regime: GlacierRegime,
    ice_data: tuple[Field, Mask],
    meltwater_points: tuple[XY, ...],
) -> tuple[Mask, tuple[Geometry, ...]]:
    """Update `dry_mask` for `regime` and return any `ON_ICE` crevasse exclusion polygons."""
    ice_thickness_m, ice_mask = ice_data
    terrain = surfaces.terrain
    base_dry = np.array(terrain.dry_mask, dtype=bool, copy=True)
    on_land = terrain.ocean_distance_m > 0.0

    if regime is GlacierRegime.TERMINUS:
        return np.asarray(base_dry & (~ice_mask), dtype=bool), ()

    if regime is GlacierRegime.ON_ICE:
        ice_top = terrain.height + ice_thickness_m
        gy, gx = gradient(ice_top)
        ice_slope = np.hypot(gx / frame.grid.step, gy / frame.grid.step)
        crevasse = np.asarray(ice_mask & (ice_slope > ON_ICE_MAX_CREVASSE_SLOPE), dtype=bool)
        stable_ice = np.asarray(
            (ice_thickness_m >= ON_ICE_STABLE_THICKNESS_M) & (~crevasse) & on_land,
            dtype=bool,
        )
        updated = np.asarray((base_dry & (~crevasse)) | stable_ice, dtype=bool)
        crevasse_polys = (
            _contour_polygons(
                frame.grid,
                np.where(ice_mask, ice_slope, 0.0),
                ON_ICE_MAX_CREVASSE_SLOPE,
                frame.grid_box,
            )
            if bool(np.any(crevasse))
            else ()
        )
        return updated, crevasse_polys

    if regime is GlacierRegime.SUBGLACIAL:
        cavity_candidates = np.asarray(
            ((ice_thickness_m >= SUBGLACIAL_MIN_ICE_M) | ice_mask) & on_land,
            dtype=bool,
        )
        labels = np.zeros(cavity_candidates.shape, dtype=np.int64)
        ndi.label(cavity_candidates, output=labels)
        anchor_labels: set[int] = set()
        for pt in (frame.center, *meltwater_points):
            r, c = _cell_index(frame.grid, pt)
            lbl = int(labels.item(r, c))
            if lbl > 0:
                anchor_labels.add(lbl)
        fire_field = surfaces.craft_field(Craft.FIRE)
        if fire_field is not None:
            hot_labels = labels[(fire_field >= SUBGLACIAL_FIRE_THRESHOLD) & (labels > 0)]
            unique_hot = np.unique(hot_labels)
            anchor_labels.update(unique_hot.item(i) for i in range(unique_hot.size))
        cavity_mask = np.isin(labels, sorted(anchor_labels)) if anchor_labels else cavity_candidates
        return np.asarray(base_dry | cavity_mask, dtype=bool), ()

    return base_dry, ()


@dataclass(frozen=True)
class GlacierSurvey:
    """Glacier ice sheet, realm adaptation and cultural context for glacier regime selection."""

    ice: Ice | None = None
    realms: Realms | None = None
    cultures: Cultures | None = None

    def detect(self, frame: WindowFrame, surfaces: WindowSurfaces) -> _GlacierOutcome:
        """Sample glacier cover, resolve settlement regime and emit strict glacier encounters."""
        terrain = surfaces.terrain
        base_dry = np.array(terrain.dry_mask, dtype=bool, copy=True)
        if self.ice is None:
            return _GlacierOutcome(GlacierRegime.NONE, None, base_dry, (), (), (), ())

        x, y = frame.grid.points()
        ice_thickness_m: Field = np.asarray(np.maximum(0.0, self.ice.cover(x, y)), dtype=np.float64)
        has_ice_cover = bool(np.any(ice_thickness_m > MIN_ICE_THICKNESS_M))
        glacier_subjects = [
            gl
            for gl in self.ice.glaciers.resolved
            if not gl.geometry.is_empty and gl.geometry.intersects(frame.grid_box)
        ]
        meltwater_points = tuple(
            (float(mw.point[0]), float(mw.point[1]))
            for mw in self.ice.meltwater
            if frame.grid_box.covers(Point(mw.point[0], mw.point[1]))
        )
        if not has_ice_cover and not glacier_subjects:
            return _GlacierOutcome(GlacierRegime.NONE, None, base_dry, (), (), meltwater_points, ())

        center_pt = Point(frame.center[0], frame.center[1])
        fire_field = surfaces.craft_field(Craft.FIRE)
        realm_adapted, cold_adapted, subterranean = _glacier_culture_flags(
            frame.settlement.domain, self.realms, self.cultures
        )
        signals = _GlacierSignals(
            max_ice_m=float(ice_thickness_m.max()),
            ice_at_center_m=_sample_nearest(frame.grid, ice_thickness_m, frame.center),
            center_covered=any(gl.geometry.covers(center_pt) for gl in glacier_subjects),
            has_meltwater=bool(meltwater_points),
            fire_strength=float(np.max(fire_field)) if fire_field is not None else 0.0,
            sanctity_strength=float(np.max(surfaces.sanctity)),
            realm_glacier_adapted=realm_adapted,
            cold_people_adapted=cold_adapted,
            subterranean_people_adapted=subterranean,
        )
        regime = signals.resolve_regime(frame.settlement.id)

        ice_mask = np.asarray(ice_thickness_m > MIN_ICE_THICKNESS_M, dtype=bool)
        if not has_ice_cover and glacier_subjects:
            ice_mask = _rasterize_polys(
                frame.grid, [gl.geometry.intersection(frame.grid_box) for gl in glacier_subjects]
            )

        updated_dry, crevasse_exclusions = _glacier_dry_mask(
            frame, surfaces, regime, (ice_thickness_m, ice_mask), meltwater_points
        )

        encounters: list[SiteEncounter] = []
        terminus_exclusions: list[Geometry] = []
        intensity = unit(
            max(GLACIER_INTENSITY_FLOOR, signals.max_ice_m / GLACIER_INTENSITY_SCALE_M)
        )
        for gl in glacier_subjects:
            profile = glacier_profile(gl.domain.key, regime)
            clipped = gl.geometry.intersection(frame.grid_box)
            if clipped.is_empty:
                continue
            encounters.append(SiteEncounter("glacier", gl.domain.key, clipped, intensity, profile))
            if regime is GlacierRegime.TERMINUS:
                terminus_exclusions.extend(polygons(area(clipped)))

        if has_ice_cover and not glacier_subjects:
            ice_polys = _contour_polygons(
                frame.grid, ice_thickness_m, MIN_ICE_THICKNESS_M, frame.grid_box
            )
            if ice_polys:
                profile = glacier_profile("glacier", regime)
                encounters.append(
                    SiteEncounter("glacier", "glacier", union(ice_polys), intensity, profile)
                )
                if regime is GlacierRegime.TERMINUS:
                    terminus_exclusions.extend(ice_polys)

        return _GlacierOutcome(
            regime=regime,
            ice_thickness_m=ice_thickness_m if has_ice_cover else None,
            dry_mask=updated_dry,
            terminus_exclusions=tuple(terminus_exclusions),
            crevasse_exclusions=crevasse_exclusions,
            meltwater_points=meltwater_points,
            encounters=tuple(encounters),
        )


def _detect_cascades(
    frame: WindowFrame,
    water: Water,
) -> tuple[list[SiteEncounter], list[Geometry], list[XY]]:
    """Detect waterfalls, cataracts and rapids with plunge-pool hard exclusions."""
    encounters: list[SiteEncounter] = []
    exclusions: list[Geometry] = []
    cascade_points: list[XY] = []
    for casc in water.cascades.resolved:
        if casc.geometry.is_empty or not casc.geometry.intersects(frame.grid_box):
            continue
        profile = cascade_profile(casc.domain.kind)
        centroid = casc.geometry.centroid
        pt: XY = (float(centroid.x), float(centroid.y))
        cascade_points.append(pt)
        pool_r = max(
            casc.domain.pool * CASCADE_POOL_MULT,
            casc.domain.frontage * CASCADE_FRONTAGE_SHARE,
            frame.grid.step,
        )
        pool_poly = area(Point(pt[0], pt[1]).buffer(pool_r).intersection(frame.grid_box))
        if profile.is_hard_exclusion and not pool_poly.is_empty:
            exclusions.extend(polygons(pool_poly))
            enc_geom: Geometry = pool_poly
        else:
            enc_geom = casc.geometry.intersection(frame.grid_box)
        intensity = unit(max(CASCADE_INTENSITY_FLOOR, casc.domain.drop_m / CASCADE_DROP_NORM_M))
        encounters.append(SiteEncounter("cascade", casc.domain.kind, enc_geom, intensity, profile))
    return encounters, exclusions, cascade_points


def _detect_springs(
    frame: WindowFrame,
    surfaces: WindowSurfaces,
    water: Water,
) -> tuple[list[SiteEncounter], list[Geometry], list[XY]]:
    """Detect resurgences and seeps, recording oasis groves in arid or greenwood settings."""
    encounters: list[SiteEncounter] = []
    groves: list[Geometry] = []
    spring_points: list[XY] = []
    for spring in water.springs.resolved:
        if spring.geometry.is_empty or not spring.geometry.intersects(frame.grid_box):
            continue
        profile = spring_profile(spring.domain.form, greenwood=spring.domain.greenwood)
        centroid = spring.geometry.centroid
        pt: XY = (float(centroid.x), float(centroid.y))
        spring_points.append(pt)
        local_aridity = surfaces.environment.sample_aridity(pt)
        oasis_r = max(
            frame.grid.step * OASIS_RADIUS_MIN_CELLS,
            min(
                OASIS_RADIUS_MAX_SHARE * frame.char_radius_m,
                OASIS_DISCHARGE_SCALE_M * sqrt(max(spring.domain.discharge, 0.0) + 1.0),
            ),
        )
        oasis_poly = area(Point(pt[0], pt[1]).buffer(oasis_r).intersection(frame.grid_box))
        if (
            local_aridity >= OASIS_ARIDITY_THRESHOLD or spring.domain.greenwood
        ) and not oasis_poly.is_empty:
            groves.extend(polygons(oasis_poly))
        intensity = unit(
            max(
                SPRING_INTENSITY_FLOOR,
                spring.domain.discharge / (spring.domain.discharge + SPRING_DISCHARGE_NORM),
            )
        )
        enc_geom: Geometry = oasis_poly if not oasis_poly.is_empty else Point(pt[0], pt[1])
        encounters.append(SiteEncounter("spring", spring.domain.form, enc_geom, intensity, profile))
    return encounters, groves, spring_points


def _detect_valleys_and_saline_lakes(frame: WindowFrame, water: Water) -> list[SiteEncounter]:
    """Detect river valley earthworks and saline lakes inside `grid_box`."""
    encounters: list[SiteEncounter] = []
    for river in water.rivers.resolved:
        work = river.domain.work
        if work is None or river.geometry.is_empty or not river.geometry.intersects(frame.grid_box):
            continue
        profile = valley_profile(work.valley)
        fp = work.floodplain
        if fp is not None and not fp.is_empty and fp.intersects(frame.grid_box):
            enc_geom: Geometry = area(fp.intersection(frame.grid_box))
        else:
            enc_geom = river.geometry.intersection(frame.grid_box)
        intensity = unit(
            max(
                VALLEY_INTENSITY_FLOOR,
                river.domain.discharge / (river.domain.discharge + VALLEY_DISCHARGE_NORM),
            )
        )
        encounters.append(SiteEncounter("valley", work.valley, enc_geom, intensity, profile))

    for lake in water.lakes.resolved:
        if (
            not lake.domain.saline
            or lake.geometry.is_empty
            or not lake.geometry.intersects(frame.grid_box)
        ):
            continue
        profile = climate_ocean_profile("saline-lake")
        clipped = area(lake.geometry.intersection(frame.grid_box))
        if not clipped.is_empty:
            encounters.append(
                SiteEncounter(
                    "climate-ocean", "saline-lake", clipped, SALINE_LAKE_INTENSITY, profile
                )
            )
    return encounters


def _detect_landforms_and_summits(
    frame: WindowFrame,
    landforms: Landforms | None,
    summits: Summits | None,
) -> list[SiteEncounter]:
    """Detect all intersecting landforms and high summits inside `grid_box`."""
    encounters: list[SiteEncounter] = []
    if landforms is not None:
        for feat in landforms.formations:
            if feat.geometry.is_empty or not feat.geometry.intersects(frame.grid_box):
                continue
            profile = landform_profile(str(feat.domain.group), feat.domain.kind)
            clipped = feat.geometry.intersection(frame.grid_box)
            intensity = unit(
                max(LANDFORM_INTENSITY_FLOOR, abs(feat.domain.relief) / LANDFORM_RELIEF_NORM_M)
            )
            encounters.append(
                SiteEncounter("landform", feat.domain.kind, clipped, intensity, profile)
            )

    if summits is not None and len(summits.peaks) and summits.peaks.shape[1] >= PEAK_COLUMNS:
        x0, y0, x1, y1 = frame.grid_box.bounds
        peaks = summits.peaks
        in_box = (
            (peaks[:, 0] >= x0) & (peaks[:, 0] <= x1) & (peaks[:, 1] >= y0) & (peaks[:, 1] <= y1)
        )
        matched = np.flatnonzero(in_box)
        radius = max(frame.grid.step, SUMMIT_RADIUS_SHARE * frame.char_radius_m)
        for i in range(matched.size):
            idx = matched.item(i)
            px = peaks.item(idx, 0)
            py = peaks.item(idx, 1)
            prom = peaks.item(idx, 3)
            profile = climate_ocean_profile("summit")
            geom = area(Point(px, py).buffer(radius).intersection(frame.grid_box))
            intensity = unit(max(SUMMIT_INTENSITY_FLOOR, prom / SUMMIT_PROMINENCE_NORM_M))
            encounters.append(SiteEncounter("climate-ocean", "summit", geom, intensity, profile))

    return encounters


def _detect_resources(frame: WindowFrame, resources: Resources | None) -> list[SiteEncounter]:
    """Detect all intersecting Copperhead resource deposits strictly."""
    if resources is None:
        return []
    encounters: list[SiteEncounter] = []
    for family in resources.families:
        for origin in family.resolved:
            occ = resources.details.get(origin.id)
            geom = origin.geometry
            if occ is not None:
                if not occ.exposed.is_empty and occ.exposed.intersects(frame.grid_box):
                    geom = occ.exposed
                elif not occ.core.is_empty and occ.core.intersects(frame.grid_box):
                    geom = occ.core
            if geom.is_empty or not geom.intersects(frame.grid_box):
                continue
            profile = resource_profile(origin.domain.material)
            clipped = geom.intersection(frame.grid_box)
            raw_int = (
                occ.yield_.richness
                if occ is not None
                else max(RESOURCE_INTENSITY_FLOOR, origin.domain.emphasis)
            )
            encounters.append(
                SiteEncounter("resource", origin.domain.material, clipped, unit(raw_int), profile)
            )
    return encounters


@dataclass(frozen=True)
class HydroTerrainSurvey:
    """Water features, landforms, summits and mineral/timber resources intersecting the city."""

    water: Water
    landforms: Landforms | None = None
    summits: Summits | None = None
    resources: Resources | None = None

    def detect(self, frame: WindowFrame, surfaces: WindowSurfaces) -> _HydroTerrainOutcome:
        """Survey hydrological features, landforms, summits and resources strictly."""
        casc_enc, casc_excl, cascade_pts = _detect_cascades(frame, self.water)
        spr_enc, spr_groves, spring_pts = _detect_springs(frame, surfaces, self.water)
        val_enc = _detect_valleys_and_saline_lakes(frame, self.water)
        land_enc = _detect_landforms_and_summits(frame, self.landforms, self.summits)
        res_enc = _detect_resources(frame, self.resources)
        return _HydroTerrainOutcome(
            encounters=(*casc_enc, *spr_enc, *val_enc, *land_enc, *res_enc),
            hard_exclusions=tuple(casc_excl),
            preserved_groves=tuple(spr_groves),
            spring_points=tuple(spring_pts),
            cascade_points=tuple(cascade_pts),
        )


def _detect_fire_magic(
    frame: WindowFrame,
    surfaces: WindowSurfaces,
    fire: FireLayer | None,
) -> tuple[list[SiteEncounter], list[Geometry]]:
    """Detect Fire systems (vents) and geothermal halos inside `grid_box`."""
    if fire is None:
        return [], []
    encounters: list[SiteEncounter] = []
    exclusions: list[Geometry] = []
    energy = surfaces.craft_field(Craft.FIRE)
    if energy is None:
        energy = np.clip(fire.sample(frame.grid, "energy"), MIN_UNIT, MAX_UNIT)
    max_energy = float(np.max(energy))
    for fs in fire.systems:
        if fs.axis.is_empty or not fs.axis.intersects(frame.grid_box):
            continue
        profile = magic_profile("fire", "vent")
        clipped_axis = fs.axis.intersection(frame.grid_box)
        buf_r = max(FIRE_VENT_WIDTH_SHARE * fs.width, frame.grid.step)
        vent_poly = area(clipped_axis.buffer(buf_r).intersection(frame.grid_box))
        vent_mask = _rasterize_polys(frame.grid, [vent_poly]) if not vent_poly.is_empty else None
        local_energy = (
            float(np.max(energy[vent_mask]))
            if vent_mask is not None and bool(np.any(vent_mask))
            else max_energy
        )
        if local_energy >= FIRE_HOT_THRESHOLD and not vent_poly.is_empty:
            exclusions.extend(polygons(vent_poly))
        enc_geom: Geometry = vent_poly if not vent_poly.is_empty else clipped_axis
        encounters.append(
            SiteEncounter(
                "magic", "fire:vent", enc_geom, unit(max(local_energy, FIRE_HOT_THRESHOLD)), profile
            )
        )
    if max_energy >= FIRE_HOT_THRESHOLD:
        halo_polys = _contour_polygons(frame.grid, energy, FIRE_HOT_THRESHOLD, frame.grid_box)
        if halo_polys:
            profile = magic_profile("fire", "geothermal")
            encounters.append(
                SiteEncounter(
                    "magic", "fire:geothermal", union(halo_polys), unit(max_energy), profile
                )
            )
    return encounters, exclusions


def _detect_veil_magic(
    frame: WindowFrame,
    veil: VeilLayer | None,
) -> tuple[list[SiteEncounter], list[Geometry]]:
    """Detect Veil openings (with rift-eye exclusions) and strong tear zones."""
    if veil is None:
        return [], []
    encounters: list[SiteEncounter] = []
    exclusions: list[Geometry] = []
    eye_r = max(frame.grid.step * VEIL_EYE_MIN_CELLS, VEIL_EYE_RADIUS_SHARE * frame.char_radius_m)
    for op in veil.openings:
        op_pt = Point(op.point[0], op.point[1])
        if not frame.grid_box.covers(op_pt):
            continue
        profile = magic_profile("veil", "opening")
        eye_poly = area(op_pt.buffer(eye_r).intersection(frame.grid_box))
        if not eye_poly.is_empty:
            exclusions.extend(polygons(eye_poly))
        enc_geom: Geometry = eye_poly if not eye_poly.is_empty else op_pt
        encounters.append(SiteEncounter("magic", "veil:opening", enc_geom, MAX_UNIT, profile))

    tear = np.clip(veil.sample(frame.grid, "tear"), MIN_UNIT, MAX_UNIT)
    max_tear = float(np.max(tear))
    if max_tear >= VEIL_TEAR_THRESHOLD:
        tear_polys = _contour_polygons(frame.grid, tear, VEIL_TEAR_THRESHOLD, frame.grid_box)
        if tear_polys:
            profile = magic_profile("veil", "tear")
            encounters.append(
                SiteEncounter("magic", "veil:tear", union(tear_polys), unit(max_tear), profile)
            )
    return encounters, exclusions


def _detect_greenwood_magic(
    frame: WindowFrame,
    surfaces: WindowSurfaces,
    greenwood: GreenwoodLayer | None,
) -> tuple[list[SiteEncounter], list[Geometry]]:
    """Detect Greenwood living groves and extract high-vitality preserved canopies."""
    if greenwood is None:
        return [], []
    encounters: list[SiteEncounter] = []
    vitality = surfaces.craft_field(Craft.GREENWOOD)
    if vitality is None:
        vitality = np.clip(greenwood.sample(frame.grid, "vitality"), MIN_UNIT, MAX_UNIT)
    max_vit = float(np.max(vitality))
    vit_polys = (
        _contour_polygons(frame.grid, vitality, GREENWOOD_VITALITY_THRESHOLD, frame.grid_box)
        if max_vit >= GREENWOOD_VITALITY_THRESHOLD
        else ()
    )
    resolved_hits = [
        s
        for s in greenwood.family.resolved
        if not s.geometry.is_empty and s.geometry.intersects(frame.grid_box)
    ]
    for subj in resolved_hits:
        profile = magic_profile("greenwood", "grove")
        encounters.append(
            SiteEncounter(
                "magic",
                "greenwood:grove",
                subj.geometry.intersection(frame.grid_box),
                unit(max(GREENWOOD_VITALITY_THRESHOLD, max_vit)),
                profile,
            )
        )
    if not resolved_hits and vit_polys:
        profile = magic_profile("greenwood", "grove")
        encounters.append(
            SiteEncounter("magic", "greenwood:grove", union(vit_polys), unit(max_vit), profile)
        )
    return encounters, list(vit_polys)


def _detect_salt_magic(
    frame: WindowFrame,
    surfaces: WindowSurfaces,
    salt: SaltLayer | None,
) -> list[SiteEncounter]:
    """Detect Salt deposits and crusts inside `grid_box`."""
    if salt is None:
        return []
    encounters: list[SiteEncounter] = []
    deposit = surfaces.craft_field(Craft.SALT)
    if deposit is None:
        deposit = np.clip(salt.sample(frame.grid, "deposit"), MIN_UNIT, MAX_UNIT)
    max_dep = float(np.max(deposit))
    resolved_hits = [
        s
        for s in salt.family.resolved
        if not s.geometry.is_empty and s.geometry.intersects(frame.grid_box)
    ]
    for subj in resolved_hits:
        profile = magic_profile("salt", "crust")
        encounters.append(
            SiteEncounter(
                "magic",
                "salt:crust",
                subj.geometry.intersection(frame.grid_box),
                unit(max(SALT_DEPOSIT_THRESHOLD, max_dep)),
                profile,
            )
        )
    if not resolved_hits and max_dep >= SALT_DEPOSIT_THRESHOLD:
        dep_polys = _contour_polygons(frame.grid, deposit, SALT_DEPOSIT_THRESHOLD, frame.grid_box)
        if dep_polys:
            profile = magic_profile("salt", "crust")
            encounters.append(
                SiteEncounter("magic", "salt:crust", union(dep_polys), unit(max_dep), profile)
            )
    return encounters


def _detect_hallowed_magic(
    frame: WindowFrame,
    surfaces: WindowSurfaces,
    hallowed: Sanctuaries | None,
) -> list[SiteEncounter]:
    """Detect Hallowed sanctuaries inside `grid_box`."""
    if hallowed is None:
        return []
    encounters: list[SiteEncounter] = []
    max_sanc = float(np.max(surfaces.sanctity))
    resolved_hits = [
        s
        for s in hallowed.family.resolved
        if not s.geometry.is_empty and s.geometry.intersects(frame.grid_box)
    ]
    for subj in resolved_hits:
        profile = magic_profile("hallowed", "sanctuary")
        encounters.append(
            SiteEncounter(
                "magic",
                "hallowed:sanctuary",
                subj.geometry.intersection(frame.grid_box),
                unit(max(HALLOWED_SANCTITY_THRESHOLD, max_sanc)),
                profile,
            )
        )
    if not resolved_hits and max_sanc >= HALLOWED_SANCTITY_THRESHOLD:
        sanc_polys = _contour_polygons(
            frame.grid, surfaces.sanctity, HALLOWED_SANCTITY_THRESHOLD, frame.grid_box
        )
        if sanc_polys:
            profile = magic_profile("hallowed", "sanctuary")
            encounters.append(
                SiteEncounter(
                    "magic", "hallowed:sanctuary", union(sanc_polys), unit(max_sanc), profile
                )
            )
    return encounters


def _sample_ley_axis(aurora: Aurora, x: Field, y: Field) -> Field | None:
    """Interpolate half-turn Aurora ley axis cleanly without pi-wrap discontinuities."""
    axis = aurora.axis
    valid = np.isfinite(axis)
    if not bool(np.any(valid)):
        return None
    safe_axis = np.where(valid, axis, 0.0)
    cos2 = aurora.grid.linear(np.cos(2.0 * safe_axis), x, y, wraps=aurora.wraps)
    sin2 = aurora.grid.linear(np.sin(2.0 * safe_axis), x, y, wraps=aurora.wraps)
    return np.asarray(0.5 * np.arctan2(sin2, cos2), dtype=np.float64)


def _detect_aurora_magic(
    frame: WindowFrame,
    surfaces: WindowSurfaces,
    aurora: Aurora | None,
) -> tuple[list[SiteEncounter], Field | None]:
    """Detect Aurora crystal outcrops and ley-line axis alignment."""
    if aurora is None:
        return [], None
    encounters: list[SiteEncounter] = []
    x, y = frame.grid.points()
    crystal = np.clip(
        aurora.grid.linear(aurora.crystal, x, y, wraps=aurora.wraps), MIN_UNIT, MAX_UNIT
    )
    max_crystal = float(np.max(crystal))
    if max_crystal >= AURORA_CRYSTAL_THRESHOLD:
        crys_polys = _contour_polygons(
            frame.grid, crystal, AURORA_CRYSTAL_THRESHOLD, frame.grid_box
        )
        if crys_polys:
            profile = magic_profile("aurora", "crystal")
            encounters.append(
                SiteEncounter(
                    "magic", "aurora:crystal", union(crys_polys), unit(max_crystal), profile
                )
            )
    ley_axis_rad = _sample_ley_axis(aurora, x, y)
    aur_field = surfaces.craft_field(Craft.AURORA)
    max_aur = float(np.max(aur_field)) if aur_field is not None else 0.0
    if max_aur >= AURORA_LEY_THRESHOLD:
        center_axis: float | None = None
        if ley_axis_rad is not None:
            val = _sample_nearest(frame.grid, ley_axis_rad, frame.center)
            if isfinite(val):
                center_axis = val
        profile = magic_profile("aurora", "ley").with_alignment(center_axis)
        aur_polys = (
            _contour_polygons(frame.grid, aur_field, AURORA_LEY_THRESHOLD, frame.grid_box)
            if aur_field is not None
            else (frame.grid_box,)
        )
        enc_geom: Geometry = union(aur_polys) if aur_polys else frame.grid_box
        encounters.append(SiteEncounter("magic", "aurora:ley", enc_geom, unit(max_aur), profile))
    return encounters, ley_axis_rad


def _detect_pressure_magic(
    frame: WindowFrame,
    surfaces: WindowSurfaces,
    pressure: Pressure | None,
) -> tuple[list[SiteEncounter], list[Geometry], tuple[Field, Field] | None]:
    """Detect Pressure loci (excluding strong cores) and sample directional flux."""
    if pressure is None:
        return [], [], None
    encounters: list[SiteEncounter] = []
    exclusions: list[Geometry] = []
    x, y = frame.grid.points()
    p_grid = pressure.arrivals.grid
    p_wraps = pressure.arrivals.wraps
    fx = np.asarray(p_grid.linear(pressure.flux_x, x, y, wraps=p_wraps), dtype=np.float64)
    fy = np.asarray(p_grid.linear(pressure.flux_y, x, y, wraps=p_wraps), dtype=np.float64)

    for loc in pressure.sources:
        loc_pt = Point(loc.centre[0], loc.centre[1])
        loc_r = max(
            PRESSURE_LOCUS_WIDTH_SHARE * loc.width_m, frame.grid.step * PRESSURE_LOCUS_MIN_CELLS
        )
        loc_disc = loc_pt.buffer(loc_r)
        if not loc_disc.intersects(frame.grid_box):
            continue
        profile = magic_profile("pressure", "locus")
        clipped = area(loc_disc.intersection(frame.grid_box))
        if loc.strength >= PRESSURE_LOCUS_EXCLUDE_STRENGTH and not clipped.is_empty:
            exclusions.extend(polygons(clipped))
        enc_geom: Geometry = clipped if not clipped.is_empty else loc_pt
        encounters.append(
            SiteEncounter("magic", "pressure:locus", enc_geom, unit(loc.strength), profile)
        )

    p_field = surfaces.craft_field(Craft.PRESSURE)
    max_p = float(np.max(p_field)) if p_field is not None else 0.0
    if max_p >= PRESSURE_FLUX_THRESHOLD:
        cfx = _sample_nearest(frame.grid, fx, frame.center)
        cfy = _sample_nearest(frame.grid, fy, frame.center)
        bearing = atan2(cfy, cfx) if hypot(cfx, cfy) > MIN_VECTOR_NORM else None
        profile = magic_profile("pressure", "flux").with_alignment(bearing)
        flux_polys = (
            _contour_polygons(frame.grid, p_field, PRESSURE_FLUX_THRESHOLD, frame.grid_box)
            if p_field is not None
            else (frame.grid_box,)
        )
        enc_geom = union(flux_polys) if flux_polys else frame.grid_box
        encounters.append(SiteEncounter("magic", "pressure:flux", enc_geom, unit(max_p), profile))

    return encounters, exclusions, (fx, fy)


@dataclass(frozen=True)
class MagicSurvey:
    """All seven physical magic layers inspected for structured urban encounters."""

    fire: FireLayer | None = None
    veil: VeilLayer | None = None
    greenwood: GreenwoodLayer | None = None
    salt: SaltLayer | None = None
    hallowed: Sanctuaries | None = None
    aurora: Aurora | None = None
    pressure: Pressure | None = None

    def detect(self, frame: WindowFrame, surfaces: WindowSurfaces) -> _MagicOutcome:
        """Detect all seven Copperhead magic layers and structured sub-features."""
        fire_enc, fire_excl = _detect_fire_magic(frame, surfaces, self.fire)
        veil_enc, veil_excl = _detect_veil_magic(frame, self.veil)
        green_enc, green_groves = _detect_greenwood_magic(frame, surfaces, self.greenwood)
        salt_enc = _detect_salt_magic(frame, surfaces, self.salt)
        hall_enc = _detect_hallowed_magic(frame, surfaces, self.hallowed)
        aur_enc, ley_axis = _detect_aurora_magic(frame, surfaces, self.aurora)
        pres_enc, pres_excl, flux_xy = _detect_pressure_magic(frame, surfaces, self.pressure)
        return _MagicOutcome(
            encounters=(
                *fire_enc,
                *veil_enc,
                *green_enc,
                *salt_enc,
                *hall_enc,
                *aur_enc,
                *pres_enc,
            ),
            hard_exclusions=(*fire_excl, *veil_excl, *pres_excl),
            preserved_groves=tuple(green_groves),
            ley_axis_rad=ley_axis,
            pressure_flux_xy=flux_xy,
        )


def _detect_strange_flora(
    frame: WindowFrame,
    ecosystems: Ecosystems,
) -> SiteEncounter | None:
    """Detect tear-borne strange flora points or masks inside `grid_box`."""
    x, y = frame.grid.points()
    stranger_pts = [
        Point(s.point[0], s.point[1])
        for s in ecosystems.strangers
        if frame.grid_box.covers(Point(s.point[0], s.point[1]))
    ]
    strange_field = np.asarray(
        ecosystems.read(ecosystems.strange.astype(np.float64), x, y), dtype=np.float64
    )
    max_strange = float(np.max(strange_field))
    if not stranger_pts and max_strange < STRANGE_MASK_THRESHOLD:
        return None
    parts_list: list[Geometry] = []
    s_rad = max(frame.grid.step * STRANGE_RADIUS_CELLS, STRANGE_RADIUS_SHARE * frame.char_radius_m)
    for pt in stranger_pts:
        disc = area(pt.buffer(s_rad).intersection(frame.grid_box))
        if not disc.is_empty:
            parts_list.append(disc)
    if max_strange >= STRANGE_MASK_THRESHOLD:
        parts_list.extend(
            _contour_polygons(frame.grid, strange_field, STRANGE_MASK_THRESHOLD, frame.grid_box)
        )
    if not parts_list:
        return None
    profile = ecosystem_profile("strange")
    return SiteEncounter(
        "ecosystem",
        "strange",
        union(parts_list),
        unit(max(STRANGE_INTENSITY_FLOOR, max_strange)),
        profile,
    )


def _detect_ecosystems(
    frame: WindowFrame,
    surfaces: WindowSurfaces,
    ecosystems: Ecosystems,
) -> tuple[list[SiteEncounter], list[Geometry]]:
    """Detect named ecosystem places, giant fungal groves, ancient stands and strange flora."""
    encounters: list[SiteEncounter] = []
    groves: list[Geometry] = []
    x, y = frame.grid.points()

    for place in ecosystems.places.resolved:
        if place.geometry.is_empty or not place.geometry.intersects(frame.grid_box):
            continue
        profile = ecosystem_profile(place.domain.family)
        clipped = place.geometry.intersection(frame.grid_box)
        intensity = ECOSYSTEM_GREAT_INTENSITY if place.domain.great else ECOSYSTEM_NORMAL_INTENSITY
        encounters.append(
            SiteEncounter("ecosystem", place.domain.family, clipped, intensity, profile)
        )

    fungal = surfaces.environment.fungal
    if fungal is not None and float(np.max(fungal)) >= FUNGAL_GROVE_THRESHOLD:
        fungal_polys = _contour_polygons(frame.grid, fungal, FUNGAL_GROVE_THRESHOLD, frame.grid_box)
        if fungal_polys:
            groves.extend(fungal_polys)
            profile = ecosystem_profile("mushroom")
            encounters.append(
                SiteEncounter(
                    "ecosystem",
                    "mushroom",
                    union(fungal_polys),
                    unit(float(np.max(fungal))),
                    profile,
                )
            )

    stand_years = np.asarray(ecosystems.read(ecosystems.stand_years, x, y), dtype=np.float64)
    ancient_mask = (stand_years >= ANCIENT_STAND_YEARS) & (
        surfaces.environment.woodland >= ANCIENT_WOODLAND_THRESHOLD
    )
    if bool(np.any(ancient_mask)):
        ancient_score: Field = np.asarray(
            np.where(
                ancient_mask, np.minimum(MAX_UNIT, stand_years / ANCIENT_STAND_NORM_YEARS), 0.0
            ),
            dtype=np.float64,
        )
        ancient_polys = _contour_polygons(
            frame.grid,
            ancient_score,
            ANCIENT_STAND_YEARS / ANCIENT_STAND_NORM_YEARS,
            frame.grid_box,
        )
        if ancient_polys:
            groves.extend(ancient_polys)
            profile = ecosystem_profile("ancient-grove")
            encounters.append(
                SiteEncounter(
                    "ecosystem",
                    "ancient-grove",
                    union(ancient_polys),
                    unit(float(ancient_score.max())),
                    profile,
                )
            )

    strange_enc = _detect_strange_flora(frame, ecosystems)
    if strange_enc is not None:
        encounters.append(strange_enc)

    return encounters, groves


def _detect_wildlife(
    frame: WindowFrame,
    biogeography: Biogeography | None,
) -> tuple[list[SiteEncounter], list[Geometry]]:
    """Detect wildlife sites (checking parent population danger) and magic silences."""
    if biogeography is None:
        return [], []
    encounters: list[SiteEncounter] = []
    exclusions: list[Geometry] = []
    pops_by_id = {p.id: p.domain for p in biogeography.populations.resolved}

    for site in biogeography.sites.resolved:
        if site.geometry.is_empty or not site.geometry.intersects(frame.grid_box):
            continue
        parent = pops_by_id.get(site.parent) if site.parent is not None else None
        dangerous = bool(parent is not None and parent.is_dangerous)
        profile = wildlife_profile(site.domain.kind, dangerous=dangerous)
        clipped = site.geometry.intersection(frame.grid_box)
        if dangerous or profile.is_hard_exclusion:
            if clipped.area > 0.0:
                exclusions.extend(polygons(area(clipped)))
            else:
                rad = max(site.domain.width_m, frame.grid.step * WILDLIFE_CORE_MIN_CELLS)
                disc = area(site.centre.buffer(rad).intersection(frame.grid_box))
                exclusions.extend(polygons(disc))
        intensity = unit(float(parent.bold) if parent is not None else WILDLIFE_DEFAULT_INTENSITY)
        encounters.append(SiteEncounter("wildlife", site.domain.kind, clipped, intensity, profile))

    for silence in biogeography.silences.resolved:
        if silence.geometry.is_empty or not silence.geometry.intersects(frame.grid_box):
            continue
        profile = wildlife_profile("silence")
        clipped = silence.geometry.intersection(frame.grid_box)
        encounters.append(
            SiteEncounter("wildlife", "silence", clipped, WILDLIFE_SILENCE_INTENSITY, profile)
        )

    return encounters, exclusions


def _detect_ocean_and_climate(
    frame: WindowFrame,
    surfaces: WindowSurfaces,
    ocean: Ocean | None,
    thermal: Thermal,
    moisture: Moisture,
) -> tuple[Field | None, list[SiteEncounter]]:
    """Sample storm exposure and detect coastal ocean regimes and extreme climate signals."""
    encounters: list[SiteEncounter] = []
    storm_exposure: Field | None = None
    x, y = frame.grid.points()
    near_coast = bool(
        np.any(
            surfaces.terrain.ocean_distance_m
            <= max(NEAR_COAST_RADIUS_MULT * frame.char_radius_m, NEAR_COAST_MIN_M)
        )
    )

    if ocean is not None:
        exposure = np.clip(ocean.read(ocean.exposure, x, y), MIN_UNIT, MAX_UNIT)
        storminess = np.clip(ocean.read(ocean.storminess, x, y), MIN_UNIT, MAX_UNIT)
        storm_exposure = np.asarray(
            np.clip(0.5 * (exposure + storminess), MIN_UNIT, MAX_UNIT), dtype=np.float64
        )
        max_storm = float(np.max(storm_exposure))
        if near_coast and max_storm >= STORM_EXPOSURE_THRESHOLD:
            encounters.append(
                SiteEncounter(
                    "climate-ocean",
                    "storm-coast",
                    frame.grid_box,
                    unit(max_storm),
                    climate_ocean_profile("storm-coast"),
                )
            )
        upwelling = np.clip(ocean.read(ocean.upwelling, x, y), MIN_UNIT, MAX_UNIT)
        max_upwell = float(np.max(upwelling))
        if near_coast and max_upwell >= UPWELLING_THRESHOLD:
            encounters.append(
                SiteEncounter(
                    "climate-ocean",
                    "upwelling",
                    frame.grid_box,
                    unit(max_upwell),
                    climate_ocean_profile("upwelling"),
                )
            )

    fog = np.clip(moisture.read(moisture.fog, x, y), MIN_UNIT, MAX_UNIT)
    max_fog = float(np.max(fog))
    if max_fog >= HEAVY_FOG_THRESHOLD:
        encounters.append(
            SiteEncounter(
                "climate-ocean",
                "heavy-fog",
                frame.grid_box,
                unit(max_fog),
                climate_ocean_profile("heavy-fog"),
            )
        )

    contrast = np.clip(moisture.read(moisture.seasonal_contrast, x, y), MIN_UNIT, MAX_UNIT)
    max_contrast = float(np.max(contrast))
    if max_contrast >= MONSOON_CONTRAST_THRESHOLD:
        encounters.append(
            SiteEncounter(
                "climate-ocean",
                "monsoon",
                frame.grid_box,
                unit(max_contrast),
                climate_ocean_profile("monsoon"),
            )
        )

    seasonal_range = np.asarray(thermal.read(thermal.seasonal_range_c, x, y), dtype=np.float64)
    max_range = float(np.max(seasonal_range))
    if max_range >= EXTREME_WINTER_RANGE_C:
        encounters.append(
            SiteEncounter(
                "climate-ocean",
                "extreme-winter",
                frame.grid_box,
                unit(max_range / EXTREME_WINTER_NORM_C),
                climate_ocean_profile("extreme-winter"),
            )
        )

    best_plume = 0.0
    for _name, plume_field in thermal.plumes:
        vals = np.asarray(thermal.read(plume_field, x, y), dtype=np.float64)
        best_plume = max(best_plume, float(np.max(vals)))
    if best_plume >= WARM_PLUME_THRESHOLD_C:
        encounters.append(
            SiteEncounter(
                "climate-ocean",
                "warm-plume",
                frame.grid_box,
                unit(best_plume / WARM_PLUME_NORM_C),
                climate_ocean_profile("warm-plume"),
            )
        )

    return storm_exposure, encounters


@dataclass(frozen=True)
class LivingClimateSurvey:
    """Ecosystems, biogeography, ocean regimes and climate extremes at a city window."""

    ecosystems: Ecosystems
    thermal: Thermal
    moisture: Moisture
    biogeography: Biogeography | None = None
    ocean: Ocean | None = None

    def detect(self, frame: WindowFrame, surfaces: WindowSurfaces) -> _LivingClimateOutcome:
        """Survey ecosystems, wildlife, ocean exposure and extreme climate signals strictly."""
        eco_enc, eco_groves = _detect_ecosystems(frame, surfaces, self.ecosystems)
        wild_enc, wild_excl = _detect_wildlife(frame, self.biogeography)
        storm_exposure, climate_enc = _detect_ocean_and_climate(
            frame, surfaces, self.ocean, self.thermal, self.moisture
        )
        return _LivingClimateOutcome(
            encounters=(*eco_enc, *wild_enc, *climate_enc),
            hard_exclusions=tuple(wild_excl),
            preserved_groves=tuple(eco_groves),
            storm_exposure=storm_exposure,
        )


def _safeguard_exclusion(
    grid: Grid,
    geom: Geometry,
    glacier_dry: Mask,
    base_dry_count: int,
    safe_core: Geometry,
) -> tuple[Geometry, ...]:
    """Clip a single non-terminus exclusion if it would swallow over 85% of dry ground."""
    if geom.is_empty or geom.area <= 0.0:
        return ()
    if base_dry_count <= 0:
        return tuple(polygons(area(geom)))
    excl_mask = _rasterize_polys(grid, [geom])
    if int(np.count_nonzero(excl_mask & glacier_dry)) / base_dry_count <= MAX_EXCLUSION_DRY_SHARE:
        return tuple(polygons(area(geom)))
    trimmed = area(geom.difference(safe_core))
    if not trimmed.is_empty and trimmed.area > 0.0:
        trimmed_mask = _rasterize_polys(grid, [trimmed])
        if (
            int(np.count_nonzero(trimmed_mask & glacier_dry)) / base_dry_count
            <= MAX_EXCLUSION_DRY_SHARE
        ):
            return tuple(polygons(trimmed))
    return ()


def _apply_exclusions_and_water(
    frame: WindowFrame,
    terrain: CityTerrain,
    glacier_dry: Mask,
    exclusions: tuple[Sequence[Geometry], Sequence[Geometry]],
    fresh_points: Sequence[XY],
) -> tuple[Mask, Field, tuple[Geometry, ...]]:
    """Safeguard non-terminus exclusions against wiping the buildable arena and fold fresh portals."""
    terminus_exclusions, other_exclusions = exclusions
    base_dry_count = int(np.count_nonzero(glacier_dry))
    safe_core_r = max(
        SAFE_CORE_RADIUS_SHARE * frame.char_radius_m, SAFE_CORE_MIN_CELLS * frame.grid.step
    )
    safe_core = Point(frame.center[0], frame.center[1]).buffer(safe_core_r)

    safe_others: list[Geometry] = []
    for geom in other_exclusions:
        safe_others.extend(
            _safeguard_exclusion(frame.grid, geom, glacier_dry, base_dry_count, safe_core)
        )

    dry_mask = glacier_dry.copy()
    if safe_others:
        other_mask = _rasterize_polys(frame.grid, safe_others)
        remaining = int(np.count_nonzero(dry_mask & (~other_mask)))
        min_keep = (
            max(1, int(MIN_REMAINING_DRY_SHARE * base_dry_count)) if base_dry_count > 0 else 0
        )
        if remaining >= min_keep:
            dry_mask = np.asarray(dry_mask & (~other_mask), dtype=bool)
        else:
            core_mask = _rasterize_polys(frame.grid, [safe_core])
            dry_mask = np.asarray(dry_mask & ((~other_mask) | core_mask), dtype=bool)

    water_distance_m = np.array(terrain.water_distance_m, dtype=np.float64, copy=True)
    if fresh_points:
        x, y = frame.grid.points()
        for px, py in fresh_points:
            water_distance_m = np.minimum(water_distance_m, np.hypot(x - px, y - py))

    all_exclusions = (*terminus_exclusions, *safe_others)
    return dry_mask, np.asarray(water_distance_m, dtype=np.float64), all_exclusions


@dataclass(frozen=True)
class EncounterSurveys:
    """Coordinated pre-city encounter detectors across ice, hydrology, ecology and magic."""

    glacier: GlacierSurvey
    hydro: HydroTerrainSurvey
    living: LivingClimateSurvey
    magic: MagicSurvey

    def run(self, frame: WindowFrame, surfaces: WindowSurfaces) -> EncounterOutcome:
        """Survey every pre-city Copperhead product inside a city window through strict profiles."""
        glacier = self.glacier.detect(frame, surfaces)
        hydro = self.hydro.detect(frame, surfaces)
        living = self.living.detect(frame, surfaces)
        magic_out = self.magic.detect(frame, surfaces)

        other_exclusions = (
            *glacier.crevasse_exclusions,
            *hydro.hard_exclusions,
            *magic_out.hard_exclusions,
            *living.hard_exclusions,
        )
        fresh_portals = (*hydro.spring_points, *glacier.meltwater_points)
        dry_mask, water_distance_m, all_exclusions = _apply_exclusions_and_water(
            frame,
            surfaces.terrain,
            glacier.dry_mask,
            (glacier.terminus_exclusions, other_exclusions),
            fresh_portals,
        )

        updated_terrain = replace(
            surfaces.terrain,
            dry_mask=dry_mask,
            water_distance_m=water_distance_m,
            ice_thickness_m=glacier.ice_thickness_m,
            glacier_regime=glacier.regime,
            storm_exposure=living.storm_exposure,
        )
        all_encounters = (
            *glacier.encounters,
            *hydro.encounters,
            *magic_out.encounters,
            *living.encounters,
        )
        all_groves = (
            *hydro.preserved_groves,
            *magic_out.preserved_groves,
            *living.preserved_groves,
        )

        return EncounterOutcome(
            terrain=updated_terrain,
            encounters=all_encounters,
            hard_exclusions=all_exclusions,
            preserved_groves=all_groves,
            spring_points=hydro.spring_points,
            cascade_points=hydro.cascade_points,
            meltwater_points=glacier.meltwater_points,
            ley_axis_rad=magic_out.ley_axis_rad,
            pressure_flux_xy=magic_out.pressure_flux_xy,
        )
