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

## Moving a capability while V2 is changing

Use one production path for each outcome. Python takes over execution and
can invoke existing V2 implementations for products that have yet to move.
Keep the product and revision contracts usable by downstream consumers
throughout the transition. Change internal V2 interfaces when necessary.

For each capability, answer these questions in its implementation work.

1. **What works today?** Identify the V2 reference revision, production
   entry points, inputs, outputs, readers and representative tests. Include
   authored data, prior science experiments and calibrated examples.
2. **What was being changed?** Read the relevant process, strategy and
   product [design rows](../generation.md#design-catalogues), decisions and
   unfinished refactor work. Distinguish shipped behavior, intended design
   and known gaps. Recheck changes made to V2 during the port.
3. **What proves parity?** Exercise the old and new paths on the same small
   inputs. Check causal responses and the affected authoring operation.
   For scale-sensitive work, use a parent and child. For geographic quality,
   inspect the kept atlas. Measure a representative workload including
   transfers when choosing a computational boundary.
4. **What can be retired?** Switch the production callers and verify the
   downstream product. Remove the replaced implementation and any temporary
   bridge with no remaining callers. Retain useful kernels, source data and
   behavioral tests. Record any remaining difference explicitly.

For geology, this means reconciling the family conversion, shape fitting,
terrain synthesis and parent capture together where they meet. For example,
a newly resolved crater must be able to excavate the inherited surface while
an inherited valley must avoid a second excavation. Establish how V2 handles
each case before treating either as a demonstrated baseline.
