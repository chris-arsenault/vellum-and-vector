"""Matched interventions on the live climate pipeline, holding sibling inputs fixed."""

from dataclasses import replace

import numpy as np
from atlas.generation.copperhead.catalogues.interactions import HEAT
from atlas.generation.copperhead.catalogues.magic.fire import ACTIVE
from atlas.generation.copperhead.processes import climate
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.climate import (
    CurrentControls,
    ThermalControls,
    WindControls,
)
from atlas.generation.copperhead.products.magic import Layer

from .contract import Edge, Effect, measure


def effects():
    for source in (
        "terrain",
        "coast.distance",
        "fire.energy",
        "aurora.incident",
        "greenwood.vitality",
        "hallowed.sanctity",
        "pressure.intensity",
        "salt.deposit",
    ):
        area = {"terrain": "land", "coast.distance": "coast"}.get(source, "source")
        action = {"terrain": "flatten", "coast.distance": "reverse sign"}.get(
            source, "remove"
        )
        if source != "salt.deposit":
            yield Effect(
                Edge(source, "atmosphere"),
                "wind.velocity",
                action,
                area,
                0.04,
                "relative",
            )
        if source not in ("greenwood.vitality", "pressure.intensity"):
            minimum, direction = {
                "terrain": (1, "increase"),
                "fire.energy": (2, "decrease"),
                "aurora.incident": (0.75, "increase"),
            }.get(source, (0.25, "either"))
            yield Effect(
                Edge(source, "thermal"),
                "thermal.mean_c",
                action,
                area,
                minimum,
                "°C",
                direction,
            )
    for source, action in (
        ("wind.speed", "scale 0.1"),
        ("wind.heading", "rotate 90 degrees"),
    ):
        yield Effect(
            Edge("wind", "thermal"),
            "thermal.seasonal_range_c",
            action,
            "coastal land",
            0.5,
            "°C",
            component=source,
        )
        yield Effect(
            Edge("wind", "ocean"),
            "ocean.surface",
            action,
            "sea",
            0.05,
            "relative",
            component=source,
        )
    yield Effect(
        Edge("wind", "thermal"),
        "thermal.mean_c",
        "expose",
        "sheltered",
        0.25,
        "°C",
        component="wind.shelter",
    )
    yield Effect(
        Edge("ocean.temperature_c", "thermal"),
        "thermal.mean_c",
        "warm 8°C",
        "coastal land",
        1,
        "°C",
        "increase",
    )
    for source, area in (
        ("pressure.sources", "pressure"),
        ("pressure.intensity", "pressure"),
        ("pressure.flux.east", "pressure"),
        ("pressure.flux.north", "pressure"),
        ("hallowed.sanctity", "source"),
        ("land", "coast"),
    ):
        layer = "pressure.flux" if source.startswith("pressure.flux.") else source
        yield Effect(
            Edge(layer, "ocean"),
            "ocean.surface",
            "remove",
            area,
            0.05,
            "relative",
            component=source if layer != source else "",
        )
    for source, area, action in (
        ("pressure.intensity", "shelf", "remove"),
        ("terrain", "sea", "flatten"),
        ("coast.distance", "coast", "reverse sign"),
        ("salt.dissolved", "source", "remove"),
    ):
        yield Effect(
            Edge(source, "ocean"), "ocean.temperature_c", action, area, 0.25, "°C"
        )


def erase(layer, key):
    if isinstance(layer, Layer):
        occurrences = {}
        for uid, item in layer.items():
            fields = item.pattern.fields
            pattern = replace(
                item.pattern, fields=fields | {key: np.zeros_like(fields[key])}
            )
            occurrences[uid] = replace(item, pattern=pattern)
        return replace(layer, occurrences=occurrences)
    if key == "sources":
        return replace(layer, sources=())
    return replace(layer, **{key: np.zeros_like(getattr(layer, key))})


def change(g, source):
    if source == "terrain":
        return replace(
            g,
            terrain=replace(
                g.terrain, heights=np.where(g.coast.distance > 0, 0.0, -10.0)
            ),
        )
    if source == "coast.distance":
        return replace(g, coast=replace(g.coast, distance=-g.coast.distance))
    if source == "land":
        return replace(g, land=replace(g.land, land=()))
    name, _, key = source.partition(".")
    if key == "flux.east":
        key = "flux_x"
    elif key == "flux.north":
        key = "flux_y"
    other = erase(getattr(g.magic, name), key)
    return replace(g, magic=replace(g.magic, **{name: other}))


def solve(g, parent=None, sky=None, sea=None):
    return climate.realize(
        World(g, sky, sea),
        WindControls(),
        CurrentControls(),
        ThermalControls(),
        parent,
    )


def outputs(result):
    wind = result.atmosphere.wind
    ocean = result.ocean
    air = result.thermal.sample(*wind.grid.points())
    return {
        "wind.velocity": wind.surface,
        "ocean.surface": ocean.surface,
        "ocean.temperature_c": ocean.temperature_c,
        "thermal.mean_c": air.mean_c,
        "thermal.seasonal_range_c": air.seasonal_range_c,
    }


