"""Replay individual world solvers against their immediate, realized inputs."""

from dataclasses import replace
from unittest.mock import patch

import numpy as np
import shapely as sh
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.tectonics import Role
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.processes import geology as geo
from atlas.generation.copperhead.products.provinces import ROCK_KEYS
from atlas.generation.materials.crust import Crust

from .climate import change
from .contract import Edge, Effect, measure


def effects():
    # The formation footprint and the individual magical quantities are measured
    # before any subsequent terrain correction can hide a missing response.
    for consumer, sources, output, minimum, unit in (
        ("coast", "land", "coast.distance", 1000, "m"),
        ("coast", "islands", "coast.surface", 5, "m"),
        ("provinces", "land", "crust type", 1, "class"),
        (
            "substrate",
            "coast.distance coast.surface provinces systems",
            "substrate",
            5,
            "m",
        ),
        ("landforms", "land provinces systems crust", "formation footprint", 1, "body"),
        ("landforms", "rock", "formation rock", 1, "class"),
        ("fire", "provinces systems formations", "fire.energy", 0.05, "energy"),
        (
            "hallowed",
            "provinces systems substrate",
            "hallowed.sanctity",
            0.05,
            "sanctity",
        ),
        (
            "construction",
            "coast.distance substrate formations fire.hardening hallowed.sanctity",
            "relief",
            2,
            "m",
        ),
        ("pressure", "rock", "excavation", 0.5, "m"),
        ("aurora", "rock", "aurora.retained", 0.02, "memory"),
        ("aurora", "coast.distance grain relief", "cleaving", 0.5, "m"),
        ("greenwood", "coast.distance", "dissolution", 0.5, "m"),
        (
            "greenwood",
            "provinces systems relief",
            "greenwood.vitality",
            0.05,
            "vitality",
        ),
        ("salt", "coast.distance", "expansion", 0.5, "m"),
        (
            "salt",
            "systems formations relief crust rock",
            "salt.deposit",
            0.05,
            "deposit",
        ),
        (
            "pressure",
            "coast.distance relief",
            "pressure.intensity",
            0.02,
            "intensity",
        ),
        (
            "veil",
            "fire.energy greenwood.vitality salt.deposit aurora.retained pressure.intensity coast.distance",
            "veil.tear",
            0.02,
            "tear",
        ),
        ("veil", "hallowed.sanctity", "veil.openings", 1, "site"),
        ("veil", "relief", "displacement", 2, "m"),
        ("veil", "formations", "moved footprint", 1, "body"),
        ("coherence", "coast.distance formed", "terrain", 2, "m"),
    ):
        if (
            consumer in {"fire", "hallowed", "greenwood", "salt"}
            and "provinces" in sources.split()
        ):
            sources += " crust rock"
        for source in sources.split():
            action = {
                "land": "remove largest landmass",
                "coast.distance": "reverse sign",
                "coast.surface": "raise 200 m",
                "crust": "exchange crust types",
                "provinces": "turn province strike 90 degrees",
                "grain": "turn 90 degrees",
                "rock": "shift rock suite",
                "relief": "flatten",
                "substrate": "flatten",
                "formed": "flatten",
            }.get(source, "remove")
            if source == "provinces" and consumer in ("substrate", "hallowed"):
                action = "exchange continental and marine province lithology"
            if source == "systems" and consumer == "substrate":
                action = "introduce a spreading ridge across the deep basin"
            if source == "systems" and consumer in ("salt", "greenwood"):
                action = "introduce a fault through the host"
            if consumer == "veil" and source == "coast.distance":
                action = "move coast offshore"
            if consumer in {"greenwood", "salt", "hallowed"} and source in {
                "substrate",
                "relief",
            }:
                action = "submerge"
            layer = {
                "islands": "land",
                "grain": "provinces",
                "coast.surface": "terrain",
                "substrate": "terrain",
                "relief": "terrain",
                "formed": "terrain",
            }.get(source, source)
            yield Effect(
                Edge(layer, consumer),
                output,
                action,
                "active footprint",
                minimum,
                unit,
                fraction=0.01,
                component=source if source != layer else "",
            )


