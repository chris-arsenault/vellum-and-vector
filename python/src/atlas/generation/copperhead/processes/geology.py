"""Realize each geological checkpoint and refine from an immediate parent."""

from dataclasses import dataclass, field, replace
from math import ceil
from time import perf_counter

import atlas_native
import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.magic import veil
from atlas.generation.copperhead.displacement import Flow
from atlas.generation.copperhead.grid import Grid, smoothstep
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.landforms import Feature, Landforms
from atlas.generation.copperhead.products.magic import Magic
from atlas.generation.copperhead.products.provinces import Samples, Structure
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Bounds, Scale
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.requests import Controls, Defaults

from . import coherence, continents, landforms, magic, provinces
from .coherence import Constraints, Summits
from .continents.terrain import Coast, ground
from .landforms.terrain import Support, build
from .magic.tears import Contacts, dislocate, tears
from .provinces.terrain import develop


@dataclass(frozen=True)
class Construction:
    seed: int
    controls: Controls
    constraints: Constraints
    land: Continents
    coast: Coast
    structure: Structure
    materials: Samples
    substrate: Surface
    forms: Landforms
    magic: Magic
    foundation: Surface
    formed: Surface
    aurora_change: Field
    greenwood_change: Field
    salt_change: Field
    pressure_change: Field
    tectonic_m: Field
    hallowed_change: Field
    original_forms: Landforms
    before_veil: Surface
    movement: Flow | None

    def material(self, values: Field) -> Field:
        """Locate a scalar carried by the ground, supplied on the construction grid."""
        if values.shape != self.before_veil.heights.shape:
            raise ValueError("Material samples must cover the construction grid")
        return self.movement.reverse.sample(values) if self.movement else values

    def reference(self) -> Surface:
        """Recover the construction coordinates without interpolating a tear twice."""
        if self.movement is None:
            return self.terrain if isinstance(self, Geology) else self.formed
        if not isinstance(self, Geology):
            return self.before_veil
        correction = self.movement.forward.sample(self.terrain.heights - self.formed.heights)
        return Surface(self.formed.grid, self.before_veil.heights + correction)


@dataclass(frozen=True)
class Geology(Construction):
    terrain: Surface
    summits: Summits


def lattice(scale: Scale) -> Grid:
    # Fit longitude exactly, including the join of a cylindrical world.
    step = scale.width / ceil(scale.width / scale.detail)
    a, b, _, _ = scale.bounds
    rows = round(scale.height / step)
    if rows < 2 or scale.width / step < 2:
        raise ValueError("Terrain needs at least two rows and columns")
    bottom = b + (scale.height - rows * step) * 0.5
    return Grid.cover((a, bottom, a + scale.width, bottom + rows * step), step)


@dataclass(frozen=True)
class Instructions:
    coasts: continents.Instructions = field(default_factory=continents.Instructions)
    structure: provinces.Instructions = field(default_factory=provinces.Instructions)
    formations: tuple[Feature, ...] = ()
    rolls: tuple[int, int, int, int] = (0, 0, 0, 0)
    footprint: Geometry | None = None


