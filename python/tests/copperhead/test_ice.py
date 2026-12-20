"""One glacier on explicit ground, including a crop without a head or toe."""

from dataclasses import replace

import numpy as np
import pytest
import shapely as geo
from worlds import chart, stand

from atlas.generation import checkpoint
from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.catalogues.glaciers import CAP, TONGUE, Controls
from atlas.generation.copperhead.catalogues.magic import aurora, fire
from atlas.generation.copperhead.grid import Grid, downhill
from atlas.generation.copperhead.processes import ice
from atlas.generation.copperhead.processes.ice import flood
from atlas.generation.copperhead.processes.ice.flow import Network
from atlas.generation.copperhead.processes.stages import rewind
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.climate import Episode, Temperature, WorldPast
from atlas.generation.copperhead.products.ice import Ice, Instructions, Pin
from atlas.generation.copperhead.products.terrain import Surface

GRID = Grid.cover((0, -4500, 24000, 4500), 1000)
X, Y = GRID.points()
FLAT = np.zeros_like(X)
DEFAULT = Controls()
UNCHANGED = Instructions()
BUDGET = np.where((X < 3000) & np.equal(Y, 0), 1000.0, 0.0)


def valley(grid: Grid = GRID) -> ice.Ground:
    x, y = grid.points()
    h = 1100 - x * 0.02 + np.abs(y) * 0.1
    empty = np.zeros_like(x)
    laws = ice.Laws(
        empty > 0, empty, empty, aurora.ice_retention, aurora.sliding, aurora.ice_memory
    )
    return ice.Ground(Surface(grid, h), h < 0, np.ones_like(x), laws, wraps=False)


def climate(rain: Field = BUDGET, *, cooling: float = 0.0) -> ice.Climate:
    past = Episode(20000, cooling, 1.0, -100.0)
    air = Temperature(np.where(rain > 0, -10.0, 1.0), np.zeros_like(rain))
    return ice.Climate(air, rain, np.zeros_like(rain), WorldPast(past, past, past))


def solve(
    bed: ice.Ground,
    sky: ice.Climate,
    *,
    parent: Ice | None = None,
    edits: Instructions = UNCHANGED,
    controls: Controls = DEFAULT,
) -> Ice:
    frame = chart(bed.surface.grid)
    inputs = ice.Inputs(7, frame, bed, edits, parent)
    result = ice.work(bed, sky, controls, edits, parent)
    worked = bed.surface.raised(result.inherited + result.change.metres)
    return ice.finish(inputs, result, worked)


def test_join_supplies_one_inland_terminus_and_work_survives_rewind_only_once() -> None:
    bed = valley()
    rain = np.where((X < 3000) & np.equal(np.abs(Y), 1000), 1000.0, 0.0)
    sheet = solve(bed, climate(rain))
    assert sheet.transport.gross.max() > 4e6
    assert len(sheet.meltwater) == 1
    outlet = sheet.meltwater[0]
    assert outlet.volume_m3_year > 4e6
    assert outlet.point[0] > 22000
    assert sheet.displacement[:, 10].min() < -10
    assert sheet.deposits_m.max() > 0
    w = stand(bed.surface)
    worked = w.settle("ice", bed.surface.raised(sheet.displacement)).adding(sheet)
    saved = checkpoint.decode(checkpoint.encode(worked))
    assert isinstance(saved, World)
    assert saved.ice.meltwater[0].source == outlet.source
    earlier = rewind(saved, "ice")
    assert earlier.find(Ice) is None
    assert np.max(earlier.terrain.heights - saved.terrain.heights) > 10


def test_off_map_head_feeds_a_crossing_without_an_edge_outlet() -> None:
    parent = solve(valley(), climate())
    grid = Grid.cover((7000, -3500, 16000, 3500), 500)
    bed = valley(grid)
    child = solve(bed, climate(np.zeros_like(bed.surface.heights)), parent=parent)
    assert child.transport.flux.max() > 2e6
    assert not child.meltwater
    assert child.glaciers.resolved[0].id == parent.glaciers.resolved[0].id
    assert child.thickness[:, 8].max() > 20
    assert child.displacement.min() < -5
    assert child.retained_snow_m.max() == 0


