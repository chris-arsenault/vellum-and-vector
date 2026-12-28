"""Fast unit tests for Phase 2 urban ground assembly and organic city body synthesis."""

from __future__ import annotations

from dataclasses import dataclass
from math import cos, pi, sin
from uuid import UUID

import numpy as np
from shapely import LineString, Point, Polygon, box

from atlas.generation.copperhead.arrays import XY, Field, Mask, identity
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.ecosystems import EVERY
from atlas.generation.copperhead.catalogues.magic.hallowed import HALLOWED
from atlas.generation.copperhead.catalogues.magic.medium import Pattern
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementRole,
    SettlementTier,
    SiteSupports,
)
from atlas.generation.copperhead.catalogues.urban.controls import (
    BODY_STEEP_BAR_GRADE,
    CityLayoutControls,
)
from atlas.generation.copperhead.catalogues.urban.encounters import (
    GlacierRegime,
    cascade_profile,
    ecosystem_profile,
    glacier_profile,
    magic_profile,
    spring_profile,
)
from atlas.generation.copperhead.catalogues.water import BASIN, MEANDERING
from atlas.generation.copperhead.families.settlements import known as known_settlement
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.urban.body import form_body
from atlas.generation.copperhead.processes.urban.ground import (
    CityClimateInputs,
    CityMagicInputs,
    CityPhysicalInputs,
    CitySocialInputs,
    build_city_ground,
)
from atlas.generation.copperhead.products.civilization import Bazaar, Civilization, Paths
from atlas.generation.copperhead.products.climate import (
    Atmosphere,
    Bends,
    Circulation,
    Episode,
    Flow,
    Moisture,
    Thermal,
    Wind,
    WindControls,
    WorldPast,
)
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.ecosystems import Downwind, Earth, Ecosystems, Felt
from atlas.generation.copperhead.products.magic import (
    Aurora,
    FireLayer,
    GreenwoodLayer,
    Occurrence,
    Opening,
    Pressure,
    SaltLayer,
    Sanctuaries,
    Source,
    VeilLayer,
)
from atlas.generation.copperhead.products.realms import OVERLAND_WAY_KINDS, Way, Ways
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.products.shores import Arm, Mouth
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.products.urban import (
    CityCivicFields,
    CityEnvironment,
    CityGround,
    CityTerrain,
    SiteEncounter,
)
from atlas.generation.copperhead.products.water import Drainage, Exchange, Lake, River, Water
from atlas.generation.copperhead.scale import Bounds, Quality, Scale
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Family, Radii, Subject
from atlas.generation.copperhead.transport import Arrivals

WORLD_BOUNDS: Bounds = (0.0, 0.0, 12_000.0, 12_000.0)
CITY_BOUNDS: Bounds = (2_000.0, 2_000.0, 8_000.0, 8_000.0)
CITY_CENTER: XY = (5_000.0, 5_000.0)
TEST_SEED = 202605


def _cover_index(dominant: str) -> int:
    for idx, member in enumerate(EVERY.members):
        if member.dominant == dominant:
            return idx
    return 0


def _make_settlement(
    tag: str,
    point: XY,
    *,
    population: int = 40_000,
    density_km2: float = 8_000.0,
    built_character: str = "broad market squares, radial caravan roads",
) -> Subject[Settlement]:
    uid = identity(TEST_SEED, f"settlement/{tag}")
    domain = Settlement(
        id=uid,
        name=tag.title(),
        tier=SettlementTier.CITY,
        role=SettlementRole.MARKET,
        secondary_roles=(),
        population=population,
        density_km2=density_km2,
        urban_capable=True,
        catchment_km=30.0,
        supports=SiteSupports(farmland=0.7, access=0.6),
        causes=(),
        built_character=built_character,
    )
    return known_settlement(domain, Point(point[0], point[1]), pinned=False)


def _make_layer_occurrence(
    grid: Grid,
    tag: str,
    quantity: str,
    values: Field,
) -> dict[UUID, Occurrence]:
    uid = identity(TEST_SEED, f"magic/{tag}")
    x0, y0, x1, y1 = grid.centres
    centre = Point(0.5 * (x0 + x1), 0.5 * (y0 + y1))
    span = max(x1 - x0, y1 - y0)
    source = Source(HALLOWED, TEST_SEED, (1, 1, 1), ())
    subj = Subject(uid, centre, Radii(span, span), source, body=box(x0, y0, x1, y1))
    pattern = Pattern({quantity: values}, values, ())
    return {uid: Occurrence(subj, grid, pattern)}


@dataclass(frozen=True)
class _WayAttrs:
    """Traffic, quality and goods payload for synthetic test ways."""

    traffic: float = 60.0
    quality: float = 0.8
    goods: tuple[str, ...] = ("grain", "cloth")


def _make_way(
    tag: str,
    kind: WayKind,
    geom: Geometry,
    endpoints: tuple[UUID, UUID],
    attrs: _WayAttrs = _WayAttrs(),
) -> Subject[Way]:
    uid = identity(TEST_SEED, f"way/{tag}")
    way = Way(
        id=uid,
        first=endpoints[0],
        second=endpoints[1],
        kind=kind,
        length_km=geom.length / 1000.0,
        travel_days=1.0,
        return_days=1.0,
        traffic=attrs.traffic,
        quality=attrs.quality,
        goods=attrs.goods,
    )
    centre = geom.centroid
    return Subject(uid, centre, Radii(geom.length, geom.length), way, body=geom)


def _make_water(
    grid: Grid,
    river_lines: tuple[LineString, ...] = (),
    lake_polys: tuple[Polygon, ...] = (),
    *,
    river_regime: str = "perennial",
    mouths: tuple[Subject[Mouth], ...] = (),
) -> Water:
    shape = (len(grid.y), len(grid.x))
    n = shape[0] * shape[1]
    zeros_f = np.zeros(shape, dtype=np.float64)
    zeros_1d = np.zeros(n, dtype=np.float64)
    idx_1d = np.arange(n, dtype=np.int64)
    basins_1d = np.zeros(n, dtype=np.int64)
    drainage = Drainage(
        target=idx_1d,
        area=zeros_1d,
        discharge=zeros_1d,
        depth=zeros_f,
        basins=basins_1d,
        forming=zeros_1d,
        groundwater=Exchange(idx_1d, zeros_1d, zeros_1d, zeros_1d),
    )
    river_subjects: list[Subject[River]] = []
    for i, line in enumerate(river_lines):
        rid = identity(TEST_SEED, f"river/{i}")
        river = River(
            form=MEANDERING,
            cells=np.array([0], dtype=np.int64),
            discharge=220.0,
            area_m2=1e8,
            gradient=0.001,
            downstream=None,
            outlet="ocean",
            regime=river_regime,
            forming=220.0,
            loss=0.0,
        )
        river_subjects.append(Subject(rid, line.centroid, Radii(1000.0, 1000.0), river, body=line))

    lake_subjects: list[Subject[Lake]] = []
    for i, poly in enumerate(lake_polys):
        lid = identity(TEST_SEED, f"lake/{i}")
        lake = Lake(
            basin=i + 1,
            form=BASIN,
            stage_m=10.0,
            sill_m=10.0,
            depth_m=8.0,
            inflow=40.0,
            outflow=40.0,
            saline=False,
            outlet=None,
        )
        lake_subjects.append(Subject(lid, poly.centroid, Radii(500.0, 500.0), lake, body=poly))

    return Water(
        grid=grid,
        wraps=False,
        drainage=drainage,
        rivers=Family(subjects=tuple(river_subjects)),
        lakes=Family(subjects=tuple(lake_subjects)),
        mouths=Family(subjects=mouths),
    )


