//! Semantic commitment types, kernel-backed footprint discounting, and the unified remainder
//! contract shared across course, network, and region realizers.
use super::roles::{CourseInterval, CourseProfile};
use crate::spatial::Point;
use atlas_map::{
    spatial::{BoundsIndex, SpatialKernel},
    AuthoringLevel, Bounds, Commitment, DimensionResolution, FeatureAuthority, GeographicProfile,
    Geometry, Id, PopulationAccounting, Position, ResolutionDimension, ResolutionState,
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

/// A known subject's real asymmetric 2D footprint subtracted from a `WholePopulation` distribution,
/// network swath, or cumulative [`SiteRemainder`].
///
/// Distance to `footprint` is evaluated through [`SpatialKernel::distance`] (zero anywhere inside
/// a polygon footprint, decaying smoothly over `falloff_m` outside it)—never assuming every
/// established feature is a circle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountedFootprint {
    /// Actual occupied geometry (`Polygon`, `MultiPolygon`, `LineString`, or `Point`).
    pub footprint: Geometry,
    /// Characteristic linear span (metres) used for peer separation alongside spacing rules.
    pub characteristic_m: f64,
    /// Smooth decay distance (metres) outside the footprint boundary.
    pub falloff_m: f64,
    /// Share of local intensity explained inside `footprint` (`0..=1`).
    pub weight: f64,
}

impl AccountedFootprint {
    pub fn new(footprint: Geometry, characteristic_m: f64, falloff_m: f64, weight: f64) -> Self {
        Self {
            footprint,
            characteristic_m: characteristic_m.max(0.),
            falloff_m: falloff_m.max(0.),
            weight: weight.clamp(0., 1.),
        }
    }

    /// Capture bounds covering the footprint plus its discounting falloff halo.
    pub fn padded_bounds(&self, k: &dyn SpatialKernel) -> Result<Bounds, String> {
        let Bounds(w, s, e, n) = k.bounds(&self.footprint)?;
        let halo = self.falloff_m * 3.;
        Ok(Bounds(w - halo, s - halo, e + halo, n + halo))
    }

    /// Fraction (`0..=1`) of local intensity at `p` explained by this established footprint.
    pub fn coverage_at(&self, k: &dyn SpatialKernel, p: Point) -> Result<f64, String> {
        if self.weight <= 0. {
            return Ok(0.);
        }
        let pt = Geometry::Point {
            coordinates: Position::XY(p),
        };
        let d = k.distance(&self.footprint, &pt)?;
        if d <= 0. {
            return Ok(self.weight);
        }
        if self.falloff_m <= 0. {
            return Ok(0.);
        }
        let u = d / self.falloff_m;
        Ok(self.weight * (-0.5 * u * u).exp())
    }
}

/// R-tree-indexed discounting helper over a slice of [`AccountedFootprint`]s.
pub(crate) struct FootprintDiscountIndex<'a> {
    accounted: &'a [AccountedFootprint],
    index: BoundsIndex,
}

impl<'a> FootprintDiscountIndex<'a> {
    pub(crate) fn build(
        k: &dyn SpatialKernel,
        accounted: &'a [AccountedFootprint],
    ) -> Result<Self, String> {
        let mut index = BoundsIndex::default();
        for a in accounted {
            index.push(a.padded_bounds(k)?);
        }
        Ok(Self { accounted, index })
    }

    pub(crate) fn discount(
        &self,
        k: &dyn SpatialKernel,
        raw: f64,
        p: Point,
    ) -> Result<f64, String> {
        if !raw.is_finite() || raw <= 0. {
            return Ok(0.);
        }
        if self.accounted.is_empty() {
            return Ok(raw);
        }
        let hits = self.index.query(Bounds(p[0], p[1], p[0], p[1]));
        if hits.is_empty() {
            return Ok(raw);
        }
        let mut explained = 0.0f64;
        for idx in hits {
            let cov = self.accounted[idx].coverage_at(k, p)?;
            if cov > 0. {
                explained = 1. - (1. - explained) * (1. - cov);
            }
        }
        Ok((raw * (1. - explained)).max(0.))
    }
}

/// Combine 2D [`AccountedFootprint`] discounts against `raw` intensity at `p` via the spatial kernel.
pub fn discount_footprints(
    k: &dyn SpatialKernel,
    raw: f64,
    p: Point,
    accounted: &[AccountedFootprint],
) -> Result<f64, String> {
    if !raw.is_finite() || raw <= 0. {
        return Ok(0.);
    }
    if accounted.is_empty() {
        return Ok(raw);
    }
    let mut explained = 0.0f64;
    for a in accounted {
        let cov = a.coverage_at(k, p)?;
        if cov > 0. {
            explained = 1. - (1. - explained) * (1. - cov);
        }
    }
    Ok((raw * (1. - explained)).max(0.))
}

/// A known subject's 1D stretch subtracted from a [`CourseSwath`] or [`CourseRemainder`].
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
        let u = dist / self.margin_m;
        self.weight * (-0.5 * u * u).exp()
    }
}

/// Unified 2D remainder contract returned by **every** 2D realizer (`realize_in_region`,
/// `realize_potential_in_region`, and `realize_along_network`).
///
/// Preserves the cumulative asymmetric [`AccountedFootprint`]s of both parent giants and newly
/// realized peers so every finer child pass discounts them spatially—never flattening to an
/// average and never skipping discounting.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteRemainder {
    pub accounted: Vec<AccountedFootprint>,
    #[serde(default)]
    pub accounting: PopulationAccounting,
}

