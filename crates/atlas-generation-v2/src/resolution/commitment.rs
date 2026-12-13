//! Semantic commitment types and one unified 2D spatial exclusion contract ([`Remainder`])
//! shared across courses, networks, and regions.
//!
//! Rather than tracking conservation-of-intensity integrals or Gaussian decay fields across
//! scales, a [`Remainder`] simply records the real 2D geometries already claimed by parent
//! landmarks and earlier passes so finer passes leave them undisturbed and realize peers in the
//! remaining ground.
use super::roles::CourseStretch;
use crate::spatial::Point;
use atlas_map::{
    spatial::{BoundsIndex, SpatialKernel},
    AuthoringLevel, Bounds, Commitment, DimensionResolution, FeatureAuthority, GeographicProfile,
    Geometry, Id, PopulationAccounting, Position, ResolutionDimension, ResolutionState,
};
use serde::{Deserialize, Serialize};

/// Favorable conditions that support an occurrence without guaranteeing any count.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Potential<F> {
    pub suitability: F,
}

impl<F> Potential<F> {
    pub fn new(suitability: F) -> Self {
        Self { suitability }
    }
}

/// A real 2D geometry already claimed by an established landmark or previously realized peer
/// (an asymmetric edifice polygon, a waterfall stretch polyline, or a site locus), plus the
/// clearance around it within which finer passes should not stack another peer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Occupied {
    pub footprint: Geometry,
    pub clearance_m: f64,
}

impl Occupied {
    pub fn new(footprint: Geometry, clearance_m: f64) -> Self {
        Self {
            footprint,
            clearance_m: clearance_m.max(0.),
        }
    }

    pub fn padded_bounds(&self, k: &dyn SpatialKernel) -> Result<Bounds, String> {
        let Bounds(w, s, e, n) = k.bounds(&self.footprint)?;
        let pad = self.clearance_m;
        Ok(Bounds(w - pad, s - pad, e + pad, n + pad))
    }
}

/// Unified remainder passed into and returned by **every** realizer (`realize_along_course`,
/// `realize_along_network`, `realize_in_region`, and `realize_potential_in_region`).
///
/// Accumulates [`Occupied`] footprints across passes so finer scales never double-count parent
/// giants or siblings while freely realizing peers in unconsumed space.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Remainder {
    pub occupied: Vec<Occupied>,
    #[serde(default)]
    pub accounting: PopulationAccounting,
}

impl Remainder {
    pub fn new(occupied: Vec<Occupied>) -> Self {
        Self {
            occupied,
            accounting: PopulationAccounting::WholePopulation,
        }
    }