def _make_climate(
    grid: Grid,
    scale: Scale,
    temp_c: float = 15.0,
    rain_mm: float = 900.0,
    wind_xy: XY = (4.0, 2.0),
) -> tuple[Thermal, Moisture, Atmosphere]:
    shape = (len(grid.y), len(grid.x))
    thermal = Thermal(
        grid=grid,
        wraps=False,
        period=None,
        background_c=np.full(shape, temp_c, dtype=np.float64),
        adjustment_c=np.zeros(shape, dtype=np.float64),
        seasonal_range_c=np.full(shape, 12.0, dtype=np.float64),
        maritime_cost_m=np.zeros(shape, dtype=np.float64),
        anchors=(),
        marine_c=np.full(shape, temp_c, dtype=np.float64),
    )
    moisture = Moisture(
        grid=grid,
        wraps=False,
        period=None,
        vapour=np.full(shape, 0.5, dtype=np.float64),
        annual_mm=np.full(shape, rain_mm, dtype=np.float64),
        demand_mm=np.full(shape, 1200.0, dtype=np.float64),
        seasonal_contrast=np.full(shape, 0.2, dtype=np.float64),
        fog=np.zeros(shape, dtype=np.float64),
        anchors=(),
        bends=Bends(TEST_SEED, scale, grid.step),
    )
    east = np.full(shape, wind_xy[0], dtype=np.float64)
    north = np.full(shape, wind_xy[1], dtype=np.float64)
    speed = np.hypot(east, north)
    flow = Flow(east, north, speed)
    zeros = np.zeros(shape, dtype=np.float64)
    wind = Wind(
        grid=grid,
        wraps=False,
        circulation=Circulation(zeros, zeros, flow),
        surface=flow,
        shelter=zeros,
        height_m=np.full(shape, 20.0, dtype=np.float64),
        terrain_shelter=zeros,
    )
    ep = Episode(10_000.0, 0.0, 1.0, 0.0)
    atmosphere = Atmosphere(WorldPast(ep, ep, ep), wind, WindControls())
    return thermal, moisture, atmosphere


def _make_ecosystems(grid: Grid, cover_idx: int, fertility: float = 0.65) -> Ecosystems:
    shape = (len(grid.y), len(grid.x))
    zeros = np.zeros(shape, dtype=np.float64)
    earth = Earth(
        fertility=np.full(shape, fertility, dtype=np.float64),
        wet=np.full(shape, 0.08, dtype=np.float64),
        organic_m=np.full(shape, 0.4, dtype=np.float64),
        silt_m=np.full(shape, 0.2, dtype=np.float64),
        rain_m=np.full(shape, 0.9, dtype=np.float64),
    )
    return Ecosystems(
        grid=grid,
        wraps=False,
        cover=np.full(shape, cover_idx, dtype=np.int64),
        soil=np.zeros(shape, dtype=np.int64),
        earth=earth,
        stand_years=np.full(shape, 40.0, dtype=np.float64),
        downwind=Downwind(zeros, zeros, zeros),
        felt=Felt(zeros, zeros, zeros, zeros, zeros, zeros),
        presence=zeros,
        places=Family(),
        lands=Family(),
        strangers=(),
        strange=np.zeros(shape, dtype=bool),
    )


def _make_civilization(grid: Grid, flow_val: float = 1.2, law_val: float = 0.8) -> Civilization:
    shape = (len(grid.y), len(grid.x))
    n = shape[0] * shape[1]
    toward = np.arange(n, dtype=np.int64).reshape(shape)
    return Civilization(
        grid=grid,
        wraps=False,
        hearths=(),
        hearth=np.full(shape, -1, dtype=np.int64),
        away=np.zeros(shape, dtype=np.float64),
        paths=Paths(toward=toward, flow=np.full(shape, flow_val, dtype=np.float64)),
        beside=np.zeros(shape, dtype=np.float64),
        contact=np.zeros(shape, dtype=np.float64),
        life=np.full(shape, 0.5, dtype=np.float64),
        law=np.full(shape, law_val, dtype=np.float64),
        lawful_m=np.zeros(shape, dtype=np.float64),
        danger=np.full(shape, 0.05, dtype=np.float64),
        bazaar=Bazaar(grid, wraps=False, wants={}),
    )


@dataclass(frozen=True)
class _SyntheticGroundSpec:
    """Compact specification for building direct small CityGround grids in body tests."""

    bounds: Bounds = (0.0, 0.0, 4_000.0, 4_000.0)
    step_m: float = 50.0
    aridity: float = 0.25
    mean_temp_c: float = 15.0
    water_polygons: tuple[Geometry, ...] = ()
    neighbor_exclusions: tuple[Geometry, ...] = ()
    glacier_regime: GlacierRegime = GlacierRegime.NONE
    encounters: tuple[SiteEncounter, ...] = ()
    hard_exclusions: tuple[Geometry, ...] = ()
    preserved_groves: tuple[Geometry, ...] = ()
    spring_points: tuple[XY, ...] = ()
    cascade_points: tuple[XY, ...] = ()
    meltwater_points: tuple[XY, ...] = ()


def _direct_ground(
    settlement_id: UUID,
    spec: _SyntheticGroundSpec,
    overrides: dict[str, Field | Mask] | None = None,
) -> CityGround:
    """Construct a fast self-contained CityGround for testing organic body synthesis."""
    grid = Grid.cover(spec.bounds, spec.step_m)
    shape = (len(grid.y), len(grid.x))
    ov = overrides or {}

    def field(name: str, default: float) -> Field:
        if name in ov:
            return np.asarray(ov[name], dtype=np.float64)
        return np.full(shape, default, dtype=np.float64)

    def opt_field(name: str) -> Field | None:
        return np.asarray(ov[name], dtype=np.float64) if name in ov else None

    dry = np.asarray(ov["dry_mask"], dtype=bool) if "dry_mask" in ov else np.ones(shape, dtype=bool)
    terrain = CityTerrain(
        grid=grid,
        height=field("height", 20.0),
        slope=field("slope", 0.02),
        dry_mask=dry,
        water_distance_m=field("water_distance_m", 10_000.0),
        ocean_distance_m=field("ocean_distance_m", 10_000.0),
        ice_thickness_m=opt_field("ice_thickness_m"),
        glacier_regime=spec.glacier_regime,
        storm_exposure=opt_field("storm_exposure"),
    )
    environment = CityEnvironment(
        grid=grid,
        fertility=field("fertility", 0.6),
        wetness=field("wetness", 0.05),
        woodland=field("woodland", 0.10),
        hazard=field("hazard", 0.02),
        aridity=field("aridity", spec.aridity),
        mean_temp_c=field("mean_temp_c", spec.mean_temp_c),
        wind_xy=(3.0, 1.0),
        fungal=opt_field("fungal"),
    )
    civic = CityCivicFields(
        grid=grid,
        road_distance_m=field("road_distance_m", 10_000.0),
        flow=field("flow", 1.0),
        law=field("law", 0.8),
        danger=field("danger", 0.05),
        sanctity=field("sanctity", 0.0),
    )
    return CityGround(
        settlement_id=settlement_id,
        terrain=terrain,
        environment=environment,
        civic=civic,
        water_polygons=spec.water_polygons,
        neighbor_exclusions=spec.neighbor_exclusions,
        selection_bounds=spec.bounds,
        encounters=spec.encounters,
        hard_exclusions=spec.hard_exclusions,
        preserved_groves=spec.preserved_groves,
        spring_points=spec.spring_points,
        cascade_points=spec.cascade_points,
        meltwater_points=spec.meltwater_points,
    )


def _compactness(geom: Geometry) -> float:
    """Isoperimetric quotient 4*pi*A / P^2 (1.0 for a perfect circle)."""
    if geom.is_empty or geom.length <= 0.0:
        return 0.0
    return float(4.0 * pi * geom.area / (geom.length * geom.length))


def _make_all_magic(base_grid: Grid) -> CityMagicInputs:
    """Populate all seven physical magic layers across `base_grid`."""
    shape = (len(base_grid.y), len(base_grid.x))
    zeros_f = np.zeros(shape, dtype=np.float64)
    fire = FireLayer(
        Family(),
        _make_layer_occurrence(base_grid, "fire", "energy", np.full(shape, 0.5)),
        None,
        (),
    )
    veil_opening = Opening(
        identity(TEST_SEED, "open"), identity(TEST_SEED, "tear"), (5_200.0, 5_000.0)
    )
    veil = VeilLayer(Family(), {}, None, (veil_opening,))
    green = GreenwoodLayer(
        Family(),
        _make_layer_occurrence(base_grid, "green", "vitality", np.full(shape, 0.4)),
        None,
    )
    salt = SaltLayer(
        Family(),
        _make_layer_occurrence(base_grid, "salt", "deposit", np.full(shape, 0.35)),
        None,
    )
    hallowed = Sanctuaries(
        Family(),
        _make_layer_occurrence(base_grid, "hallowed", "sanctity", np.full(shape, 0.75)),
        None,
        base_grid,
        np.ones(shape, dtype=bool),
        frozenset(),
    )
    aurora = Aurora(
        base_grid,
        wraps=False,
        incident=np.full(shape, 0.6),
        exposure=zeros_f,
        retained=np.full(shape, 0.45),
        crystal=zeros_f,
        axis=zeros_f,
        rock=np.zeros(shape, dtype=np.int64),
    )
    pressure = Pressure(
        sources=(),
        arrivals=Arrivals(base_grid, wraps=False, rows=np.empty((0, 7), dtype=np.float64)),
        intensity=np.full(shape, 0.42),
        flux_x=zeros_f,
        flux_y=zeros_f,
        opposition=zeros_f,
        absorption=zeros_f,
    )
    return CityMagicInputs(fire, veil, green, salt, hallowed, aurora, pressure)


