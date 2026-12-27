"""Terminal flow, land building and exposed former water on small explicit beds."""

from dataclasses import replace

import numpy as np
import shapely as geo
from worlds import chart

from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.catalogues.mouths import surf, wetness
from atlas.generation.copperhead.catalogues.water import YEAR, Controls, RiverWork
from atlas.generation.copperhead.grid import Grid, downhill
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.processes import water
from atlas.generation.copperhead.processes.climate.planetary import history
from atlas.generation.copperhead.processes.water.history import confined, inundation
from atlas.generation.copperhead.processes.water.mouths import Receiver, passes
from atlas.generation.copperhead.processes.water.routing import Boundary
from atlas.generation.copperhead.processes.water.shores import connected, terminal_hosts
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.continents import Water as Sea
from atlas.generation.copperhead.products.ice import Meltwater
from atlas.generation.copperhead.products.shores import Arm
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.products.water import Water
from atlas.generation.copperhead.spatial import polygons
from atlas.generation.geology_features import drainage


def bed(grid: Grid, z: Field) -> water.Ground:
    return water.Ground(
        Surface(grid, z), z < 0, np.zeros_like(z, dtype=bool), np.zeros_like(z), wraps=False
    )


def coast(q: float, *, protected: bool = False, tendency: float = 0.5) -> Water:
    grid = Grid.cover((-12000, -12000, 12000, 12000), 200)
    x, y = grid.points()
    z = np.where(x < 0, -x * 0.003 + abs(y) * 0.021, -x * 0.002)
    zero = np.zeros_like(z)
    ground = bed(grid, z)
    if protected:
        ground = replace(ground, protected=x >= 0)
    ocean = Sea(identity(1, "ocean"), geo.box(0, -12000, 12000, 12000), open=True)
    melt = Meltwater(identity(7, "ice"), (-11100, 100), q * YEAR)
    air = water.Supply(zero, zero + 14, zero, (melt,), zero)
    inputs = water.Inputs(
        7,
        chart(grid),
        Controls(),
        (ocean,),
        work=RiverWork(deltas=tendency),
        past=history(7, Planet()),
    )
    return water.solve(inputs, ground, air)


def test_split_delta_builds_dry_ground_around_two_open_passes() -> None:
    small = coast(10).mouths.resolved[0].domain
    network = coast(1300)
    site = network.mouths.resolved[0]
    mouth = site.domain
    assert small.form == "fan"
    assert mouth.form == "bird-foot"
    assert 0 < mouth.retained < mouth.delivered
    assert mouth.gain.area > 5 * small.gain.area
    trunk, main, branch = mouth.arms
    assert 0.2 < branch.share < main.share < 0.8
    assert branch.depth > 0.5 * main.depth
    for arm in (main, branch):
        assert arm.terminal
        assert arm.line.length > trunk.width * 5
        assert arm.line.touches(trunk.line)
        assert mouth.gain.disjoint(arm.line)
    marks = {m.id: m for m in drainage(network)}
    assert marks[site.id].kind == "delta"
    assert marks[mouth.host].geometry.covers(branch.line)
    assert ("part-of", site.id) in marks[branch.id].links
    assert network.shores
    assert network.deposits is not None
    gain = geo.contains_xy(mouth.gain, *network.grid.points())
    assert not network.shores.marine[gain].any()
    assert np.all(network.deposits[gain] > 0)
    assert network.deposits[gain].sum() * network.grid.step**2 <= mouth.retained


def test_only_the_branch_share_enters_a_crop_below_the_split() -> None:
    network = coast(1300)
    mouth = network.mouths.resolved[0].domain
    arm = mouth.arms[-1]
    p = arm.line.interpolate(0.66, normalized=True)
    grid = Grid.cover(p.buffer(450).bounds, 30)
    ground = bed(grid, np.full_like(grid.points()[0], -10))
    receiver = Receiver(mouth.receiver, geo.box(*grid.centres), mouth.stage, lake=False)
    cropped = connected(network.mouths.resolved[0], receiver, ground)
    assert cropped
    assert 0 < cropped.domain.gain.area < mouth.gain.area / 10
    assert cropped.domain.sediment <= mouth.sediment
    boundary = Boundary.read(ground, network)
    assert 0.2 < boundary.discharge.sum() / mouth.discharge < 0.4
    assert 0.2 < boundary.flood.sum() / mouth.forming < 0.4
    assert 0.2 < sum(boundary.sediment.values()) / mouth.sediment < 0.4
    assert boundary.levels
    assert all(level == mouth.stage for level in boundary.levels.values())