    /// Whether `point` is already claimed by any occupied footprint in this remainder.
    pub fn claims_point(&self, k: &dyn SpatialKernel, point: Point) -> Result<bool, String> {
        let pt = Geometry::Point {
            coordinates: Position::XY(point),
        };
        for occ in &self.occupied {
            if k.distance(&occ.footprint, &pt)? <= occ.clearance_m {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Extend this remainder with newly realized footprints and mark it `UnresolvedRemainder`.
    pub fn with_additional(mut self, extra: impl IntoIterator<Item = Occupied>) -> Self {
        self.occupied.extend(extra);
        self.accounting = PopulationAccounting::UnresolvedRemainder;
        self
    }
}

/// R-tree index over [`Occupied`] footprints for fast exclusion checks inside realizers.
pub(crate) struct OccupiedIndex<'a> {
    items: &'a [Occupied],
    index: BoundsIndex,
}

impl<'a> OccupiedIndex<'a> {
    pub(crate) fn build(k: &dyn SpatialKernel, items: &'a [Occupied]) -> Result<Self, String> {
        let mut index = BoundsIndex::default();
        for occ in items {
            index.push(occ.padded_bounds(k)?);
        }
        Ok(Self { items, index })
    }

    pub(crate) fn claims_point(
        &self,
        k: &dyn SpatialKernel,
        point: Point,
        extra_clearance_m: f64,
    ) -> Result<bool, String> {
        if self.items.is_empty() {
            return Ok(false);
        }
        let pad = extra_clearance_m.max(0.);
        let hits = self.index.query(Bounds(
            point[0] - pad,
            point[1] - pad,
            point[0] + pad,
            point[1] + pad,
        ));
        if hits.is_empty() {
            return Ok(false);
        }
        let pt = Geometry::Point {
            coordinates: Position::XY(point),
        };
        for idx in hits {
            let occ = &self.items[idx];
            if k.distance(&occ.footprint, &pt)? <= occ.clearance_m + pad {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Aggregate strength and qualitative character of a phenomenon across 2D space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Distribution<F, C> {
    pub strength: F,
    pub character: C,
    #[serde(default)]
    pub accounting: PopulationAccounting,
}

impl<F, C> Distribution<F, C> {
    pub fn whole(strength: F, character: C) -> Self {
        Self {
            strength,
            character,
            accounting: PopulationAccounting::WholePopulation,
        }
    }

    pub fn profile(&self, relationships: DimensionResolution) -> GeographicProfile {
        GeographicProfile::new(
            Commitment::Distribution {
                accounting: self.accounting,
            },
            ResolutionState::swath(relationships),
            FeatureAuthority::generated(),
        )
    }
}

/// An unresolved linear swath carried as a 2D stretch along a reference course.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseSwath<C> {
    pub stretch: CourseStretch,
    pub strength: f64,
    pub character: C,
    #[serde(default)]
    pub accounting: PopulationAccounting,
}

impl<C> CourseSwath<C> {
    pub fn whole(stretch: CourseStretch, strength: f64, character: C) -> Self {
        Self {
            stretch,
            strength: strength.max(0.),
            character,
            accounting: PopulationAccounting::WholePopulation,
        }
    }

    pub fn profile(&self) -> GeographicProfile {
        GeographicProfile::new(
            Commitment::Distribution {
                accounting: self.accounting,
            },
            ResolutionState::swath(DimensionResolution::Determined),
            FeatureAuthority::generated(),
        )
    }
}

/// An unresolved swath distributed along a polyline network (fault lines, rift belts, ridge axes).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkSwath<F, C> {
    pub strength: F,
    pub character: C,
    #[serde(default)]
    pub accounting: PopulationAccounting,
}

impl<F, C> NetworkSwath<F, C> {
    pub fn whole(strength: F, character: C) -> Self {
        Self {
            strength,
            character,
            accounting: PopulationAccounting::WholePopulation,
        }
    }
}

/// A particular occurrence with durable cross-map identity (`place_id`), independent 6D
/// [`ResolutionState`], and independent [`FeatureAuthority`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Established<T> {
    pub id: Id,
    #[serde(default)]
    pub authority: FeatureAuthority,
    #[serde(default)]
    pub resolution: ResolutionState,
    pub subject: T,
}

impl<T> Established<T> {
    pub fn generated(id: Id, subject: T) -> Self {
        Self {
            id,
            authority: FeatureAuthority::generated(),
            resolution: ResolutionState::coarse_landmark(
                DimensionResolution::Open,
                DimensionResolution::Open,
            ),
            subject,
        }
    }

    pub fn with_resolution(mut self, resolution: ResolutionState) -> Self {
        self.resolution = resolution;
        self
    }

    pub fn with_authority(mut self, authority: FeatureAuthority) -> Self {
        self.authority = authority;
        self
    }

    pub fn required(id: Id, subject: T) -> Self {
        Self::generated(id, subject).with_authority(
            FeatureAuthority::generated()
                .with_dimension(ResolutionDimension::Existence, AuthoringLevel::Required),
        )
    }

    pub fn pinned(id: Id, subject: T) -> Self {
        Self::generated(id, subject)
            .with_resolution(ResolutionState::determined())
            .with_authority(FeatureAuthority::pinned())
    }

    pub fn profile(&self) -> GeographicProfile {
        GeographicProfile::new(
            Commitment::Established,
            self.resolution,
            self.authority.clone(),
        )
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Established<U> {
        Established {
            id: self.id,
            authority: self.authority,
            resolution: self.resolution,
            subject: f(self.subject),
        }
    }
}

/// An established subject whose internal constituents are already partially or wholly known.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolved<T, P> {
    pub whole: Established<T>,
    pub parts: Vec<Established<P>>,
    #[serde(default)]
    pub complete: bool,
}

impl<T, P> Resolved<T, P> {
    pub fn partial(whole: Established<T>, parts: Vec<Established<P>>) -> Self {
        Self {
            whole,
            parts,
            complete: false,
        }
    }

    pub fn complete(whole: Established<T>, parts: Vec<Established<P>>) -> Self {
        Self {
            whole,
            parts,
            complete: true,
        }
    }

    pub fn profile(&self) -> GeographicProfile {
        GeographicProfile::new(
            Commitment::Resolved {
                complete: self.complete,
            },
            self.whole.resolution,
            self.whole.authority.clone(),
        )
    }
}
