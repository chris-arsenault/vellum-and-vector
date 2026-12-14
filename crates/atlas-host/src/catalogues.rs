//! Every authored catalogue in the engine, listed once, for readers that explore them
//! (ADR 0027). The host is the one place that knows every catalogue: each crate declares
//! its own, and this registry names them all.
use atlas_catalogue::{schema_of, Catalogue, CatalogueItem, Inputs, Weighed};
use atlas_generation_v2::{
    civilization::{
        ancestries::ANCESTRIES,
        catalogues::{
            devotion::{DevotionGround, DEVOTIONS},
            goods::GOODS,
            places::{WorkSite, GREAT_WORKS, PLACE_KINDS},
            ways::{
                BuildingGround, GovernanceGround, RiteGround, BUILDINGS, GOVERNANCES, LIVINGS,
                RITES,
            },
        },
        FORMS, LAND_USES, CROSSING_WORK_FORMS, CrossingWorkSetting, LANDMARK_FORMS,
        LandmarkSetting, SETTLEMENT_FORMS, SettlementSetting,
    },
    climate::CLIMATE_BANDS,
    continents::{
        body_form::{ContinentGround, CONTINENT_PLANS},
        chain_form::{ChainGround, CHAIN_FORMS},
        coast_form::{CoastGround, COAST_FORMS},
        IslandSetting, ISLAND_FORMS,
    },
    crafts::{ConfluenceSetting, LocalMagicGround, CRAFT_MEETING_FORMS, LOCAL_MAGIC_SITES},
    ecology::{
        DepositSetting, FaunaSetting, StandSetting, BESTIARY_SPECIES, CREATURES, DEPOSIT_FORMS,
        FAUNA_FORMS, STAND_FORMS,
    },
    hydrology::{
        cascade_form::{CascadeGround, CASCADE_FORMS},
        GlacierSetting, KarstSetting, LakeSetting, MouthSetting, BRINK_PLANFORMS, CASCADE_TIERS,
        FLOW_SPLITS, GLACIER_FORMS, INCISION_MODES, KARST_FORMS, LAKE_FORMS, RIVER_MOUTH_FORMS,
        TOE_RESPONSES,
    },
    landforms::{
        crater_form::{CraterGround, CRATER_FORMS},
        edifice_form::{EdificeGround, EDIFICE_FORMS},
        mountain_form::{MountainGround, MOUNTAIN_FORMS},
        rim_form::{RimGround, RIM_FORMS},
        CaprockSetting, OrogenSetting, VentSetting, EDIFICES, ESCARPMENT_FORMS, OROGEN_FORMS,
    },
    languages::{VoiceGround, BASE_VOICES},
    processes::PROCESSES,
    prominence::PROMINENCE,
    resolution::{SiteContext, FAMILIES, MEDIA},
    street::{
        HoldingSite, InstitutionSite, SignatureGround, StyleGround, TradeSite, HOLDING_USES,
        PREMISES, SERVICES, STREET_STYLES, STREET_TIERS, TRADES,
    },
    urban::{
        CivicGround, DistrictGround, HotspotGround, OpenCrafts, WorkGround, CIVIC_ORDERS,
        DISTRICT_TRAITS, ECONOMIC_ROLES, HOTSPOTS, SOCIAL_CHARACTERS, URBAN_WORKS,
    },
};
use atlas_map::town::{BUILDING_FUNCTIONS, SIZES, STREET_CLASSES, USES};
use atlas_materials::{COMMODITIES, CRAFTS, CRUSTS, DEPOSITS, ROCKS, SETTINGS, SOIL_KINDS};
use atlas_publication::{
    catalogue::{FEATURE_KINDS, LANDMARKS},
    layers::{LAYERS, VIEW_PRESETS},
    HEX_SIZES, PROFILES,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::marker::PhantomData;

/// The part of the world a catalogue describes, which a reader finds it under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CatalogueGroup {
    /// Rock, crust, soil, what the ground yields, and the crafts of magic.
    Ground,
    /// The processes that make a map and the climate they publish.
    Generation,
    /// Creatures of the bestiary.
    Life,
    /// Peoples, their ways, and the places they raise.
    Peoples,
    /// The order, quarters and works of a city.
    Cities,
    /// Streets, holdings, trades and premises.
    Streets,
    /// Sizes, street classes and building uses of the published town.
    Towns,
    /// The kinds, layers and views a published map is read through, and its names.
    Maps,
}