def test_only_a_connected_cut_becomes_sea_and_marine_ice_stays_water() -> None:
    bed = replace(valley(), marine=X > 22000)
    low = ((X > 14000) & np.equal(Y, 0)) | ((X < 5000) & np.equal(Y, 0))
    inputs = ice.Inputs(7, chart(GRID), bed, Instructions(), None)
    water, drowned = flood(inputs, Surface(GRID, np.where(low, -5.0, 30.0)))
    assert water[4, 16]
    assert not water[4, 2]
    assert drowned.contains(geo.Point(16500, 0))
    sky = replace(climate(), air=Temperature(FLAT - 10, FLAT))
    sheet = solve(bed, sky)
    assert not sheet.meltwater
    assert sheet.sea[:, -1].min() > 1
    assert sheet.thickness[:, -1].max() == 0
    warm = replace(sky, air=Temperature(FLAT + 1, FLAT + 16))
    seasonal = solve(bed, warm)
    assert seasonal.sea[:, -1].max() == 1
    assert not solve(bed, sky, controls=Controls(marine=0)).sea.any()


def test_old_dry_sheet_leaves_work_but_no_active_ice_or_melt() -> None:
    sky = replace(climate(FLAT, cooling=12), air=Temperature(FLAT + 8, FLAT))
    sheet = solve(valley(), sky, edits=Instructions(protected=(geo.box(0, -5000, 5000, 5000),)))
    assert sheet.relict.max() > 10
    assert sheet.displacement.min() < -1
    assert not sheet.displacement[:, :5].any()
    assert not sheet.thickness.any()
    assert not sheet.meltwater


def test_cap_stays_a_cap_in_a_small_crop_and_tongues_spread_on_open_ground() -> None:
    broad = Grid.cover((0, -40000, 80000, 40000), 4000)
    bed = valley(broad)
    sheet = solve(bed, climate(np.full_like(bed.surface.heights, 1000.0)))
    cap = max(sheet.glaciers.resolved, key=lambda s: s.geometry.area)
    assert cap.domain == CAP
    crop = valley(Grid.cover((8000, 5000, 22000, 19000), 1000))
    child = solve(crop, climate(np.full_like(crop.surface.heights, 1000.0)), parent=sheet)
    assert any(s.id == cap.id and s.domain == CAP for s in child.glaciers.resolved)
    confined = solve(valley(), climate())
    open_bed = replace(valley(), surface=Surface(GRID, 1100 - X * 0.02))
    open_ice = solve(open_bed, climate())
    assert np.count_nonzero(open_ice.thickness[:, 8]) > np.count_nonzero(confined.thickness[:, 8])
    assert all(s.domain == TONGUE for s in open_ice.glaciers.resolved)


def test_heat_liberates_basal_water_charge_moves_and_wards_divert() -> None:
    bed = valley()
    laws = replace(bed.laws, charge=FLAT + 1, basal=FLAT + 0.2)
    target = downhill(bed.surface.heights, laws.barrier, wraps=False)
    flow = Network(GRID, target, ~bed.marine, laws).route(BUDGET * 0.001, FLAT)
    assert flow.charge[4, 5] > 0
    assert flow.edges.basal.max() > 1e6
    assert flow.release.sum() > 2e6
    assert not flow.charge[:, -1].any()
    assert flow.ground_charge.max() > 0
    blocked = (X > 6000) & (X < 8000) & np.equal(Y, 0)
    sheet = solve(replace(bed, laws=replace(bed.laws, barrier=blocked)), climate())
    assert not sheet.thickness[blocked].any()
    assert not sheet.displacement[blocked].any()
    target = downhill(X, bed.marine, wraps=True)
    assert target[len(GRID.x) - 1] == 0


def test_authored_ice_keeps_its_identity_and_refuses_an_uphill_route() -> None:
    pin = Pin(identity(7, "ice pin"), geo.LineString([(500, 0), (16000, 0)]))
    sheet = solve(valley(), climate(FLAT), edits=Instructions(pins=(pin,)))
    assert any(
        s.pinned and s.id == pin.id and s.geometry.equals(pin.geometry)
        for s in sheet.glaciers.resolved
    )
    with pytest.raises(ValueError, match="downhill"):
        solve(
            valley(),
            climate(),
            edits=Instructions(pins=(replace(pin, geometry=pin.geometry.reverse()),)),
        )


