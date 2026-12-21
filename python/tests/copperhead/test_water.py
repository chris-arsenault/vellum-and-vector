"""Directed rivers and lake stages on small, explicit beds."""

from dataclasses import replace

import numpy as np
import pytest
import shapely as geo
from worlds import chart

from atlas.generation import checkpoint
from atlas.generation.controls import RiversLakes
from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.catalogues.geography import CRUST_KEYS, ROCK_KEYS
from atlas.generation.copperhead.catalogues.magic import greenwood
from atlas.generation.copperhead.catalogues.river_work import CANYON, CURTAIN, HORSESHOE, Geology
from atlas.generation.copperhead.catalogues.water import (
    YEAR,
    Controls,
    Course,
    RequiredFall,
    RiverWork,
)
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import water
from atlas.generation.copperhead.processes.water.routing import Boundary, join_diagonals
from atlas.generation.copperhead.processes.water.sections import Carver
from atlas.generation.copperhead.processes.world import Run
from atlas.generation.copperhead.products.continents import Water as Sea
from atlas.generation.copperhead.products.ice import Meltwater
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.products.water import Water
from atlas.generation.geology_editor import water_controls
from atlas.generation.geology_features import drainage
from atlas.generation.materials.crust import Crust
from atlas.generation.materials.rock import Rock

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
    assert inlet.domain.profile.level[-1] == pytest.approx(pool.stage_m)
    spill = next(r for r in high.rivers.resolved if r.domain.cells.item(0) == pool.outlet)
    assert spill.domain.profile.level[0] == pytest.approx(pool.stage_m)
    assert any(r.domain.outlet == "marine" for r in high.rivers.resolved)
    saved = checkpoint.decode(checkpoint.encode(high))
    assert isinstance(saved, Water)
    marks = {m.id: m for m in drainage(saved)}
    assert {m.kind for m in marks.values()} == {"river", "lake", "delta", "channel-surface"}
    fan = saved.mouths.resolved[0]
    assert dict(marks[fan.id].links) == {"on-river": inlet.id, "drains-into": lake.id}
    assert fan.domain.stage == pool.stage_m
    assert fan.domain.gain.intersection(lake.geometry).area < 0.01
    assert fan.domain.gain.distance(geo.Point(spill.domain.profile.xy[0, :])) > GRID.step
    assert lake.geometry.covers(geo.Point(fan.domain.arms[0].line.coords[-1]))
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


def test_a_hollow_beside_an_inherited_river_fills_to_the_level_the_river_keeps() -> None:
    parent = solve(bed(valley()), climate(4))
    grid = Grid.cover((10700, -350, 11300, 350), 100)
    x, y = grid.points()
    wet = np.zeros_like(x) + 4000
    z = (23500 - x) * 0.002 + abs(y) * 0.08
    # A hollow beside the course, deeper than the river the parent keeps there.
    z = np.where((np.abs(x - 10800) < 150) & (np.abs(y - 200) < 150), z - 12, z)
    child = solve(bed(z, grid), water.Supply(wet, wet * 0 + 10, wet * 0, (), wet * 0), parent)
    kept = min(Boundary.read(bed(z, grid), parent).levels.values())
    assert child.lakes.resolved
    assert all(lake.domain.stage_m > kept - 0.5 for lake in child.lakes.resolved)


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
    spilled = [r for r in high.rivers.resolved if r.domain.outlet == "ocean"]
    assert spilled
    # The spilled water starts on the shore beyond the sill and runs down from there.
    inland = seas[0].geometry
    assert all(not inland.covers(geo.Point(r.geometry.coords[0])) for r in spilled)
    surveys = [r.domain.survey for r in spilled]
    assert all(s is not None and s.level.item(0) > 5 for s in surveys)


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
    dry_profile = next(r.domain.profile for r in network.rivers.resolved if r.id == dry.id)
    assert np.all(np.diff(dry_profile.level) <= 0)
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
    branches = [r for r in reaches.values() if r.domain.downstream == target]
    assert len(branches) >= 2
    for branch in branches:
        p = branch.domain.profile
        assert np.all(np.diff(p.level) <= 0)
        assert p.level[-1] == pytest.approx(reaches[target].domain.profile.level.item(0))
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
    for r in reaches.values():
        assert np.all(np.diff(r.domain.profile.level) <= 0)
        assert r.domain.profile.along[-1] == pytest.approx(r.geometry.length)