/// One catalogue as a reader explores it.
#[derive(Clone, Debug, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CatalogueListing {
    pub id: String,
    pub name: String,
    pub about: String,
    pub group: CatalogueGroup,
    /// The name of its key type. A field of another item whose schema refers to the
    /// definition of this name holds ids of this catalogue's items.
    pub key: String,
    /// The JSON schema of its items: each field's type and description, with the types
    /// they hold under `$defs`, each named by its type.
    pub schema: serde_json::Value,
    /// Its items in key order.
    pub items: Vec<ListedItem>,
    /// The inputs it is weighed against, where a process draws from it by weight.
    pub weighed_by: Vec<CatalogueInputs>,
}
/// Inputs a catalogue is weighed against, which a reader sets to see its odds.
#[derive(Clone, Debug, Serialize, ts_rs::TS)]
pub struct CatalogueInputs {
    /// The name of the inputs' type, unique within the catalogue.
    pub id: String,
    /// The JSON schema of the inputs: each field's type and description.
    pub schema: serde_json::Value,
    /// A typical case, where a reader starts.
    pub typical: serde_json::Value,
}
/// What a reader asks the odds of: a weighed catalogue, which of its inputs, and the
/// values they are set to.
#[derive(Clone, Debug, Deserialize, ts_rs::TS)]
pub struct OddsRequest {
    pub catalogue: String,
    pub inputs: String,
    pub values: serde_json::Value,
}
/// One item's weight for the inputs a reader set, and its share of the whole.
#[derive(Clone, Debug, Serialize, ts_rs::TS)]
pub struct ItemOdds {
    pub id: String,
    pub weight: f64,
    /// Its weight over the catalogue's whole weight: how often a draw takes it.
    pub share: f64,
}
/// One item of a listed catalogue.
#[derive(Clone, Debug, Serialize, ts_rs::TS)]
pub struct ListedItem {
    /// The item's id: its key in the one text form references to it use.
    pub id: String,
    /// The item as its schema describes it: its key, name and about, then its own facts.
    pub facts: serde_json::Value,
}

/// A catalogue of any item type, as the registry holds it.
trait Listed: Sync {
    fn listing(&self, group: CatalogueGroup) -> CatalogueListing;
    #[cfg(test)]
    fn check(&self) -> Result<(), String>;
    /// The values its key can take, as its own schema lists them.
    #[cfg(test)]
    fn key_values(&self) -> std::collections::BTreeSet<String>;
}
impl<I: CatalogueItem> Listed for Catalogue<I> {
    fn listing(&self, group: CatalogueGroup) -> CatalogueListing {
        CatalogueListing {
            id: self.id.into(),
            name: self.name.into(),
            about: self.about.into(),
            group,
            key: <I::Key as JsonSchema>::schema_name().into_owned(),
            schema: schema_of::<I>(),
            items: self
                .iter()
                .map(|item| ListedItem {
                    id: item.id(),
                    facts: serde_json::to_value(item).expect("A catalogue item serializes"),
                })
                .collect(),
            weighed_by: weighings()
                .iter()
                .filter(|w| w.catalogue() == self.id)
                .map(|w| w.inputs())
                .collect(),
        }
    }
    #[cfg(test)]
    fn check(&self) -> Result<(), String> {
        Catalogue::check(self)
    }
    #[cfg(test)]
    fn key_values(&self) -> std::collections::BTreeSet<String> {
        tests::constants(&schema_of::<I::Key>())
    }
}

