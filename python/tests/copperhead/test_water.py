"""Directed rivers and lake stages on small, explicit beds."""

from dataclasses import replace

import numpy as np
import pytest
import shapely as geo
from worlds import chart

from atlas.generation import checkpoint
from atlas.generation.controls import RiversLakes
from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.catalogues.magic import greenwood
from atlas.generation.copperhead.catalogues.water import YEAR, Controls
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import water
from atlas.generation.copperhead.processes.water.routing import join_diagonals
from atlas.generation.copperhead.processes.world import Run
from atlas.generation.copperhead.products.continents import Water as Sea
from atlas.generation.copperhead.products.ice import Meltwater
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.products.water import Water
from atlas.generation.geology_editor import water_controls
from atlas.generation.geology_features import drainage

GRID = Grid.cover((0, -5500, 25000, 5500), 1000)
X, Y = GRID.points()
ZERO = np.zeros_like(X)
SOURCE = identity(7, "ice")


def bed(z: Field, grid: Grid = GRID) -> water.Ground:
    return water.Ground(
        Surface(grid, z), z < 0, np.zeros_like(z, dtype=bool), np.zeros_like(z), wraps=False
    )


def climate(q: float) -> water.Supply:
    return water.Supply(ZERO, ZERO + 17, ZERO, (Meltwater(SOURCE, (2500, 0), q * YEAR),), ZERO)


def solve(
    ground: water.Ground, supply: water.Supply, parent: Water | None = None, seed: int = 7
) -> Water:
    inputs = water.Inputs(seed, chart(ground.grid), Controls())
    return water.solve(inputs, ground, supply, parent)


def valley(grade: float = 0.002) -> Field:
    return (23500 - X) * grade + abs(Y) * 0.08


def basin() -> water.Ground:
    return bed(
        np.where((X > 6500) & (X < 13500), np.abs(X - 9500) * 0.002 + np.abs(Y) * 0.009, valley())
    )


def test_lake_fills_to_sill_before_passing_water_and_links_to_river() -> None:
    ground = basin()
    dry = solve(ground, climate(0.0))
    assert not dry.lakes.resolved
    low = solve(ground, climate(0.09))
    high = solve(ground, climate(4.0))
    lake = high.lakes.resolved[0]
    pool = lake.domain
    salt = low.lakes.resolved[0].domain
    assert salt.saline
    assert salt.stage_m < salt.sill_m
    assert salt.outlet is None
    assert salt.outflow == 0
    assert pool.depth_m > salt.depth_m + 5
    assert pool.stage_m == pool.sill_m
    assert pool.outflow > 2
    assert not pool.saline
    assert pool.outlet is not None
    assert high.drainage.discharge.reshape(X.shape)[5, -1] > 2
    assert low.drainage.discharge.reshape(X.shape)[5, -1] == 0
    inlet = next(r for r in high.rivers.resolved if r.domain.downstream == lake.id)
    assert inlet.geometry.distance(lake.geometry) < 0.01
    assert any(r.domain.outlet == "marine" for r in high.rivers.resolved)
    saved = checkpoint.decode(checkpoint.encode(high))
    assert isinstance(saved, Water)
    marks = {m.id: m for m in drainage(saved)}
    assert {m.kind for m in marks.values()} == {"river", "lake"}
    outlet = dict(marks[lake.id].links)["outlet"]
    assert marks[outlet].geometry.distance(lake.geometry) < 0.01
    assert dict(marks[inlet.id].links)["drains-into"] == lake.id


def test_closed_upper_lake_cannot_supply_a_lower_basin() -> None:
    z = valley()
    z[5, 6:10] = 3
    z[5, 15:18] = 2
    dry = solve(bed(z), climate(0.05))
    assert dry.drainage.depth[5, 16] == 0
    wet = solve(bed(z), climate(0.18))
    assert wet.drainage.depth[5, 16] > 0
    assert wet.drainage.discharge.reshape(X.shape)[5, -1] == 0