impl SiteRemainder {
    pub fn new(accounted: Vec<AccountedFootprint>) -> Self {
        Self {
            accounted,
            accounting: PopulationAccounting::WholePopulation,
        }
    }

    /// Evaluate spatially accurate residual intensity at `p` after discounting all cumulative
    /// accounted footprints.
    pub fn residual_at(&self, k: &dyn SpatialKernel, raw: f64, p: Point) -> Result<f64, String> {
        discount_footprints(k, raw, p, &self.accounted)
    }

    /// Extend this remainder with additional newly realized footprints, marking the cumulative
    /// remainder as [`PopulationAccounting::UnresolvedRemainder`] for finer child passes.
    pub fn with_additional(mut self, extra: impl IntoIterator<Item = AccountedFootprint>) -> Self {
        self.accounted.extend(extra);
        self.accounting = PopulationAccounting::UnresolvedRemainder;
        self
    }
}

/// Unified 1D remainder contract returned by `realize_along_course`.
///
/// Carries the underlying [`CourseSwath`]s together with the **cumulative** [`AccountedInterval`]s
/// of both parent landmarks and newly realized peers, so finer maps evaluate exact spatially
/// varying residual intensity at every station without flat averaging or skipped discounting.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseRemainder<C> {
    pub swaths: Vec<CourseSwath<C>>,
    pub accounted: Vec<AccountedInterval>,
}

impl<C> Default for CourseRemainder<C> {
    fn default() -> Self {
        Self {
            swaths: Vec::new(),
            accounted: Vec::new(),
        }
    }
}

impl<C> CourseRemainder<C> {
    pub fn new(swaths: Vec<CourseSwath<C>>, accounted: Vec<AccountedInterval>) -> Self {
        Self { swaths, accounted }
    }

    /// Spatially accurate residual intensity at `station_m` on `course`, discounting all
    /// cumulative accounted stretches (both parent landmarks and previously realized peers).
    pub fn residual_at(&self, course: Id, station_m: f64) -> f64 {
        let mut best = 0.0f64;
        for swath in &self.swaths {
            if swath.interval.course != course {
                continue;
            }
            best = best.max(swath.residual_at(station_m, &self.accounted));
        }
        best
    }

    /// Remap both swaths and cumulative accounted stretches onto a clipped/refined child course.
    pub fn remap(
        &self,
        k: &dyn SpatialKernel,
        parent: &CourseProfile,
        child: &CourseProfile,
        step_m: f64,
        max_lateral_m: f64,
    ) -> Result<Self, String>
    where
        C: Clone,
    {
        let mut swaths = Vec::new();
        for sw in &self.swaths {
            if let Some(mapped) = sw.remap(k, parent, child, step_m, max_lateral_m)? {
                swaths.push(mapped);
            }
        }
        let mut accounted = Vec::new();
        for acc in &self.accounted {
            if let Some(interval) =
                child.remap_interval(k, parent, acc.interval, step_m, max_lateral_m)?
            {
                accounted.push(AccountedInterval::new(interval, acc.margin_m, acc.weight));
            }
        }
        Ok(Self { swaths, accounted })
    }
}

/// Aggregate intensity and qualitative character of a phenomenon across 2D space.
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

    /// Evaluate the remaining intensity at `p` after discounting `accounted` footprints.
    ///
    /// Note: discounting is never skipped, even on `UnresolvedRemainder`, because `accounted`
    /// accumulates realized siblings and parent landmarks across passes.
    pub fn residual_at(
        &self,
        k: &dyn SpatialKernel,
        raw: f64,
        p: Point,
        accounted: &[AccountedFootprint],
    ) -> Result<f64, String> {
        if !raw.is_finite() || raw <= 0. {
            return Ok(0.);
        }
        discount_footprints(k, raw, p, accounted)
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

/// An unresolved linear swath along a directed reference course.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseSwath<C> {
    pub interval: CourseInterval,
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

    /// Remaining swath intensity at `station_m` after discounting any established stretches.
    ///
    /// Note: even an `UnresolvedRemainder` swath still respects `accounted` stretches passed in
    /// (such as siblings realized in the current pass), so discounting is never silently skipped.
    pub fn residual_at(&self, station_m: f64, accounted: &[AccountedInterval]) -> f64 {
        if !self.intensity.is_finite()
            || self.intensity <= 0.
            || station_m < self.interval.start_m
            || station_m > self.interval.end_m
        {
            return 0.;
        }
        if accounted.is_empty() {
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
        k: &dyn SpatialKernel,
        parent: &CourseProfile,
        child: &CourseProfile,
        step_m: f64,
        max_lateral_m: f64,
    ) -> Result<Option<Self>, String>
    where
        C: Clone,
    {
        let Some(interval) =
            child.remap_interval(k, parent, self.interval, step_m, max_lateral_m)?
        else {
            return Ok(None);
        };
        Ok(Some(Self {
            interval,
            intensity: self.intensity,
            character: self.character.clone(),
            accounting: self.accounting,
        }))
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

    pub fn residual_at(
        &self,
        k: &dyn SpatialKernel,
        raw: f64,
        p: Point,
        accounted: &[AccountedFootprint],
    ) -> Result<f64, String> {
        if !raw.is_finite() || raw <= 0. {
            return Ok(0.);
        }
        discount_footprints(k, raw, p, accounted)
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