/// Every catalogue with the group a reader finds it under.
fn registry() -> [(CatalogueGroup, &'static dyn Listed); 78] {
    use CatalogueGroup::*;
    [
        (Ground, &ROCKS),
        (Ground, &CRUSTS),
        (Ground, &DEPOSITS),
        (Ground, &SOIL_KINDS),
        (Ground, &SETTINGS),
        (Ground, &COMMODITIES),
        (Ground, &CRAFTS),
        (Ground, &LOCAL_MAGIC_SITES),
        (Ground, &CRAFT_MEETING_FORMS),
        (Ground, &BRINK_PLANFORMS),
        (Ground, &FLOW_SPLITS),
        (Ground, &INCISION_MODES),
        (Ground, &TOE_RESPONSES),
        (Ground, &CASCADE_TIERS),
        (Ground, &GLACIER_FORMS),
        (Ground, &LAKE_FORMS),
        (Ground, &RIVER_MOUTH_FORMS),
        (Ground, &KARST_FORMS),
        (Ground, &EDIFICES),
        (Ground, &OROGEN_FORMS),
        (Ground, &ESCARPMENT_FORMS),
        (Ground, &ISLAND_FORMS),
        (Ground, &DEPOSIT_FORMS),
        (Generation, &FAMILIES),
        (Generation, &MEDIA),
        (Generation, &PROCESSES),
        (Generation, &CLIMATE_BANDS),
        (Generation, &CONTINENT_PLANS),
        (Generation, &COAST_FORMS),
        (Generation, &RIM_FORMS),
        (Generation, &CHAIN_FORMS),
        (Generation, &CASCADE_FORMS),
        (Generation, &EDIFICE_FORMS),
        (Generation, &MOUNTAIN_FORMS),
        (Generation, &CRATER_FORMS),
        (Life, &CREATURES),
        (Life, &BESTIARY_SPECIES),
        (Life, &STAND_FORMS),
        (Life, &FAUNA_FORMS),
        (Peoples, &BASE_VOICES),
        (Peoples, &ANCESTRIES),
        (Peoples, &GOODS),
        (Peoples, &DEVOTIONS),
        (Peoples, &LIVINGS),
        (Peoples, &GOVERNANCES),
        (Peoples, &BUILDINGS),
        (Peoples, &RITES),
        (Peoples, &FORMS),
        (Peoples, &LAND_USES),
        (Peoples, &PLACE_KINDS),
        (Peoples, &GREAT_WORKS),
        (Peoples, &SETTLEMENT_FORMS),
        (Peoples, &CROSSING_WORK_FORMS),
        (Peoples, &LANDMARK_FORMS),
        (Cities, &CIVIC_ORDERS),
        (Cities, &ECONOMIC_ROLES),
        (Cities, &SOCIAL_CHARACTERS),
        (Cities, &DISTRICT_TRAITS),
        (Cities, &URBAN_WORKS),
        (Cities, &HOTSPOTS),
        (Streets, &STREET_TIERS),
        (Streets, &STREET_STYLES),
        (Streets, &HOLDING_USES),
        (Streets, &TRADES),
        (Streets, &PREMISES),
        (Streets, &SERVICES),
        (Towns, &SIZES),
        (Towns, &STREET_CLASSES),
        (Towns, &USES),
        (Towns, &BUILDING_FUNCTIONS),
        (Maps, &PROFILES),
        (Maps, &HEX_SIZES),
        (Maps, &LAYERS),
        (Maps, &VIEW_PRESETS),
        (Maps, &*FEATURE_KINDS),
        (Maps, &PROMINENCE),
        (Maps, &*LANDMARKS),
        (Maps, &*atlas_names::CULTURES),
    ]
}

/// Every catalogue in the engine with its items, for a reader to explore.
pub fn catalogues() -> Vec<CatalogueListing> {
    registry()
        .iter()
        .map(|(group, catalogue)| catalogue.listing(*group))
        .collect()
}

/// A weighed catalogue with one type of input it is weighed against.
trait Weighing: Sync {
    fn catalogue(&self) -> &'static str;
    fn inputs(&self) -> CatalogueInputs;
    fn odds(&self, values: serde_json::Value) -> Result<Vec<ItemOdds>, String>;
}
struct WeighedBy<I: 'static, In>(&'static Catalogue<I>, PhantomData<fn() -> In>);
impl<I: Weighed<In>, In: Inputs> Weighing for WeighedBy<I, In> {
    fn catalogue(&self) -> &'static str {
        self.0.id
    }
    fn inputs(&self) -> CatalogueInputs {
        CatalogueInputs {
            id: In::schema_name().into_owned(),
            schema: schema_of::<In>(),
            typical: serde_json::to_value(In::typical()).expect("Inputs serialize"),
        }
    }
    fn odds(&self, values: serde_json::Value) -> Result<Vec<ItemOdds>, String> {
        let inputs: In = serde_json::from_value(values).map_err(|e| e.to_string())?;
        let weights: Vec<_> = self
            .0
            .iter()
            .map(|item| {
                let w = item.weight(&inputs);
                (item, if w.is_finite() { w.max(0.) } else { 0. })
            })
            .collect();
        let total: f64 = weights.iter().map(|(_, w)| w).sum();
        Ok(weights
            .into_iter()
            .map(|(item, weight)| ItemOdds {
                id: item.id(),
                weight,
                share: if total > 0. { weight / total } else { 0. },
            })
            .collect())
    }
}
fn weighed<I: Weighed<In>, In: Inputs + 'static>(
    catalogue: &'static Catalogue<I>,
) -> Box<dyn Weighing> {
    Box::new(WeighedBy::<I, In>(catalogue, PhantomData))
}

