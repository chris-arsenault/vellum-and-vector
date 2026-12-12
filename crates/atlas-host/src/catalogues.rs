//! Every authored catalogue in the engine, listed once, for readers that explore them
//! (ADR 0027). The host is the one place that knows every catalogue: each crate declares
//! its own, and this registry names them all.
use atlas_catalogue::{Catalogue, CatalogueItem};
use atlas_generation_v2::{
    civilization::{
        ancestries::ANCESTRIES,
        catalogues::{
            devotion::DEVOTIONS,
            goods::GOODS,
            places::{GREAT_WORKS, PLACE_KINDS},
            ways::{BUILDINGS, GOVERNANCES, LIVINGS, RITES},
        },
        FORMS, LAND_USES,
    },
    climate::CLIMATE_BANDS,
    ecology::{BESTIARY_SPECIES, CREATURES},
    languages::BASE_VOICES,
    processes::PROCESSES,
    prominence::PROMINENCE,
    street::{HOLDING_USES, PREMISES, SERVICES, STREET_STYLES, STREET_TIERS, TRADES},
    urban::{
        CIVIC_ORDERS, DISTRICT_TRAITS, ECONOMIC_ROLES, HOTSPOTS, SOCIAL_CHARACTERS, URBAN_WORKS,
    },
};
use atlas_map::town::{BUILDING_FUNCTIONS, SIZES, STREET_CLASSES, USES};
use atlas_materials::{COMMODITIES, CRAFTS, CRUSTS, DEPOSITS, ROCKS, SETTINGS, SOIL_KINDS};
use atlas_publication::{
    catalogue::{FEATURE_KINDS, LANDMARKS},
    layers::{LAYERS, VIEW_PRESETS},
    HEX_SIZES, PROFILES,
};
use serde::Serialize;

/// One catalogue as a reader explores it.
#[derive(Clone, Debug, Serialize, ts_rs::TS)]
pub struct CatalogueListing {
    pub id: String,
    pub name: String,
    pub about: String,
    /// The type of key its items are named by. A field of another catalogue's items
    /// declared with this type holds ids of this catalogue's items.
    pub key: String,
    /// Its items in key order: each item's key (its id), name and about, then its own
    /// facts.
    pub items: Vec<serde_json::Value>,
}

/// A catalogue of any item type, as the registry holds it.
trait Listed: Sync {
    fn listing(&self) -> CatalogueListing;
    #[cfg(test)]
    fn check(&self) -> Result<(), String>;
}
impl<I: CatalogueItem> Listed for Catalogue<I> {
    fn listing(&self) -> CatalogueListing {
        CatalogueListing {
            id: self.id.into(),
            name: self.name.into(),
            about: self.about.into(),
            key: key_type(std::any::type_name::<I::Key>()),
            items: self
                .iter()
                .map(|item| serde_json::to_value(item).expect("A catalogue item serializes"))
                .collect(),
        }
    }
    #[cfg(test)]
    fn check(&self) -> Result<(), String> {
        Catalogue::check(self)
    }
}
/// A key type's name without the modules it is declared in.
fn key_type(path: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    for c in path.chars() {
        if c.is_alphanumeric() || c == '_' || c == ':' {
            word.push(c);
        } else {
            out.push_str(word.rsplit("::").next().unwrap_or_default());
            word.clear();
            out.push(c);
        }
    }
    out.push_str(word.rsplit("::").next().unwrap_or_default());
    out
}

/// Every catalogue, grouped by the crate that declares it.
fn registry() -> [&'static dyn Listed; 47] {
    [
        &ROCKS,
        &CRUSTS,
        &DEPOSITS,
        &SOIL_KINDS,
        &SETTINGS,
        &COMMODITIES,
        &CRAFTS,
        &PROCESSES,
        &PROMINENCE,
        &CLIMATE_BANDS,
        &CREATURES,
        &BESTIARY_SPECIES,
        &BASE_VOICES,
        &ANCESTRIES,
        &GOODS,
        &DEVOTIONS,
        &LIVINGS,
        &GOVERNANCES,
        &BUILDINGS,
        &RITES,
        &FORMS,
        &LAND_USES,
        &PLACE_KINDS,
        &GREAT_WORKS,
        &CIVIC_ORDERS,
        &ECONOMIC_ROLES,
        &SOCIAL_CHARACTERS,
        &DISTRICT_TRAITS,
        &URBAN_WORKS,
        &HOTSPOTS,
        &STREET_TIERS,
        &STREET_STYLES,
        &HOLDING_USES,
        &TRADES,
        &PREMISES,
        &SERVICES,
        &SIZES,
        &STREET_CLASSES,
        &USES,
        &BUILDING_FUNCTIONS,
        &PROFILES,
        &HEX_SIZES,
        &LAYERS,
        &VIEW_PRESETS,
        &*FEATURE_KINDS,
        &*LANDMARKS,
        &*atlas_names::CULTURES,
    ]
}

/// Every catalogue in the engine with its items, for a reader to explore.
pub fn catalogues() -> Vec<CatalogueListing> {
    registry().iter().map(|c| c.listing()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Every catalogue keeps the contract, no two share an id, and no two are keyed by
    /// the same type, so a field typed with a key refers to exactly one catalogue.
    #[test]
    fn every_catalogue_keeps_the_contract_once() {
        let registry = registry();
        for catalogue in registry {
            assert_eq!(catalogue.check(), Ok(()));
        }
        let listings = catalogues();
        let ids: BTreeSet<_> = listings.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids.len(), listings.len(), "catalogue ids repeat");
        let keys: BTreeSet<_> = listings.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys.len(), listings.len(), "key types repeat: {keys:?}");
    }
    /// Each item serializes with its entry flattened beside its own facts: a key and a
    /// name.
    #[test]
    fn every_item_lists_its_key_and_name() {
        for listing in catalogues() {
            assert!(!listing.items.is_empty(), "{} has no items", listing.id);
            for item in &listing.items {
                let key = item.get("key").filter(|k| !k.is_null());
                let name = item.get("name").and_then(|v| v.as_str());
                assert!(
                    key.is_some() && name.is_some_and(|s| !s.is_empty()),
                    "{}: {item}",
                    listing.id
                );
            }
        }
    }
    #[test]
    fn key_types_drop_their_modules() {
        assert_eq!(key_type("atlas_materials::rock::Rock"), "Rock");
        assert_eq!(
            key_type("(atlas_publication::layers::LayerId, &str)"),
            "(LayerId, &str)"
        );
    }
}