def test_retained_snow_is_not_runoff_and_bed_leakage_reduces_flow() -> None:
    full = replace(climate(1), rain_mm=ZERO + 1500)
    ground = bed(valley())
    wet = solve(ground, full)
    snow = solve(ground, replace(full, retained_m=ZERO + 1.5))
    porous = solve(replace(ground, permeability=ZERO + 0.8), climate(1))
    trunk = snow.rivers.resolved[0].domain
    assert 0.99 < trunk.discharge < 1.01
    assert wet.drainage.discharge.max() > 2 * trunk.discharge
    assert porous.drainage.discharge.reshape(X.shape)[5, -1] < 0.6


def test_crop_inherits_discharge_and_identity_even_between_two_samples() -> None:
    parent = solve(bed(valley()), climate(4))
    grid = Grid.cover((10700, -350, 11300, 350), 100)
    x, y = grid.points()
    dry = np.zeros_like(x)
    ground = bed((23500 - x) * 0.002 + abs(y) * 0.08, grid)
    child = solve(ground, water.Supply(dry, dry, dry, (), dry), parent)
    river = child.rivers.resolved[0]
    assert river.id == parent.rivers.resolved[0].id
    assert river.domain.discharge > 3.9
    assert river.domain.outlet == "external"
    assert river.geometry.bounds[2] - river.geometry.bounds[0] >= 500


def test_river_and_lake_forms_change_real_geometry_across_seeds() -> None:
    a = solve(basin(), climate(5))
    b = solve(basin(), climate(5), seed=91)
    ponds = [s.lakes.resolved[0].geometry for s in (a, b)]
    assert ponds[0].symmetric_difference(ponds[1]).area > 0.03 * ponds[0].area
    assert all(p.is_valid and p.contains(geo.Point(9500, 0)) for p in ponds)
    gentle = solve(bed(valley(0.0005)), climate(5)).rivers.resolved[0]
    steep = solve(bed(valley(0.025)), climate(5)).rivers.resolved[0]
    other = solve(bed(valley(0.0005)), climate(5), seed=91).rivers.resolved[0]
    assert steep.domain.form != gentle.domain.form
    assert gentle.geometry.hausdorff_distance(other.geometry) > 150
    assert gentle.geometry.length > steep.geometry.length
    assert gentle.domain.dimensions[0] > steep.domain.dimensions[0]


def test_seam_wraps_and_sanctuary_blocks_the_shortcut() -> None:
    z = np.minimum(X, 25000 - X) * 0.005 + abs(Y) * 0.01
    z[5, -1] = -1
    wrapped = replace(bed(z), wraps=True)
    result = solve(wrapped, climate(2))
    assert result.drainage.discharge.reshape(X.shape)[5, -1] > 1
    ward = replace(wrapped, barrier=(X < 1000) & (abs(Y) < 2000))
    guarded = solve(ward, climate(2))
    assert not guarded.drainage.discharge.reshape(X.shape)[ward.barrier].any()
    assert np.max(guarded.drainage.depth) > 0


def test_a_crop_inside_a_lake_holds_the_external_stage_and_identity() -> None:
    parent = solve(basin(), climate(4))
    grid = Grid.cover((8800, -600, 10200, 600), 100)
    x, y = grid.points()
    dry = np.zeros_like(x)
    crop = bed(abs(x - 9500) * 0.002 + abs(y) * 0.009, grid)
    child = solve(crop, water.Supply(dry, dry, dry, (), dry), parent)
    lake = child.lakes.resolved[0]
    original = parent.lakes.resolved[0]
    assert lake.id == original.id
    assert abs(lake.domain.stage_m - original.domain.stage_m) < 0.5
    assert child.drainage.depth.min() > 5
    assert lake.domain.saline == original.domain.saline


def test_large_overflow_breaches_a_weak_sill_but_resistant_bed_holds() -> None:
    ground = basin()
    flood = climate(28)
    cut = solve(ground, flood)
    hard = solve(replace(ground, resistance=ZERO + 3), flood)
    assert hard.lakes.resolved
    assert not cut.lakes.resolved
    assert cut.rivers.resolved[0].domain.outlet == "marine"