def construct(
    seed: int,
    scale: Scale,
    controls: Controls,
    constraints: Constraints,
    *,
    parent: Construction | None = None,
    edits: Instructions = Instructions(),
    roll: int = 0,
    timings: dict[str, float] | None = None,
) -> tuple[Construction, Support, Field | None]:
    """Stop at physical construction. Unfinished parents supply raw relief."""
    now = perf_counter()

    def mark(stage: str) -> None:
        nonlocal now
        end = perf_counter()
        if timings is not None:
            timings[stage] = end - now
        now = end

    coast_controls = continents.Controls.model_validate(controls.coasts.model_dump(by_alias=False))
    coast_roll, structure_roll, forms_roll, relief_roll = edits.rolls

    def stream(original: int, purpose: str, n: int) -> int:
        return atlas_native.process_seeds(seed, b"", [(purpose, n)])[0] if n else original

    instructions = replace(
        edits.coasts,
        heights=tuple(
            (a.point, a.height) for a in constraints.anchors if scale.frame.covers(a.point)
        ),
    )
    if parent is None:
        land = continents.world(seed, scale, coast_controls, instructions, roll=coast_roll)
    else:
        land = continents.region(
            replace(parent.land, seed=stream(parent.land.seed, "landmass-topology", coast_roll)),
            scale.bounds,
            coast_controls,
            instructions,
            footprint=edits.footprint,
            sampling=scale,
            grain_at=parent.structure.grain,
        )
    mark("continents")
    grid = lattice(land.scale)
    chart = parent.structure.chart if parent else scale
    coast = ground(land, grid, 0.55 * min(chart.width, chart.height))
    if parent:
        # A newly resolved island can put a beach in a formerly deep cell.
        # Restore the inherited grade as the old offshore distance is reached.
        old_shore = Surface(parent.formed.grid, parent.coast.distance).sample(
            *grid.points(), wraps=parent.land.scale.cylindrical
        )
        retention = smoothstep(
            0.0, np.maximum(parent.formed.grid.step, np.abs(old_shore)), np.abs(coast.distance)
        )
        coast = replace(
            coast,
            parent_weight=retention,
            surface=parent.coast.surface.refine(
                coast.surface, coast.distance, wraps=parent.land.scale.cylindrical, weight=retention
            ),
        )
    mark("coast")
    structure_controls = provinces.Controls.model_validate(
        controls.structure.model_dump(by_alias=False)
    )
    st = (
        provinces.region(
            replace(
                parent.structure,
                seed=stream(parent.structure.seed, "geological-structure", structure_roll),
            ),
            land,
            structure_controls,
            edits.structure,
        )
        if parent
        else provinces.world(seed, land, structure_controls, edits.structure, roll=structure_roll)
    )
    mark("provinces")
    substrate, samples = develop(
        coast, st, stream(st.seed, "elevation", relief_roll), controls.roughness
    )
    inherited = None
    base = substrate
    if parent:
        points = grid.points()
        wraps = parent.land.scale.cylindrical
        rock = parent.substrate.sample(*points, wraps=wraps)
        source = parent.terrain if isinstance(parent, Geology) else parent.formed
        inherited = source.sample(*points, wraps=wraps)
        # Add the same newly resolved rock detail to the two distinct grades.
        # The finished parent already contains its own broad substrate.
        detail = substrate.detail(coast.distance, parent.substrate.grid.step)
        reference = (
            parent.reference().sample(*points, wraps=wraps) if parent.movement else inherited
        )
        base = substrate.over(reference, coast.distance, detail, coast.parent_weight)
        substrate = substrate.over(rock, coast.distance, detail, coast.parent_weight)
    mark("substrate")
    forms = (
        landforms.region(
            replace(
                parent.original_forms,
                seed=stream(parent.original_forms.seed, "landforms", forms_roll),
                controls=controls.landforms,
            ),
            land,
            st,
            pins=edits.formations,
        )
        if parent
        else landforms.world(
            seed, land, st, controls.landforms, pins=edits.formations, roll=roll or forms_roll
        )
    )
    mark("landforms")
    fire = magic.fire_layer(st, forms, parent.magic.fire if parent else None)
    hardening = fire.sample(grid, "hardening")
    mark("fire")
    old_wards = parent.magic.hallowed if parent else None
    wards = magic.hallowed_layer(st, forms, base, old_wards)
    protection = magic.Protection(wards, base, coast.distance, old_wards)
    mark("hallowed")
    period = land.scale.width if land.scale.cylindrical else None
    support: Support = {}
    formed = build(
        base,
        coast.distance,
        forms.formations,
        period,
        support=support,
        hardening=hardening,
        deform=protection,
        inherited=frozenset(s.id for s in parent.forms.formations) if parent else frozenset(),
        parent_step=parent.formed.grid.step if parent else None,
    )
    mark("construction")
    before = formed.heights
    sky, formed = magic.crystallize(
        seed, st.chart, samples, formed, coast.distance, parent.magic.aurora if parent else None
    )
    aurora_change = formed.heights - before
    mark("aurora")
    prior = parent.magic.greenwood if parent else None
    colonies = magic.greenwood_layer(st, forms, formed, prior)
    parent_step = parent.formed.grid.step if parent else None
    before = formed.heights
    formed = magic.displace(
        formed, coast.distance, colonies, "dissolution_m", -1, prior, parent_step
    )
    greenwood_change = formed.heights - before
    mark("greenwood")
    prior = parent.magic.salt if parent else None
    deposits = magic.salt_layer(st, forms, formed, prior)
    before = formed.heights
    formed = magic.displace(formed, coast.distance, deposits, "expansion_m", 1, prior, parent_step)
    salt_change = formed.heights - before
    mark("salt")
    before = formed.heights
    pressure, formed = magic.crush(
        land,
        st.chart,
        samples.rock.reshape(before.shape),
        formed,
        coast.distance,
        parent.magic.pressure if parent else None,
    )
    pressure_change = formed.heights - before
    mark("pressure")
    contacts = Contacts(
        grid,
        {"energy": fire, "vitality": colonies, "deposit": deposits},
        {"retained": sky.retained, "pressure": veil.coastal(pressure.intensity, coast.distance)},
        wards,
    )
    fractures = tears(seed, scale, contacts, parent.magic.veil if parent else None)
    sources = Magic(fire, colonies, deposits, wards, sky, pressure, fractures)
    before_veil = formed
    formed, moved, movement = dislocate(fractures, formed, coast.distance, forms, support)
    mark("veil")
    return (
        Construction(
            seed,
            controls,
            constraints,
            land,
            coast,
            st,
            samples,
            substrate,
            moved,
            sources,
            base,
            formed,
            aurora_change,
            greenwood_change,
            salt_change,
            pressure_change,
            protection.incoming,
            protection.change,
            forms,
            before_veil,
            movement,
        ),
        support,
        inherited,
    )


