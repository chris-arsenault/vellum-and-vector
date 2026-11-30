//! The one list of a map's steps. Preflight and composition read each step's
//! specification; execution binds each step's executable to the map's owners.
pub mod ground;
pub mod people;
pub mod regional;
pub mod town;
pub mod world;
use super::{Entry, Executable, Registry};
use crate::{
    atlas::{physical::Physical, state::State},
    execution::{Command, Projection},
    field::{projection::channels::Channel, refinement::people::Parent, Field},
};
use std::{collections::BTreeSet, io, rc::Rc};

/// What the list depends on before a map's owners exist.
pub struct Listing<'a> {
    /// The ledger keys a captured parent carries into the workspace.
    pub carried: Vec<String>,
    /// The physical channels the map publishes, and the derived ones.
    pub physical: &'a [Channel],
    pub derived: &'a BTreeSet<String>,
    /// Whether the map is refined from a parent: a Region, City or Street map.
    pub refined: bool,
}

/// A map's owners, which the steps' executables bind to.
pub struct Owners<'a> {
    pub physical: &'a Rc<Physical>,
    pub world: &'a crate::atlas::world::Operations,
    pub people: &'a crate::atlas::people::Operations,
    pub field: &'a Projection<State, Field>,
    /// What a refined map's people take from its parent.
    pub parent: Parent,
    pub seed: i32,
    pub refined: Option<Refined<'a>>,
}
/// The owners only a refined map has.
pub struct Refined<'a> {
    pub capture: crate::atlas::regional::begin::Capture,
    pub work: &'a crate::atlas::regional::work::Work,
    pub town: &'a crate::atlas::town::development::Operations,
}
impl<'a> Owners<'a> {
    pub fn refined(&self) -> io::Result<&Refined<'a>> {
        self.refined
            .as_ref()
            .ok_or_else(|| io::Error::other("A refined map's step is bound to a World map"))
    }
    pub fn town(&self) -> io::Result<&'a crate::atlas::town::development::Operations> {
        Ok(self.refined()?.town)
    }
}

/// A command that takes no input, as an executable.
fn unit(command: &Command<State>) -> Executable {
    Executable::command(command.clone(), |_, _| Ok(()))
}
/// The input of a process whose command takes its algorithm as the contract declares it.
fn as_declared<S>(
    _: &State,
    _: &super::Input,
    strategy: S,
) -> crate::execution::ExecutionResult<S> {
    Ok(strategy)
}

/// Every step a map registers, in one list.
pub fn steps<'o>(listing: &Listing<'_>) -> io::Result<Vec<Entry<Owners<'o>>>> {
    let mut steps = world::steps(listing);
    steps.extend(people::steps()?);
    if listing.refined {
        steps.extend(regional::steps()?);
        steps.extend(town::steps()?);
        steps.extend(ground::steps()?);
    }
    Ok(steps)
}

/// The steps as declared, for preflight and for composing a map's sequence.
pub fn declared(listing: &Listing<'_>) -> io::Result<Registry> {
    Registry::declared(steps(listing)?)
}

/// The steps as declared for a map that does not exist yet: what it would inherit, what it
/// would publish and whether it is refined.
pub fn reviewed(
    selection: &crate::atlas::features::Selection,
    inherited: &BTreeSet<String>,
    published: &BTreeSet<String>,
    refined: bool,
) -> io::Result<Registry> {
    let carried = if inherited.contains("Elevation") {
        crate::field::inheritance::products(|name| inherited.contains(name))
    } else {
        Vec::new()
    };
    let physical = crate::field::projection::channels::physical()
        .into_iter()
        .filter(|channel| {
            channel.selected(&|id| selection.get(id).is_some_and(|selected| selected.enabled))
        })
        .collect::<Vec<_>>();
    declared(&Listing {
        carried,
        physical: &physical,
        derived: published,
        refined,
    })
}

/// The steps a map of this kind registers, when only their places in a sequence matter.
pub fn sittings(refined: bool) -> io::Result<Registry> {
    declared(&Listing {
        carried: Vec::new(),
        physical: &[],
        derived: &BTreeSet::new(),
        refined,
    })
}
