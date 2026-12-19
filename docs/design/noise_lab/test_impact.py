"""Production world queries, direct physical responses and GIS projections."""

from dataclasses import replace

import numpy as np
import pytest
from atlas.generation.copperhead.catalogues.interactions import HEAT
from atlas.generation.copperhead.processes import climate
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.climate import (
    CurrentControls,
    ThermalControls,
    WindControls,
)

from .impact import climate as trials
from .impact import probes
from .impact.basin import basin
from .impact.climate import Experiment
from .impact.contract import Edge, Effect, measure
from .impact.world import Inspection

SEA = Edge("ocean.temperature_c", "thermal")
PROBE = Effect(SEA, "thermal.mean_c", "warm 8°C", "coastal land", 1, "°C", "increase")


def test_one_new_heat_provider_reaches_the_solver_point_and_overlay():
    g = basin()
    control = Experiment(g)
    state = World(g)

    def vents(s):
        return np.where(s.coast > 0, 4.0, 0.0)

    extra = HEAT.response("vent.warming", vents)
    state = World(g, book=state.book.including(extra))
    xy = (3.05e6, 1.95e6)
    assert "wind.speed" not in state.state_at(*xy)
    grid = control.stations.grid
    before = control.world.state_at(*xy, HEAT)[HEAT.name]
    assert state.state_at(*xy, HEAT, grid=grid)[HEAT.name] > before + 3
    climate.realize(state, WindControls(), CurrentControls(), ThermalControls())
    assert "wind.speed" in state.state_at(*xy)
    study = Inspection(state)
    added = study.explain("thermal.mean_c", *xy)
    assert added.value > control.world.state_at(*xy)["thermal.mean_c"] + 3
    assert added.contributions["vent.warming"] > 3
    assert study.delta("vent.warming").at(*xy) > 3
    assert np.nanmax(study.delta("vent.warming").values) > 3
    assert study.delta("vent.warming").at(2.95e6, 1.95e6) < 1
    assert study.without("vent").delta("thermal.mean_c").at(*xy) < -3


def test_new_signed_incident_field_encounters_the_existing_barrier():
    sites = World(basin()).surface
    incoming = np.ones_like(sites.coast)
    moved = sites.transport(incoming)
    assert moved.min() < 0.3
    assert moved.max() > 1.1
    reverse = sites.transport(-incoming)
    assert reverse.min() < -1.1
    assert reverse.max() > -0.3


def test_delta_requires_area_direction_and_material_effect():
    area = np.zeros((20, 20), dtype=bool)
    delta = np.full(area.shape, 3.0)
    assert measure(PROBE, delta, area).status == "unexercised"
    area[:10] = True
    delta[area] = 0.01
    delta[0, 0] = 50
    assert measure(PROBE, delta, area).status == "weak"
    delta[area] = -4.0
    assert measure(PROBE, delta, area).status == "weak"
    delta[:3] = 2.0
    assert measure(PROBE, delta, area).status == "pass"
    delta[0, 0] = np.nan
    assert measure(PROBE, delta, area).status == "invalid"
    with pytest.raises(ValueError):
        replace(PROBE, minimum=0)


def test_climate_runs_every_promised_intervention_and_samples_the_actual_map():
    from .impact.publication import audit

    air = probes(trials)
    world = Experiment(basin())
    child = Experiment(basin(True), world.base)
    for experiment in (world, child):
        for rule, result, _, _ in experiment.run(air):
            assert result.status == "pass", (rule, result)
        assert not audit(experiment.g, experiment.base)["violations"]
        info = experiment.world.sample([(2.95e6, 1.95e6), (3.05e6, 1.95e6)])
        assert np.isfinite(info["ocean.temperature_c"][0])
        assert np.isnan(info["ocean.temperature_c"][1])
        assert "fire_c" not in info
        diagnostics = trials.temperature_terms(
            experiment.world,
            experiment.base.thermal,
            ThermalControls(),
            experiment.parent.atmosphere.wind if experiment.parent else None,
        )
        assert diagnostics["fire.warming"].max() > 1
        assert diagnostics["terrain.lapse"].min() < -1
        assert experiment.world.state_at(3.05e6, 1.95e6)["terrain"] > 0