/// Every weighed catalogue with each input it is weighed against.
fn weighings() -> Vec<Box<dyn Weighing>> {
    vec![
        weighed::<_, VoiceGround>(&BASE_VOICES),
        weighed::<_, ContinentGround>(&CONTINENT_PLANS),
        weighed::<_, CoastGround>(&COAST_FORMS),
        weighed::<_, RimGround>(&RIM_FORMS),
        weighed::<_, ChainGround>(&CHAIN_FORMS),
        weighed::<_, CascadeGround>(&CASCADE_FORMS),
        weighed::<_, EdificeGround>(&EDIFICE_FORMS),
        weighed::<_, MountainGround>(&MOUNTAIN_FORMS),
        weighed::<_, CraterGround>(&CRATER_FORMS),
        weighed::<_, DevotionGround>(&DEVOTIONS),
        weighed::<_, GovernanceGround>(&GOVERNANCES),
        weighed::<_, BuildingGround>(&BUILDINGS),
        weighed::<_, RiteGround>(&RITES),
        weighed::<_, WorkSite>(&GREAT_WORKS),
        weighed::<_, OpenCrafts>(&CRAFTS),
        weighed::<_, LocalMagicGround>(&LOCAL_MAGIC_SITES),
        weighed::<_, ConfluenceSetting>(&CRAFT_MEETING_FORMS),
        weighed::<_, SiteContext>(&BRINK_PLANFORMS),
        weighed::<_, SiteContext>(&FLOW_SPLITS),
        weighed::<_, SiteContext>(&INCISION_MODES),
        weighed::<_, SiteContext>(&TOE_RESPONSES),
        weighed::<_, SiteContext>(&CASCADE_TIERS),
        weighed::<_, GlacierSetting>(&GLACIER_FORMS),
        weighed::<_, LakeSetting>(&LAKE_FORMS),
        weighed::<_, MouthSetting>(&RIVER_MOUTH_FORMS),
        weighed::<_, KarstSetting>(&KARST_FORMS),
        weighed::<_, VentSetting>(&EDIFICES),
        weighed::<_, OrogenSetting>(&OROGEN_FORMS),
        weighed::<_, CaprockSetting>(&ESCARPMENT_FORMS),
        weighed::<_, IslandSetting>(&ISLAND_FORMS),
        weighed::<_, DepositSetting>(&DEPOSIT_FORMS),
        weighed::<_, StandSetting>(&STAND_FORMS),
        weighed::<_, FaunaSetting>(&FAUNA_FORMS),
        weighed::<_, SettlementSetting>(&SETTLEMENT_FORMS),
        weighed::<_, CrossingWorkSetting>(&CROSSING_WORK_FORMS),
        weighed::<_, LandmarkSetting>(&LANDMARK_FORMS),
        weighed::<_, CivicGround>(&CIVIC_ORDERS),
        weighed::<_, DistrictGround>(&ECONOMIC_ROLES),
        weighed::<_, DistrictGround>(&SOCIAL_CHARACTERS),
        weighed::<_, WorkGround>(&URBAN_WORKS),
        weighed::<_, HotspotGround>(&HOTSPOTS),
        weighed::<_, StyleGround>(&STREET_STYLES),
        weighed::<_, HoldingSite<'static>>(&HOLDING_USES),
        weighed::<_, SignatureGround>(&TRADES),
        weighed::<_, TradeSite<'static>>(&TRADES),
        weighed::<_, InstitutionSite<'static>>(&PREMISES),
    ]
}

/// What a reader asks of the catalogues, through either host.
#[derive(Deserialize)]
#[serde(tag = "method", content = "request", rename_all = "camelCase")]
pub enum CatalogueCall {
    List,
    Odds(OddsRequest),
}
impl CatalogueCall {
    pub fn answer(self) -> Result<serde_json::Value, String> {
        let value = match self {
            Self::List => serde_json::to_value(catalogues()),
            Self::Odds(request) => serde_json::to_value(odds(request)?),
        };
        value.map_err(|e| e.to_string())
    }
}