def alter(g, edge):
    source = edge.layer
    if edge.consumer == "veil" and source == "coast.distance":
        return replace(
            g, coast=replace(g.coast, distance=g.coast.distance + 3 * geo.veil.WIDTH_M)
        )
    if edge.consumer == "hallowed" and source == "substrate":
        return replace(
            g, substrate=geo.Surface(g.substrate.grid, -abs(g.substrate.heights) - 1)
        )
    if edge.consumer in {"greenwood", "salt"} and source == "relief":
        return replace(
            g, before_veil=geo.Surface(g.terrain.grid, -abs(g.before_veil.heights) - 1)
        )
    if source == "land":
        mass = max(g.land.land, key=lambda m: m.geometry.area)
        return replace(
            g, land=replace(g.land, land=tuple(m for m in g.land.land if m is not mass))
        )
    if source == "islands":
        return replace(g, land=replace(g.land, islands=Family()))
    if source == "coast.surface":
        return replace(
            g,
            coast=replace(
                g.coast,
                surface=geo.Surface(g.terrain.grid, g.coast.surface.heights + 200),
            ),
        )
    if source == "provinces" and edge.consumer in {
        "hallowed",
        "substrate",
        "construction",
    }:
        return provinces(g)
    if source == "systems" and edge.consumer in {"substrate", "salt", "greenwood"}:
        return transect(g, edge.consumer)
    if source == "provinces":
        blocks = tuple(
            replace(b, domain=replace(b.domain, strike=b.domain.strike + np.pi / 2))
            for b in g.structure.provinces.subjects
        )
        return replace(
            g,
            structure=replace(
                g.structure, provinces=replace(g.structure.provinces, subjects=blocks)
            ),
        )
    if source == "crust":

        def swap(block):
            key = block.domain.crust
            new = Crust.SHIELD if key != Crust.SHIELD else Crust.SEDIMENTARY
            return replace(block, domain=replace(block.domain, crust=new))

        blocks = tuple(map(swap, g.structure.provinces.subjects))
        return replace(
            g,
            structure=replace(
                g.structure, provinces=replace(g.structure.provinces, subjects=blocks)
            ),
        )
    if source == "systems":
        return replace(g, structure=replace(g.structure, systems=Family()))
    if source == "formations":
        return replace(
            g, original_forms=replace(g.original_forms, families={}, sections=())
        )
    if source in {"substrate", "formed", "relief"}:
        field = "before_veil" if source == "relief" else source
        surface = getattr(g, field)
        return replace(
            g, **{field: geo.Surface(surface.grid, np.sign(surface.heights) * 10)}
        )
    if source == "grain":
        return replace(
            g, materials=replace(g.materials, grain=g.materials.grain + np.pi / 2)
        )
    if source == "rock":
        return replace(
            g,
            materials=replace(
                g.materials, rock=(g.materials.rock + 1) % len(ROCK_KEYS)
            ),
        )
    return change(g, source)


def provinces(g):
    from atlas.generation.materials.crust import CRUSTS

    def exchange(b):
        if CRUSTS[b.domain.crust].marine:
            kind = (
                Crust.SHELF_SEDIMENT
                if b.domain.crust == Crust.OCEAN_BASALT
                else Crust.OCEAN_BASALT
            )
            return replace(b, domain=replace(b.domain, crust=kind))
        kind = Crust.SEDIMENTARY if b.domain.crust == Crust.SHIELD else Crust.SHIELD
        return replace(
            b, domain=replace(b.domain, crust=kind, strike=b.domain.strike + np.pi / 2)
        )

    original = g.structure.provinces
    layer = replace(original, subjects=tuple(map(exchange, original.subjects)))
    return replace(g, structure=replace(g.structure, provinces=layer))


def transect(g, consumer):
    st = g.structure
    if consumer == "substrate":
        i, j = np.unravel_index(g.substrate.heights.argmin(), g.substrate.heights.shape)
        grid = g.substrate.grid
        x, y = grid.x[j], grid.y[i]
        span = g.scale.span / 4
        role = Role.RIDGE
    else:
        item = host(g, consumer)
        x, y = item.subject.centre.coords[0]
        span = item.extent_m
        role = Role.FAULT
    source = st.paths[0]
    body = sh.LineString([(x - span, y), (x + span, y)])
    route = replace(source.domain, role=role, width=span / 2)
    trace = replace(
        source,
        id=identity(source.id, "crossing"),
        centre=sh.Point(x, y),
        body=body,
        domain=route,
    )
    systems = replace(st.systems, subjects=(*st.systems.subjects, trace))
    return replace(g, structure=replace(st, systems=systems))