def test_cutting_the_downstream_input_fails_even_if_a_field_is_read(monkeypatch):
    from atlas.generation.copperhead.processes.climate import ThermalModel

    original = ThermalModel.solve
    experiment = Experiment(basin())
    held = experiment.base.ocean.temperature_c

    def trivial(self, seed, water, parent, exterior):
        return original(self, seed, held + 0.00001 * (water - held), parent, exterior)

    monkeypatch.setattr(ThermalModel, "solve", trivial)
    _, measurement, _, _ = next(experiment.run({SEA: [PROBE]}))
    assert measurement.eligible > 10
    assert measurement.status == "weak"


def test_a_contact_measures_ward_sealing_and_actual_feature_motion(monkeypatch):
    from .impact import geology

    contact = basin(contact=True)
    rules = {e: terms for e, terms in probes(geology).items() if e.consumer == "veil"}
    assert all(
        result.status == "pass" for _, result, _, _ in geology.run(contact, rules)
    )

    def unchanged(layer, ground, shore, forms, support):
        return ground, forms, None

    monkeypatch.setattr(geology.geo, "dislocate", unchanged)
    motion = {e: t for e, t in rules.items() if e.layer in {"terrain", "formations"}}
    for _, result, _, _ in geology.run(contact, motion):
        assert result.status != "pass"


def test_projection_identity_and_public_input_order():
    from atlas.generation.copperhead.products.effects import (
        PUBLIC,
        vector_owner,
    )
    from atlas.generation.copperhead.products.effects import Effect as PublicEffect

    from .impact.publication import validate

    validate(PUBLIC)
    with pytest.raises(ValueError, match="No GIS"):
        validate((*PUBLIC, PublicEffect("mystery", "coast")))
    with pytest.raises(ValueError, match="Multiple owners"):
        validate((*PUBLIC, replace(PUBLIC[0], key="other")))
    with pytest.raises(ValueError, match="one public effect"):
        vector_owner("magic", "unknown")
    assert vector_owner("climate", "Pressure") == "ocean.storms"
    assert vector_owner("oceans", "Pressure") == "ocean.surface"
    data = Experiment(basin())
    values = data.world.state_at(2.95e6, 1.95e6)
    assert {
        "wind.east",
        "pressure.flux.east",
        "pressure.flux.north",
        "thermal.mean_c",
    } <= values.keys()
    assert not {"background_c", "pressure.arrivals"} & values.keys()


def test_publication_checks_missing_output_even_when_the_field_exists(monkeypatch):
    from atlas.generation import geology_rasters

    from .impact.publication import audit

    data = Experiment(basin())
    original = geology_rasters.climate_fields

    def missing(*args):
        yield from (row for row in original(*args) if row[0] != "wind.speed")

    monkeypatch.setattr(geology_rasters, "climate_fields", missing)
    assert "Missing raster raster:wind-speed" in audit(data.g, data.base)["violations"]


def test_missing_addressable_feature_and_point_queries(monkeypatch):
    from atlas.generation import geology_features

    from .impact.publication import audit

    data = Experiment(basin())
    g, weather = data.g, data.base
    land = g.land.land[0].id
    assert land in geology_features.features_at(g, weather, 3.05e6, 1.95e6)["land"]
    original = geology_features.projections

    def missing(*args):
        yield from ((k, m) for k, m in original(*args) if m.id != land)

    monkeypatch.setattr(geology_features, "projections", missing)
    assert f"Missing land feature {land}" in audit(g, weather)["violations"]


