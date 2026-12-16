# Copperhead — Generation V3

Copperhead replaces the execution architecture while preserving V2's working
science and authoring behavior as closely as possible. Start fresh where
Python needs control of execution. Start from the existing algorithms,
catalogues, fitted data, tests and production callers everywhere else.
The [Python generation design](generation-v2/python-generation.md) describes
the division of work between Python, scientific libraries and native kernels.

## Two kinds of parity

**Operational parity** means an author can still do the same work. Generate
to a stage, inspect a result, vary a control, reroll a candidate, accept or
reject it, edit or lock a feature, save, reopen, undo, refine and refresh a
child. Preserve which products change, what can be reused, what is published
and what later processes can read. Keep the editor, MCP, LAN, hosted worker
and science harness on the same production implementations. Check the
affected workflow through its real entry point.

**Algorithmic parity** means retaining the mechanisms that produce the
outcome. Carry over the physical model, units, parameter meanings, order of
operations, spatial supports, conditioned draws, form weights, fitted curves
and interactions with other products. A plausible picture can hide a lost
mechanism. Check how the same constructed inputs respond to changes in
their causes. Preserve stable identities and references where consumers
depend on them. Floating-point replay and identical raster bytes are outside
the goal.

Separate changes to the science from moving its implementation. Where exact
behavior cannot carry over, identify the difference, the affected callers
and the reason before retiring the old path. Keep known defects and unfinished
design work visible without turning them into required behavior.

## V2 designs to carry forward

When V2 has two implementations of an idea, prefer the shared designs below.
Preserve the behavior still supplied by older paths as they are replaced.

### Processes own outcomes, catalogues own domain knowledge

Keep [outcome-owning processes](../adr/0020-current-generation-outcome-owning-processes.md).
Each process reads declared inputs and instructions, selects the appropriate
strategy and produces typed revisions. Run each affected process once per
candidate. A process can iterate internally. Install declared amendments to
other products together with the originating product. Rejecting the candidate
leaves the accepted checkpoint intact.

Keep the [catalogue contract](../adr/0027-catalogue-contract.md) and
[named facts and draws](../adr/0028-catalogue-facts-and-draws-as-named-data.md).
Items own their properties, transformations, references and weight functions.
Processes assemble the local conditions and use the result. Inspection and
generation use the same keys, schemas, weights and exclusions. A new rock or
form should be expressible in its catalogue whenever the existing mechanisms
can realize it.

### Families share one resolution model

Keep the [family and resolution contract](../adr/0031-library-owned-scale-resolution.md).
The family describes its physical carrier, distribution, occurrence, parts,
ground changes and effects. The shared resolver handles inheritance,
localization, settlement, articulation and decomposition. Preserve the
distinction between an unresolved distribution and an established occurrence.
Keep body size, localization scale, positional uncertainty and effect reach
separate. Respect existing network and mosaic representations where the
product has different semantics.

### Finer maps develop the same geography

Keep the [living parent relationship](../adr/0034-living-parent-boundary-and-multiscale-refinement.md)
and the parent product revisions each child actually read. Preserve authored
overrides across explicit refresh. A child carries the immediate parent's
effective terrain, adds finer structure from the owning models and applies
only the additional reshaping. Effects can reach across the boundary from
outside the crop. Check both nested refinement and direct jumps.

Map extent and the physical carrier govern which features can be resolved
and how large they are. Mesh spacing controls computation. Products can use
different representations and sampling densities on the same map.

### Chance, noise and form catalogues remain shared

Keep [atlas-chance](../process-noise.md) as the source of draws and fields.
Preserve product seeds, named streams, stable subject identities, spatial
correlation, conditioning and physical wavelengths. Storage IDs and iteration
order must not become sources of randomness. Python supplies causes and
parameters and can request whole batches from the existing primitives.

Preserve the [form catalogues and generic shaper](../adr/0032-shape-profiles-generic-shaper-and-feature-catalogues.md)
along with their [teachers, descriptors and fitting workflow](../shape-profiles.md).
The owning catalogue defines the forms, their causes and their curves over
physical length. The process selects a form in context. The shaper evaluates
it over the requested band. A child adds wavelengths its parent did not
resolve. Keep the calibrated figures and the means to reproduce and inspect
them in the science harness.

## Example of parity across a process boundary

Consider a waterfall on a river crossing resistant beds over softer rock.
The rock catalogue supplies the contact properties. The waterfall form
catalogues weigh the possible responses to those properties, the discharge
and the channel geometry. The family and resolver determine when a reach
with a distribution of falls can support an individual occurrence, settle
its position on the river and articulate its body and ground changes.

The [rock test](../../python/tests/test_materials.py) checks that sandstone
over shale undercuts more readily than the reverse. The
[waterfall test](../../crates/atlas-generation-v2/src/hydrology/waterfalls.rs)
checks that sandstone over shale favors a waterfall more strongly than shale
over shale under the same geometry and forcing. Keep both checks. Then
follow an established fall into a child crop. Its identity survives, the
established ground work is applied
once, and downstream readers can still see its effects. Drawing a similar
cliff in a terrain raster would prove none of those behaviors.

## Two running generators, one editor

Keep V2 operational throughout the migration. Cut the editor over to a
shared interface that can select V2 or Copperhead when creating a map.
Each generator owns its execution and private working state. Both publish
into the atlas. A Copperhead run stops at its last implemented process.
Silently completing it with V2 would obscure missing work and invalidate
performance comparisons.

Build one process at a time. Use the relevant V2
implementation, [design rows](../generation.md#design-catalogues), fitted
data and behavioral tests for that process. Other V2 refactors can remain
unresolved. Keep V2 available as a comparison even after a Copperhead
process works. Retiring V2 is a separate decision.

### First slice — continental formation

Start with the real world landmass process, from coast controls to the
landmass geometry, coast reaches and island subjects the next processes
will consume. Exercise it directly in the [science harness](noise_lab/README.md).
Use the same Copperhead implementation in the generator and the harness.
For comparison, V2's [`Continents::at_scale`](../../crates/atlas-generation-v2/src/continents.rs)
already runs independently of provinces, landforms and elevation.

Compare the same process with the same seed, world frame, quality and coast
controls. Time just the equivalent process in each engine. Compare
rough geographic complexity using land share, the size distribution of
connected landmasses and coastline length measured at a common physical
resolution. Inspect the two outputs at the same extent. Preserve meaningful
responses to controls without requiring matching outlines.

### First editor milestone

Use the existing continental geology checkpoint for the first full editor
workflow. Build provinces, landforms and elevation in separate process
slices as needed to reach it. Then verify creation, publication, viewing,
saving, reopening and rerolling through the shared editor with both engines.
Measure publication and end-to-end time separately. Standalone publication
of a landmass product is optional. Avoid adding a special preview, GIS
format or intermediate checkpoint solely to display the first slice.

### Proposed map and job contract

- Offer the engine choice at creation. Save it on the creation request so
  a queued job or retry uses the same engine before any map exists.
- Add a nullable `generator_version` to `map.revisions` and expose it in
  the descriptor and map listings. Preserve the value for a map's lifetime.
  Distinguish existing generated V2 maps from hand-authored maps. Keep
  generator identity separate from the revision ID and saved-view version.
- Reopen, advance, reroll and refresh through the stored engine. A child
  inherits its parent's engine. Validate the engine before decoding private
  checkpoints. A comparison creates two independent maps.
- Let each engine advertise supported processes and actions. Keep the
  common GIS layer, feature, raster and asset contracts. The viewer can
  display the published layers without loading either generator.
