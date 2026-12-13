//! Semantic commitment types, scale readiness, swath accounting, and remainder tracking.
//!
//! Progressive geographic resolution depends on knowing *what a parent map actually committed to*
//! and *what it deliberately deferred* because ordinary instances were sub-scale:
//! - [`ScaleReadiness`] / [`ResolutionMode`]: continuous physical ratio deciding whether a
//!   phenomenon stays deferred as a swath (promoting only rare iconic giants), realizes discrete
//!   peers, or articulates fine internal anatomy.
//! - [`Potential`]: favorable conditions over a region with no guaranteed count (0, 1, or many).
//! - [`Distribution`]: aggregate 2D population intensity + qualitative character with explicit
//!   [`Accounting`] (`WholePopulation` vs `UnresolvedRemainder`) and [`AccountedFootprint`]
//!   discounting.
//! - [`CourseSwath`] / [`AccountedInterval`]: linear course-based potential/distribution swath
//!   (e.g. a steep river escarpment stretch) with 1D remainder accounting and clipping remap.
//! - [`NetworkSwath`]: structural/corridor swath over a network (e.g. fault or volcanic rift
//!   system) with junction-aware 2D giant discounting.
//! - [`Established`] / [`Resolved`]: durable named subjects and partially decomposed complexes
//!   carrying [`Authority`].
use super::roles::{CourseInterval, CourseProfile};
use crate::spatial::Point;
use atlas_map::Id;
use serde::{Deserialize, Serialize};

/// Authoring authority for an established subject, independent of geographic resolution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Authority {
    /// Produced by generation and accepted into the map; survives refinement with compatible detail.
    #[default]
    Generated,
    /// Requested or shaped by a worldbuilder; constraints must be honored or surfaced as notices.
    Authored,
    /// Explicitly locked by the author; refinement must not move or replace it.
    Pinned,
}

impl Authority {
    pub fn is_locked(self) -> bool {
        matches!(self, Self::Authored | Self::Pinned)
    }
}

/// Whether an aggregate swath or [`Distribution`] describes the whole population or only the
/// unresolved remainder after already-established subjects have been accounted for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Accounting {
    /// Intensity includes already-established subjects; child refinement must discount them
    /// before localizing additional occurrences so giants are never double-counted.
    #[default]
    WholePopulation,
    /// Intensity already excludes established subjects and represents only unresolved capacity.
    UnresolvedRemainder,
}

/// How a phenomenon should be handled at a given map resolution based on the continuous ratio
/// between the phenomenon's physical span and the map's sampling spacing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResolutionMode {
    /// Ordinary instances are sub-scale at this map spacing: emit unresolved swath potential /
    /// distribution, and promote only rare extreme-tail landmarks to [`Established`].
    DeferToSwath,
    /// Map spacing resolves individual peer occurrences: honor established parents, discount them
    /// from parent swaths, generatively realize new peers, and carry unresolved remainder forward.
    RealizePeers,
    /// Map spacing is much finer than the phenomenon's characteristic span: articulate geometry,
    /// decompose into [`super::roles::Relation::PartOf`] constituents, and shape local ground.
    ArticulateDetail,
}

/// Continuous physical scale-readiness thresholds for deciding [`ResolutionMode`] without
/// arbitrary scale-name switches or magic clamps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleReadiness {
    /// Minimum `phenomenon_span_m / map_spacing_m` ratio to begin realizing ordinary discrete
    /// instances instead of deferring them to an unresolved swath.
    pub realize_ratio: f64,
    /// Minimum `phenomenon_span_m / map_spacing_m` ratio to articulate internal geometry and
    /// decompose complexes into sub-parts.
    pub articulate_ratio: f64,
}

impl Default for ScaleReadiness {
    fn default() -> Self {
        Self {
            realize_ratio: 0.75,
            articulate_ratio: 4.0,
        }
    }
}

impl ScaleReadiness {
    pub fn new(realize_ratio: f64, articulate_ratio: f64) -> Self {
        let r = realize_ratio.max(1e-3);
        Self {
            realize_ratio: r,
            articulate_ratio: articulate_ratio.max(r),
        }
    }

    /// Classify how a phenomenon of physical size `phenomenon_span_m` behaves on a map whose
    /// physical sampling spacing is `map_spacing_m`.
    pub fn mode(self, phenomenon_span_m: f64, map_spacing_m: f64) -> ResolutionMode {
        let spacing = map_spacing_m.max(1e-3);
        let ratio = phenomenon_span_m.max(0.) / spacing;
        if ratio < self.realize_ratio {
            ResolutionMode::DeferToSwath
        } else if ratio < self.articulate_ratio {
            ResolutionMode::RealizePeers
        } else {
            ResolutionMode::ArticulateDetail
        }
    }

    /// Continuous visibility factor in `0..=1` indicating how fully a phenomenon of size
    /// `phenomenon_span_m` is resolved at `map_spacing_m` (`0` deep in swath deferral, `1` at full
    /// articulation).
    pub fn resolvability(self, phenomenon_span_m: f64, map_spacing_m: f64) -> f64 {
        let spacing = map_spacing_m.max(1e-3);
        let ratio = phenomenon_span_m.max(0.) / spacing;
        let span = (self.articulate_ratio - self.realize_ratio * 0.25).max(1e-3);
        ((ratio - self.realize_ratio * 0.25) / span).clamp(0., 1.)
    }
}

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

