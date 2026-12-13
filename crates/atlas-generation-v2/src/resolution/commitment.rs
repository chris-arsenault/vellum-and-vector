//! Semantic commitment types, swath remainder accounting, and cross-scale subject state.
//!
//! Uses the canonical cross-scale feature axes from [`atlas_map::geographic`] (ADR 0029):
//! - [`Commitment`] (`Potential`, `Distribution`, `Established`, `Resolved`)
//! - [`PopulationAccounting`] (`WholePopulation`, `UnresolvedRemainder`)
//! - [`ResolutionState`] / [`ResolutionDimension`] / [`DimensionResolution`] (6 *independent*
//!   dimensions with no global completeness ladder)
//! - [`FeatureAuthority`] / [`AuthoringLevel`] (authoring intent independent of geographic
//!   resolution, with optional per-dimension overrides)
//! - [`GeographicProfile`] (complete persisted profile carried on GIS features)
//!
//! Adds generation-side swath wrappers and remainder discounting across all three native
//! geometries:
//! - [`Potential`] (favorable conditions over 2D space)
//! - [`Distribution`] + [`AccountedFootprint`] (2D aggregate intensity with giant discounting)
//! - [`CourseSwath`] + [`AccountedInterval`] (1D course stretch with giant discounting + remap)
//! - [`NetworkSwath`] (network corridor swath with 2D giant discounting)
//! - [`Established`] / [`Resolved`] (durable subjects carrying full 6D [`ResolutionState`] and
//!   [`FeatureAuthority`])
use super::roles::{CourseInterval, CourseProfile};
use crate::spatial::Point;
use atlas_map::{
    AuthoringLevel, Commitment, DimensionResolution, FeatureAuthority, GeographicProfile, Id,
    PopulationAccounting, ResolutionDimension, ResolutionState,
};
use serde::{Deserialize, Serialize};

/// Favorable conditions that support an occurrence without guaranteeing any count.
///
/// Zero, one, or several outcomes are all valid under refinement, subject to local evidence and
/// chance. Consumed directly by [`super::operators::delineate_potential`] and
/// [`super::realize::realize_potential_in_region`].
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

/// A known subject's 2D footprint subtracted from a [`PopulationAccounting::WholePopulation`]
/// [`Distribution`] or [`NetworkSwath`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountedFootprint {
    pub center: Point,
    /// Characteristic physical radius (metres) over which this subject accounts for aggregate
    /// intensity.
    pub radius_m: f64,
    /// Share of local peak intensity explained by this subject at its center (`0..=1`).
    pub weight: f64,
}

impl AccountedFootprint {
    pub fn new(center: Point, radius_m: f64, weight: f64) -> Self {
        Self {
            center,
            radius_m: radius_m.max(0.),
            weight: weight.clamp(0., 1.),
        }
    }
}

/// A known subject's 1D stretch subtracted from a [`PopulationAccounting::WholePopulation`]
/// [`CourseSwath`].
///
/// Inside `[interval.start_m, interval.end_m]`, the subject accounts for `weight` of local swath
/// opportunity, tapering smoothly over `margin_m` beyond each end so adjacent portions of a long
/// steep river remain free to realize additional falls or rapids.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountedInterval {
    pub interval: CourseInterval,
    /// Smooth falloff distance (metres) outside `interval` endpoints.
    pub margin_m: f64,
    /// Share of local swath capacity explained inside `interval` (`0..=1`).
    pub weight: f64,
}

impl AccountedInterval {
    pub fn new(interval: CourseInterval, margin_m: f64, weight: f64) -> Self {
        Self {
            interval,
            margin_m: margin_m.max(0.),
            weight: weight.clamp(0., 1.),
        }
    }

    /// Fraction of opportunity at `station_m` on `course` explained by this established stretch.
    pub fn coverage_at(self, course: Id, station_m: f64) -> f64 {
        if self.interval.course != course || self.weight <= 0. {
            return 0.;
        }
        if station_m >= self.interval.start_m && station_m <= self.interval.end_m {
            return self.weight;
        }
        if self.margin_m <= 0. {
            return 0.;
        }
        let dist = if station_m < self.interval.start_m {
            self.interval.start_m - station_m
        } else {
            station_m - self.interval.end_m
        };
        if dist >= self.margin_m * 3. {
            return 0.;
        }
        let u = dist / self.margin_m;
        self.weight * (-0.5 * u * u).exp()
    }
}

/// Combine 2D [`AccountedFootprint`] discounts against a raw intensity at `p`.
pub(crate) fn discount_2d(raw: f64, p: Point, accounted: &[AccountedFootprint]) -> f64 {
    if !raw.is_finite() || raw <= 0. {
        return 0.;
    }
    if accounted.is_empty() {
        return raw;
    }
    let mut explained = 0.0f64;
    for a in accounted {
        if a.radius_m <= 0. || a.weight <= 0. {
            continue;
        }
        let d2 = (p[0] - a.center[0]).powi(2) + (p[1] - a.center[1]).powi(2);
        let r2 = a.radius_m * a.radius_m;
        if d2 <= r2 * 9. {
            let contrib = a.weight.clamp(0., 1.) * (-0.5 * d2 / r2).exp();
            explained = 1. - (1. - explained) * (1. - contrib);
        }
    }
    (raw * (1. - explained)).max(0.)
}