def test_opposing_diagonals_join_on_the_shorter_path_to_the_sill() -> None:
    index = np.arange(4).reshape((2, 2))
    rows, cols = np.divmod(index.ravel(), 2)
    for start, end in [(1, 2), (2, 1)]:
        links = np.array([3, -1, -1, -1])
        links[start] = end
        cost = np.array([5.0, 4.0, 4.0, 1.0])
        cost[end] = 2.0
        result = join_diagonals(rows, cols, index, links, cost)
        assert result[start] == result[0] == 3


def test_inland_sea_loses_water_then_spills_towards_the_open_coast() -> None:
    z = valley()
    z[5, 10:13] = -1
    basin_id = identity(7, "inland")
    seas = (
        Sea(basin_id, geo.box(10000, -500, 13000, 500), open=False),
        Sea(identity(7, "ocean"), geo.box(24000, -500, 25000, 500), open=True),
    )
    inputs = water.Inputs(7, chart(GRID), Controls(), seas)
    low = water.solve(inputs, bed(z), climate(0.02))
    high = water.solve(inputs, bed(z), climate(5))
    assert low.drainage.discharge.reshape(X.shape)[5, -1] == 0
    assert 4 < high.drainage.discharge.reshape(X.shape)[5, -1] < 5
    assert not high.lakes.resolved
    assert any(r.domain.downstream == basin_id for r in high.rivers.resolved)
    assert any(r.domain.outlet == "ocean" for r in high.rivers.resolved)


def test_broad_shallow_floor_drains_while_deep_rock_basin_holds() -> None:
    plateau = (X > 5500) & (X < 14500) & (abs(Y) < 3500)
    z = np.where(plateau, 3, valley())
    shallow = solve(bed(z), climate(4))
    deep = solve(replace(bed(z), surface=Surface(GRID, np.where(plateau, -40, z))), climate(4))
    assert not shallow.lakes.resolved
    assert deep.lakes.resolved


def test_moving_ice_passes_runoff_without_becoming_a_lake() -> None:
    ground = basin()
    ice = (X > 6500) & (X < 13500)
    result = solve(replace(ground, frozen=ice), climate(4))
    assert not result.drainage.depth[ice].any()
    assert result.drainage.discharge.reshape(X.shape)[5, -1] > 3


def twin_pools(
    rock: float, temperature: float, *, ridge: float = 84, rain: float = 0, extent: float = 1200000
) -> Water:
    grid = Grid.cover((0, 0, extent, extent), 3000)
    z = np.full((len(grid.y), len(grid.x)), -1.0)
    z[96:104, 94:105] = 80
    z[99:101, 97:99] = 3
    z[99:101, 100:102] = 3
    z[99:101, 99] = ridge
    zero = np.zeros_like(z)
    melt = tuple(Meltwater(SOURCE, (u, 298500), 3 * YEAR) for u in (295500, 301500))
    ground = replace(bed(z, grid), resistance=zero + rock)
    return solve(ground, water.Supply(zero + rain, zero + temperature, zero, melt, zero))


def test_low_divide_can_become_a_strait_with_one_balanced_outlet() -> None:
    joined = twin_pools(1.0, 16)
    assert joined.drainage.depth[99, 99] > 0
    (lake,) = joined.lakes.resolved
    assert lake.geometry.geom_type == "Polygon"
    assert lake.geometry.contains(geo.Point(298500, 298500))
    assert lake.domain.inflow > 5
    assert 2 < lake.domain.outflow < lake.domain.inflow
    assert lake.domain.outlet is not None