/// A known subject's 2D footprint subtracted from a [`Accounting::WholePopulation`] distribution
/// or [`NetworkSwath`].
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

/// A known subject's 1D stretch subtracted from a [`Accounting::WholePopulation`] [`CourseSwath`].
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
    pub accounting: Accounting,
}

impl<F, C> Distribution<F, C> {
    pub fn whole(intensity: F, character: C) -> Self {
        Self {
            intensity,
            character,
            accounting: Accounting::WholePopulation,
        }
    }

    pub fn remainder(intensity: F, character: C) -> Self {
        Self {
            intensity,
            character,
            accounting: Accounting::UnresolvedRemainder,
        }
    }

    /// Evaluate the remaining intensity at `p` after accounting for already-established subjects.
    ///
    /// When `self.accounting` is [`Accounting::UnresolvedRemainder`], returns `raw` unchanged.
    /// When [`Accounting::WholePopulation`], discounts `raw` smoothly by each accounted subject's
    /// Gaussian influence so refining a belt never invents a second giant to explain the same peak.
    pub fn residual_at(&self, raw: f64, p: Point, accounted: &[AccountedFootprint]) -> f64 {
        if !raw.is_finite() || raw <= 0. {
            return 0.;
        }
        if self.accounting == Accounting::UnresolvedRemainder {
            return raw;
        }
        discount_2d(raw, p, accounted)
    }
}

/// An unresolved linear swath along a directed reference course (e.g. a steep escarpment stretch
/// along a river, a cliffed coastal reach, or an upland gorge corridor).
///
/// Coarse maps emit `CourseSwath` instead of stamping premature sub-scale features; finer maps
/// remap the swath onto clipped/refined courses, discount any already-established landmarks via
/// [`AccountedInterval`], generatively realize zero, one, or many discrete occurrences, and pass
/// unresolved remainder capacity downward.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseSwath<C> {
    pub interval: CourseInterval,
    /// Aggregate opportunity density along this stretch (positive scalar; domain-specific scale).
    pub intensity: f64,
    pub character: C,
    #[serde(default)]
    pub accounting: Accounting,
}

impl<C> CourseSwath<C> {
    pub fn whole(interval: CourseInterval, intensity: f64, character: C) -> Self {
        Self {
            interval,
            intensity: intensity.max(0.),
            character,
            accounting: Accounting::WholePopulation,
        }
    }

    pub fn remainder(interval: CourseInterval, intensity: f64, character: C) -> Self {
        Self {
            interval,
            intensity: intensity.max(0.),
            character,
            accounting: Accounting::UnresolvedRemainder,
        }
    }

    /// Remaining swath intensity at `station_m` after discounting any established stretches when
    /// `self.accounting == Accounting::WholePopulation`.
    pub fn residual_at(&self, station_m: f64, accounted: &[AccountedInterval]) -> f64 {
        if !self.intensity.is_finite()
            || self.intensity <= 0.
            || station_m < self.interval.start_m
            || station_m > self.interval.end_m
        {
            return 0.;
        }
        if self.accounting == Accounting::UnresolvedRemainder || accounted.is_empty() {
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
}

/// An unresolved swath distributed along a polyline network (fault lines, rift belts, ridge axes).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkSwath<F, C> {
    pub intensity: F,
    pub character: C,
    #[serde(default)]
    pub accounting: Accounting,
}

impl<F, C> NetworkSwath<F, C> {
    pub fn whole(intensity: F, character: C) -> Self {
        Self {
            intensity,
            character,
            accounting: Accounting::WholePopulation,
        }
    }

    pub fn remainder(intensity: F, character: C) -> Self {
        Self {
            intensity,
            character,
            accounting: Accounting::UnresolvedRemainder,
        }
    }

    pub fn residual_at(&self, raw: f64, p: Point, accounted: &[AccountedFootprint]) -> f64 {
        if !raw.is_finite() || raw <= 0. {
            return 0.;
        }
        if self.accounting == Accounting::UnresolvedRemainder {
            return raw;
        }
        discount_2d(raw, p, accounted)
    }
}

/// A particular occurrence with durable cross-map identity that child refinement must preserve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Established<T> {
    pub id: Id,
    #[serde(default)]
    pub authority: Authority,
    pub subject: T,
}

impl<T> Established<T> {
    pub fn generated(id: Id, subject: T) -> Self {
        Self {
            id,
            authority: Authority::Generated,
            subject,
        }
    }

    pub fn authored(id: Id, subject: T) -> Self {
        Self {
            id,
            authority: Authority::Authored,
            subject,
        }
    }

    pub fn pinned(id: Id, subject: T) -> Self {
        Self {
            id,
            authority: Authority::Pinned,
            subject,
        }
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Established<U> {
        Established {
            id: self.id,
            authority: self.authority,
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
}
