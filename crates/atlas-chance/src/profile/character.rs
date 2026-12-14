//! What a profile says about a shore, wavelength by wavelength.
//!
//! Every figure is a [`ScaleCurve`] read at the physical length it applies to: a
//! wavelength for roughness, a mouth width for inlets and capes, a body length for
//! detached bodies. One character therefore shows different organisation at world and
//! regional extents, and a refinement reads the same curves in its finer band.
use super::ScaleCurve;

/// Smooth wandering of the line itself, octave by octave.
#[derive(Clone, Debug, PartialEq)]
pub struct Roughness {
    /// Standard swing of one octave as a share of its wavelength.
    pub amplitude: ScaleCurve,
    /// From nought to one: how far swells sharpen into cusps pointing away from the
    /// line's left, with rounded hollows between.
    pub cusp: ScaleCurve,
    /// From minus one to one: how far swings away from the left outweigh swings toward
    /// it in size.
    pub skew: ScaleCurve,
    /// How patchy the swing is along the line: the spread of its log.
    pub patchiness: ScaleCurve,
    /// How much longer the swells run along the grain than across it; one where there
    /// is no grain to follow.
    pub grain: ScaleCurve,
    /// From nought to one: how far each octave's runs of line are drawn along
    /// [`Roughness::facets`], so the line keeps a few directions at every length, as
    /// rock splitting on joints or cleavage does.
    pub facet: ScaleCurve,
    /// Bearings in radians from the grain, or from east where there is no grain, that
    /// facets run along, either way. None, no facets.
    pub facets: Vec<f64>,
}

/// Cuts into the line's left (inlets) or tongues out from it (capes).
#[derive(Clone, Debug, PartialEq)]
pub struct Motif {
    /// The share of the line's length along which mouths of one octave of width open.
    /// Each opened stretch adds about twice its depth of new line, so with
    /// [`Motif::aspect`] this sets how much longer, and how much rougher, an octave
    /// makes the line.
    pub rate: ScaleCurve,
    /// Median length over mouth width.
    pub aspect: ScaleCurve,
    /// Spread of the log of that ratio.
    pub spread: ScaleCurve,
    /// Width at the far end over width at the mouth.
    pub taper: ScaleCurve,
    /// Standard turn of the axis, in radians, over a step as long as the mouth is wide.
    pub wander: ScaleCurve,
    /// Radians the axis leans from square to the line, away from the line it was cut
    /// into.
    pub lean: ScaleCurve,
    /// From nought to one: how far the axis turns to follow the grain.
    pub grain: ScaleCurve,
}

/// Bodies standing apart from the line on its right. They are set apart only from the
/// lines given to shape, never from one another; a cluster of members is how bodies
/// gather.
#[derive(Clone, Debug, PartialEq)]
pub struct Detached {
    /// Clusters per stretch of line as long as one octave's bodies.
    pub rate: ScaleCurve,
    /// Mean bodies in a cluster.
    pub members: ScaleCurve,
    /// Distance of a cluster from the line, in body lengths.
    pub offset: ScaleCurve,
    /// Spread of a cluster, in body lengths.
    pub spread: ScaleCurve,
    /// Length over width.
    pub elongation: ScaleCurve,
    /// From nought to one: how far bodies and their clusters lie along the line.
    pub parallel: ScaleCurve,
    /// From nought to one: how far bodies turn to follow the grain.
    pub grain: ScaleCurve,
}

/// How much one feature's draw of its character differs from another's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Variation {
    /// Spread of the log of each trait: the roughness, inlet, cape and detached rates.
    pub spread: f64,
    /// From nought to one: how far the traits rise and fall together.
    pub coupling: f64,
}

/// A whole shore character: what a profile gives the generic shaper.
#[derive(Clone, Debug, PartialEq)]
pub struct Character {
    pub roughness: Roughness,
    pub inlets: Motif,
    pub capes: Motif,
    pub detached: Detached,
    pub variation: Variation,
}

fn zero() -> ScaleCurve {
    ScaleCurve::flat(0.)
}

impl Motif {
    /// No cuts or tongues at any width.
    pub fn none() -> Self {
        Self {
            rate: zero(),
            aspect: ScaleCurve::flat(1.),
            spread: zero(),
            taper: ScaleCurve::flat(0.5),
            wander: zero(),
            lean: zero(),
            grain: zero(),
        }
    }
    pub fn mix(&self, o: &Self, t: f64) -> Self {
        Self {
            rate: self.rate.mix(&o.rate, t),
            aspect: self.aspect.mix(&o.aspect, t),
            spread: self.spread.mix(&o.spread, t),
            taper: self.taper.mix(&o.taper, t),
            wander: self.wander.mix(&o.wander, t),
            lean: self.lean.mix(&o.lean, t),
            grain: self.grain.mix(&o.grain, t),
        }
    }
}

impl Detached {
    /// No bodies at any size.
    pub fn none() -> Self {
        Self {
            rate: zero(),
            members: ScaleCurve::flat(1.),
            offset: ScaleCurve::flat(1.),
            spread: ScaleCurve::flat(1.),
            elongation: ScaleCurve::flat(1.5),
            parallel: zero(),
            grain: zero(),
        }
    }
    pub fn mix(&self, o: &Self, t: f64) -> Self {
        Self {
            rate: self.rate.mix(&o.rate, t),
            members: self.members.mix(&o.members, t),
            offset: self.offset.mix(&o.offset, t),
            spread: self.spread.mix(&o.spread, t),
            elongation: self.elongation.mix(&o.elongation, t),
            parallel: self.parallel.mix(&o.parallel, t),
            grain: self.grain.mix(&o.grain, t),
        }
    }
}

impl Roughness {
    /// A line that does not wander.
    pub fn none() -> Self {
        Self {
            amplitude: zero(),
            cusp: zero(),
            skew: zero(),
            patchiness: zero(),
            grain: ScaleCurve::flat(1.),
            facet: zero(),
            facets: Vec::new(),
        }
    }
    pub fn mix(&self, o: &Self, t: f64) -> Self {
        Self {
            amplitude: self.amplitude.mix(&o.amplitude, t),
            cusp: self.cusp.mix(&o.cusp, t),
            skew: self.skew.mix(&o.skew, t),
            patchiness: self.patchiness.mix(&o.patchiness, t),
            grain: self.grain.mix(&o.grain, t),
            facet: self.facet.mix(&o.facet, t),
            // Bearings do not blend: a line runs along one set of joints or another.
            facets: if t < 0.5 {
                self.facets.clone()
            } else {
                o.facets.clone()
            },
        }
    }
}

impl Character {
    /// A line left as it is: the start a character is written from.
    pub fn plain() -> Self {
        Self {
            roughness: Roughness::none(),
            inlets: Motif::none(),
            capes: Motif::none(),
            detached: Detached::none(),
            variation: Variation {
                spread: 0.,
                coupling: 0.,
            },
        }
    }
    /// `t` of the way from `self` to `other` in every figure at every length.
    pub fn mix(&self, other: &Self, t: f64) -> Self {
        Self {
            roughness: self.roughness.mix(&other.roughness, t),
            inlets: self.inlets.mix(&other.inlets, t),
            capes: self.capes.mix(&other.capes, t),
            detached: self.detached.mix(&other.detached, t),
            variation: Variation {
                spread: self.variation.spread
                    + (other.variation.spread - self.variation.spread) * t,
                coupling: self.variation.coupling
                    + (other.variation.coupling - self.variation.coupling) * t,
            },
        }
    }
}