def test_cold_rock_saturated_ground_and_high_divides_keep_the_pools_separate() -> None:
    assert len(twin_pools(1.0, 16, extent=400000).lakes.resolved) == 2
    assert len(twin_pools(2.4, 16).lakes.resolved) == 1
    assert len(twin_pools(1.0, -4).lakes.resolved) == 1
    for pair in (
        twin_pools(2.4, -4),
        twin_pools(1.0, 16, ridge=125),
        twin_pools(1.0, 16, rain=2400),
    ):
        left, right = pair.lakes.resolved
        assert left.geometry.disjoint(right.geometry)
        assert pair.drainage.depth[99, 99] == 0


def test_slope_wash_fills_small_hollows_but_leaves_deep_or_cold_rock_lakes() -> None:
    ground = replace(basin(), permeability=ZERO + 0.4)
    rain = replace(climate(2), rain_mm=ZERO + 500)
    dry = solve(ground, climate(2))
    filled = solve(ground, rain)
    cold = solve(replace(ground, resistance=ZERO + 2.4), replace(rain, mean_c=ZERO - 5))
    floor = (X > 6500) & (X < 13500) & (abs(Y) < 2000)
    deep = solve(replace(ground, surface=Surface(GRID, ground.surface.heights - 200 * floor)), rain)
    assert dry.drainage.depth[5, 9] > 10
    assert not filled.lakes.resolved
    assert filled.drainage.discharge.reshape(X.shape)[5, -1] > 2
    assert cold.drainage.depth[5, 9] > 10
    assert deep.drainage.depth[5, 9] > 100


def test_losing_river_leaves_a_dry_bed_and_reappears_at_a_spring() -> None:
    conduits = ((X > 5000) & (X < 15000)).astype(float)
    network = solve(replace(bed(valley()), conduits=conduits), climate(1))
    discharge = network.drainage.discharge.reshape(X.shape)
    assert discharge[5, 4] > 0.9
    assert discharge[5, 10] == 0
    assert 0.95 < discharge[5, 16] < 1.05
    (spring,) = network.springs.resolved
    assert spring.centre.x == 15500
    assert not spring.domain.greenwood
    marks = {m.id: m for m in drainage(network)}
    dry = next(m for m in marks.values() if m.attrs.get("regime") == "dry")
    assert dry.attrs["dischargeM3S"] == 0
    assert dry.attrs["widthM"]
    assert dry.geometry.intersects(spring.geometry)
    outlet = marks[spring.domain.receiver]
    assert outlet.geometry.intersects(spring.geometry)
    assert ("feeds", outlet.id) in marks[spring.id].links
    assert any(k == "fed-by" and source in marks for k, source in marks[spring.id].links)
    assert dict(dry.links)["drains-into"] == outlet.id


def test_child_crossing_keeps_buried_flow_separate_from_the_dry_bed() -> None:
    conduits = ((X > 5000) & (X < 15000)).astype(float)
    parent = solve(replace(bed(valley()), conduits=conduits), climate(1))
    grid = Grid.cover((10500, -1050, 19500, 1050), 100)
    x, y = grid.points()
    blank = np.zeros_like(x)
    local = bed((23500 - x) * 0.002 + abs(y) * 0.08, grid)
    child = solve(
        replace(local, conduits=(x < 15000).astype(float)),
        water.Supply(blank, blank, blank, (), blank),
        parent,
    )
    assert child.drainage.discharge.reshape(x.shape)[10, 20] == 0
    assert 0.95 < child.drainage.discharge.reshape(x.shape)[10, -1] < 1.05
    assert any(
        r.domain.regime == "dry" and r.geometry.bounds[0] == 10500 for r in child.rivers.resolved
    )
    assert child.springs.resolved[0].id == parent.springs.resolved[0].id


def test_dry_storm_channel_cannot_keep_a_lake_open() -> None:
    pulse = np.where(X < 7000, 140.0, 0.0)
    wet = replace(climate(0), rain_mm=pulse, aridity=ZERO + 1)
    ground = replace(basin(), permeability=ZERO + 0.6)
    network = solve(ground, wet)
    assert any(r.domain.regime == "dry" for r in network.rivers.resolved)
    assert network.drainage.discharge.reshape(X.shape)[5, 17] == 0
    assert not network.lakes.resolved
    assert not solve(ground, climate(0)).rivers.resolved


