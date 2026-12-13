//! Typed physical ground and channel shaping directives paired with realized geography.
//!
//! When a coarse map commits an iconic landmark (such as a major world waterfall on a smooth
//! 15 km elevation ramp) or a regional map generatively realizes a new formation from a parent
//! swath (a waterfall, incised canyon, scarp, or secondary volcano), the terrain or channel bed
//! underneath cannot remain flat and unchanged.
//!
//! Each owning process translates these typed directives into its own terrain/bed amendments
//! (e.g. `hydrology::Amendment` or elevation relief composition), keeping ADR 0020 single-pass
//! ownership intact while ensuring generative realization and physical terrain always agree.
use crate::spatial::Point;
use serde::{Deserialize, Serialize};

/// A typed physical terrain or bed deformation accompanying a realized geographic subject.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum GroundShaping {
    /// A concentrated channel drop with a downstream scoured plunge pool (waterfall / cataract lip).
    StepDrop {
        crest: Point,
        /// Unit downstream tangent at the crest.
        tangent: Point,
        drop_m: f64,
        width_m: f64,
        pool_depth_m: f64,
        pool_length_m: f64,
    },
    /// A linear incised corridor (regional canyon, gorge, fault ravine, or entrenched valley).
    CarveCorridor {
        axis: Vec<Point>,
        width_m: f64,
        depth_m: f64,
        /// Relative wall steepness (`0..=1`, higher = steeper canyon walls).
        wall_steepness: f64,
    },
    /// A localized positive relief edifice (secondary volcano, cinder cone, dome, or rock spire).
    BuildEdifice {
        center: Point,
        radius_m: f64,
        height_m: f64,
        /// Optional summit crater depression in metres (`0` for non-cratered domes/spires).
        crater_depth_m: f64,
    },
    /// A localized surface depression (plunge basin, sinkhole, kettle, or marsh hollow).
    DepressBasin {
        center: Point,
        radius_m: f64,
        depth_m: f64,
    },
}

/// Pairs any realized or articulated subject with the ground-shaping directives required to make
/// the underlying terrain/bed physically consistent with it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shaped<T> {
    pub subject: T,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shaping: Vec<GroundShaping>,
}

impl<T> Shaped<T> {
    pub fn unshaped(subject: T) -> Self {
        Self {
            subject,
            shaping: Vec::new(),
        }
    }

    pub fn with_shaping(subject: T, shaping: Vec<GroundShaping>) -> Self {
        Self { subject, shaping }
    }

    pub fn with_one(subject: T, directive: GroundShaping) -> Self {
        Self {
            subject,
            shaping: vec![directive],
        }
    }
}