def test_build_city_ground_edts_magic_and_multimodal_approaches() -> None:
    """build_city_ground samples EDTs, dry mask, all 7 magics, neighbors and all WayKinds."""
    scale = Scale(bounds=WORLD_BOUNDS, quality=Quality.STANDARD, cylindrical=False, latitudes=None)
    base_grid = Grid.cover(WORLD_BOUNDS, 250.0)
    x, _ = base_grid.points()
    heights = np.where(x >= 3_000.0, 20.0 + 0.01 * (x - 3_000.0), -15.0)
    elevation = Elevation(heights, Surface(base_grid, heights))

    # Ocean lies west of x = 3000; land east of x = 3000.
    land_poly = box(3_000.0, 0.0, 12_000.0, 12_000.0)
    continents = Continents(
        seed=TEST_SEED,
        scale=scale,
        land=(Landmass(identity(TEST_SEED, "mainland"), land_poly),),
    )
    river_line = LineString([(5_000.0, 1_500.0), (5_000.0, 8_500.0)])
    lake_poly = box(6_200.0, 5_800.0, 6_800.0, 6_400.0)
    water = _make_water(base_grid, river_lines=(river_line,), lake_polys=(lake_poly,))
    thermal, moisture, atmosphere = _make_climate(base_grid, scale, temp_c=16.0, wind_xy=(5.0, 1.0))
    ecosystems = _make_ecosystems(base_grid, _cover_index("fungi"), fertility=0.72)

    city = _make_settlement("port-city", CITY_CENTER, population=35_000, density_km2=7_000.0)
    neighbor = _make_settlement(
        "neighbor", (7_400.0, 5_000.0), population=12_000, density_km2=6_000.0
    )
    settlements = Settlements(places=Family(subjects=(city, neighbor)))

    all_kinds = tuple(WayKind)
    # Place the 4 overland ways on cardinal bearings (90 deg apart) and 4 non-overland on diagonals.
    way_subjects = tuple(
        _make_way(
            kind.value,
            kind,
            LineString(
                [
                    (
                        CITY_CENTER[0]
                        + 2_800.0 * cos(0.5 * pi * (i % 4) + (0.25 * pi if i >= 4 else 0.0)),
                        CITY_CENTER[1]
                        + 2_800.0 * sin(0.5 * pi * (i % 4) + (0.25 * pi if i >= 4 else 0.0)),
                    ),
                    CITY_CENTER,
                ]
            ),
            (city.id, neighbor.id),
        )
        for i, kind in enumerate(all_kinds)
    )
    ways = Ways(routes=Family(subjects=way_subjects))
    civ = _make_civilization(base_grid, flow_val=2.5, law_val=0.85)

    physical = CityPhysicalInputs(
        elevation,
        continents,
        water,
        ecosystems,
        CityClimateInputs(thermal, moisture, atmosphere),
    )
    social = CitySocialInputs(settlements, ways, civ)
    magic = _make_all_magic(base_grid)

    ground = build_city_ground(city, CITY_BOUNDS, physical, social, magic)

    # Dry mask respects ocean (west of 3000) and lake (6200..6800, 5800..6400).
    assert not ground.is_dry((2_500.0, 5_000.0))
    assert not ground.is_dry((6_500.0, 6_100.0))
    assert ground.is_dry((4_200.0, 5_000.0))

    # Ocean and water EDTs are finite, zero on water, and grow inland.
    assert ground.ocean_distance((2_500.0, 5_000.0)) == 0.0
    assert ground.ocean_distance((4_000.0, 5_000.0)) > 800.0
    assert ground.ocean_distance((5_500.0, 5_000.0)) > ground.ocean_distance((4_000.0, 5_000.0))
    assert ground.water_distance((5_000.0, 5_000.0)) < ground.water_distance((4_200.0, 5_000.0))
    assert np.isfinite(ground.terrain.water_distance_m).all()
    assert np.isfinite(ground.terrain.ocean_distance_m).all()
    assert np.isfinite(ground.civic.road_distance_m).all()

    # Multimodal approaches preserve all 8 WayKinds; road EDT is small at city center.
    found_kinds = {approach.way_kind for approach in ground.approaches}
    assert found_kinds == set(all_kinds)
    assert ground.road_distance(CITY_CENTER) < 250.0
    assert ground.road_distance((7_500.0, 7_500.0)) > ground.road_distance(CITY_CENTER)

    # All 7 magic systems and sanctity sampled cleanly; fungal ecosystem & wind captured.
    assert ground.sanctity_at(CITY_CENTER) > 0.70
    for craft in Craft:
        assert ground.craft_strength(craft, (5_200.0, 5_000.0)) > 0.25
    assert ground.sample_fungal(CITY_CENTER) > 0.50
    assert ground.wind_xy == (5.0, 1.0)
    assert ground.flow_at(CITY_CENTER) > 2.0
    assert ground.law_at(CITY_CENTER) > 0.80
    assert len(ground.neighbor_exclusions) >= 1


def test_build_city_ground_step_scales_continuously_without_hard_clamp() -> None:
    """Grid step scales smoothly with settlement size instead of clamping to fixed metres."""
    scale = Scale(bounds=WORLD_BOUNDS, quality=Quality.STANDARD, cylindrical=False, latitudes=None)
    base_grid = Grid.cover(WORLD_BOUNDS, 500.0)
    heights = np.full((len(base_grid.y), len(base_grid.x)), 25.0, dtype=np.float64)
    continents = Continents(
        seed=TEST_SEED,
        scale=scale,
        land=(Landmass(identity(TEST_SEED, "land"), box(*WORLD_BOUNDS)),),
    )
    thermal, moisture, atmosphere = _make_climate(base_grid, scale)
    physical = CityPhysicalInputs(
        Surface(base_grid, heights),
        continents,
        _make_water(base_grid),
        _make_ecosystems(base_grid, _cover_index("grass")),
        CityClimateInputs(thermal, moisture, atmosphere),
    )
    small = _make_settlement("small", CITY_CENTER, population=5_000, density_km2=12_000.0)
    large = _make_settlement("large", CITY_CENTER, population=250_000, density_km2=4_000.0)
    civ = _make_civilization(base_grid)

    small_ground = build_city_ground(
        small,
        WORLD_BOUNDS,
        physical,
        CitySocialInputs(Settlements(Family(subjects=(small,))), Ways(Family()), civ),
        CityMagicInputs(),
    )
    large_ground = build_city_ground(
        large,
        WORLD_BOUNDS,
        physical,
        CitySocialInputs(Settlements(Family(subjects=(large,))), Ways(Family()), civ),
        CityMagicInputs(),
    )
    # Small settlement steps finer than V2's old 45 m floor; metropolis steps coarser than 140 m cap.
    assert small_ground.step_m < 40.0
    assert large_ground.step_m > 150.0


