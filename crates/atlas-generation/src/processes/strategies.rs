//! Where and when a process's algorithms run, and where they sit in a map's sequence.
//! Each owner declares these beside its algorithms.
mod applicability;
mod contract;
#[cfg(test)]
mod tests;
pub use applicability::{EffectTime, MapType, Resolution, ScaleBand, Scope, Site, Timing};
pub use contract::{Absent, Condition, Contract, NoSource, Place, Source, Strategy};

/// The stages a map's sequence is made of. A sequence names stages and loops; every step
/// that sits in a stage runs there, in its declared order.
pub mod stage {
    /// Making a World map's workspace and records.
    pub const WORLD_OPEN: &str = "world.open";
    /// Making a refined map's workspace and carrying its parent in.
    pub const CHILD_OPEN: &str = "child.open";
    /// The start of a physical epoch.
    pub const EPOCH_OPEN: &str = "epoch.open";
    /// What an epoch or era did to the people's ground, before they live through it.
    pub const HISTORY_MEET: &str = "history.meet";
    /// One pass of the people's steps on the land.
    pub const SOCIETY: &str = "society";
    /// The start of a refined map's round.
    pub const ROUND_OPEN: &str = "round.open";
    /// A City map's order, chosen once before its rounds.
    pub const CITY_OPEN: &str = "city.open";
    /// The start of a City map's settlement turn.
    pub const TURN_OPEN: &str = "turn.open";
    /// What a City sites once, in its first settlement turn.
    pub const CITY_ONCE: &str = "city.once";
    /// The city's own steps of a settlement turn.
    pub const CITY_TURN: &str = "city.turn";
    /// What a City fixes after its last turn.
    pub const CITY_FINAL: &str = "city.final";
    /// Founding a Street map's town.
    pub const STREET_OPEN: &str = "street.open";
    /// One development round of a Street map's town.
    pub const STREET_ROUND: &str = "street.round";
    /// What a Street map's town fixes after its last round.
    pub const STREET_FINAL: &str = "street.final";
    /// The routes that join what a Street map's town left.
    pub const STREET_ROUTES: &str = "street.routes";
    /// Writing the map from finished state.
    pub const PUBLISH: &str = "publish";
    /// Writing the people a map holds, where people take part in it.
    pub const PEOPLE_PUBLISH: &str = "people.publish";
    /// Naming what the map published.
    pub const NAMES: &str = "names";
    /// Writing a City's own geography, after the map's.
    pub const CITY_PUBLISH: &str = "city.publish";
}