def test_world_inspection_reads_stored_climate_and_native_grids(tmp_path, monkeypatch):
    from uuid import UUID

    from atlas.generation import checkpoint
    from atlas.generation.candidates import Saved, Settings
    from atlas.generation.copperhead.processes import climate, geology

    g = basin()
    base = Experiment(g).base
    settings = Settings(
        UUID(int=1),
        UUID(int=2),
        0,
        g.scale,
        g.structure.chart,
        g.seed,
        g.controls,
        g.constraints,
        geology.Instructions(),
        None,
    )
    path = tmp_path / "saved.chg"
    path.write_bytes(
        checkpoint.encode(Saved(settings, g, base.atmosphere, base.ocean, base.thermal))
    )

    def unexpected(*args, **kwargs):
        pytest.fail("Read-only inspection tried to run generation")

    monkeypatch.setattr(climate, "realize", unexpected)
    monkeypatch.setattr(geology, "world", unexpected)
    world = Inspection.load(path)
    inland = (3.05e6, 1.95e6)
    offshore = (2.95e6, 1.95e6)
    point = world.state_at(*inland)
    assert point.features["land"]
    assert point.values["ocean.temperature_c"] is None
    assert np.isfinite(world.world.sample([offshore, inland])["ocean.temperature_c"][0])
    assert world.delta("hallowed.diversion").grid is world.geology.terrain.grid
    assert world.delta("fire.warming").grid is world.climate.thermal.grid
    assert world.delta("fire.warming").at(*inland) > 1
    assert world.explain("ocean.temperature_c", *inland).value is None
    assert world.delta("ocean.carried").at(*inland) is None
    with pytest.raises(ValueError, match="outside"):
        world.delta("thermal.marine").at(-1, 0)
    for output, xy in (
        ("terrain", (2.999e6, 1.95e6)),
        ("thermal.mean_c", inland),
        ("wind.speed", inland),
        ("ocean.temperature_c", offshore),
    ):
        info = world.explain(output, *xy)
        assert info.value == pytest.approx(sum(info.contributions.values()))
        assert info.value == pytest.approx(world.state_at(*xy).values[output])


def test_world_explains_an_anchor_between_stations():
    from atlas.generation.copperhead.products.climate import Bearing

    g = basin()
    base = Experiment(g).base
    xy = (3100000.0, 1950000.0)
    pin = Bearing(center=xy, radius_metres=5000, value=-40.0)
    world = Inspection(
        World.realized(g, replace(base, thermal=replace(base.thermal, anchors=(pin,))))
    )
    info = world.explain("thermal.mean_c", *xy)
    assert info.value < -39
    assert info.contributions["thermal.anchors"] < -10
    assert world.delta("thermal.anchors").at(*xy) == pytest.approx(
        info.contributions["thermal.anchors"]
    )


def test_one_pressure_comparison_carries_through_the_parent_and_serves_multiple_outputs(
    monkeypatch,
):
    from atlas.generation.copperhead.processes import climate

    root = basin()
    parent = Inspection(Experiment(root).world)
    child = basin(True)
    world = Inspection(Experiment(child, parent.climate).world, parent)
    original = climate.realize
    calls = []

    def record(g, *args):
        calls.append(g)
        return original(g, *args)

    monkeypatch.setattr(climate, "realize", record)
    study = world.without("pressure")
    assert np.nanmax(abs(study.delta("ocean.surface.speed").values)) > 0.05
    assert np.nanmax(abs(study.delta("thermal.mean_c").values)) > 0.25
    assert len(calls) == 2
    assert all("pressure" not in w.book.providers for w in calls)
    assert calls[1].geology is child
    assert child.magic.pressure.sources


def extended(g, *responses):
    world = World(g)
    return World(g, book=world.book.including(*responses))


def test_another_wave_source_cannot_charge_pressure_or_steal_its_lineage():
    from uuid import UUID

    from atlas.generation import geology_features
    from atlas.generation.copperhead.catalogues.fields import BeamOrigin
    from atlas.generation.copperhead.catalogues.interactions import (
        BEAMS,
        LIFT,
        SEA_HEAT,
        STORM,
        WAVES,
        Beams,
    )

    g = basin()
    p = g.magic.pressure
    zero = np.zeros_like(p.intensity)
    g = replace(
        g,
        magic=replace(
            g.magic, pressure=replace(p, intensity=zero, flux_x=zero, flux_y=zero)
        ),
    )
    tide = WAVES.response("tide.power", lambda s: np.where(s.coast <= 0, 1.0, 0.0))
    origin = BeamOrigin(UUID(int=567), (1.0e6, 1.5e6), (1.0e6, 1.5e6), (1.0, 0.0), 1.0)

    def emit(s):
        power = s.value(tide)
        return Beams((origin,), power, power, np.zeros_like(power))

    world = extended(g, tide, BEAMS.response("tide.beams", emit))
    view = world.surface
    assert view.ask(WAVES).max() > 0.9
    for question, key in [
        (SEA_HEAT, "pressure.warming"),
        (LIFT, "pressure.lift"),
        (STORM, "pressure.storms"),
    ]:
        assert not view.answers(question)[key].any()
    assert not view.answers(BEAMS)["pressure.beams"].intensity.any()
    result = climate.realize(
        world, WindControls(), CurrentControls(), ThermalControls()
    )
    assert result.ocean.storminess.max() > 0.1
    marks = [
        mark
        for effect, mark in geology_features.projections(g, result)
        if effect == "ocean.surface" and origin.id in mark.causes
    ]
    assert marks and all(
        mark.kind == "tide-current" and mark.attrs["tideSource"] == str(origin.id)
        for mark in marks
    )
    assert not World(g, book=world.book.without("tide")).surface.ask(WAVES).any()
    assert World(g, book=world.book.without("pressure")).surface.ask(WAVES).max() > 0.9


