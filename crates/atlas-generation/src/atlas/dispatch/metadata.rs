use crate::processes::strategies::{Contract, EffectTime, Site, Source, Timing};
use std::{io, rc::Rc};

/// What a registered step is. A process can only be registered through its owner's
/// contract. Which of the other two a step is, is what its registration says; nothing
/// in code can tell a step that changes the world from one that does not, so each
/// publication and orchestration step is kept to that by review.
#[derive(Clone)]
pub enum Category {
    /// A phenomenon of the world, with the algorithms its owner declares.
    Process(Applicability),
    /// Writes the map from finished state and decides nothing about the world.
    Publication,
    /// What the orchestrator does to a map itself: make the workspace, prepare records,
    /// open an epoch, round or turn, carry a parent into a child. It computes no phenomenon.
    Orchestration,
}

impl Category {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Process(_) => "Process",
            Self::Publication => "Publication",
            Self::Orchestration => "Orchestration",
        }
    }
}

/// An algorithm a process runs at a site.
#[derive(Clone, Copy, Debug)]
pub struct Selected {
    pub name: &'static str,
    pub time: EffectTime,
}

type Selector = dyn Fn(Site, Timing, Option<&str>) -> Vec<Selected>;

/// Which of a process's algorithms one call runs, as its contract chooses them.
#[derive(Clone)]
pub struct Applicability(Rc<Selector>);

impl Applicability {
    pub(super) fn of<A: Copy + 'static, I: Source + Copy + 'static, B: Source + Copy + 'static>(
        owner: Contract<A, I, B>,
    ) -> Self {
        Self(Rc::new(move |site, timing, named| {
            owner
                .chosen(site, timing, named)
                .into_iter()
                .map(|strategy| Selected {
                    name: strategy.name,
                    time: strategy.time,
                })
                .collect()
        }))
    }

    pub(super) fn chosen(&self, site: Site, timing: Timing, named: Option<&str>) -> Vec<Selected> {
        (self.0)(site, timing, named)
    }
}

/// Where a step sits in a map's sequence. A process with several algorithms names the one
/// that sits here, unless every one of them does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sitting {
    pub stage: &'static str,
    pub order: i32,
    pub strategy: Option<&'static str>,
}

/// The sittings of a process: one for each place its algorithms name. A place holds either
/// every algorithm of the process, which then run by where the map is, or exactly one.
pub(super) fn sittings<A: Copy, I: Source + Copy, B: Source + Copy>(
    owner: &Contract<A, I, B>,
) -> io::Result<Vec<Sitting>> {
    let mut result: Vec<Sitting> = Vec::new();
    for strategy in owner.strategies {
        for place in strategy.places {
            let here = owner
                .strategies
                .iter()
                .filter(|other| other.places.contains(place))
                .count();
            let named = match here {
                all if all == owner.strategies.len() => None,
                1 => Some(strategy.name),
                _ => {
                    return Err(io::Error::other(format!(
                        "{} / {}: a place holds one algorithm of a process or all of them",
                        owner.id, strategy.name
                    )))
                }
            };
            let sitting = Sitting {
                stage: place.stage,
                order: place.order,
                strategy: named,
            };
            if !result.contains(&sitting) {
                result.push(sitting);
            }
        }
    }
    Ok(result)
}