def test_a_held_shelf_cannot_be_built_over_and_a_mouth_can_stay_plain() -> None:
    network = coast(1300, protected=True, tendency=1)
    assert network.shores
    assert network.shores.gain.is_empty
    assert network.shores.marine[network.grid.points()[0] >= 0].all()
    plain = coast(6500)
    assert not plain.mouths.resolved
    assert plain.rivers.resolved[0].geometry.bounds[2] <= 0.01
    estuary = coast(3500).mouths.resolved[0].domain
    assert estuary.kind == "estuary"
    assert estuary.loss.area > 0
    assert estuary.gain.is_empty


def test_old_lake_bed_lies_outside_the_active_margin() -> None:
    grid = Grid.cover((-30000, -30000, 30000, 30000), 2000)
    x, y = grid.points()
    z = np.where(x > 19000, (24000 - x) * 0.03 + abs(y) * 0.03, 0.014 * np.hypot(x, y))
    zero = np.zeros_like(z)
    air = water.Supply(zero + 300, zero + 17, zero, (), zero)
    inputs = water.Inputs(7, chart(grid), Controls(), past=history(7, Planet()))
    network = water.solve(inputs, bed(grid, z), air)
    earlier = network.history
    assert earlier
    assert earlier.intermittent.any()
    assert earlier.former.any()
    assert not (earlier.former & (earlier.intermittent | network.submerged())).any()
    i = int(np.argmax(earlier.former))
    trace = network.margin(x.item(i), y.item(i))
    assert trace
    assert trace.basin
    assert trace.trace == "former bed"
    assert trace.stage_m
    assert trace.stage_m > z.item(i)
    assert trace.age_years == earlier.past.pluvial.age_years
    current = water.solve(replace(inputs, past=None), bed(grid, z), air)
    assert np.allclose(current.drainage.depth, network.drainage.depth)


def test_high_sea_cannot_reach_a_hollow_behind_a_ridge() -> None:
    heights = np.array([[-1.0, 1.0, 1.0, 10.0, 1.0, 1.0]] * 3)
    trace = inundation(heights < 0, heights, 4, wraps=False)
    assert trace[:, 1:3].all()
    assert not trace[:, 3:].any()


def test_new_junctions_do_not_strand_the_mouth_on_an_upstream_piece() -> None:
    network = coast(1300)
    site = network.mouths.resolved[0]
    original = network.rivers.resolved[0]
    reach = original.domain
    tail = replace(original, id=identity(original.id, "tail"))
    middle = replace(
        original,
        id=identity(original.id, "middle"),
        domain=replace(reach, downstream=tail.id, outlet="river"),
    )
    head = replace(
        original, domain=replace(reach, downstream=middle.id, outlet="river", inherited=original.id)
    )
    network = replace(network, rivers=replace(network.rivers, subjects=(head, middle, tail)))
    hosts = terminal_hosts(network, [site])
    assert hosts[tail.id].id == site.id
    assert head.id not in hosts


def test_a_crop_through_an_offshore_bar_keeps_the_receiver() -> None:
    grid = Grid.cover((0, 0, 2000, 2000), 100)
    sea = Continents(7, chart(grid), ())
    patch = geo.box(100, 500, 1800, 1400)
    delta = sea.amended(patch, geo.Polygon())
    assert delta.surface.covers(patch)
    assert not delta.waters[0].geometry.covers(patch.centroid)
    assert sea.waters[0].id == delta.waters[0].id
    assert sea.surface.is_empty


def test_mobile_shore_takes_more_work_and_retains_more_water() -> None:
    rock = np.array([0.5, 2.0])
    one = np.ones_like(rock)
    cut = surf(one, one, one, rock, np.array([0.01, 0.5]))
    assert 0 < cut.item(1) < cut.item(0) / 3
    assert cut.item(0) < 1
    zero = np.zeros_like(one)
    wet = wetness(one, one, zero, zero, (np.array([0.1, 0.9]), zero, np.array([2.0, 0.0])))
    assert wet.item(0) > 2 * wet.item(1)