def host(g, consumer):
    return max(getattr(g.magic, consumer).values(), key=lambda o: o.extent_m)


def footprints(forms, grid, *, material=False):
    x, _y = grid.points()
    result = np.zeros_like(x)
    for f in forms.formations:
        w = geo.Surface(grid, result).window(f.geometry.bounds, 0)
        if w:
            mask = sh.intersects_xy(f.geometry, *w.grid.points())
            if material:
                w.read(result)[mask] = 1 + ROCK_KEYS.index(f.domain.rock)
            else:
                w.read(result)[:] += mask
    return result


def construction(g):
    d = g.coast.distance
    m = g.magic
    protection = geo.magic.Protection(m.hallowed, g.substrate, d)
    effects = geo.landforms.TerrainEffects(
        m.fire.sample(g.substrate.grid, "hardening"), protection
    )
    period = g.scale.width if g.scale.cylindrical else None
    return geo.apply_relief(
        g.substrate, d, g.original_forms.formations, period, support={}, effects=effects
    ).heights


def surface_at(g, stage):
    # Each local operation receives the immediately preceding grade.
    z = g.before_veil.heights
    for process, delta in (
        ("pressure", g.pressure_change),
        ("salt", g.salt_change),
        ("greenwood", g.greenwood_change),
        ("aurora", g.aurora_change),
    ):
        z = z - delta
        if process == stage:
            break
    return geo.Surface(g.before_veil.grid, z)


def contact(g, output):
    m = g.magic
    grid = g.terrain.grid
    if output in {"veil.tear", "veil.openings"}:
        signals = geo.Contacts(
            grid,
            {"energy": m.fire, "vitality": m.greenwood, "deposit": m.salt},
            {
                "retained": m.aurora.retained,
                "pressure": geo.veil.coastal(m.pressure.intensity, g.coast.distance),
            },
            m.hallowed,
        )
        tears = geo.tears(g.seed, g.scale, signals, None)
        if output == "veil.tear":
            return tears.sample(grid, "tear")
        occupancy = np.zeros_like(g.coast.distance)
        for opening in tears.openings:
            x, y = opening.point
            occupancy[abs(grid.y - y).argmin(), abs(grid.x - x).argmin()] += 1
        return occupancy
    result, forms, _ = geo.dislocate(
        m.veil, g.before_veil, g.coast.distance, g.original_forms, {}
    )
    if output == "displacement":
        return result.heights - g.before_veil.heights
    return footprints(forms, grid) - footprints(g.original_forms, grid)


def solve(g, stage, output, probe_grid=None):
    st, m = g.structure, g.magic
    grid = g.terrain.grid
    d = g.coast.distance
    forms = g.original_forms
    if stage == "coast":
        shore = geo.ground(g.land, grid, 0.55 * min(g.scale.width, g.scale.height))
        return shore.distance if output == "coast.distance" else shore.surface.heights
    if stage == "provinces":
        structure = geo.provinces.world(
            g.seed,
            g.land,
            geo.provinces.Controls.model_validate(g.controls.structure.model_dump()),
        )
        x, y = grid.points()
        return (
            structure.sample(np.column_stack((x.ravel(), y.ravel())), nearest=True)
            .crust.reshape(x.shape)
            .astype(float)
        )
    if stage == "substrate":
        return geo.develop_substrate(g.coast, st, st.seed, g.controls.roughness)[
            0
        ].heights
    if stage == "landforms":
        return footprints(
            geo.landforms.world(g.seed, g.land, st, g.controls.landforms),
            grid,
            material=output == "formation rock",
        )
    if stage == "fire":
        return geo.magic.fire_layer(st, forms).sample(grid, "energy")
    if stage == "hallowed":
        return geo.magic.hallowed_layer(st, forms, g.substrate).sample(grid, "sanctity")
    if stage == "construction":
        return construction(g)
    if stage == "veil":
        return contact(g, output)
    if stage == "coherence":
        return geo.coherence.finish(
            g.formed,
            d,
            g.constraints,
        ).heights
    surface = surface_at(g, stage)
    if stage == "aurora":
        sky, after = geo.magic.crystallize(
            g.seed, st.chart, g.materials, surface, d, None
        )
        return (
            sky.retained
            if output == "aurora.retained"
            else after.heights - surface.heights
        )
    if stage == "greenwood":
        if output == "dissolution":
            return (
                geo.magic.displace(surface, d, m.greenwood, "dissolution_m", -1).heights
                - surface.heights
            )
        return geo.magic.greenwood_layer(st, forms, surface).sample(
            probe_grid or grid, "vitality"
        )
    if stage == "salt":
        if output == "expansion":
            return (
                geo.magic.displace(surface, d, m.salt, "expansion_m", 1).heights
                - surface.heights
            )
        return geo.magic.salt_layer(st, forms, surface).sample(
            probe_grid or grid, "deposit"
        )
    if stage == "pressure":
        pressure, after = geo.magic.crush(
            g.land, st.chart, g.materials.rock.reshape(d.shape), surface, d, None
        )
        return (
            after.heights - surface.heights
            if output == "excavation"
            else pressure.intensity
        )
    raise KeyError(stage)