/// Each item's weight and share for the inputs a reader set.
pub fn odds(request: OddsRequest) -> Result<Vec<ItemOdds>, String> {
    weighings()
        .iter()
        .find(|w| w.catalogue() == request.catalogue && w.inputs().id == request.inputs)
        .ok_or_else(|| format!("{} is not weighed by {}", request.catalogue, request.inputs))?
        .odds(request.values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::collections::{BTreeMap, BTreeSet};

    /// Every catalogue keeps the contract, no two share an id, and no two are keyed by
    /// the same type, so a field typed with a key refers to exactly one catalogue.
    #[test]
    fn every_catalogue_keeps_the_contract_once() {
        for (_, catalogue) in registry() {
            assert_eq!(catalogue.check(), Ok(()));
        }
        for site in LOCAL_MAGIC_SITES.items {
            let id = site.id();
            assert!(
                FEATURE_KINDS
                    .items
                    .iter()
                    .any(|f| atlas_catalogue::id_of(&f.key().0) == "magic" && f.key().1 == id),
                "LOCAL_MAGIC_SITES item {id} must be registered in FEATURE_KINDS under magic"
            );
        }
        let listings = catalogues();
        let ids: BTreeSet<_> = listings.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids.len(), listings.len(), "catalogue ids repeat");
        let keys: BTreeSet<_> = listings.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys.len(), listings.len(), "key types repeat: {keys:?}");
    }
    /// Each item lists its id beside its facts, which hold its key and name; ids are
    /// unique within the catalogue.
    #[test]
    fn every_item_lists_its_id_key_and_name() {
        for listing in catalogues() {
            assert!(!listing.items.is_empty(), "{} has no items", listing.id);
            let ids: BTreeSet<_> = listing.items.iter().map(|i| i.id.as_str()).collect();
            assert_eq!(
                ids.len(),
                listing.items.len(),
                "{} repeats an id",
                listing.id
            );
            for item in &listing.items {
                let key = item.facts.get("key").filter(|k| !k.is_null());
                let name = item.facts.get("name").and_then(Value::as_str);
                assert!(
                    key.is_some() && name.is_some_and(|s| !s.is_empty()) && !item.id.is_empty(),
                    "{}: {:?}",
                    listing.id,
                    item.facts
                );
            }
        }
    }
    /// A definition in an item's schema named like a catalogue's key is that key, so a
    /// reader that follows it reaches the right catalogue: two types that share a name
    /// would send a reader to the wrong one.
    #[test]
    fn a_reference_by_key_name_reaches_its_own_catalogue() {
        let registry = registry();
        let listings = catalogues();
        let by_key: BTreeMap<&str, usize> = listings
            .iter()
            .enumerate()
            .map(|(at, c)| (c.key.as_str(), at))
            .collect();
        for listing in &listings {
            let Some(Value::Object(defs)) = listing.schema.get("$defs") else {
                continue;
            };
            for (name, def) in defs {
                if let Some(&at) = by_key.get(name.as_str()) {
                    assert_eq!(
                        constants(def),
                        registry[at].1.key_values(),
                        "{}: its {name} is not the key of {}",
                        listing.id,
                        listings[at].id
                    );
                }
            }
        }
    }
    /// A reader can set every weighed catalogue's inputs by name: they hold no number by
    /// position, and their typical case reads back and draws something.
    #[test]
    fn every_weighing_takes_named_inputs_and_gives_odds() {
        let listings = catalogues();
        for weighing in weighings() {
            let inputs = weighing.inputs();
            let id = format!("{} by {}", weighing.catalogue(), inputs.id);
            assert!(
                listings.iter().any(|c| c.id == weighing.catalogue()),
                "{id}: not listed"
            );
            let positional = atlas_catalogue::positional_numbers(&inputs.schema);
            assert!(positional.is_empty(), "{id}: positional {positional:?}");
            let odds = odds(OddsRequest {
                catalogue: weighing.catalogue().into(),
                inputs: inputs.id.clone(),
                values: inputs.typical,
            })
            .unwrap_or_else(|e| panic!("{id}: {e}"));
            let total: f64 = odds.iter().map(|o| o.share).sum();
            assert!((total - 1.).abs() < 1e-9, "{id}: shares sum to {total}");
        }
    }
    /// The fixed values a schema allows, wherever it lists them.
    pub(super) fn constants(schema: &Value) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        collect(schema, &mut out);
        out
    }
    fn collect(schema: &Value, out: &mut BTreeSet<String>) {
        match schema {
            Value::Object(map) => {
                for (field, value) in map {
                    match (field.as_str(), value) {
                        ("const", v) => {
                            out.insert(v.to_string());
                        }
                        ("enum", Value::Array(values)) => {
                            out.extend(values.iter().map(Value::to_string));
                        }
                        ("$defs" | "description" | "title", _) => {}
                        _ => collect(value, out),
                    }
                }
            }
            Value::Array(values) => values.iter().for_each(|v| collect(v, out)),
            _ => {}
        }
    }
}
