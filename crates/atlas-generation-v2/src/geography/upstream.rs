//! What a process may read of the products made before it.
use super::Owned;
use crate::{
    geology::{Geology, Product},
    processes::ProcessId,
};
use atlas_catalogue::Closed;
use std::{any::Any, collections::BTreeMap};

/// The upstream products one process may read: exactly those its catalogue item's
/// `reads` declares. Scheduling and re-run lineage follow the same declaration, so a
/// read of anything else is an error rather than an input that silently goes stale.
pub struct Upstream<'a> {
    owner: ProcessId,
    products: BTreeMap<ProcessId, &'a dyn Any>,
}
impl<'a> Upstream<'a> {
    /// The declared reads of `owner`, none of them supplied yet.
    pub fn of(owner: ProcessId) -> Self {
        Self {
            owner,
            products: BTreeMap::new(),
        }
    }
    /// The declared reads of `owner` found among a checkpoint's products.
    pub(crate) fn resolve(owner: ProcessId, g: &'a Geology) -> Self {
        let mut up = Self::of(owner);
        for &id in owner.item().reads {
            if let Some(Product::Geography(outcome)) = g.revision(id).map(|r| &r.value) {
                up.products.insert(id, outcome.product());
            }
        }
        up
    }
    /// Supply a product directly, as a test does.
    ///
    /// # Panics
    /// When the owner does not declare the product among its reads.
    #[must_use]
    pub fn with<T: Owned + 'static>(mut self, product: &'a T) -> Self {
        if let Err(e) = self.declares(T::ID) {
            panic!("{e}");
        }
        self.products.insert(T::ID, product);
        self
    }
    /// The process these are the reads of.
    pub fn owner(&self) -> ProcessId {
        self.owner
    }
    /// Whether the owner declares `id` among its reads.
    pub fn reads(&self, id: ProcessId) -> bool {
        self.owner.item().reads.contains(&id)
    }
    /// Whether the owner declares `id` among its reads, as an error when it does not.
    pub fn declares(&self, id: ProcessId) -> Result<(), String> {
        if self.reads(id) {
            Ok(())
        } else {
            Err(format!(
                "{} reads {} without declaring it",
                self.owner.owner(),
                id.owner()
            ))
        }
    }
    /// A declared upstream product that must exist.
    pub fn get<T: Owned + 'static>(&self) -> Result<&'a T, String> {
        self.optional::<T>()?
            .ok_or_else(|| format!("Missing upstream revision for {}", T::ID.owner()))
    }
    /// A declared upstream product that a map may not have made.
    pub fn optional<T: Owned + 'static>(&self) -> Result<Option<&'a T>, String> {
        self.declares(T::ID)?;
        Ok(self
            .products
            .get(&T::ID)
            .and_then(|p| p.downcast_ref::<T>()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        climate::{Ocean, Thermal, Wind},
        magic_foundations::MagicSources,
        processes::PROCESSES,
    };
    use ProcessId as P;

    #[test]
    fn a_process_reads_only_what_it_declares() {
        let up = Upstream::of(Thermal::ID);
        assert!(up.declares(Wind::ID).is_ok());
        let err = Upstream::of(Wind::ID).get::<Ocean>().err().unwrap();
        assert!(err.contains("without declaring"), "{err}");
        let missing = up.get::<Ocean>().err().unwrap();
        assert!(missing.contains("Missing upstream"), "{missing}");
    }
    #[test]
    fn every_declared_read_is_made_earlier_in_the_run() {
        for spec in PROCESSES.iter() {
            for read in spec.reads {
                assert!(
                    *read < spec.entry.key,
                    "{:?} reads {read:?}, which no earlier process makes",
                    spec.entry.key
                );
            }
        }
    }
    #[test]
    #[should_panic(expected = "without declaring")]
    fn supplying_an_undeclared_product_is_refused() {
        let sources = MagicSources::default();
        let _ = Upstream::of(MagicSources::ID).with(&sources);
    }
    #[test]
    fn every_street_process_declares_all_shared_local_reads() {
        let required = [
            P::NaturalRegions,
            P::Soils,
            P::SurfaceCover,
            P::Resources,
            P::ProductiveLand,
            P::Settlements,
            P::Economy,
            P::Cultures,
            P::RegionalWays,
            P::RegionalPlaces,
            P::RiversLakes,
        ];
        for spec in PROCESSES.iter().filter(|p| p.stage == "Street composition") {
            for dep in required {
                assert!(
                    spec.reads.contains(&dep),
                    "{:?} must declare {dep:?} for StreetInputs ground queries",
                    spec.entry.key
                );
            }
        }
    }
}