def test_bed_order_is_vertical_and_distinct_from_the_outcrop() -> None:
    platform = np.full(2, CRUST_KEYS.index(Crust.SEDIMENTARY), dtype=np.int64)
    rock = np.array([ROCK_KEYS.index(Rock.SANDSTONE), ROCK_KEYS.index(Rock.SHALE)])
    site = Geology(rock, platform, None)
    assert site.contact(0, 3).lower is None
    assert Geology(rock, None, None).contact(0, 30).undercut == 0
    assert site.contact(0, 30).undercut > site.contact(1, 30).undercut
    hardened = Geology(rock, platform, np.ones(2))
    assert hardened.contact(1, 30).ledge > site.contact(1, 30).ledge


def test_a_required_fall_spends_real_head_and_publishes_its_host() -> None:
    river, fall = identity(7, "trunk"), identity(7, "falls")
    request = RiversLakes(
        courses=[{"id": str(river), "course": [[2500, 0], [22500, 0]]}],
        requirements=[
            {
                "id": str(fall),
                "kind": "waterfall",
                "point": [11000, 0],
                "dropM": 45,
                "river": str(river),
            }
        ],
        incision=0.72,
        floodplains=0.8,
    )
    run = water_controls(Run(7, chart(GRID)), request)
    work = run.water_shaping.work
    assert work.incision > 0.7
    assert work.floodplains > 0.7
    inputs = water.Inputs(7, run.scale, run.water, work=work)
    network = water.solve(inputs, bed(valley(0.02)), climate(100))
    loaded = checkpoint.decode(checkpoint.encode(network))
    assert isinstance(loaded, Water)
    marks = {m.id: m for m in drainage(loaded)}
    assert marks[fall].kind == "waterfall"
    assert ("on-river", river) in marks[fall].links
    assert marks[fall].geometry.intersects(marks[river].geometry)
    assert marks[fall].attrs["dropMetres"] == 45
    r = next(s.domain for s in loaded.rivers.resolved if s.id == river)
    falls = [s.domain for s in loaded.cascades.resolved if s.domain.host == river]
    assert sum(f.drop_m for f in falls) <= r.profile.descent
    assert np.all(np.diff(r.profile.level) <= 1e-7)
    assert (r.profile.level - r.profile.bed).max() > r.dimensions[1] + 10
    with pytest.raises(ValueError, match="available descent"):
        water.solve(inputs, bed(valley()), climate(100))


def fine_valley(grade: float, wind: float | None = None) -> Water:
    grid = Grid.cover((0, -405, 4500, 405), 10)
    x, y = grid.points()
    flat = np.zeros_like(x)
    ground = bed(100 + (4500 - x) * grade + abs(y) * 0.12, grid)
    if wind is not None:
        conduits = ((x > 2700) & (x < 4000)).astype(float) * 10
        ground = replace(ground, conduits=conduits, wind=(flat, flat + wind))
    supply = water.Supply(flat, flat + 14, flat, (Meltwater(SOURCE, (2500, 0), 10 * YEAR),), flat)
    return solve(ground, supply)


def test_open_ground_receives_sediment_and_steep_ground_concentrates_descent() -> None:
    gentle = fine_valley(0.002)
    steep = fine_valley(0.03)
    assert not gentle.cascades.resolved
    assert len(steep.cascades.resolved) > 1
    (river,) = steep.rivers.resolved
    assert all(s.domain.host == river.id for s in steep.cascades.resolved)
    (plain,) = gentle.rivers.resolved
    open_work = plain.domain.work
    cut = river.domain.work
    assert open_work
    assert cut
    assert open_work.channel
    assert open_work.floodplain
    assert cut.floodplain
    assert open_work.floodplain.area > 2 * cut.floodplain.area
    assert open_work.deposited > cut.deposited
    assert cut.sediment > 0
    assert gentle.deposits is not None
    assert gentle.deposits.max() > 0
    marks = list(drainage(gentle))
    assert any(m.kind == "channel-surface" and ("on-river", plain.id) in m.links for m in marks)
    assert any("floodplain" in m.attrs for m in marks)


def test_exposed_bed_redistributes_debris_with_the_wind_without_spray() -> None:
    north, south = fine_valley(0.03, 1), fine_valley(0.03, -1)
    dry = next(r for r in north.rivers.resolved if r.domain.regime == "dry")
    assert dry.domain.work
    assert dry.domain.work.channel is None
    assert all(s.domain.host != dry.id for s in north.cascades.resolved)
    assert north.change is not None
    assert south.change is not None
    x, y = north.grid.points()
    bank = (x > 2950) & (x < 3750)
    delta = north.change - south.change
    assert delta[bank & (y > 0)].mean() > 0
    assert delta[bank & (y < 0)].mean() < 0
    assert north.change[bank & (y == 0)].min() < -1