def test_another_drag_multiplies_and_is_inspectable_without_a_wind_special_case():
    from atlas.generation.copperhead.catalogues.interactions import MOBILITY

    g = basin()
    world = extended(
        g, MOBILITY.response("mist.drag", lambda s: np.full_like(s.coast, 0.5))
    )
    climate.realize(world, WindControls(), CurrentControls(), ThermalControls())
    study = Inspection(world)
    xy = (3.05e6, 1.95e6)
    value = world.state_at(*xy, MOBILITY)[MOBILITY.name]
    assert 0 < value < 0.5
    assert 0.45 < study.delta("mist.drag").at(*xy) < 0.55
    assert study.delta("greenwood.drag").values.max() > 0
    assert study.delta("pressure.resistance").values.min() < 0.9
    assert np.nanmax(study.without("mist").delta("wind.speed").values) > 0.2


def test_registered_barriers_compose_on_air_current_and_marine_heat():
    from atlas.generation.copperhead.catalogues.interactions import BARRIERS

    g = basin()
    base = Experiment(g)
    incident = []

    def barrier(s):
        def damp(values):
            incident.append(values)
            return values * 0.5

        return damp

    world = extended(g, BARRIERS.response("mist.damp", barrier))
    result = climate.realize(
        world, WindControls(), CurrentControls(), ThermalControls()
    )
    assert (
        result.atmosphere.wind.surface.speed.mean()
        < base.base.atmosphere.wind.surface.speed.mean() * 0.6
    )
    assert (
        result.ocean.surface.speed.mean() < base.base.ocean.surface.speed.mean() * 0.8
    )
    assert np.max(np.abs(result.thermal.marine_c)) < np.max(
        np.abs(base.base.thermal.marine_c)
    )
    assert all(np.any(v) for v in incident)
    assert (
        np.nanmax(abs(Inspection(world).without("mist").delta("wind.speed").values))
        > 0.2
    )


def test_mixed_coast_pixel_uses_the_same_shore_grade_in_gis_and_world(monkeypatch):
    from types import SimpleNamespace

    from atlas.generation import geology_rasters
    from rasterio.io import MemoryFile

    g = basin()
    chart = g.scale.model_copy(update={"cylindrical": True})
    g = replace(
        g,
        land=replace(g.land, scale=chart),
        structure=replace(g.structure, chart=chart, scale=chart),
    )
    study = Experiment(g)
    samples = []

    def capture(writer, header, key, *args):
        if key != "terrain":
            return
        with MemoryFile(args[-1]) as image, image.open() as ds:
            row, col = 0, ds.width - 1
            xy = ds.xy(row, col)
            samples.append((ds.read(1)[row, col], study.world.state_at(*xy)["terrain"]))

    monkeypatch.setattr(geology_rasters, "publish_raster", capture)
    geology_rasters.rasters(
        None, SimpleNamespace(bounds=list(chart.bounds)), g, study.base
    )
    assert samples and all(
        0 < value and abs(value - grade) < 1 for value, grade in samples
    )


