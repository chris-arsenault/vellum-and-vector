//! Noise profiles: reusable descriptions of how a feature is organised across scales, and
//! the measurements that tell one organisation from another.
//!
//! A profile is a family of draws, not a single figure. Domain crates declare profiles in
//! their own catalogues: what a coast type or a range type is belongs to them. This module
//! holds only the generic mathematics.
//!
//! - [`describe`] measures a shore (open courses with land on the left, and closed rings)
//!   per ruler length. It runs the same way on real coastlines and on generated ones, so a
//!   profile can be compared with its teacher.
//! - [`ScaleCurve`] states a figure as a function of physical length, so one profile reads
//!   differently at a world's lengths and at a region's.
//! - [`Realization`] is one feature's own draw of its profile: named traits that rise and
//!   fall together as far as the profile couples them.
//! - [`Character`] holds the figures for shaping a line: roughness per wavelength, inlets
//!   and capes per mouth width, detached bodies per length. Characters blend by
//!   [`Character::mix`].
//! - [`shape`] shapes lines by characters within one band of lengths, stretch by stretch,
//!   and keeps every line it makes from crossing another.
//! - [`lay`] sets bodies along a course by a [`Chain`]'s figures, and [`describe_chain`]
//!   measures how a set of bodies is arranged.

mod chain;
mod character;
pub mod describe;
mod geometry;
mod realization;
mod scale;
mod shape;

pub use chain::{describe_chain, lay, outline, Chain, ChainDescription, Laid};
pub use character::{Character, Detached, Motif, Roughness, Variation};
pub use describe::{describe, dyadic_rulers, Band, Bodies, Description, Runs, Shore};
pub use geometry::{inside, Point, Segment, Segments};
pub use realization::Realization;
pub use scale::ScaleCurve;
pub use shape::{shape, Body, Course, Fence, Setting, Shaped, Stretch};
