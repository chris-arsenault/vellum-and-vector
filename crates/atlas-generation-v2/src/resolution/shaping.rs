//! Typed physical ground and channel shaping directives paired with realized geography.
//!
//! Every directive carries real vector geometry or an asymmetric terrain-fitted [`Body`]
//! footprint—never a compass circle (`center + radius_m`)—so realized coarse landmarks (such as
//! a world waterfall on a smooth ramp) and regional discoveries (incised canyons, volcanic
//! edifices, plunge pools) deform terrain consistently with their articulated shape.
use super::roles::{Body, Locus};
use crate::spatial::Point;
use atlas_map::Geometry;
use serde::{Deserialize, Serialize};

/// A typed physical terrain or bed deformation accompanying a realized geographic subject.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum GroundShaping {
    /// A concentrated channel drop along an articulated crest geometry (single or island-split
    /// arms) with an optional organic downstream plunge-pool [`Body`].
    StepDrop {
        /// Articulated bank-to-bank crest (`LineString` or `MultiLineString`).
        crest: Geometry,
        /// Unit downstream tangent at the crest.
        downstream_tangent: Point,
        drop_m: f64,
        /// Optional scoured plunge pool (`(footprint_body, max_depth_m)`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pool: Option<(Body, f64)>,
    },
    /// A linear incised corridor (regional canyon, gorge, fault ravine, or entrenched valley).
    CarveCorridor {
        /// Corridor centerline (`LineString` or `MultiLineString`).
        axis: Geometry,
        width_m: f64,
        depth_m: f64,
        /// Relative wall steepness (`0..=1`, higher = steeper canyon walls).
        wall_steepness: f64,
    },
    /// A positive relief edifice shaped over an asymmetric [`Body`] footprint (volcanic cone,
    /// dome, massif, or rock spire) with optional irregular summit crater [`Body`].
    BuildEdifice {
        footprint: Body,
        summit: Locus,
        height_m: f64,
        /// Optional summit crater depression (`(crater_body, depth_m)`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        crater: Option<(Body, f64)>,
    },
    /// A surface depression shaped over an organic [`Body`] footprint (plunge basin, sinkhole,
    /// kettle, or marsh hollow).
    DepressBasin { footprint: Body, depth_m: f64 },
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
