# Python generation and native computation

**Target architecture.** Python owns generation, including its scientific
equations. The science harness and production call the same implementations.
Rust supplies computational operations that Python can compose. A scientist
changing the relationship between rock porosity and permeability should be
able to observe the effect in a production drainage calculation using the
same installed native binary.

This document expands [ADR 0035](../../adr/0035-generation-domain-ownership.md).
[Copperhead](../copperhead.md) describes the authoring behavior, algorithms
and shared designs to preserve as execution moves into Python.
The [process inventory](../../generation.md#process-ownership) describes the
current implementation. The examples below illustrate the intended division
of work. They do not define new Python APIs or propose changes to the science.

## What each layer owns

| Layer | Responsibility | Implementation |
| --- | --- | --- |
| Application | Requests, permissions, jobs, edits, persistence and publication transactions | Python services and PostGIS |
| Generation orchestration | Product dependencies, strategies, execution order, invalidation, reuse and refinement | Typed Python |
| Domain libraries | Catalogue facts, physical relationships, classification rules, probability weights and transformations | Typed Python with Pydantic at data boundaries |
| Generation processes | How terrain, water, ecosystems and settlements develop from earlier products, which models apply and how their results combine | Python |
| Scientific computation | Array expressions, interpolation, filtering, statistics, optimization and standard solvers | Python using NumPy, SciPy or another suitable scientific library |
| Specialized kernels | Expensive operations that available libraries handle poorly, such as a traversal over a custom adaptive mesh | Rust where the workload justifies it |
| Computational foundations | Deterministic chance and noise, spatial indexes, geometry, packed work buffers, raster and bulk codecs | Existing Rust libraries and native dependencies such as GEOS |
| Bindings | Validate buffer shapes and types, manage native resource lifetimes, invoke a batch operation and return results | PyO3 with typed Python signatures |

**A numerical equation is still part of the model.** The coefficient that
determines how much water infiltrates bedrock belongs to hydrology. The
relationship between jointing and permeability belongs to the rock catalogue.
Both can be evaluated over arrays in compiled library code while the equations
remain editable in Python.

Keep each rule with its owner. A process asks the rock library for permeability.
It should never reproduce the rock catalogue as a series of tests for basalt,
shale and limestone. Likewise, the rock library should not decide how a river
responds to those properties.

For [Copperhead](../copperhead.md#first-slice--continental-formation),
Python owns scientific relationships, domain catalogues, identity, scale and
family resolution. Rust supplies reusable chance, noise, shape growth and
packed computation. Python catalogue items select and compose the shapes.
Pass arrays and packed shape parameters down to
native functions and use their results in Python. A native operation must
never call back into Python to evaluate a rule. Choose the spatial implementation
from the workload and measured cost.

## How production executes a process

At commit `1aae0e5e`, [Python's draft](../../../python/src/atlas/generation/drafts.py)
validates a stage limit and calls `self.native.compute(through)`. The
[binding](../../../python/native/src/v2/drafts.rs) hands execution through that
stage to the Rust draft. Much of the scientific composition is consequently
invisible to the Python caller.

In the target design the process itself is readable and executable in Python.
For example, a simplified hydrology process would expose the following decisions.

```python
def generate_hydrology(context, terrain, climate, geology):
    mesh = build_drainage_mesh(context, terrain)
    materials = geology.sample(mesh.coordinates)
    runoff = calculate_runoff(
        climate.sample(mesh.coordinates),
        materials.permeability,
        mesh.area,
    )
    drainage = resolve_drainage(mesh, runoff)
    rivers = develop_rivers(drainage, materials)
    lakes = develop_lakes(drainage, climate)
    waterfalls = develop_waterfalls(rivers, materials)
    return Hydrology(rivers, lakes, waterfalls)
```

The harness can call `calculate_runoff` with constructed inputs or run the
process against a prepared mesh. Production can keep a mesh, spatial index or
large terrain buffer resident behind a native handle. Python chooses the next
operation and passes the handle together with the necessary arrays. It need
not construct an object per station or copy the whole draft between calls.

## Where the boundary falls in V2

### Rock and crust

The [materials library](../../../python/src/atlas/generation/materials/) owns
the keys, mineral properties, heat transformations, weathering, permeability,
hardness and effects of one bed lying over another. Crusts own their ordered
rock suites, shares, arrangement and relief. Invariant properties can be
computed once for a given model and reused across batches. Quantities that
depend on climate, position or another changing input are evaluated when those
inputs are available.

At `1aae0e5e`, the [build tool](../../../python/tools/materials.py) writes
rock and crust keys, properties and a table of bed contacts into Rust source.
Changing a physical relationship requires regenerating that source and
rebuilding the wheel. Precomputation is useful. Compiling the results into
the native binary ties the scientific iteration cycle to the Rust build.

In the target design Python can index a property array by rock ID or pass
the array once to an operation that already holds the IDs in native memory.
The consumer receives only the inputs it uses. A drainage operation that
needs permeability has no reason to know the names or mineral composition
of the rocks. Preserve public keys and the meaning of stored identifiers
when changing their in-memory representation.

### Lithology

[Lithology](../../../crates/atlas-generation-v2/src/structure/lithology.rs)
currently locates a province, chooses a layout, samples a field and maps
the result to a rock. These responsibilities separate naturally.

1. Use the spatial index to locate the containing provinces for a batch of
   world coordinates. Preserve world wrapping and points outside provinces.
2. Python selects bodies or bands from the crust, derives the orientation,
   spacing, noise parameters and degree of wandering, and requests the
   appropriate field from `atlas-chance`. Preserve the world frame, lineage,
   province identity and draw streams so refinement reads the same geology.
3. Python applies the geological equation and maps positions into the ordered
   suite. For bodies, use the patch field's rank. For bands, the calculation
   for one province can be expressed as follows.

```python
across = coordinates @ strike_normal
wander = noise.sample(
    coordinates,
    scale=wander_scale,
    octaves=octaves,
)
position = (across / repeat_distance + wander_strength * wander) % 1.0
indices = np.searchsorted(suite_ends[:-1], position, side="right")
rock_ids = suite_rock_ids[indices]
```

The last rock covers the remaining interval. A scientist can change the
band equation using the same noise and spatial primitives. Consumers that
currently request one sample at a time inside a Rust loop must expose their
sample coordinates in batches or accept previously sampled fields. Calling
Python at every point would defeat the purpose of batching.

### Hydrology

The [water implementation](../../../crates/atlas-generation-v2/src/hydrology/water.rs)
combines independent station calculations with a traversal in which each
downstream result depends on earlier upstream results.

**Independent station calculations.** Hydrology owns the water balance,
infiltration, evaporation and erosion equations. The existing runoff model
can be expressed over arrays of active land stations.

```python
rain = np.maximum(rainfall_mm, 0)
potential = np.maximum(temperature_c + 6, 1) * 28
evaporation = rain / np.sqrt(1 + (rain / potential) ** 2)
excess = np.maximum(rain - evaporation, 0)
runoff = (
    station_area
    * (excess / 1000)
    * (1 - 0.68 * permeability)
    / SECONDS_YEAR
)
```

**Dependent traversal.** Riverbed seepage depends on the square root of
discharge at the station after upstream contributions and lake losses.
Python can prepare the loss coefficient from permeability, dryness and
spacing. The discharge itself becomes available during traversal. Applying
seepage once after accumulating the entire network would change downstream
flows.

One option is to evaluate independent groups of ready stations in batches.
Another is a specialized native accumulation solver that accepts the loss
coefficients and evaluates the discharge-dependent term inside the traversal.
Compare the cost on representative drainage graphs if this choice matters.
If the solver retains part of the equation, document exactly which
relationship it implements and why. The rest of the water balance,
river development and lake formation remain independently editable.

### Waterfalls and landforms

The [waterfall catalogues](../../../crates/atlas-generation-v2/src/hydrology/waterfalls.rs)
weigh possible forms using bedding, undercutting, jointing, discharge and
maturity. Python owns those relationships, candidate criteria, how the
selected forms combine and the deformation profiles they request. The shared
resolution library owns identity, commitment and decomposition across scales
as described in [ADR 0031](../../adr/0031-library-owned-scale-resolution.md).
Keep those decisions shared across families as the implementation moves.

Native operations can evaluate profile drops over many windows, interpolate
terrain, clip geometry, rasterize a corridor and apply a supplied deformation
profile to a packed buffer. The family determines what should form and how it
changes the terrain. Deterministic draws continue through `atlas-chance`.

### Soils

The [soil catalogue](../../../crates/atlas-generation-v2/src/materials/soil.rs) owns
classification thresholds, precedence and the properties implied by an
authored soil kind. The [hillslope process](../../../crates/atlas-generation-v2/src/ecology/soils/hillslope.rs)
combines parent material, moisture, temperature, slope position and other
conditions to calculate depth, nutrients, drainage and retention.

Both sets of rules belong in Python. Evaluate them over arrays, preserving
the order in which wetness, salinity, parent rock and other conditions decide
the result. A sediment transport traversal across an irregular mesh can be
considered separately if the workload warrants a specialized solver.

## Choosing an implementation

| Workload | First place to look |
| --- | --- |
| Elementwise equations, masks, classification, indexed lookups, interval searches | NumPy |
| Interpolation, distributions, filtering, distance transforms, sparse systems | SciPy |
| Connected components and image morphology | SciPy or scikit-image |
| Spatial containment, nearest neighbours, clipping and distance | Existing spatial contracts and GEOS |
| Seeded draws, procedural fields and noise | `atlas-chance` |
| Adaptive mesh traversal, irregular flow accumulation, repeated profile scans | Existing algorithms and packed buffers, then a specialized kernel where justified |

Check production availability before adopting a library. At `1aae0e5e`,
[the Python package](../../../python/pyproject.toml) includes NumPy in the
development and science groups and SciPy in the science group. Neither is
a production dependency. When a process adopts one, include it in the
appropriate runtime package and verify the LAN and hosted builds, package
size and import cost. Keep plotting and experiment-only tools out of the
production dependency set.

### What merits a Rust operation

Start by naming the operation, the inputs it reads and the result it returns.
The existing [typed bindings](../../../python/native/atlas_native.pyi) for
`noise_grid` and `profile_drops` illustrate useful boundaries. Other possible
operations include locating points in an index, sampling a mesh at supplied
coordinates or traversing a graph given adjacency and outlet arrays.

Prefer a native implementation when an existing native library already
provides the operation, the work depends on resident native structures, or
measurements show a material cost that a specialized algorithm can address.
Include preparation, conversion, transfer and consumption in that measurement
at the frequency they occur in production.

Keep the binding small. Specify array shapes, units, element types, ownership
and lifetime. Avoid per-point language crossings. A kernel can implement the
mathematics intrinsic to its algorithm. Its caller chooses the model,
parameters and place in the generation process. An existing Rust caller is
an interface we can change.

## Example of a later Copperhead process

[Copperhead starts with continental formation](../copperhead.md#two-running-generators-one-editor).
When it reaches lithology, follow the capability through its production
readers, including callers nested inside native loops.

- Use one Python implementation for the catalogue, science harness and
  production process. Supply batches to the spatial and noise operations.
- Exercise real consumers on small constructed inputs, including bands,
  bodies and a material-sensitive drainage or soil calculation.
- Change a Python geological equation and observe the predicted change in
  a production consumer using the **unchanged native binary**. Restore the
  model afterwards. An updated catalogue listing alone proves only inspection.
- Compare the two running generators on equivalent work at representative
  volume. For rock sampling, use a few common materials at drainage-station
  scale, include the real cost of preparing and passing data, and report
  total elapsed time. A full map is unnecessary for that question.
- Keep V2's implementation operational for comparison. Copperhead should
  have no dependency on V2's generated catalogue tables. Identify the
  native operations Copperhead uses and the workload each serves.

Passing property tables into a monolithic native draft can remove the need
to recompile. Completing the process migration also requires Python to choose
and compose the scientific operations that consume those properties.