def test_form_body_stretches_along_road_and_waterfront_and_is_non_circular() -> None:
    """Body stretches along an incoming east-west road & waterfront while staying non-circular."""
    settlement = _make_settlement(
        "riverport", (2_000.0, 2_000.0), population=24_000, density_km2=12_000.0
    )
    spec = _SyntheticGroundSpec(bounds=(0.0, 0.0, 4_000.0, 4_000.0), step_m=50.0)
    grid = Grid.cover(spec.bounds, spec.step_m)
    _, y = grid.points()

    # River along y = 1600..1700 (south of center); highway running east-west at y = 2000.
    water_poly = box(0.0, 1_550.0, 4_000.0, 1_700.0)
    dry_mask = ~((y >= 1_550.0) & (y <= 1_700.0))
    road_dist = np.abs(y - 2_000.0)
    water_dist = np.where(dry_mask, np.minimum(np.abs(y - 1_550.0), np.abs(y - 1_700.0)), 0.0)

    ground = _direct_ground(
        settlement.id,
        _SyntheticGroundSpec(bounds=spec.bounds, step_m=spec.step_m, water_polygons=(water_poly,)),
        overrides={
            "dry_mask": dry_mask,
            "road_distance_m": road_dist,
            "water_distance_m": water_dist,
        },
    )
    body = form_body(ground, settlement, CityLayoutControls(), TEST_SEED)

    assert not body.geometry.is_empty
    assert body.covers((2_000.0, 2_000.0))
    # Never enters the river channel.
    assert body.geometry.intersection(water_poly).area < 1.0
    # Stretches much wider east-west along the highway & waterfront than north-south.
    west, south, east, north = body.geometry.bounds
    assert (east - west) > 1.25 * (north - south)
    # Clearly non-circular organic shape.
    assert _compactness(body.geometry) < 0.92
    assert "approach-corridor" in body.causes
    assert "waterfront-pull" in body.causes


def test_form_body_avoids_cliffs_wetlands_hazards_and_neighbors() -> None:
    """Body deflects away from steep cliffs, wetlands, hazards and neighboring settlement footprints."""
    settlement = _make_settlement(
        "valley-town", (2_000.0, 2_000.0), population=18_000, density_km2=10_000.0
    )
    bounds: Bounds = (0.0, 0.0, 4_000.0, 4_000.0)
    grid = Grid.cover(bounds, 50.0)
    x, y = grid.points()

    # North of y = 2350: sheer cliff; east of x = 2400: deep marsh + beast hazard;
    # west of x = 1550: neighboring town exclusion polygon.
    slope = np.where(y >= 2_350.0, 0.95, 0.02)
    wetness = np.where(x >= 2_400.0, 0.92, 0.05)
    hazard = np.where(x >= 2_400.0, 0.88, 0.02)
    neighbor = box(600.0, 1_400.0, 1_550.0, 2_600.0)

    ground = _direct_ground(
        settlement.id,
        _SyntheticGroundSpec(bounds=bounds, step_m=50.0, neighbor_exclusions=(neighbor,)),
        overrides={"slope": slope, "wetness": wetness, "hazard": hazard},
    )
    body = form_body(ground, settlement, CityLayoutControls(), TEST_SEED)

    # Zero encroachment into the neighboring town's exclusion.
    assert body.geometry.intersection(neighbor).area == 0.0
    # Centroid shifts south-west/south away from northern cliffs and eastern marsh/hazard.
    centroid = body.geometry.centroid
    assert centroid.y < 2_000.0
    assert centroid.x < 2_100.0
    assert "slope-deflection" in body.causes
    assert "wetland-deflection" in body.causes
    assert "hazard-deflection" in body.causes


def test_form_body_scales_smoothly_with_population_and_spread() -> None:
    """Realized body area grows monotonically with population and body_spread."""
    bounds: Bounds = (0.0, 0.0, 6_000.0, 6_000.0)
    center: XY = (3_000.0, 3_000.0)
    small = _make_settlement("town", center, population=12_000, density_km2=10_000.0)
    big = _make_settlement("capital", center, population=60_000, density_km2=10_000.0)

    spec = _SyntheticGroundSpec(bounds=bounds, step_m=60.0)
    small_body = form_body(_direct_ground(small.id, spec), small, CityLayoutControls(), TEST_SEED)
    wide_body = form_body(
        _direct_ground(small.id, spec),
        small,
        CityLayoutControls(body_spread=1.8),
        TEST_SEED,
    )
    big_body = form_body(_direct_ground(big.id, spec), big, CityLayoutControls(), TEST_SEED)

    assert small_body.area_m2 > 0.0
    assert wide_body.area_m2 > small_body.area_m2 * 1.4
    assert big_body.area_m2 > small_body.area_m2 * 3.0


def test_form_body_embraces_hallowed_sanctuary_and_covers_multi_bank_anchors() -> None:
    """Hallowed interiors remain active buildable urban ground and cross-river anchors form banks."""
    bounds: Bounds = (0.0, 0.0, 4_000.0, 4_000.0)
    grid = Grid.cover(bounds, 50.0)
    x, y = grid.points()

    # Hallowed sanctuary occupies the eastern half near center (active inhabited ground!).
    sanctity = np.where((x >= 2_050.0) & (x <= 2_800.0) & (np.abs(y - 2_000.0) <= 500.0), 0.90, 0.0)
    # River splits north bank (center at y=2200) and south bank (anchor at y=1650).
    river = box(0.0, 1_850.0, 4_000.0, 1_950.0)
    dry_mask = ~((y >= 1_850.0) & (y <= 1_950.0))

    settlement = _make_settlement(
        "sanctuary-city", (2_000.0, 2_200.0), population=24_000, density_km2=12_000.0
    )
    ground = _direct_ground(
        settlement.id,
        _SyntheticGroundSpec(bounds=bounds, step_m=50.0, water_polygons=(river,)),
        overrides={"dry_mask": dry_mask, "sanctity": sanctity},
    )
    south_anchor: XY = (2_000.0, 1_650.0)
    body = form_body(ground, settlement, CityLayoutControls(), TEST_SEED, anchors=(south_anchor,))

    # Hallowed interior is covered (not carved out!) and pulls growth eastward.
    assert body.covers((2_300.0, 2_200.0))
    assert body.geometry.centroid.x > 2_000.0
    assert "hallowed-precinct" in body.causes

    # Both banks are occupied, the explicit south-bank anchor is covered, and river stays dry-free.
    assert body.covers((2_000.0, 2_200.0))
    assert body.covers(south_anchor)
    assert len(body.dry_banks) >= 2
    assert body.geometry.intersection(river).area < 1.0
    assert "multi-bank" in body.causes


def test_landlocked_city_near_domain_border_has_no_fake_ocean() -> None:
    """Outskirts margin outside continents.domain never creates fake ocean or waterfront pull."""
    scale = Scale(bounds=WORLD_BOUNDS, quality=Quality.STANDARD, cylindrical=False, latitudes=None)
    base_grid = Grid.cover(WORLD_BOUNDS, 250.0)
    heights = np.full((len(base_grid.y), len(base_grid.x)), 40.0, dtype=np.float64)
    continents = Continents(
        seed=TEST_SEED,
        scale=scale,
        land=(Landmass(identity(TEST_SEED, "inland"), box(*WORLD_BOUNDS)),),
    )
    thermal, moisture, atmosphere = _make_climate(base_grid, scale)
    physical = CityPhysicalInputs(
        Surface(base_grid, heights),
        continents,
        _make_water(base_grid),
        _make_ecosystems(base_grid, _cover_index("grass")),
        CityClimateInputs(thermal, moisture, atmosphere),
    )
    # Selection touches west/south map border so 10% outskirts margin extends to x < 0, y < 0.
    border_bounds: Bounds = (0.0, 0.0, 4_000.0, 4_000.0)
    city = _make_settlement(
        "border-town", (1_500.0, 1_500.0), population=20_000, density_km2=10_000.0
    )
    social = CitySocialInputs(
        Settlements(Family(subjects=(city,))), Ways(Family()), _make_civilization(base_grid)
    )
    ground = build_city_ground(city, border_bounds, physical, social, CityMagicInputs())

    assert ground.water_polygons == ()
    assert ground.terrain.dry_mask.all()
    assert ground.ocean_distance((1_500.0, 1_500.0)) > 10_000.0
    assert ground.water_distance((1_500.0, 1_500.0)) > 10_000.0

    body = form_body(ground, city, CityLayoutControls(), TEST_SEED)
    assert "waterfront-pull" not in body.causes
    assert body.sheltered_water == ()