def run(
    seed: int,
    scale: Scale,
    controls: Controls,
    constraints: Constraints,
    *,
    parent: Geology | None = None,
    edits: Instructions = Instructions(),
    roll: int = 0,
    timings: dict[str, float] | None = None,
) -> Geology:
    raw, support, inherited = construct(
        seed, scale, controls, constraints, parent=parent, edits=edits, roll=roll, timings=timings
    )
    start = perf_counter()
    period = raw.land.scale.width if raw.land.scale.cylindrical else None
    terrain = coherence.finish(
        raw.formed,
        raw.coast.distance,
        constraints,
        parent=inherited,
        parent_weight=raw.coast.parent_weight,
        period=period,
    )
    summits = coherence.measure(terrain, raw.land.scale.cylindrical, support)
    if timings is not None:
        timings["coherence"] = perf_counter() - start
    return Geology(
        seed,
        controls,
        constraints,
        raw.land,
        raw.coast,
        raw.structure,
        raw.materials,
        raw.substrate,
        raw.forms,
        raw.magic,
        raw.foundation,
        raw.formed,
        raw.aurora_change,
        raw.greenwood_change,
        raw.salt_change,
        raw.pressure_change,
        raw.tectonic_m,
        raw.hallowed_change,
        raw.original_forms,
        raw.before_veil,
        raw.movement,
        terrain,
        summits,
    )


EMPTY = Constraints()


def world(
    seed: int,
    scale: Scale = continents.DEFAULT_SCALE,
    *,
    controls: Controls | None = None,
    constraints: Constraints = EMPTY,
    roll: int = 0,
    timings: dict[str, float] | None = None,
) -> Geology:
    return run(
        seed,
        scale,
        controls or Defaults(action="defaults").controls(),
        constraints,
        roll=roll,
        timings=timings,
    )


def region(parent: Geology, bounds: Bounds, *, timings: dict[str, float] | None = None) -> Geology:
    scale = parent.land.scale.model_copy(update={"bounds": bounds, "cylindrical": False})
    return run(
        parent.seed, scale, parent.controls, parent.constraints, parent=parent, timings=timings
    )
