//! Semantic commitment types: what a parent map actually knows when handing geography to a child.
//!
//! Three maps can share the same diffuse shading while committing to very different facts:
//! favorable conditions ([`Potential`]), an aggregate population ([`Distribution`]), a particular
//! named subject ([`Established`]), or a subject whose parts are already known ([`Resolved`]).
//! Keeping those meanings distinct prevents child maps from silently double-counting aggregates
//! or erasing established identities.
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

/// Whether an aggregate [`Distribution`] describes the whole population or only the unresolved
/// remainder after already-established subjects have been accounted for.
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

/// Favorable conditions that support an occurrence without guaranteeing any count.
///
/// Zero, one, or several outcomes are all valid under refinement, subject to other evidence.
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

/// A known subject's contribution subtracted from a [`Accounting::WholePopulation`] distribution.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountedFootprint {
    pub center: Point,
    /// Characteristic physical radius (metres) over which this subject accounts for aggregate
    /// intensity.
    pub radius_m: f64,
    /// Share of local peak intensity explained by this subject at its center (typically `0..=1`).
    pub weight: f64,
}

/// Aggregate intensity and qualitative character of a phenomenon across space.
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
        if self.accounting == Accounting::UnresolvedRemainder || accounted.is_empty() {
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