def test_flat_coastal_port_beside_deep_shelf_has_no_phantom_cliff() -> None:
    """Cross-shoreline seafloor drop does not create phantom coastal cliffs on dry port land."""
    scale = Scale(bounds=WORLD_BOUNDS, quality=Quality.STANDARD, cylindrical=False, latitudes=None)
    base_grid = Grid.cover(WORLD_BOUNDS, 150.0)
    x, _ = base_grid.points()
    # Flat 8 m coastal plain east of x=4000 beside a steep -200 m seafloor shelf west of x=4000.
    heights = np.where(x >= 4_000.0, 8.0, -200.0)
    continents = Continents(
        seed=TEST_SEED,
        scale=scale,
        land=(Landmass(identity(TEST_SEED, "coast"), box(4_000.0, 0.0, 12_000.0, 12_000.0)),),
    )
    thermal, moisture, atmosphere = _make_climate(base_grid, scale)
    physical = CityPhysicalInputs(
        Surface(base_grid, heights),
        continents,
        _make_water(base_grid),
        _make_ecosystems(base_grid, _cover_index("grass")),
        CityClimateInputs(thermal, moisture, atmosphere),
    )
    port = _make_settlement(
        "flat-port", (4_400.0, 5_000.0), population=24_000, density_km2=10_000.0
    )
    social = CitySocialInputs(
        Settlements(Family(subjects=(port,))), Ways(Family()), _make_civilization(base_grid)
    )
    ground = build_city_ground(
        port, (2_500.0, 2_500.0, 7_500.0, 7_500.0), physical, social, CityMagicInputs()
    )

    dry_slopes = ground.terrain.slope[ground.terrain.dry_mask]
    assert float(dry_slopes.max()) < 0.05
    assert ground.sample_slope((4_100.0, 5_000.0)) < 0.02

    body = form_body(ground, port, CityLayoutControls(), TEST_SEED)
    assert "slope-deflection" not in body.causes
    assert "waterfront-pull" in body.causes


def test_settlement_center_in_water_snaps_cleanly_to_dry_land() -> None:
    """A settlement whose nominal centre sits inside water snaps onto dry land without entering water."""
    bounds: Bounds = (0.0, 0.0, 4_000.0, 4_000.0)
    grid = Grid.cover(bounds, 50.0)
    _, y = grid.points()
    water_poly = box(0.0, 1_550.0, 4_000.0, 1_750.0)
    dry_mask = ~((y >= 1_550.0) & (y <= 1_750.0))

    # Nominal centre sits inside the river band.
    wet_center: XY = (2_000.0, 1_650.0)
    settlement = _make_settlement(
        "bridge-town", wet_center, population=20_000, density_km2=10_000.0
    )
    ground = _direct_ground(
        settlement.id,
        _SyntheticGroundSpec(bounds=bounds, step_m=50.0, water_polygons=(water_poly,)),
        overrides={"dry_mask": dry_mask},
    )
    body = form_body(ground, settlement, CityLayoutControls(), TEST_SEED)

    assert not body.geometry.is_empty
    assert body.area_m2 > 0.0
    assert body.geometry.intersection(water_poly).area < 1.0
    assert not body.covers(wet_center)


def test_delta_mouth_arms_dry_arroyo_air_change_and_non_incident_sea_lane() -> None:
    """Delta arms exclude land, dry arroyos do not, air_change_c shifts temp, passing sea lanes filter out."""
    scale = Scale(bounds=WORLD_BOUNDS, quality=Quality.STANDARD, cylindrical=False, latitudes=None)
    base_grid = Grid.cover(WORLD_BOUNDS, 250.0)
    shape = (len(base_grid.y), len(base_grid.x))
    heights = np.full(shape, 15.0, dtype=np.float64)
    continents = Continents(
        seed=TEST_SEED,
        scale=scale,
        land=(Landmass(identity(TEST_SEED, "delta-land"), box(*WORLD_BOUNDS)),),
    )
    # Ephemeral dry arroyo crosses city center; delta arm crosses south of city at y=4200.
    arroyo = LineString([(2_000.0, 5_000.0), (8_000.0, 5_000.0)])
    arm_line = LineString([(2_000.0, 4_200.0), (8_000.0, 4_200.0)])
    arm = Arm(
        identity(TEST_SEED, "arm/0"), arm_line, share=0.6, width=220.0, depth=6.0, terminal=True
    )
    mouth_id = identity(TEST_SEED, "mouth/0")
    mouth = Mouth(
        host=identity(TEST_SEED, "river/host"),
        receiver=identity(TEST_SEED, "sea/recv"),
        outlet="ocean",
        form="delta",
        stage=0.0,
        delivered=100.0,
        retained=60.0,
        exposure=0.2,
        drift=0.1,
        discharge=300.0,
        forming=300.0,
        arms=(arm,),
        approach=arm_line,
        gain=Polygon(),
        loss=Polygon(),
        sediment=50.0,
    )
    mouth_subj = Subject(
        mouth_id, Point(5_000.0, 4_200.0), Radii(1000.0, 1000.0), mouth, body=arm.channel
    )
    water = _make_water(base_grid, river_lines=(arroyo,), river_regime="dry", mouths=(mouth_subj,))
    thermal, moisture, atmosphere = _make_climate(base_grid, scale, temp_c=14.0)
    physical = CityPhysicalInputs(
        Surface(base_grid, heights),
        continents,
        water,
        _make_ecosystems(base_grid, _cover_index("grass")),
        CityClimateInputs(
            thermal, moisture, atmosphere, air_change_c=np.full(shape, 3.5, dtype=np.float64)
        ),
    )

    city = _make_settlement("delta-city", CITY_CENTER, population=30_000, density_km2=8_000.0)
    other_a = _make_settlement("port-a", (1_000.0, 5_000.0))
    other_b = _make_settlement("port-b", (11_000.0, 5_000.0))
    passing_sea_lane = _make_way(
        "passing-ocean",
        WayKind.OCEAN_LANE,
        LineString([(1_000.0, 5_000.0), (11_000.0, 5_000.0)]),
        (other_a.id, other_b.id),
    )
    incident_sea_lane = _make_way(
        "local-coastal",
        WayKind.COASTAL_LANE,
        LineString([(2_000.0, 5_000.0), CITY_CENTER]),
        (city.id, other_a.id),
    )
    social = CitySocialInputs(
        Settlements(Family(subjects=(city, other_a, other_b))),
        Ways(Family(subjects=(passing_sea_lane, incident_sea_lane))),
        _make_civilization(base_grid),
    )
    ground = build_city_ground(city, CITY_BOUNDS, physical, social, CityMagicInputs())

    # Delta arm is wet water; ephemeral dry arroyo at CITY_CENTER stays dry.
    assert not ground.is_dry((5_000.0, 4_200.0))
    assert ground.water_distance((5_000.0, 4_200.0)) == 0.0
    assert ground.is_dry(CITY_CENTER)
    assert ground.water_distance(CITY_CENTER) > 500.0

    # air_change_c (+3.5 C over 14.0 C base) applied cleanly.
    assert ground.sample_temp_c(CITY_CENTER) > 17.0

    # Non-incident offshore ocean lane filtered out; incident coastal lane retained.
    approach_ids = {approach.way_id for approach in ground.approaches}
    assert passing_sea_lane.id not in approach_ids
    assert incident_sea_lane.id in approach_ids