def test_crop_on_a_deep_shelf_builds_levees_and_fills_the_branch_to_grade() -> None:
    parent = coast(1300)
    m = parent.mouths.resolved[0].domain
    arm = m.arms[-1]
    centre = arm.line.interpolate(0.66, normalized=True)
    grid = Grid.cover(centre.buffer(900).bounds, 12)
    x, y = grid.points()
    zero = np.zeros_like(x)
    ground = bed(grid, zero - 26)
    air = water.Supply(zero, zero + 14, zero, (), zero)
    receiver = Sea(m.receiver, geo.box(*grid.centres), open=True)
    inputs = water.Inputs(7, chart(grid), Controls(), (receiver,))
    child = water.solve(inputs, ground, air, parent)
    assert child.shores
    assert child.change is not None
    assert child.deposits is not None
    heights = child.change - 26
    wet = geo.contains_xy(arm.channel, x, y)
    land = ~child.shores.marine
    assert heights[wet].min() >= -arm.depth - 0.01
    assert heights[wet].min() < -0.95 * arm.depth
    assert heights[wet].max() > -0.3 * arm.depth
    assert child.deposits[wet].min() > 20
    assert heights[land].min() > 0
    assert np.std(heights[land]) > 0.2
    assert np.ptp(child.shores.wetland[land]) > 0.04


def test_a_terminal_pond_requires_a_new_exit_beyond_its_feeder() -> None:
    grid = Grid.cover((-2000, -2000, 2000, 2000), 25)
    ocean = geo.box(-2000, -2000, 2000, 2000)
    bank = geo.box(-1700, -900, 1000, 900)
    pool = geo.Point(400, 0).buffer(150)
    arm = Arm(
        identity(7, "pass"), geo.LineString([(-1700, 0), (400, 0)]), 1.0, 70.0, 4.0, terminal=True
    )
    network = coast(10)
    site = network.mouths.resolved[0]
    gain = bank.difference(pool.union(arm.channel))
    mouth = replace(site.domain, arms=(arm,), gain=gain)
    solved = connected(
        replace(site, body=bank, domain=mouth),
        Receiver(mouth.receiver, ocean, 0, lake=False),
        bed(grid, np.full_like(grid.points()[0], -5)),
    )
    assert solved
    branch = solved.domain.arms[0]
    assert branch.line.length > arm.line.length
    # Close the incoming arm. The pool must still drain to the ocean.
    after = ocean.difference(solved.domain.gain.union(geo.box(-200, -100, 0, 100)))
    pocket = next(p for p in polygons(after) if p.contains(pool.centroid))
    assert pocket.intersects(ocean.boundary)


def test_a_drowned_valley_needs_banks_on_both_sides_of_a_continuous_trough() -> None:
    x, y = np.meshgrid(np.arange(12.0), np.arange(-4.0, 5.0))
    trace = np.equal(y, 0)
    slope = -x - 20
    for heights in (slope, slope + np.maximum(y, 0)):
        target = downhill(heights, ~trace, wraps=False)
        assert not confined(trace.ravel(), heights, target, wraps=False).any()
    valley = slope + np.abs(y)
    target = downhill(valley, ~trace, wraps=False)
    assert confined(trace.ravel(), valley, target, wraps=False)[4, 1:-1].all()


def test_a_trunk_that_outruns_its_delta_ends_there_and_never_forks() -> None:
    def arm(name: str, x: tuple[float, float], y: float, *, terminal: bool) -> Arm:
        line = geo.LineString(np.column_stack((np.linspace(*x, 40), np.linspace(0, y, 40))))
        return Arm(identity(1, name), line, 0.5, 200.0, 5.0, terminal)

    grid = Grid.cover((-5_000, -30_000, 90_000, 30_000), 1_000)
    ground = bed(grid, np.full_like(grid.points()[0], -50))
    trunk = arm("trunk", (0, 50_000), 0, terminal=False)
    forks = [arm(n, (50_000, 80_000), y, terminal=True) for n, y in (("a", 9_000), ("b", -9_000))]
    sea, dry = geo.box(1, -30_000, 90_000, 30_000), np.zeros_like(ground.marine)
    short = passes((trunk, *forks), sea, geo.box(0, -5_000, 15_000, 5_000), ground, dry)
    assert [a.terminal for a in short] == [True]
    assert 15_000 < short[0].line.length < 25_000
    whole = passes((trunk, *forks), sea, geo.box(0, -12_000, 85_000, 12_000), ground, dry)
    assert [a.terminal for a in whole] == [False, True, True]


def test_a_river_starts_with_the_water_of_the_rivers_above_it() -> None:
    network = coast(1300)
    rising = network.headwaters()
    for river in network.rivers.resolved:
        above = [r for r in network.rivers.resolved if r.domain.downstream == river.id]
        if network.enters(river.domain.head):
            assert rising[river.id] == river.domain.discharge
        elif above:
            assert rising[river.id] >= max(r.domain.discharge for r in above)
