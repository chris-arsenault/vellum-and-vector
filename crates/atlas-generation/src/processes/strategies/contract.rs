use super::{EffectTime, MapType, Scope, Site, Timing};
use std::io;

/// Where an algorithm sits in a map's sequence: a stage and its order within it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub stage: &'static str,
    pub order: i32,
}

impl Place {
    pub const fn at(stage: &'static str, order: i32) -> Self {
        Self { stage, order }
    }
}

/// One algorithm of a process: where and when it runs, where it sits in a sequence and what
/// it takes as starting and boundary input.
///
/// ```compile_fail
/// use atlas_generation::processes::strategies::{Condition, EffectTime, Strategy};
/// let _: Strategy<()> = Strategy {
///     name: "read a place",
///     runs: &[],
///     time: EffectTime::Present,
///     places: &[],
///     boundary: Condition::None,
///     algorithm: (),
/// };
/// ```
///
/// ```compile_fail
/// use atlas_generation::processes::strategies::{Condition, EffectTime, Strategy};
/// let _: Strategy<()> = Strategy {
///     name: "read a place",
///     runs: &[],
///     time: EffectTime::Present,
///     places: &[],
///     initial: Condition::None,
///     algorithm: (),
/// };
/// ```
#[derive(Clone, Copy)]
pub struct Strategy<A, I: Source = NoSource, B: Source = NoSource> {
    pub name: &'static str,
    /// The maps and cell sizes the algorithm runs at. It runs nowhere else.
    pub runs: &'static [Scope],
    pub time: EffectTime,
    /// An algorithm that sits twice in a stage names the stage twice.
    pub places: &'static [Place],
    pub initial: Condition<I>,
    pub boundary: Condition<B>,
    pub algorithm: A,
}

/// The type of input a process receives is determined by the source it declares.
pub trait Source {
    type Value;
}

#[derive(Clone, Copy)]
pub enum NoSource {}
impl Source for NoSource {
    type Value = std::convert::Infallible;
}

/// Inapplicability is explicit. A declared source can itself lack evidence.
#[derive(Clone, Copy)]
pub enum Condition<S: Source> {
    None,
    From { source: S, absent: Absent },
}

#[derive(Clone, Copy)]
pub enum Absent {
    Error(&'static str),
    Empty,
}

impl<S: Source> Condition<S> {
    pub fn source(self) -> Option<S> {
        match self {
            Self::None => None,
            Self::From { source, .. } => Some(source),
        }
    }

    pub fn bind(
        self,
        provide: impl FnOnce(S) -> io::Result<Option<S::Value>>,
    ) -> io::Result<Option<S::Value>> {
        let Self::From { source, absent } = self else {
            return Ok(None);
        };
        let value = provide(source)?;
        if let (None, Absent::Error(message)) = (&value, absent) {
            return Err(io::Error::other(message));
        }
        Ok(value)
    }
}

/// A process: its name and its algorithms.
#[derive(Clone, Copy)]
pub struct Contract<A: 'static, I: Source + 'static = NoSource, B: Source + 'static = NoSource> {
    pub id: &'static str,
    pub strategies: &'static [Strategy<A, I, B>],
}

impl<A: Copy, I: Source + Copy, B: Source + Copy> Contract<A, I, B> {
    /// Every algorithm has a name of its own, somewhere to run and somewhere to sit, and
    /// only a World map spends the years of history.
    pub fn validate(&self) -> io::Result<()> {
        let invalid =
            |name: &str, detail: &str| io::Error::other(format!("{} / {name}: {detail}", self.id));
        for (i, strategy) in self.strategies.iter().enumerate() {
            let name = strategy.name;
            if name.trim().is_empty() || self.strategies[..i].iter().any(|s| s.name == name) {
                return Err(invalid(name, "missing or repeated algorithm name"));
            }
            if strategy.runs.is_empty() || strategy.places.is_empty() {
                return Err(invalid(name, "runs nowhere or sits in no stage"));
            }
            if strategy.time.clock() == Timing::Elapsed
                && strategy
                    .runs
                    .iter()
                    .any(|scope| scope.map != MapType::World)
            {
                return Err(invalid(
                    name,
                    "a refined map cannot spend the years of world history",
                ));
            }
        }
        Ok(())
    }

    /// The algorithms that run at a site on a clock, in the order they are declared.
    pub fn select(&self, site: Site, timing: Timing) -> Vec<Strategy<A, I, B>> {
        self.strategies
            .iter()
            .filter(|s| s.time.clock() == timing && s.runs.iter().any(|scope| scope.contains(site)))
            .copied()
            .collect()
    }

    /// The algorithms one call of a sequence runs: those that apply at the site on the
    /// call's clock, or among them the one the call names.
    pub fn chosen(
        &self,
        site: Site,
        timing: Timing,
        named: Option<&str>,
    ) -> Vec<Strategy<A, I, B>> {
        let mut chosen = self.select(site, timing);
        if let Some(named) = named {
            chosen.retain(|strategy| strategy.name == named);
        }
        chosen
    }
}