def test_offshore_islet_anchor_spills_onto_nearby_mainland_shore() -> None:
    """When coastline refinement leaves an anchor nearest a tiny islet, body spills onto mainland."""
    city = _make_settlement("bay-metro", CITY_CENTER, population=120_000, density_km2=6_000.0)
    grid = Grid.cover(CITY_BOUNDS, 120.0)
    xx, yy = grid.points()
    # Center (5000, 5000) lies in open bay; tiny 1-cell islet sits at (5000, 5360),
    # while broad mainland shore starts south at y <= 4400.
    islet = (np.abs(xx - 5_000.0) <= 65.0) & (np.abs(yy - 5_360.0) <= 65.0)
    mainland = yy <= 4_400.0
    dry = np.asarray(islet | mainland, dtype=bool)
    shape = dry.shape
    zeros = np.zeros(shape, dtype=np.float64)
    ocean_poly = box(2_000.0, 4_400.0, 8_000.0, 8_000.0).difference(
        box(4_935.0, 5_295.0, 5_065.0, 5_425.0)
    )
    terrain = CityTerrain(
        grid=grid,
        height=np.where(dry, 20.0, -10.0),
        slope=zeros,
        dry_mask=dry,
        water_distance_m=np.where(dry, 120.0, 0.0),
        ocean_distance_m=np.where(dry, 120.0, 0.0),
    )
    env = CityEnvironment(
        grid=grid,
        fertility=np.full(shape, 0.6, dtype=np.float64),
        wetness=zeros,
        woodland=zeros,
        hazard=zeros,
        aridity=np.full(shape, 0.2, dtype=np.float64),
        mean_temp_c=np.full(shape, 16.0, dtype=np.float64),
        wind_xy=(2.0, 1.0),
    )
    civic = CityCivicFields(
        grid=grid,
        road_distance_m=np.full(shape, 500.0, dtype=np.float64),
        flow=np.full(shape, 15.0, dtype=np.float64),
        law=np.full(shape, 0.7, dtype=np.float64),
        danger=zeros,
        sanctity=zeros,
    )
    ground = CityGround(
        settlement_id=city.id,
        terrain=terrain,
        environment=env,
        civic=civic,
        water_polygons=(ocean_poly,),
        selection_bounds=CITY_BOUNDS,
    )

    body = form_body(ground, city, CityLayoutControls(), TEST_SEED)
    # Without spillover, body collapses to the ~0.015 km2 islet; with spillover it fills mainland.
    assert body.area_m2 > 5_000_000.0
    assert len(body.dry_banks) >= 2


def test_approach_consolidation_bundles_parallel_rays_and_drops_distant_bypasses() -> None:
    """Narrow-bearing parallel overland rays consolidate into trunk corridors and drop far bypasses."""
    scale = Scale(bounds=WORLD_BOUNDS, quality=Quality.STANDARD, cylindrical=False, latitudes=None)
    base_grid = Grid.cover(WORLD_BOUNDS, 250.0)
    heights = np.full((len(base_grid.y), len(base_grid.x)), 30.0, dtype=np.float64)
    continents = Continents(
        seed=TEST_SEED,
        scale=scale,
        land=(Landmass(identity(TEST_SEED, "plain"), box(*WORLD_BOUNDS)),),
    )
    thermal, moisture, atmosphere = _make_climate(base_grid, scale)
    physical = CityPhysicalInputs(
        Surface(base_grid, heights),
        continents,
        _make_water(base_grid),
        _make_ecosystems(base_grid, _cover_index("grass")),
        CityClimateInputs(thermal, moisture, atmosphere),
    )

    city = _make_settlement("hub", CITY_CENTER, population=25_000, density_km2=10_000.0)
    other_a = _make_settlement("town-a", (1_000.0, 5_000.0))
    other_b = _make_settlement("town-b", (9_000.0, 5_000.0))

    # Three tight bundles of 4 parallel overland rays each (12 total, 5-15 deg apart per bundle).
    bundle_angles_deg = (
        (0.0, 6.0, 12.0, -7.0),
        (125.0, 132.0, 139.0, 118.0),
        (240.0, 248.0, 255.0, 233.0),
    )
    way_list: list[Subject[Way]] = []
    primary_ids: list[UUID] = []
    for b_idx, angles in enumerate(bundle_angles_deg):
        for r_idx, deg in enumerate(angles):
            rad = deg * pi / 180.0
            outer = (CITY_CENTER[0] + 4_500.0 * cos(rad), CITY_CENTER[1] + 4_500.0 * sin(rad))
            way = _make_way(
                f"bundle-{b_idx}-{r_idx}",
                WayKind.IMPERIAL_HIGHWAY if r_idx == 0 else WayKind.TRADE_ROAD,
                LineString([outer, CITY_CENTER]),
                (city.id, other_a.id),
                _WayAttrs(
                    traffic=120.0 - 20.0 * r_idx,
                    quality=0.9 - 0.1 * r_idx,
                    goods=(f"good-{b_idx}-{r_idx}",),
                ),
            )
            way_list.append(way)
            if r_idx == 0:
                primary_ids.append(way.id)

    # Two distant non-incident bypass roads passing ~1.8 km outside city center (> 1.25 * radius).
    far_bypass_north = _make_way(
        "far-bypass-north",
        WayKind.COUNTRY_ROAD,
        LineString([(1_000.0, 6_800.0), (9_000.0, 6_800.0)]),
        (other_a.id, other_b.id),
        _WayAttrs(traffic=200.0, goods=("bypass-contraband",)),
    )
    far_bypass_south = _make_way(
        "far-bypass-south",
        WayKind.TRADE_ROAD,
        LineString([(1_000.0, 3_200.0), (9_000.0, 3_200.0)]),
        (other_a.id, other_b.id),
        _WayAttrs(traffic=180.0, goods=("bypass-ore",)),
    )
    # Non-overland incident coastal lane stays untouched.
    coastal = _make_way(
        "coastal-in",
        WayKind.COASTAL_LANE,
        LineString([(1_000.0, 5_000.0), CITY_CENTER]),
        (city.id, other_a.id),
        _WayAttrs(traffic=80.0, goods=("salted-fish",)),
    )
    way_list.extend((far_bypass_north, far_bypass_south, coastal))

    social = CitySocialInputs(
        Settlements(Family(subjects=(city, other_a, other_b))),
        Ways(Family(subjects=tuple(way_list))),
        _make_civilization(base_grid),
    )
    ground = build_city_ground(city, WORLD_BOUNDS, physical, social, CityMagicInputs())

    overland = [app for app in ground.approaches if app.way_kind in OVERLAND_WAY_KINDS]
    non_overland = [app for app in ground.approaches if app.way_kind not in OVERLAND_WAY_KINDS]

    # 12 parallel rays + 2 distant bypasses collapse cleanly into 3 trunk corridors.
    assert len(overland) == 3
    assert {app.way_id for app in overland} == set(primary_ids)
    assert len(non_overland) == 1
    assert non_overland[0].way_id == coastal.id

    # Distant bypass roads and their goods are completely excluded.
    all_goods = {g for app in ground.approaches for g in app.goods}
    assert "bypass-contraband" not in all_goods
    assert "bypass-ore" not in all_goods

    # Combined traffic and union of goods are preserved on each consolidated trunk.
    grid_box = box(
        float(ground.grid.x.item(0)) - 0.5 * ground.step_m,
        float(ground.grid.y.item(0)) - 0.5 * ground.step_m,
        float(ground.grid.x.item(-1)) + 0.5 * ground.step_m,
        float(ground.grid.y.item(-1)) + 0.5 * ground.step_m,
    )
    for app in overland:
        assert app.traffic > 120.0
        assert len(app.goods) == 4
        # Entry point cleanly reaches the outer window edge rather than terminating mid-grid.
        assert Point(app.entry_point).distance(grid_box.boundary) <= ground.step_m


def test_form_body_fills_small_dry_interior_holes_while_keeping_lakes_and_cliffs_open() -> None:
    """Small accidental dry pockets inside body are filled; real lakes and sheer cliffs stay open."""
    bounds: Bounds = (0.0, 0.0, 4_000.0, 4_000.0)
    grid = Grid.cover(bounds, 40.0)
    x, y = grid.points()

    # City center at (2000, 2000), large enough to enclose three interior features:
    # 1) Small dry unfavored pocket at (2320, 2000) (mild slope + extreme wetness/hazard -> wrapped around)
    # 2) Real pond/lake at (1680, 2000) in water_polygons & dry_mask=False
    # 3) Genuine steep cliff crag at (2000, 2320) with slope >= BODY_STEEP_BAR_GRADE (0.85)
    dry_pocket = ((x - 2_320.0) ** 2 + (y - 2_000.0) ** 2) <= 95.0**2
    lake_poly = Point(1_680.0, 2_000.0).buffer(95.0)
    lake_mask = ((x - 1_680.0) ** 2 + (y - 2_000.0) ** 2) <= 95.0**2
    cliff_mask = ((x - 2_000.0) ** 2 + (y - 2_320.0) ** 2) <= 115.0**2

    slope = np.where(cliff_mask, 1.10, np.where(dry_pocket, 0.72, 0.02))
    wetness = np.where(dry_pocket, 1.0, 0.03)
    hazard = np.where(dry_pocket, 1.0, 0.02)
    dry_mask = ~lake_mask

    settlement = _make_settlement(
        "crater-test", (2_000.0, 2_000.0), population=55_000, density_km2=10_000.0
    )
    ground = _direct_ground(
        settlement.id,
        _SyntheticGroundSpec(bounds=bounds, step_m=40.0, water_polygons=(lake_poly,)),
        overrides={
            "dry_mask": dry_mask,
            "slope": slope,
            "wetness": wetness,
            "hazard": hazard,
        },
    )
    body = form_body(ground, settlement, CityLayoutControls(), TEST_SEED)

    assert not body.geometry.is_empty
    # Small dry pocket inside the city body is cleanly closed.
    assert body.covers((2_320.0, 2_000.0))
    # Real lake stays open (zero water encroachment).
    assert not body.covers((1_680.0, 2_000.0))
    assert body.geometry.intersection(lake_poly).area < 1.0
    # Genuine sheer cliff crag (slope >= BODY_STEEP_BAR_GRADE) stays open.
    assert not body.covers((2_000.0, 2_320.0))


