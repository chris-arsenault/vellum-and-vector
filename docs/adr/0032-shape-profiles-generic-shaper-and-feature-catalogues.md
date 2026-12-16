# 0032 — Shape profiles: one generic shaper, feature forms as catalogues

- Status: Accepted
- Date: 2026-12-14

## Context

Coasts were shaped by mechanisms written for coasts alone: a jagged or smooth ranking of
growth-mesh patches, fBm displacement of a refined ring by a coast profile, and islands placed
by hand-set odds. Each new kind of shore meant new code. None could be compared with a real
coast, and the world's coasts shared one organisation at every scale. Lake shores, range fronts
and faults face the same problem.

Three ways to give a feature many characters were open:

- **Feature-specific shaping code.** Each feature writes its own displacement and motifs. It
  is simple for one feature, but each character is code, and nothing is shared or measured.
- **Example-based synthesis.** Pieces of real shorelines are copied and stitched. It looks real
  at the scale of the examples, but it cannot reach characters with no earthly example, cannot
  follow causes, and ties output to the data.
- **One parametric shaper with fitted figures.** A generic shaper reads a character of figures,
  each a curve over physical length. A feature's kinds are catalogue items holding those
  figures. Teachers, real or synthetic, are measured with the same descriptors as shaped lines,
  and the figures are fitted to them.

## Decision

Take the third way, and split it between a generic library and the feature that owns meaning.

1. **Generic, in `atlas-chance::profile`:**
   - `Character`: roughness (swing, cusp, skew, patchiness, grain stretch, facets), inlets and
     capes (rate, aspect, taper, wander, lean, grain), detached bodies, and variation. Every
     figure is a `ScaleCurve` read at the physical length it applies to.
   - `shape`: shapes courses with land on their left inside a band `[finest, coarsest]`, octave
     by octave. Stretches blend, fences are never crossed, and lines never cross.
   - `describe`: Richardson dimension, persistence, inlets and capes by mouth, nesting,
     alignment harmonics and body statistics, per ruler length.
   - `Realization`: a feature's draws, so changing one stretch leaves the rest of a line as it
     was.
   This code knows nothing of coasts, causes or scale names.
2. **Meaning, in the owning process:** the feature's kinds are an
   [ADR 0027](0027-catalogue-contract.md) catalogue. Each item holds its figures as named knots
   (ADR 0028), the forms its finer parts take, the causes that favour it, and its teachers.
   The process draws a kind for each stretch from its causes and hands the character to
   `shape`. For coasts this is `atlas-chance/src/forms/coast_form.rs`, with reaches drawn in
   `continents/coast.rs`.
3. **Scale through physical length:** a world and a refined region read the same curves in
   their own bands. A region shapes only below its parent's finest length, so it keeps the
   parent's shape and adds finer detail.
4. **Teachers set the figures.** `scripts/science profiles fit` fits a form's inlet, cape,
   roughness and island curves to its teachers' descriptors at regional and whole-coast extent.
   A form no earthly coast shows is fitted to a synthetic teacher, built from its cause with
   the spatial kernel rather than the shaper.

## Consequences

- A new kind of coast is a catalogue item and a teacher, not code. Changing a form's figures
  changes every coast of that form and nothing else.
- Shaped and real lines are measured alike, so a form's distance from its teacher is a number
  that can be checked.
- A shaper trait that no figure can express needs a change to `atlas-chance`, such as facets for
  coasts that split along joints. Such a trait is generic and is available to every feature.
- The fit sets sizes and tilts of curves whose shapes are written, and fits one window per
  form. Within-form spread across real coasts is not measured.
- Another feature takes a profile by writing its own catalogue and calling `shape` with its
  lines, as `docs/process-noise.md` describes.
