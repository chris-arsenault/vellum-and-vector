//! One accepted selection of immutable products, with independent candidate branches.
use atlas_map::{Bounds, Id};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// A feature an outcome owner supplies to the common GIS publication path.
pub struct ProcessFeature {
    pub id: Id,
    pub layer: &'static str,
    pub kind: String,
    pub geometry: atlas_map::Geometry,
    pub attributes: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Change {
    Whole,
    Local(Bounds),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    /// Unresolved or relaxed author instructions for this realization.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub notices: BTreeMap<Id, String>,
    pub owner: String,
    pub producer: String,
    pub strategy: String,
    pub seed: u64,
    pub instructions: Id,
    pub inputs: Vec<Id>,
    pub base: Option<Id>,
    pub cause: Option<Id>,
    pub change: Change,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Revision<T> {
    pub id: Id,
    pub origin: Origin,
    pub value: T,
}
impl<T> Revision<T> {
    pub fn create(origin: Origin, value: T) -> Result<Self, String> {
        let bytes = serde_json::to_vec(&origin).map_err(|e| e.to_string())?;
        Ok(Self {
            // Saved revisions use this ID as an immutable storage key. The changed
            // geology algorithms can produce different geography from the same origin.
            id: Id::v5(
                Id::from_name("V2 continental and marine terrain frameworks"),
                &bytes,
            ),
            origin,
            value,
        })
    }
}
#[derive(Clone, Debug)]
pub struct Process<'a> {
    pub product: &'a str,
    pub reads: &'a [&'a str],
}
/// Select the transitive dependents in dependency order, including a stage with external inputs.
pub fn schedule<'a>(
    processes: &'a [Process<'a>],
    available: &[&str],
    changed: &[&str],
) -> Result<Vec<&'a str>, String> {
    let mut ready: BTreeSet<_> = available.iter().copied().collect();
    let mut dirty: BTreeSet<_> = changed.iter().copied().collect();
    let mut remaining: Vec<_> = processes.iter().collect();
    let mut selected = vec![];
    let names: BTreeSet<_> = processes.iter().map(|p| p.product).collect();
    if names.len() != processes.len() {
        return Err("A product needs one owner".into());
    }
    for name in &names {
        ready.remove(name);
    }
    while !remaining.is_empty() {
        let i = remaining
            .iter()
            .position(|p| p.reads.iter().all(|id| ready.contains(id)))
            .ok_or("A stage input is missing or cyclic")?;
        let process = remaining.remove(i);
        if dirty.contains(process.product)
            || process.reads.iter().any(|id| dirty.contains(id))
            || !available.contains(&process.product)
        {
            dirty.insert(process.product);
            selected.push(process.product);
        }
        ready.insert(process.product);
    }
    Ok(selected)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Checkpoint<T> {
    pub id: Id,
    pub products: BTreeMap<String, Arc<Revision<T>>>,
}
impl<T> Default for Checkpoint<T> {
    fn default() -> Self {
        Self {
            id: Id::NIL,
            products: BTreeMap::new(),
        }
    }
}
pub struct Candidate<T> {
    base: Id,
    pub checkpoint: Checkpoint<T>,
}
impl<T: Clone> Checkpoint<T> {
    pub fn branch(&self) -> Candidate<T> {
        Candidate {
            base: self.id,
            checkpoint: self.clone(),
        }
    }
    pub fn accept(&mut self, candidate: Candidate<T>) -> Result<(), String> {
        if candidate.base != self.id {
            return Err("The accepted stage changed while this candidate was open".into());
        }
        *self = candidate.checkpoint;
        Ok(())
    }
}
impl<T> Candidate<T> {
    /// Remove an owner's product, as for a stage that has not been run.
    pub fn withdraw(&mut self, owner: &str) {
        if self.checkpoint.products.remove(owner).is_some() {
            let ids: Vec<u8> = self
                .checkpoint
                .products
                .values()
                .flat_map(|r| r.id.to_bytes())
                .collect();
            self.checkpoint.id = Id::v5(self.base, &ids);
        }
    }
    /// Validate the effective products as a group before installing any related changes.
    pub fn install(
        &mut self,
        revisions: Vec<Revision<T>>,
        validate: impl FnOnce(&BTreeMap<String, Arc<Revision<T>>>) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = self.checkpoint.products.clone();
        let mut owners = BTreeSet::new();
        for revision in revisions {
            if !owners.insert(revision.origin.owner.clone()) {
                return Err("Duplicate product revision".into());
            }
            if let Some(base) = revision.origin.base {
                if next.get(&revision.origin.owner).map(|r| r.id) != Some(base) {
                    return Err("Amendment base is stale".into());
                }
            }
            next.insert(revision.origin.owner.clone(), Arc::new(revision));
        }
        validate(&next)?;
        let mut ids = vec![];
        for rev in next.values() {
            ids.extend(rev.id.to_bytes());
        }
        self.checkpoint = Checkpoint {
            id: Id::v5(self.base, &ids),
            products: next,
        };
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_stage_can_consume_a_previous_stage_and_only_reroll_its_dependents() {
        let steps = [
            Process {
                product: "biome",
                reads: &["temperature", "rain"],
            },
            Process {
                product: "rain",
                reads: &["terrain"],
            },
            Process {
                product: "temperature",
                reads: &["terrain"],
            },
        ];
        let existing = ["terrain", "rain", "temperature", "biome"];
        assert_eq!(
            schedule(&steps, &existing, &["rain"]).unwrap(),
            ["rain", "biome"]
        );
        assert!(schedule(&steps, &[], &[]).is_err());
    }
}