def difference(before, after):
    if isinstance(before, np.ndarray):
        return after - before
    return np.hypot(after.east - before.east, after.north - before.north)


def temperature_terms(world, t, controls, exterior):
    model = climate.thermal_model(world, controls)
    stations = model.stations
    lat = climate.PlanetaryGrid(model.chart, stations.grid, stations.coast).latitudes()
    local = model.terrain_effects(lat, exterior)
    marine = t.marine_c if t.marine_c is not None else np.zeros_like(t.background_c)
    return {
        "thermal.background": t.background_c - marine,
        "thermal.marine": marine,
        "terrain.lapse": local.lapse_c,
        "terrain.aspect": local.aspect_c,
        "terrain.pooling": local.pooling_c,
        "terrain.foehn": local.foehn_c,
        **world.surface.answers(HEAT),
    }


class Experiment:
    def __init__(self, g, parent=None):
        self.g = g
        self.parent = parent
        self.world = World(g)
        self.base = climate.realize(
            self.world, WindControls(), CurrentControls(), ThermalControls(), parent
        )
        self.stations = climate.stations(self.world)
        self.control = outputs(self.base)

    def perturb(self, edge):
        source = edge.layer
        sky, sea = self.base.atmosphere, self.base.ocean
        g = self.g
        if source.startswith("wind."):
            wind = sky.wind
            v = wind.surface
            if source == "wind.speed":
                wind = replace(
                    wind,
                    surface=replace(
                        v, east=0.1 * v.east, north=0.1 * v.north, speed=0.1 * v.speed
                    ),
                )
            elif source == "wind.heading":
                wind = replace(wind, surface=replace(v, east=-v.north, north=v.east))
            elif source == "wind.shelter":
                wind = replace(wind, shelter=np.zeros_like(wind.shelter))
            else:
                raise KeyError(source)
            sky = replace(sky, wind=wind)
        elif source == "ocean.temperature_c":
            sea = replace(
                sea, temperature_c=sea.temperature_c + 8 * (self.stations.coast <= 0)
            )
        else:
            g = change(g, source)
        if edge.consumer == "atmosphere":
            sky = climate.atmosphere(
                World(g), parent=self.parent.atmosphere if self.parent else None
            )
            return {"wind.velocity": sky.wind.surface}
        if edge.consumer == "ocean":
            sea = climate.ocean(
                World(g, sky), parent=self.parent.ocean if self.parent else None
            )
            return {
                "ocean.surface": sea.surface,
                "ocean.temperature_c": sea.temperature_c,
            }
        return outputs(solve(g, self.parent, sky, sea))

    def signal(self, source):
        sites = self.world.surface
        if source == "pressure.sources":
            if not sites.locations[source](sites.shoreline):
                return np.zeros_like(sites.coast)
            source = "pressure.intensity"
        return sites.magnitude(source)

    def support(self, effect):
        s = self.stations
        dry = s.coast > 0
        coast = abs(s.coast) < 2 * s.grid.step
        area = effect.area
        if (
            effect.edge.layer == "fire.energy"
            and not self.world.surface.ask(ACTIVE).any()
        ):
            return np.zeros_like(dry)
        if (
            effect.edge.layer == "aurora.incident"
            and not self.world.surface.peak("aurora.incident").any()
        ):
            return np.zeros_like(dry)
        if effect.edge.layer == "land" and not self.g.land.land:
            return np.zeros_like(dry)
        if effect.edge.layer == "ocean.temperature_c" and dry.all():
            return np.zeros_like(dry)
        if area == "source":
            signal = self.signal(effect.source)
            mask = signal > 0.25 * signal.max()
            if effect.edge.layer == "fire.energy":
                mask &= self.world.surface.ask(ACTIVE) > 0
            if effect.edge.consumer == "ocean":
                mask &= ~dry
            return mask
        if area in {"shelf", "pressure"}:
            if (
                effect.edge.layer.startswith("pressure.")
                and not self.signal(effect.source).any()
            ):
                return np.zeros_like(dry)
            p = self.signal("pressure.intensity")
            mask = (p > 0.25 * p.max()) & ~dry
            return mask & (s.height_m > -450) if area == "shelf" else mask
        return {
            "land": dry,
            "sea": ~dry,
            "coast": coast,
            "coastal land": dry & coast,
            "sheltered": dry & (self.base.atmosphere.wind.shelter > 0.25),
        }[area]

    def run(self, rules):
        for edge, tests in rules.items():
            changes = {}
            for test in tests:
                if test.source not in changes:
                    changes[test.source] = self.perturb(
                        Edge(test.source, edge.consumer)
                    )
                changed = changes[test.source]
                delta = difference(self.control[test.output], changed[test.output])
                area = self.support(test)
                yield test, measure(test, delta, area), delta, area