/// Aggregate intensity and qualitative character of a phenomenon across 2D space.
///
/// A small crop may legitimately resolve empty even where aggregate intensity is positive.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Distribution<F, C> {
    pub intensity: F,
    pub character: C,
    #[serde(default)]
    pub accounting: PopulationAccounting,
}

impl<F, C> Distribution<F, C> {
    pub fn whole(intensity: F, character: C) -> Self {
        Self {
            intensity,
            character,
            accounting: PopulationAccounting::WholePopulation,
        }
    }

    pub fn remainder(intensity: F, character: C) -> Self {
        Self {
            intensity,
            character,
            accounting: PopulationAccounting::UnresolvedRemainder,
        }
    }

    /// Evaluate the remaining intensity at `p` after accounting for already-established subjects.
    pub fn residual_at(&self, raw: f64, p: Point, accounted: &[AccountedFootprint]) -> f64 {
        if !raw.is_finite() || raw <= 0. {
            return 0.;
        }
        if self.accounting == PopulationAccounting::UnresolvedRemainder {
            return raw;
        }
        discount_2d(raw, p, accounted)
    }

    /// Canonical [`GeographicProfile`] for publishing this swath as a GIS feature.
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

/// An unresolved linear swath along a directed reference course (e.g. a steep escarpment stretch
/// along a river, a cliffed coastal reach, or an upland gorge corridor).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseSwath<C> {
    pub interval: CourseInterval,
    /// Aggregate opportunity density along this stretch (positive scalar; domain-specific scale).
    pub intensity: f64,
    pub character: C,
    #[serde(default)]
    pub accounting: PopulationAccounting,
}

impl<C> CourseSwath<C> {
    pub fn whole(interval: CourseInterval, intensity: f64, character: C) -> Self {
        Self {
            interval,
            intensity: intensity.max(0.),
            character,
            accounting: PopulationAccounting::WholePopulation,
        }
    }

    pub fn remainder(interval: CourseInterval, intensity: f64, character: C) -> Self {
        Self {
            interval,
            intensity: intensity.max(0.),
            character,
            accounting: PopulationAccounting::UnresolvedRemainder,
        }
    }

    /// Remaining swath intensity at `station_m` after discounting any established stretches when
    /// `self.accounting == PopulationAccounting::WholePopulation`.
    pub fn residual_at(&self, station_m: f64, accounted: &[AccountedInterval]) -> f64 {
        if !self.intensity.is_finite()
            || self.intensity <= 0.
            || station_m < self.interval.start_m
            || station_m > self.interval.end_m
        {
            return 0.;
        }
        if self.accounting == PopulationAccounting::UnresolvedRemainder || accounted.is_empty() {
            return self.intensity;
        }
        let mut explained = 0.0f64;
        for a in accounted {
            let cov = a.coverage_at(self.interval.course, station_m);
            if cov > 0. {
                explained = 1. - (1. - explained) * (1. - cov);
            }
        }
        (self.intensity * (1. - explained)).max(0.)
    }

    /// Remap this swath from an ancestor `parent` course onto a clipped or refined `child` course.
    pub fn remap(
        &self,
        parent: &CourseProfile,
        child: &CourseProfile,
        max_lateral_m: f64,
    ) -> Option<Self>
    where
        C: Clone,
    {
        let interval = child.remap_interval(parent, self.interval, max_lateral_m)?;
        Some(Self {
            interval,
            intensity: self.intensity,
            character: self.character.clone(),
            accounting: self.accounting,
        })
    }

    /// Canonical [`GeographicProfile`] for publishing this course swath to GIS.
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
    pub intensity: F,
    pub character: C,
    #[serde(default)]
    pub accounting: PopulationAccounting,
}

impl<F, C> NetworkSwath<F, C> {
    pub fn whole(intensity: F, character: C) -> Self {
        Self {
            intensity,
            character,
            accounting: PopulationAccounting::WholePopulation,
        }
    }

    pub fn remainder(intensity: F, character: C) -> Self {
        Self {
            intensity,
            character,
            accounting: PopulationAccounting::UnresolvedRemainder,
        }
    }

    pub fn residual_at(&self, raw: f64, p: Point, accounted: &[AccountedFootprint]) -> f64 {
        if !raw.is_finite() || raw <= 0. {
            return 0.;
        }
        if self.accounting == PopulationAccounting::UnresolvedRemainder {
            return raw;
        }
        discount_2d(raw, p, accounted)
    }
}

/// A particular occurrence with durable cross-map identity, independent 6D [`ResolutionState`],
/// and independent [`FeatureAuthority`].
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

    /// Canonical [`GeographicProfile`] describing this established subject in GIS storage.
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
///
/// Child refinement refines shapes and may add compatible parts when `complete` is `false`,
/// without silently replacing known parts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolved<T, P> {
    pub whole: Established<T>,
    pub parts: Vec<Established<P>>,
    /// When true, no additional peer parts should be synthesized under this whole.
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