def test_work_excludes_protected_ground_during_diversion() -> None:
    keep = (X > 7000) & (X < 12000) & (Y > 0)
    ground = replace(bed(valley()), protected=keep)
    result = solve(ground, climate(90))
    assert result.change is not None
    diverted = water.validate(ground, result, result.change, result.change - 3)
    assert not np.any(diverted[keep])
    assert diverted[~keep].min() < -3


def test_rebent_trunk_splits_around_an_inherited_crest() -> None:
    parent = solve(bed(valley(0.02)), climate(100))
    (trunk,) = parent.rivers.resolved
    grid = Grid.cover((7400, -2550, 12800, 2550), 100)
    x, y = grid.points()
    rock = np.where(x < 10300, ROCK_KEYS.index(Rock.SANDSTONE), ROCK_KEYS.index(Rock.SHALE))
    ground = bed((23500 - x) * 0.02 + abs(y - 100 * np.sin((x - 7400) * 0.0004)) * 0.08, grid)
    blank = np.zeros_like(x)
    branch = Meltwater(identity(7, "branch"), (10050, 2300), 15 * YEAR)
    rain = water.Supply(blank + 480, blank + 14, blank, (branch,), blank)
    child = solve(replace(ground, rock=rock), rain, parent)
    parts = {r.id: r for r in child.rivers.resolved if r.domain.inherited == trunk.id}
    assert len(parts) > 1
    remaining = trunk.domain.remaining_m
    assert remaining is not None
    assert sum(r.domain.remaining_m or 0 for r in parts.values()) <= remaining
    (old,) = (f for f in parent.cascades.resolved if chart(grid).frame.covers(f.centre))
    (new,) = (f for f in child.cascades.resolved if f.id == old.id)
    assert new.centre.distance(old.centre) <= old.uncertainty_m
    assert new.geometry.intersects(parts[new.domain.host].geometry)
    assert new.domain.drop_m == pytest.approx(old.domain.drop_m)
    assert child.change is not None
    local = water.amendment(ground, child, parent)
    inherited = parent.grid.linear(parent.change, x, y) if parent.change is not None else blank
    assert np.max(np.abs(local[:, 0] - inherited[:, 0])) < 1e-6
    assert np.all(local >= np.minimum(child.change, inherited) - 1e-6)


@pytest.mark.parametrize("size", [(1, 3), (3, 1)])
def test_dry_bank_at_a_clipped_edge_has_no_room_for_two_dimensional_slump(
    size: tuple[int, int],
) -> None:
    grid = Grid.cover((0, 0, *size), 1)
    rock = Geology(None, None, None).contact(0, 10)
    target = np.array([1.0, 12.0, 4.0])
    assert not np.any(Carver.slump(rock, grid, target))


def test_resolved_horseshoe_wraps_an_excavated_pool_and_releases_the_tailwater() -> None:
    grid = Grid.cover((0, -101, 400, 101), 2)
    x, y = grid.points()
    flat = np.zeros_like(x)
    ground = bed(100 + (399 - x) * 0.31 + abs(y) * 0.22, grid)
    source = Meltwater(SOURCE, (21, 0), 75 * YEAR)
    supply = water.Supply(flat, flat + 14, flat, (source,), flat)
    river, fall = identity(7, "trunk"), identity(7, "falls")
    course = Course(id=river, course=((21, 0), (399, 0)))
    pin = RequiredFall(id=fall, kind="waterfall", point=(201, 0), dropM=64, river=river)
    inputs = water.Inputs(7, chart(grid), Controls(courses=(course,)), work=RiverWork(falls=(pin,)))
    network = water.solve(inputs, ground, supply)
    site = next(s for s in network.cascades.resolved if s.id == fall)
    host = next(s.domain for s in network.rivers.resolved if s.id == river)
    width = site.domain.width
    published = next(mark for mark in drainage(network) if mark.id == fall)
    crest = published.attrs["widthM"]
    assert isinstance(crest, float)
    assert crest > 1.6 * width
    lip: Field = geo.get_coordinates(site.geometry)
    assert min(lip.item(0, 0), lip.item(-1, 0)) > site.centre.x + 0.45 * width
    assert site.geometry.intersects(site.centre)
    assert host.work
    assert host.work.channel
    channel = host.work.channel

    def span(offset: float) -> float:
        station = site.centre.x + offset * width
        return channel.intersection(geo.LineString([(station, -100), (station, 100)])).length

    # The lower shelves move the impact point downstream of the surveyed lip.
    toe = site.domain.descent(host.profile.along.item(-1)).toe / width
    assert toe > 0.5
    assert span(0) > 1.6 * width
    assert span(toe + 1) > 1.5 * max(span(-1), span(toe + 3))
    assert network.change is not None
    z = ground.surface.heights + network.change
    stations = site.centre.x + (toe + np.array([1, 3])) * width
    levels = grid.linear(z, stations, np.full(2, width * 0.8))
    assert levels.item(0) < levels.item(1) - 0.12 * pin.drop_m
    assert network.deposits is not None
    rim = (abs(x - site.centre.x) < 0.5 * width) & (abs(y) < width * 1.9)
    assert network.deposits[rim].max() < host.dimensions[1] * 0.1