def perturbed(g, test, probe_grid):
    # Families ask for material at their own sites. Intervene at the same native
    # sampler as production, not just the coarser copy in the checkpoint.
    consumer = test.edge.consumer
    if test.source == "rock" and consumer in {
        "landforms",
        "fire",
        "hallowed",
        "greenwood",
        "salt",
    }:
        original = geo.Structure.sample

        def shift(st, *args, **kwargs):
            sample = original(st, *args, **kwargs)
            return replace(
                sample,
                rock=np.where(
                    sample.rock < 0, sample.rock, (sample.rock + 1) % len(ROCK_KEYS)
                ),
            )

        with patch.object(geo.Structure, "sample", shift):
            return solve(g, consumer, test.output, probe_grid)
    other = alter(g, Edge(test.source, consumer))
    return solve(other, consumer, test.output, probe_grid)


def run(g, rules, probe_grid=None):
    control = {}
    for edge, tests in rules.items():
        for test in tests:
            key = edge.consumer, test.output
            if key not in control:
                control[key] = solve(g, *key, probe_grid)
            before = control[key]
            after = perturbed(g, test, probe_grid)
            area = (abs(before) > 0) | (abs(after) > 0)
            if test.source == "islands":
                area = g.coast.coverage > 0
            if test.source == "coast.surface":
                area = g.coast.coverage > 0.1
            if edge.layer == "fire.hardening":
                area = g.magic.fire.sample(g.terrain.grid, "hardening") > 0.05
            if edge.layer == "hallowed.sanctity" and test.output != "veil.openings":
                area &= g.magic.hallowed.sample(g.terrain.grid, "sanctity") > 0.05
            delta = after - before
            yield test, measure(test, delta, area), delta, area


def ridge_section(g):
    # The abyssal hill spectrum has a 20 km wavelength. Exercise it on a
    # 2 km grid in the deepest basin rather than aliasing it on a world grid.
    i, j = np.unravel_index(g.substrate.heights.argmin(), g.substrate.heights.shape)
    grid = g.terrain.grid
    x, y = grid.x[j], grid.y[i]
    fine = geo.Grid.cover((x - 120000, y - 120000, x + 120000, y + 120000), 2000)
    shore = geo.ground(g.land, fine, 0.55 * min(g.scale.width, g.scale.height))
    return replace(g, coast=shore)


def windows(g, rules):
    pending = rules.copy()
    ridge = Edge("systems", "substrate")
    if ridge in pending:
        case = ridge_section(g)
        yield "ridge", case.coast.surface.grid, {ridge: pending.pop(ridge)}, case
    for consumer in ("salt", "greenwood"):
        if not getattr(g.magic, consumer):
            continue
        edges = [
            e
            for e, t in pending.items()
            if e.consumer == consumer
            and t[0].output in {"salt.deposit", "greenwood.vitality"}
            and e.layer != "provinces"
        ]
        if edges:
            yield (
                consumer,
                host(g, consumer).grid,
                {e: pending.pop(e) for e in edges},
                g,
            )
    yield "geology", g.terrain.grid, pending, g
