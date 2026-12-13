//! One accepted selection of immutable products, with independent candidate branches.
use crate::processes::{ProcessFacts, ProcessId};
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
    /// Cross-scale geographic representation axes (subject identity, commitment/resolution
    /// profile, named spatial roles, and stored semantic relations; ADR 0029).
    pub subject: crate::resolution::SubjectMeta,
}

impl ProcessFeature {
    pub fn with_subject(mut self, subject: crate::resolution::SubjectMeta) -> Self {
        self.subject = subject;
        self
    }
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
/// Select the transitive dependents in dependency order, including a stage with external inputs.
pub fn schedule(
    processes: &[&ProcessFacts],
    available: &[ProcessId],
    changed: &[ProcessId],
) -> Result<Vec<ProcessId>, String> {
    let mut ready: BTreeSet<_> = available.iter().copied().collect();
    let mut dirty: BTreeSet<_> = changed.iter().copied().collect();
    let mut remaining = processes.to_vec();
    let mut selected = vec![];
    for process in processes {
        ready.remove(&process.entry.key);
    }
    while !remaining.is_empty() {
        let i = remaining
            .iter()
            .position(|p| p.reads.iter().all(|id| ready.contains(id)))
            .ok_or("A stage input is missing or cyclic")?;
        let facts = remaining.remove(i);
        let process = facts.entry.key;
        if dirty.contains(&process)
            || facts.reads.iter().any(|id| dirty.contains(id))
            || !available.contains(&process)
        {
            dirty.insert(process);
            selected.push(process);
        }
        ready.insert(process);
    }
    Ok(selected)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Checkpoint<T> {
    pub id: Id,
    pub products: BTreeMap<String, Arc<Revision<T>>>,
    /// Manifest metadata for persisted products not yet faulted in from `backing`.
    #[serde(skip)]
    pub stored: BTreeMap<String, crate::store::StoredProduct>,
    /// Pack keys for resident products loaded untouched from `backing` (skip rewriting if still
    /// present on disk; cleared whenever a product is withdrawn or reinstalled).
    #[serde(skip)]
    pub persisted: BTreeMap<String, String>,
    /// Lazy [`ByteStore`] backing handle when opened from persistent storage.
    #[serde(skip)]
    pub backing: Option<Arc<crate::store::LazyBacking>>,
    /// Values derived from the products, made once and shared by every branch.
    #[serde(skip)]
    pub derived: Derived,
}
impl<T> Default for Checkpoint<T> {
    fn default() -> Self {
        Self {
            id: Id::NIL,
            products: BTreeMap::new(),
            stored: BTreeMap::new(),
            persisted: BTreeMap::new(),
            backing: None,
            derived: Derived::default(),
        }
    }
}
impl<T> Checkpoint<T> {
    /// Deterministic checkpoint ID combining resident and still-unloaded product revisions.
    pub(crate) fn compute_id(
        base: Id,
        products: &BTreeMap<String, Arc<Revision<T>>>,
        stored: &BTreeMap<String, crate::store::StoredProduct>,
    ) -> Id {
        let mut by_owner: BTreeMap<&str, Id> = BTreeMap::new();
        for (owner, meta) in stored {
            by_owner.insert(owner.as_str(), meta.id);
        }
        for (owner, rev) in products {
            by_owner.insert(owner.as_str(), rev.id);
        }
        let mut ids = Vec::with_capacity(by_owner.len() * 16);
        for id in by_owner.values() {
            ids.extend(id.to_bytes());
        }
        Id::v5(base, &ids)
    }
    /// The process's loaded revision.
    pub fn revision(&self, owner: ProcessId) -> Option<&Arc<Revision<T>>> {
        self.products.get(owner.owner())
    }
    pub fn revision_id(&self, owner: ProcessId) -> Option<Id> {
        let owner = owner.owner();
        self.products
            .get(owner)
            .map(|r| r.id)
            .or_else(|| self.stored.get(owner).map(|s| s.id))
    }
    pub fn origin_of(&self, owner: ProcessId) -> Option<&Origin> {
        let owner = owner.owner();
        self.products
            .get(owner)
            .map(|r| &r.origin)
            .or_else(|| self.stored.get(owner).map(|s| &s.origin))
    }
    pub fn has_product(&self, owner: ProcessId) -> bool {
        self.products.contains_key(owner.owner()) || self.stored.contains_key(owner.owner())
    }
    pub fn is_empty(&self) -> bool {
        self.products.is_empty() && self.stored.is_empty()
    }
}
/// Values derived from revisions, kept under the identities of the revisions they derive
/// from. Revisions never change, so a value found under its key is the value those
/// revisions make; a branch shares what its base derived. A few are kept, the latest.
#[derive(Clone, Default)]
pub struct Derived(Arc<std::sync::Mutex<Vec<Kept>>>);
/// A derived value and the key of the revisions it derives from.
struct Kept {
    key: Id,
    value: Arc<dyn std::any::Any + Send + Sync>,
}
/// Derived values kept at once.
const DERIVED_KEPT: usize = 8;
impl std::fmt::Debug for Derived {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Derived")
    }
}
impl Derived {
    /// The value derived under `key`, made by `make` the first time it is asked for.
    pub fn get_or<V: Send + Sync + 'static>(
        &self,
        key: Id,
        make: impl FnOnce() -> Result<Arc<V>, String>,
    ) -> Result<Arc<V>, String> {
        let kept = self
            .0
            .lock()
            .map_err(|_| "Derived values were poisoned")?
            .iter()
            .find(|kept| kept.key == key)
            .and_then(|kept| kept.value.clone().downcast::<V>().ok());
        if let Some(v) = kept {
            return Ok(v);
        }
        let v = make()?;
        let mut values = self.0.lock().map_err(|_| "Derived values were poisoned")?;
        if values.len() >= DERIVED_KEPT {
            values.remove(0);
        }
        values.push(Kept {
            key,
            value: v.clone(),
        });
        Ok(v)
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
    pub fn withdraw(&mut self, owner: ProcessId) {
        let removed_loaded = self.checkpoint.products.remove(owner.owner()).is_some();
        let removed_stored = self.checkpoint.stored.remove(owner.owner()).is_some();
        self.checkpoint.persisted.remove(owner.owner());
        if removed_loaded || removed_stored {
            self.checkpoint.id = Checkpoint::compute_id(
                self.base,
                &self.checkpoint.products,
                &self.checkpoint.stored,
            );
        }
    }
    /// Validate the effective products as a group before installing any related changes.
    pub fn install(
        &mut self,
        revisions: Vec<Revision<T>>,
        validate: impl FnOnce(&BTreeMap<String, Arc<Revision<T>>>) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = self.checkpoint.products.clone();
        let mut next_stored = self.checkpoint.stored.clone();
        let mut next_persisted = self.checkpoint.persisted.clone();
        let mut owners = BTreeSet::new();
        for revision in revisions {
            if !owners.insert(revision.origin.owner.clone()) {
                return Err("Duplicate product revision".into());
            }
            if let Some(base) = revision.origin.base {
                let current = next
                    .get(&revision.origin.owner)
                    .map(|r| r.id)
                    .or_else(|| next_stored.get(&revision.origin.owner).map(|s| s.id));
                if current != Some(base) {
                    return Err("Amendment base is stale".into());
                }
            }
            next_stored.remove(&revision.origin.owner);
            next_persisted.remove(&revision.origin.owner);
            next.insert(revision.origin.owner.clone(), Arc::new(revision));
        }
        validate(&next)?;
        let id = Checkpoint::compute_id(self.base, &next, &next_stored);
        self.checkpoint = Checkpoint {
            id,
            products: next,
            stored: next_stored,
            persisted: next_persisted,
            backing: self.checkpoint.backing.clone(),
            derived: self.checkpoint.derived.clone(),
        };
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_changed_process_reruns_with_its_dependents_only_and_needs_its_inputs() {
        use crate::processes::PROCESSES;
        use ProcessId::{Elevation, GeologicalProvinces, LandformDefinitions, LandmassTopology};
        let geology: Vec<_> = PROCESSES.iter().take(4).collect();
        let existing = [
            LandmassTopology,
            GeologicalProvinces,
            LandformDefinitions,
            Elevation,
        ];
        assert_eq!(
            schedule(&geology, &existing, &[GeologicalProvinces]).unwrap(),
            [GeologicalProvinces, LandformDefinitions, Elevation]
        );
        assert!(schedule(&geology[1..], &[], &[]).is_err());
    }
}