def test_curtain_splits_follow_rock_joints_clear_of_the_central_flow() -> None:
    contact = Geology(None, None, None).contact(0, 12)
    distance = np.array([0.25, 0.0, 0.25], dtype=np.float64)
    at = np.zeros_like(distance)
    seams = np.array([0.3, 0.3, -0.3])
    left = CURTAIN.outcrops(distance, at, seams, contact)
    right = CURTAIN.outcrops(distance, at, seams[::-1], contact)
    assert left[0] > 0.7
    assert left[2] < 0.1
    assert right[0] < 0.1
    assert right[2] > 0.7
    assert left[1] < 0.1
    assert right[1] < 0.1


def test_uneven_bedding_changes_the_number_of_plunges_and_preserves_descent() -> None:
    stations = np.linspace(-50.0, 100.0, 501)
    counts: set[int] = set()
    for pattern in range(24):
        section = HORSESHOE.descent(35, 100, pattern, 150)
        counts.add(len(section.lips))
        profile = section.progress(stations)
        assert np.all(np.diff(profile) >= 0)
        assert profile.item(-1) - profile.item(0) > 0.99
        assert profile.item(300) > 0.5
    assert 1 in counts
    assert max(counts) >= 3


def test_incision_opens_alternating_dry_banks_below_a_fall() -> None:
    grid = Grid.cover((0, -502, 3200, 502), 4)
    x, y = grid.points()
    flat = np.zeros_like(x)
    plateau = 114 * np.minimum(1, (3200 - x) / 240)
    z = 100 + (3200 - x) * 0.014 + np.minimum(abs(y) * 1.3, 196) + plateau
    river = identity(17, "trunk")
    source = Meltwater(SOURCE, (42, 0), 60 * YEAR)
    course = Course(id=river, course=((42, 0), (3198, 0)))
    pin = RequiredFall(
        id=identity(17, "lip"), kind="waterfall", point=(402, 0), dropM=95, river=river
    )
    supply = water.Supply(flat, flat + 14, flat, (source,), flat)
    inputs = water.Inputs(
        17, chart(grid), Controls(courses=(course,)), work=RiverWork(falls=(pin,))
    )
    network = water.solve(inputs, bed(z, grid), supply)
    trunk = next(r.domain for r in network.rivers.resolved if r.id == river)
    assert trunk.work
    assert trunk.work.valley == "canyon"
    assert trunk.work.floodplain
    assert trunk.work.channel
    assert trunk.work.floodplain.area > 2 * trunk.work.channel.area
    assert network.change is not None
    width, depth = trunk.dimensions
    p = trunk.profile
    level = np.interp(x, p.xy[:, 0], p.level)
    low = z + network.change < level + 2 * depth
    middle = (grid.x > 900) & (grid.x < 2800)
    left = np.sum(low & (y < 0), axis=0)[middle] * grid.step
    right = np.sum(low & (y > 0), axis=0)[middle] * grid.step
    assert np.median(left + right) > 4 * width
    assert np.percentile(left - right, 90) > width
    assert np.percentile(right - left, 90) > width


def test_deep_weathered_beds_open_farther_and_leave_distinct_terraces() -> None:
    strata = Geology(None, None, None).contact(0, 100)
    limestone = Geology(np.array([ROCK_KEYS.index(Rock.LIMESTONE)]), None, None).contact(0, 100)
    depth = np.array([20.0, 200.0, 1200.0])
    cuts = CANYON.migration(strata, depth, 6000)
    assert cuts.item(1) > 5 * cuts.item(0)
    assert cuts.item(2) > 500
    assert np.all(CANYON.migration(limestone, depth, 6000) > 1.15 * cuts)
    ramp = np.linspace(0.0, 1.0, 501)
    slopes = np.diff(CANYON.benches(ramp, strata)) / np.diff(ramp)
    assert np.all(slopes >= 0)
    assert np.mean(slopes < 0.35) > 0.25
    assert np.mean(slopes > 1.7) > 0.15
