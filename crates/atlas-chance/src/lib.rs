//! Deterministic chance and spatial noise for atlas generators.
//!
//! Condition regional relief on a surveyed height and a less certain estimate.
//! Coordinates and correlation lengths are in metres. Values here are standardized.
//! ```
//! use atlas_chance::chance::{Chance, GaussianSpectrum, Observation};
//! let spectrum = GaussianSpectrum::new(Chance::named(42, "relief.spectrum"), [400., 150.], 0.5, 64)?;
//! let pins = [
//!     Observation { point: [0., 0.], value: 1.25, deviation: 0. },
//!     Observation { point: [220., 80.], value: -0.5, deviation: 0.2 },
//! ];
//! let field = spectrum.draw(Chance::named(713, "relief.realization"), &pins)?;
//! assert!((field.sample([0., 0.]) - 1.25).abs() < 1e-10);
//! # Ok::<(), &'static str>(())
//! ```
pub mod chance;
pub mod figures;
pub mod forms;
pub mod noise;
pub mod profile;
