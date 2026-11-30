//! The two processes that lay routes on real-scale ground: trails join the places no way
//! reaches, and every way then crosses water at a ford or a bridge. Each reads the ways
//! the map already holds; their algorithms are in `trails.rs` and `crossings.rs`.
use crate::{
    features::{line_profile::Piece, Feature},
    field::poi::contract::TrailRole,
    processes::strategies::{
        stage, Absent, Condition, Contract, EffectTime, Place, Scope, Source, Strategy,
    },
};

#[derive(Clone, Copy)]
pub(crate) struct ExistingWays;
impl Source for ExistingWays {
    type Value = Vec<(Feature, Vec<Piece>)>;
}
#[derive(Clone, Copy)]
pub(crate) struct WalkingPlaces;
impl Source for WalkingPlaces {
    type Value = Vec<(Feature, TrailRole)>;
}
#[derive(Clone, Copy)]
pub(crate) struct Channels;
impl Source for Channels {
    type Value = Vec<crate::atlas::state::real_scale_water::Drawn>;
}
pub(crate) type RouteStrategy<S> = Strategy<(), S, ExistingWays>;
const fn routes<S: Source>(
    name: &'static str,
    source: S,
    places: &'static [Place],
) -> RouteStrategy<S> {
    Strategy {
        name,
        runs: &[Scope::STREET],
        time: EffectTime::Present,
        places,
        initial: Condition::From {
            source,
            absent: Absent::Empty,
        },
        boundary: Condition::From {
            source: ExistingWays,
            absent: Absent::Empty,
        },
        algorithm: (),
    }
}
/// Connect unserved walking destinations to the available ways.
pub(crate) const TRAILS: Contract<(), WalkingPlaces, ExistingWays> = Contract {
    id: "real-scale.trails",
    strategies: &[routes(
        "local-footpaths",
        WalkingPlaces,
        &[Place::at(stage::STREET_ROUTES, 0)],
    )],
};
/// Resolve surveyed fords and supported bridge spans.
pub(crate) const CROSSINGS: Contract<(), Channels, ExistingWays> = Contract {
    id: "real-scale.crossings",
    strategies: &[routes(
        "crossing-realization",
        Channels,
        &[Place::at(stage::STREET_ROUTES, 1)],
    )],
};
