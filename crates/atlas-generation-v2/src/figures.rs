//! The figures a catalogue of shape forms writes a [`Character`] in (ADR 0032).
//!
//! A form of coast, of plateau rim or of any other shaped edge holds its figures as named
//! curves over physical length. [`Figured`] turns them into the character
//! [`atlas_chance::profile::shape`] reads, so every catalogue of forms is written and read
//! the same way.
use atlas_chance::profile::{Character, Detached, Motif, Roughness, ScaleCurve, Variation};
use schemars::JsonSchema;
use serde::Serialize;

/// A figure at one point of a curve: a length in metres, a temperature in degrees, a
/// height in metres or a share, as the curve says.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
pub struct Knot {
    pub at: f64,
    pub value: f64,
}
pub(crate) const fn k(at: f64, value: f64) -> Knot {
    Knot { at, value }
}
/// A curve that is nought at every length.
pub(crate) const NONE: &[Knot] = &[k(1., 0.)];
/// A curve that is one at every length.
pub(crate) const ONE: &[Knot] = &[k(1., 1.)];

/// The figures of a form's roughness, each by wavelength in metres. See
/// [`atlas_chance::profile::Roughness`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct RoughnessFigures {
    pub amplitude: &'static [Knot],
    pub cusp: &'static [Knot],
    pub skew: &'static [Knot],
    pub patchiness: &'static [Knot],
    pub grain: &'static [Knot],
    pub facet: &'static [Knot],
    pub facets: &'static [Facet],
}

/// A bearing facets run along, either way.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
pub struct Facet {
    /// Radians from the grain, or from east where there is no grain.
    pub from_grain: f64,
}
pub(crate) const fn facet(from_grain: f64) -> Facet {
    Facet { from_grain }
}

/// The figures of a form's inlets or capes, each by mouth width in metres. See
/// [`atlas_chance::profile::Motif`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct MotifFigures {
    pub rate: &'static [Knot],
    pub aspect: &'static [Knot],
    pub spread: &'static [Knot],
    pub taper: &'static [Knot],
    pub wander: &'static [Knot],
    pub lean: &'static [Knot],
    pub grain: &'static [Knot],
}

/// The figures of the bodies a form sets apart, each by body length in metres. See
/// [`atlas_chance::profile::Detached`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct IslandFigures {
    pub rate: &'static [Knot],
    pub members: &'static [Knot],
    pub offset: &'static [Knot],
    pub spread: &'static [Knot],
    pub elongation: &'static [Knot],
    pub parallel: &'static [Knot],
    pub grain: &'static [Knot],
}

/// A curve read linearly between its knots and held beyond them; one with no knots
/// weighs everything alike.
pub(crate) fn ramp(knots: &[Knot], x: f64) -> f64 {
    let Some(first) = knots.first() else {
        return 1.;
    };
    if x <= first.at {
        return first.value;
    }
    for pair in knots.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if x <= b.at {
            return a.value + (b.value - a.value) * (x - a.at) / (b.at - a.at);
        }
    }
    knots[knots.len() - 1].value
}

/// A catalogue item that writes a shape form's figures.
pub trait Figured {
    fn roughness(&self) -> &RoughnessFigures;
    fn inlets(&self) -> &MotifFigures;
    fn capes(&self) -> &MotifFigures;
    /// The bodies set apart: a coast's islands, a plateau's outliers.
    fn bodies(&self) -> &IslandFigures;
    /// Spread of the log of one feature's traits about the form's figures, and from
    /// nought to one how far they rise and fall together.
    fn variation(&self) -> Variation;

    /// The character a feature of this form is shaped by. `strength` scales its
    /// roughness and how often inlets, capes and bodies occur; one is the form as
    /// written.
    fn character(&self, strength: f64) -> Character {
        let curve = |knots: &[Knot]| {
            ScaleCurve::new(&knots.iter().map(|k| (k.at, k.value)).collect::<Vec<_>>())
        };
        let scaled = |knots: &[Knot]| curve(knots).scaled(strength);
        let motif = |m: &MotifFigures| Motif {
            rate: scaled(m.rate),
            aspect: curve(m.aspect),
            spread: curve(m.spread),
            taper: curve(m.taper),
            wander: curve(m.wander),
            lean: curve(m.lean),
            grain: curve(m.grain),
        };
        let r = self.roughness();
        let b = self.bodies();
        Character {
            roughness: Roughness {
                amplitude: scaled(r.amplitude),
                cusp: curve(r.cusp),
                skew: curve(r.skew),
                patchiness: curve(r.patchiness),
                grain: curve(r.grain),
                facet: curve(r.facet),
                facets: r.facets.iter().map(|f| f.from_grain).collect(),
            },
            inlets: motif(self.inlets()),
            capes: motif(self.capes()),
            detached: Detached {
                rate: scaled(b.rate),
                members: curve(b.members),
                offset: curve(b.offset),
                spread: curve(b.spread),
                elongation: curve(b.elongation),
                parallel: curve(b.parallel),
                grain: curve(b.grain),
            },
            variation: self.variation(),
        }
    }
}