def test_deep_canyon_sheer_walls_keep_body_on_canyon_floor() -> None:
    """Sheer 260 m canyon cliffs block vertical teleporting and stretch body along the floor."""
    bounds: Bounds = (0.0, 0.0, 6_000.0, 4_000.0)
    grid = Grid.cover(bounds, 50.0)
    _, y = grid.points()

    # Flat canyon floor y in (1750, 2250); sheer 260 m cliff walls at [1550, 1750] and [2250, 2450];
    # broad flat upper plateaus beyond y <= 1550 and y >= 2450.
    in_cliff = ((y >= 1_550.0) & (y <= 1_750.0)) | ((y >= 2_250.0) & (y <= 2_450.0))
    on_plateau = (y < 1_550.0) | (y > 2_450.0)
    height = np.where(on_plateau, 270.0, np.where(in_cliff, 140.0, 10.0))
    slope = np.where(in_cliff, BODY_STEEP_BAR_GRADE + 0.55, 0.02)

    settlement = _make_settlement(
        "canyon-city", (3_000.0, 2_000.0), population=36_000, density_km2=10_000.0
    )
    ground = _direct_ground(
        settlement.id,
        _SyntheticGroundSpec(bounds=bounds, step_m=50.0),
        overrides={"height": height, "slope": slope},
    )
    body = form_body(ground, settlement, CityLayoutControls(), TEST_SEED)

    assert not body.geometry.is_empty
    assert body.covers((3_000.0, 2_000.0))
    north_plateau = box(0.0, 2_450.0, 6_000.0, 4_000.0)
    south_plateau = box(0.0, 0.0, 6_000.0, 1_550.0)
    # Zero teleportation onto the 260 m plateaus above the sheer canyon walls.
    assert body.geometry.intersection(north_plateau).area == 0.0
    assert body.geometry.intersection(south_plateau).area == 0.0
    west, south, east, north = body.geometry.bounds
    assert (east - west) > 2.0 * (north - south)
    assert "slope-deflection" in body.causes

    # Fallback: if the settlement centre itself sits on steep ground, body is never empty.
    perched = _make_settlement("cliff-perch", (3_000.0, 2_350.0), population=12_000)
    perched_ground = _direct_ground(
        perched.id,
        _SyntheticGroundSpec(bounds=bounds, step_m=50.0),
        overrides={"height": height, "slope": np.full_like(slope, BODY_STEEP_BAR_GRADE + 0.3)},
    )
    perched_body = form_body(perched_ground, perched, CityLayoutControls(), TEST_SEED)
    assert not perched_body.geometry.is_empty
    assert perched_body.area_m2 > 0.0


def test_hard_exclusions_carved_out_and_never_refilled_by_hole_filling() -> None:
    """Glacier terminus, veil opening, plunge pool and fire vent stay strictly excluded."""
    bounds: Bounds = (0.0, 0.0, 4_000.0, 4_000.0)
    glacier_face = Point(2_000.0, 2_380.0).buffer(110.0)
    veil_eye = Point(2_340.0, 2_000.0).buffer(95.0)
    plunge_pool = Point(1_660.0, 2_000.0).buffer(95.0)
    fire_vent = Point(2_000.0, 1_640.0).buffer(95.0)
    hard_exclusions = (glacier_face, veil_eye, plunge_pool, fire_vent)
    encounters = (
        SiteEncounter(
            "glacier",
            "glacier:terminus",
            glacier_face,
            0.9,
            glacier_profile("glacier", GlacierRegime.TERMINUS),
        ),
        SiteEncounter("magic", "veil:opening", veil_eye, 0.9, magic_profile("veil", "opening")),
        SiteEncounter("cascade", "waterfall", plunge_pool, 0.9, cascade_profile("waterfall")),
        SiteEncounter("magic", "fire:vent", fire_vent, 0.9, magic_profile("fire", "vent")),
    )

    settlement = _make_settlement(
        "rift-haven", (2_000.0, 2_000.0), population=60_000, density_km2=10_000.0
    )
    ground = _direct_ground(
        settlement.id,
        _SyntheticGroundSpec(
            bounds=bounds,
            step_m=40.0,
            encounters=encounters,
            hard_exclusions=hard_exclusions,
        ),
    )
    body = form_body(ground, settlement, CityLayoutControls(), TEST_SEED)

    assert not body.geometry.is_empty
    assert body.covers((2_000.0, 2_000.0))
    for excl in hard_exclusions:
        assert body.geometry.intersection(excl).area == 0.0
        rep = excl.representative_point()
        assert not body.covers((float(rep.x), float(rep.y)))
    for cause in ("glacier-terminus", "veil-opening", "waterfall-brink", "ember-vent"):
        assert cause in body.causes


def test_fungal_canopy_groves_oasis_springs_and_storm_exposure_shape_body() -> None:
    """Dense fungal groves deflect growth, arid springs tighten oases, storms shift leeward."""
    bounds: Bounds = (0.0, 0.0, 4_000.0, 4_000.0)
    grid = Grid.cover(bounds, 50.0)
    x, _ = grid.points()
    center: XY = (2_000.0, 2_000.0)

    # 1) Dense giant fungal groves east of center vs lighter clearing west of center.
    east_grove = box(2_120.0, 1_550.0, 2_900.0, 2_450.0)
    fungal_field = np.where(x >= 2_100.0, 0.88, 0.35)
    fungal_city = _make_settlement("spore-haven", center, population=24_000, density_km2=10_000.0)
    fungal_ground = _direct_ground(
        fungal_city.id,
        _SyntheticGroundSpec(
            bounds=bounds,
            step_m=50.0,
            encounters=(
                SiteEncounter(
                    "ecosystem", "mushroom", east_grove, 0.9, ecosystem_profile("mushroom")
                ),
            ),
            preserved_groves=(east_grove,),
        ),
        overrides={"fungal": fungal_field},
    )
    fungal_body = form_body(fungal_ground, fungal_city, CityLayoutControls(), TEST_SEED)
    west_clearing = box(1_100.0, 1_550.0, 1_880.0, 2_450.0)
    assert fungal_body.geometry.centroid.x < center[0] - 60.0
    assert fungal_body.geometry.intersection(west_clearing).area > (
        fungal_body.geometry.intersection(east_grove).area * 1.4
    )
    assert _compactness(fungal_body.geometry) < 0.92
    assert "fungal-clearings" in fungal_body.causes

    # 2) Arid desert spring oasis pulls growth tightly around the irrigated spring point.
    spring_pt: XY = (2_280.0, 2_000.0)
    oasis_city = _make_settlement("oasis-town", center, population=18_000, density_km2=10_000.0)
    oasis_ground = _direct_ground(
        oasis_city.id,
        _SyntheticGroundSpec(
            bounds=bounds,
            step_m=50.0,
            aridity=0.88,
            mean_temp_c=30.0,
            encounters=(
                SiteEncounter(
                    "spring", "resurgence", Point(spring_pt), 0.95, spring_profile("resurgence")
                ),
            ),
            spring_points=(spring_pt,),
        ),
    )
    barren_ground = _direct_ground(
        oasis_city.id,
        _SyntheticGroundSpec(bounds=bounds, step_m=50.0, aridity=0.88, mean_temp_c=30.0),
    )
    oasis_body = form_body(oasis_ground, oasis_city, CityLayoutControls(), TEST_SEED)
    barren_body = form_body(barren_ground, oasis_city, CityLayoutControls(), TEST_SEED)
    assert oasis_body.geometry.centroid.x > barren_body.geometry.centroid.x + 60.0
    assert "oasis-spring" in oasis_body.causes

    # 3) Storm-battered western headland shifts coastal city into sheltered eastern leeward cove.
    storm_field = np.clip((2_200.0 - x) / 600.0, 0.0, 1.0)
    storm_city = _make_settlement("leeward-port", center, population=20_000, density_km2=10_000.0)
    storm_ground = _direct_ground(
        storm_city.id,
        _SyntheticGroundSpec(bounds=bounds, step_m=50.0),
        overrides={"storm_exposure": storm_field},
    )
    calm_ground = _direct_ground(
        storm_city.id,
        _SyntheticGroundSpec(bounds=bounds, step_m=50.0),
    )
    storm_body = form_body(storm_ground, storm_city, CityLayoutControls(), TEST_SEED)
    calm_body = form_body(calm_ground, storm_city, CityLayoutControls(), TEST_SEED)
    assert storm_body.geometry.centroid.x > calm_body.geometry.centroid.x + 50.0
    assert "storm-shelter" in storm_body.causes