def test_warm_child_with_off_map_source_keeps_the_inland_toe() -> None:
    parent = solve(valley(), climate())
    grid = Grid.cover((7000, -3500, 16000, 3500), 500)
    bed = valley(grid)
    dry = np.zeros_like(bed.surface.heights)
    warm = replace(climate(dry), air=Temperature(dry + 12, dry))
    child = solve(bed, warm, parent=parent)
    assert len(child.meltwater) == 1
    outlet = child.meltwater[0]
    assert outlet.source == parent.glaciers.resolved[0].id
    assert 8000 < outlet.point[0] < 15000
    assert outlet.volume_m3_year > 0
    assert not child.retained_snow_m.any()


def test_equatorial_frost_needs_height_charge_crystal_and_snow() -> None:
    height = np.where(X < 5000, 1600.0, 200.0)
    bed = replace(valley(), surface=Surface(GRID, height))
    rain = FLAT + 1600
    clear = FLAT + 26 - height * 0.0062
    live = FLAT + 0.004
    crystal = FLAT + 0.08

    def cover(held: Field, stone: Field, wet: Field) -> Ice:
        air = Temperature(clear - aurora.summit_frost_c(height, held, stone), FLAT + 4)
        return solve(bed, replace(climate(wet), air=air))

    sheet = cover(live, crystal, rain)
    assert sheet.thickness[:, :3].min() > 10
    assert not sheet.thickness[:, -5:].any()
    assert not cover(FLAT, crystal, rain).thickness.any()
    assert not cover(live, FLAT, rain).thickness.any()
    assert not cover(live, crystal, FLAT).thickness.any()


def test_former_sheet_reaches_cool_dry_plains_but_spares_warm_lowlands() -> None:
    sky = climate(FLAT, cooling=21)
    cold = solve(valley(), replace(sky, air=Temperature(FLAT + 8, FLAT)))
    warm = solve(valley(), replace(sky, air=Temperature(FLAT + 19, FLAT)))
    assert cold.relict.max() > 10
    assert not warm.relict.any()
    assert not warm.displacement.any()


def test_live_vein_ends_a_tongue_and_releases_its_water_at_the_crossing() -> None:
    bed = valley()
    current = np.where((X > 9000) & (X < 11000), 2.0, 0.0)
    heat = fire.basal_melt(FLAT, current)
    sheet = solve(replace(bed, laws=replace(bed.laws, basal=heat)), climate())
    assert sheet.thickness[:, 7].max() > 10
    assert not sheet.thickness[:, 9:].any()
    assert len(sheet.meltwater) == 1
    outlet = sheet.meltwater[0]
    assert 9000 < outlet.point[0] < 11000
    assert outlet.volume_m3_year > 2e6


def test_refined_fire_core_opens_a_hole_in_an_inherited_cap() -> None:
    broad = Grid.cover((0, -40000, 80000, 40000), 4000)
    bed = valley(broad)
    sheet = solve(bed, climate(np.full_like(bed.surface.heights, 1000.0)))
    child = valley(Grid.cover((8000, 5000, 22000, 19000), 1000))
    x, y = child.surface.grid.points()
    core = np.hypot(x - 15000, y - 12000) < 2400
    basal = fire.basal_melt(np.where(core, 8.0, 0.0), np.zeros_like(x))
    bed = replace(child, laws=replace(child.laws, basal=basal))
    result = solve(bed, climate(np.full_like(x, 1000.0)), parent=sheet)
    assert not result.thickness[core].any()
    assert not result.relict[core].any()
    assert result.thickness[~core].mean() > 50
    assert all(not s.geometry.contains(geo.Point(15000, 12000)) for s in result.glaciers.resolved)
    assert any(np.hypot(m.point[0] - 15000, m.point[1] - 12000) < 2400 for m in result.meltwater)