def test_marine_inputs_match_the_overlay_mask_and_inactive_origins_have_no_passage():
    from uuid import UUID

    from atlas.generation import geology_features
    from atlas.generation.copperhead.catalogues.interactions import SEA_HEAT

    g = basin()
    pressure = g.magic.pressure
    live = pressure.sources[0]
    silent = replace(
        live, id=UUID(int=806), centre=(live.centre[0] + 100, live.centre[1])
    )
    g = replace(
        g, magic=replace(g.magic, pressure=replace(pressure, sources=(live, silent)))
    )
    state = extended(g, SEA_HEAT.response("tide.heat", lambda s: np.ones_like(s.coast)))
    weather = climate.realize(
        state, WindControls(), CurrentControls(), ThermalControls()
    )
    study = Inspection(state)
    inland = (3.001e6, 1.95e6)
    assert study.delta("tide.heat").at(*inland) is None
    assert state.state_at(*inland, SEA_HEAT)[SEA_HEAT.name] is None
    assert state.state_at(2.99e6, 1.95e6, SEA_HEAT)[SEA_HEAT.name] is not None
    sources = {p.source for p in weather.ocean.passages}
    assert live.id in sources and silent.id not in sources
    assert all(storm.source != silent.id for storm in weather.ocean.storms)
    route = next(p for p in weather.ocean.passages if p.source == live.id)
    for provider, layer, kind, group, effect in [
        ("water", "oceans", "current", "Currents", "ocean.surface"),
        ("wind", "climate", "storm-track", "Storms", "ocean.storms"),
    ]:
        mark = geology_features.marine_mark(
            replace(route, provider=provider), layer, kind, group
        )
        assert geology_features.vector_owner(mark.layer, mark.group) == effect


def test_uniform_canopy_is_evaluated_once_at_each_level():
    from atlas.generation.copperhead.catalogues.interactions import CANOPY
    from atlas.generation.copperhead.products.questions import Book

    half = Book(
        (CANOPY.response("forest.cover", lambda s: np.full_like(s.coast, 0.5)),)
    )
    parent = None
    for g in (basin(), basin(True), basin(contact=True)):
        flat = replace(
            g,
            terrain=replace(g.terrain, heights=np.full_like(g.terrain.heights, 100.0)),
        )
        parent = climate.atmosphere(World(flat, book=half), parent=parent)
        wind = parent.wind
        moving = (wind.circulation.background.speed > 0.01) & (
            flat.terrain.grid.linear(flat.coast.distance, *wind.grid.points()) > 0
        )
        ratio = wind.surface.speed[moving] / wind.circulation.background.speed[moving]
        assert 0.35 < np.median(ratio) < 0.45
        assert wind.shelter.mean() > 0.45


@pytest.mark.parametrize("offset", [0, 1])
def test_a_weak_travelling_source_cannot_borrow_a_neighbours_power(offset):
    from uuid import UUID
    from atlas.generation.copperhead.catalogues.magic.pressure import field

    g = basin()
    pressure = g.magic.pressure
    strong = pressure.sources[0]
    weak = replace(strong, id=UUID(int=807), strength=0.001)
    strong_lane = pressure.arrivals.rows[0]
    weak_lane = strong_lane.copy()
    weak_lane[0] += offset
    weak_lane[1] = 1
    weak_lane[2:5] *= 0.001
    arrivals = replace(pressure.arrivals, rows=np.stack([strong_lane, weak_lane]))
    mixed = field((strong, weak), arrivals, g.terrain.heights, 1.2)
    state = World(replace(g, magic=replace(g.magic, pressure=mixed)))
    power = {source.id: source.power for _, source in state.surface.origins}
    assert power[strong.id] > 0.05
    assert 0 < power[weak.id] < 0.005
    weather = climate.realize(state, WindControls(), CurrentControls(), ThermalControls())
    sources = {p.source for p in weather.ocean.passages}
    assert strong.id in sources and weak.id not in sources


def test_impact_command_uses_the_world_mask_for_marine_deltas(tmp_path):
    import json
    from types import SimpleNamespace
    from .impact import run

    args = SimpleNamespace(terrain=[], climate=True, inputs=None, out=tmp_path, at=(3050000,1950000))
    assert run(args) == 0
    point = json.loads((tmp_path / "impact.json").read_text())["point"]
    assert point["ocean.temperature_c"] is None
    marine = [v for name, v in point["deltas"].items() if "--ocean." in name]
    assert marine and all(v is None for v in marine)
    assert point["diagnostics"]["thermal.background"] is not None