def test_glacier_regimes_produce_distinct_body_shapes_and_causes() -> None:
    """TERMINUS, ON_ICE and SUBGLACIAL regimes yield distinct geometries and regime causes."""
    bounds: Bounds = (0.0, 0.0, 4_000.0, 4_000.0)
    grid = Grid.cover(bounds, 50.0)
    x, y = grid.points()
    center: XY = (2_000.0, 2_000.0)
    city = _make_settlement("frost-hold", center, population=24_000, density_km2=10_000.0)

    # 1) TERMINUS: ice front blocks north (y >= 2200) while meltwater portal pulls east.
    ice_front = box(0.0, 2_200.0, 4_000.0, 4_000.0)
    terminus_ground = _direct_ground(
        city.id,
        _SyntheticGroundSpec(
            bounds=bounds,
            step_m=50.0,
            mean_temp_c=-6.0,
            glacier_regime=GlacierRegime.TERMINUS,
            encounters=(
                SiteEncounter(
                    "glacier",
                    "glacier:terminus",
                    ice_front,
                    0.9,
                    glacier_profile("glacier", GlacierRegime.TERMINUS),
                ),
            ),
            hard_exclusions=(ice_front,),
            meltwater_points=((2_550.0, 1_950.0),),
        ),
    )
    terminus_body = form_body(terminus_ground, city, CityLayoutControls(), TEST_SEED)
    assert terminus_body.geometry.intersection(ice_front).area == 0.0
    assert terminus_body.geometry.centroid.y < 2_000.0
    assert "glacier-terminus" in terminus_body.causes

    # 2) ON_ICE: crevasse shear zone east of x=2200 pushes compact thermal body onto flat ice west.
    crevasse_slope = np.where(x >= 2_200.0, 0.45, 0.02)
    on_ice_ground = _direct_ground(
        city.id,
        _SyntheticGroundSpec(
            bounds=bounds,
            step_m=50.0,
            mean_temp_c=-12.0,
            glacier_regime=GlacierRegime.ON_ICE,
            encounters=(
                SiteEncounter(
                    "glacier",
                    "glacier:on-ice",
                    box(*bounds),
                    0.9,
                    glacier_profile("glacier", GlacierRegime.ON_ICE),
                ),
            ),
        ),
        overrides={"slope": crevasse_slope, "ice_thickness_m": np.full_like(x, 120.0)},
    )
    on_ice_body = form_body(on_ice_ground, city, CityLayoutControls(), TEST_SEED)
    assert on_ice_body.geometry.centroid.x < center[0] - 40.0
    assert "glacier-top" in on_ice_body.causes

    # 3) SUBGLACIAL: tunnels beneath steep overlying ice (slope >= BODY_STEEP_BAR_GRADE)
    #    toward a thick-ice basal meltwater portal at (2350, 2350).
    steep_overburden = np.where(y >= 2_100.0, BODY_STEEP_BAR_GRADE + 0.35, 0.03)
    thick_ice = np.where(y >= 2_100.0, 160.0, 60.0)
    subglacial_ground = _direct_ground(
        city.id,
        _SyntheticGroundSpec(
            bounds=bounds,
            step_m=50.0,
            mean_temp_c=-14.0,
            glacier_regime=GlacierRegime.SUBGLACIAL,
            encounters=(
                SiteEncounter(
                    "glacier",
                    "glacier:subglacial",
                    box(*bounds),
                    0.95,
                    glacier_profile("glacier", GlacierRegime.SUBGLACIAL),
                ),
            ),
            meltwater_points=((2_300.0, 2_320.0),),
        ),
        overrides={"slope": steep_overburden, "ice_thickness_m": thick_ice},
    )
    subglacial_body = form_body(subglacial_ground, city, CityLayoutControls(), TEST_SEED)
    # Unlike non-subglacial regimes, subglacial caverns expand directly beneath the steep ice slope.
    assert subglacial_body.geometry.centroid.y > terminus_body.geometry.centroid.y + 150.0
    assert subglacial_body.geometry.bounds[3] > 2_250.0
    assert "subglacial-cavern" in subglacial_body.causes
    # Distinct shapes across all three regimes.
    assert terminus_body.geometry.symmetric_difference(on_ice_body.geometry).area > 100_000.0
    assert on_ice_body.geometry.symmetric_difference(subglacial_body.geometry).area > 100_000.0


def test_open_crossroads_breathes_wider_and_diffuses_along_roads_vs_compact_fortress() -> None:
    """Unconstrained fertile crossroads breathes wider with road ribbons than a compact fortress."""
    bounds: Bounds = (0.0, 0.0, 6_000.0, 6_000.0)
    center: XY = (3_000.0, 3_000.0)
    grid = Grid.cover(bounds, 50.0)
    x, y = grid.points()
    # Two perpendicular regional highways crossing at center (E-W and N-S).
    road_dist = np.minimum(np.abs(x - center[0]), np.abs(y - center[1]))

    open_city = _make_settlement(
        "verdant-crossroads",
        center,
        population=24_000,
        density_km2=10_000.0,
        built_character="terraced garden wards along radial trade highways",
    )
    fortress_uid = identity(TEST_SEED, "settlement/iron-keep")
    fortress_domain = Settlement(
        id=fortress_uid,
        name="Iron Keep",
        tier=SettlementTier.CITY,
        role=SettlementRole.FORTRESS,
        secondary_roles=(),
        population=24_000,
        density_km2=10_000.0,
        urban_capable=True,
        catchment_km=25.0,
        supports=SiteSupports(defense=0.9),
        causes=(),
        built_character="curtain wall citadel and compact barracks",
    )
    fortress_city = known_settlement(fortress_domain, Point(center[0], center[1]), pinned=False)

    open_ground = _direct_ground(
        open_city.id,
        _SyntheticGroundSpec(bounds=bounds, step_m=50.0, aridity=0.15, mean_temp_c=16.0),
        overrides={
            "fertility": np.full_like(x, 0.85),
            "road_distance_m": road_dist,
        },
    )
    fortress_ground = _direct_ground(
        fortress_city.id,
        _SyntheticGroundSpec(bounds=bounds, step_m=50.0, aridity=0.15, mean_temp_c=16.0),
        overrides={
            "fertility": np.full_like(x, 0.85),
            "road_distance_m": np.full_like(x, 10_000.0),
        },
    )

    open_body = form_body(open_ground, open_city, CityLayoutControls(), TEST_SEED)
    fort_body = form_body(fortress_ground, fortress_city, CityLayoutControls(), TEST_SEED)

    # Open fertile crossroads breathes significantly larger than a compact fortress of identical pop.
    assert open_body.area_m2 > fort_body.area_m2 * 1.25
    # Road-corridor ribbon diffusion produces a clearly non-circular starry silhouette.
    assert _compactness(open_body.geometry) < 0.78
    west, south, east, north = open_body.geometry.bounds
    assert max(east - west, north - south) > 2.3 * open_body.characteristic_radius_m