def test_permanence_changes_the_channel_regime_without_adding_water() -> None:
    supply = replace(climate(0), rain_mm=ZERO + 350, aridity=ZERO + 0.4)

    def regime(setting: float) -> Water:
        return water.solve(
            water.Inputs(7, chart(GRID), Controls(permanence=setting)), bed(valley()), supply
        )

    dry, wet = regime(0), regime(1)
    assert any(r.domain.regime == "seasonal" for r in dry.rivers.resolved)
    assert any(r.domain.regime == "perennial" for r in wet.rivers.resolved)
    assert abs(dry.drainage.discharge.max() - wet.drainage.discharge.max()) < 0.001


def test_greenwood_connects_an_otherwise_sealed_bed() -> None:
    sealed = bed(valley())
    active = ((X > 4500) & (X < 18500)).astype(float)
    roots = greenwood.conduits(active, active, ZERO)
    network = solve(replace(sealed, conduits=roots, roots=roots), climate(3))
    assert not solve(sealed, climate(3)).springs.resolved
    assert network.springs.resolved[0].domain.greenwood
    assert network.springs.resolved[0].domain.discharge > 2.9
    assert any(r.domain.regime == "dry" for r in network.rivers.resolved)


def test_authored_confluence_drains_into_the_pinned_trunk() -> None:
    main, side = identity(7, "main"), identity(7, "side")
    request = RiversLakes(
        courses=[
            {"id": str(side), "course": [[5500, 3000], [11250, 0]], "joins": str(main)},
            {"id": str(main), "course": [[2500, 0], [22500, 0]]},
        ],
        permanence=0.9,
    )
    run = water_controls(Run(7, chart(GRID)), request)
    assert run.water.permanence > 0.8
    controls = checkpoint.decode(checkpoint.encode(run.water))
    assert isinstance(controls, Controls)
    network = water.solve(water.Inputs(7, run.scale, controls), bed(valley()), climate(1))
    reaches = {r.id: r for r in network.rivers.resolved}
    assert reaches[main].pinned
    assert reaches[side].pinned
    target = reaches[side].domain.downstream
    assert target
    assert reaches[target].pinned
    assert reaches[side].geometry.intersection(reaches[target].geometry).equals(geo.Point(11250, 0))
    assert reaches[target].domain.discharge > 0.9
    uphill = RiversLakes(courses=[{"id": str(main), "course": [[22500, 0], [2500, 0]]}])
    with pytest.raises(ValueError, match="descend"):
        water.solve(
            water.Inputs(7, run.scale, water_controls(run, uphill).water), bed(valley()), climate(1)
        )


def test_diagonal_trunk_keeps_its_crossings_and_gathers_local_runoff() -> None:
    def sloping(x: Field, y: Field) -> Field:
        return (22000 - x) * 0.012 + abs(y - (x - 2500)) * 0.08

    parent = solve(bed(sloping(X, Y)), climate(4))
    grid = Grid.cover((3600, 450, 6300, 4650), 100)
    x, y = grid.points()
    blank = np.zeros_like(x)
    supply = water.Supply(blank + 1800, blank + 12, blank, (), blank)
    child = solve(bed(sloping(x, y), grid), supply, parent)
    reaches = {r.id: r for r in child.rivers.resolved}
    trunk = next(
        r for r in reaches.values() if r.geometry.bounds[0] == 3600 and r.domain.discharge >= 4
    )
    course = {trunk.id}
    while trunk.domain.downstream:
        following = reaches[trunk.domain.downstream]
        assert following.id not in course
        assert trunk.geometry.intersects(following.geometry)
        course.add(following.id)
        trunk = following
    assert parent.rivers.resolved[0].id in course
    assert trunk.geometry.bounds[2] == 6300
    assert trunk.domain.outlet == "external"
    assert trunk.domain.discharge > 4.1
