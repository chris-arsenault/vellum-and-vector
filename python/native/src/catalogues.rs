//! A catalogue and its typed inputs cross the Python boundary together.
//! One registration drives both discovery and weight evaluation.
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
        CrossingWorkSetting, LandmarkSetting, SettlementSetting, CROSSING_WORK_FORMS, FORMS,
        LANDMARK_FORMS, LAND_USES, SETTLEMENT_FORMS,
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
use pyo3::{exceptions::PyValueError, prelude::*};
use schemars::JsonSchema;
use serde_json::{json, Value};

type Weights = Vec<(String, f64, f64)>;

struct Binding {
    id: &'static str,
    describe: fn() -> Result<Value, String>,
    weigh: fn(&str, &str) -> Result<Weights, String>,
}

fn describe<I: CatalogueItem>(
    table: &Catalogue<I>,
    group: &str,
    inputs: Vec<Value>,
) -> Result<Value, String> {
    table.check()?;
    Ok(json!({
        "id": table.id, "name": table.name, "about": table.about, "group": group,
        "key": I::Key::schema_name(), "keySchema": schema_of::<I::Key>(),
        "schema": schema_of::<I>(), "weighedBy": inputs,
        "items": table.iter().map(|item| json!({"id": item.id(), "facts": item})).collect::<Vec<_>>(),
    }))
}

fn inputs<T: Inputs>() -> Result<Value, String> {
    let schema = schema_of::<T>();
    let positional = atlas_catalogue::positional_numbers(&schema);
    if !positional.is_empty() {
        return Err(format!(
            "{} has positional inputs {positional:?}",
            T::schema_name()
        ));
    }
    Ok(json!({"id": T::schema_name(), "schema": schema, "typical": T::typical()}))
}

fn weigh<T: Inputs, I: Weighed<T>>(table: &Catalogue<I>, values: &str) -> Result<Weights, String> {
    let inputs: T = serde_json::from_str(values).map_err(|e| e.to_string())?;
    Ok(table
        .distribution(&inputs)
        .map(|(item, weight, share)| (item.id(), weight, share))
        .collect())
}

macro_rules! bind {
    ($group:literal, $table:path $(, $input:ty)*) => {
        Binding {
            id: $table.id,
            describe: || describe(&$table, $group, vec![$(inputs::<$input>()?),*]),
            weigh: |name, _values| {
                $(if name == <$input>::schema_name() {
                    return weigh::<$input, _>(&$table, _values);
                })*
                Err(format!("{} is not weighed by {name}", $table.id))
            },
        }
    };
}

fn registry() -> impl Iterator<Item = Binding> {
    [
        bind!("ground", ROCKS),
        bind!("ground", CRUSTS),
        bind!("ground", DEPOSITS),
        bind!("ground", SOIL_KINDS),
        bind!("ground", SETTINGS),
        bind!("ground", COMMODITIES),
        bind!("ground", CRAFTS, OpenCrafts),
        bind!("ground", LOCAL_MAGIC_SITES, LocalMagicGround),
        bind!("ground", CRAFT_MEETING_FORMS, ConfluenceSetting),
        bind!("ground", BRINK_PLANFORMS, SiteContext),
        bind!("ground", FLOW_SPLITS, SiteContext),
        bind!("ground", INCISION_MODES, SiteContext),
        bind!("ground", TOE_RESPONSES, SiteContext),
        bind!("ground", CASCADE_TIERS, SiteContext),
        bind!("ground", GLACIER_FORMS, GlacierSetting),
        bind!("ground", LAKE_FORMS, LakeSetting),
        bind!("ground", RIVER_MOUTH_FORMS, MouthSetting),
        bind!("ground", KARST_FORMS, KarstSetting),
        bind!("ground", EDIFICES, VentSetting),
        bind!("ground", OROGEN_FORMS, OrogenSetting),
        bind!("ground", ESCARPMENT_FORMS, CaprockSetting),
        bind!("ground", ISLAND_FORMS, IslandSetting),
        bind!("ground", DEPOSIT_FORMS, DepositSetting),
        bind!("generation", FAMILIES),
        bind!("generation", MEDIA),
        bind!("generation", PROCESSES),
        bind!("generation", CLIMATE_BANDS),
        bind!("generation", CONTINENT_PLANS, ContinentGround),
        bind!("generation", COAST_FORMS, CoastGround),
        bind!("generation", RIM_FORMS, RimGround),
        bind!("generation", CHAIN_FORMS, ChainGround),
        bind!("generation", CASCADE_FORMS, CascadeGround),
        bind!("generation", EDIFICE_FORMS, EdificeGround),
        bind!("generation", MOUNTAIN_FORMS, MountainGround),
        bind!("generation", CRATER_FORMS, CraterGround),
        bind!("life", CREATURES),
        bind!("life", BESTIARY_SPECIES),
        bind!("life", STAND_FORMS, StandSetting),
        bind!("life", FAUNA_FORMS, FaunaSetting),
        bind!("peoples", BASE_VOICES, VoiceGround),
        bind!("peoples", ANCESTRIES),
        bind!("peoples", GOODS),
        bind!("peoples", DEVOTIONS, DevotionGround),
        bind!("peoples", LIVINGS),
        bind!("peoples", GOVERNANCES, GovernanceGround),
        bind!("peoples", BUILDINGS, BuildingGround),
        bind!("peoples", RITES, RiteGround),
        bind!("peoples", FORMS),
        bind!("peoples", LAND_USES),
        bind!("peoples", PLACE_KINDS),
        bind!("peoples", GREAT_WORKS, WorkSite),
        bind!("peoples", SETTLEMENT_FORMS, SettlementSetting),
        bind!("peoples", CROSSING_WORK_FORMS, CrossingWorkSetting),
        bind!("peoples", LANDMARK_FORMS, LandmarkSetting),
        bind!("cities", CIVIC_ORDERS, CivicGround),
        bind!("cities", ECONOMIC_ROLES, DistrictGround),
        bind!("cities", SOCIAL_CHARACTERS, DistrictGround),
        bind!("cities", DISTRICT_TRAITS),
        bind!("cities", URBAN_WORKS, WorkGround),
        bind!("cities", HOTSPOTS, HotspotGround),
        bind!("streets", STREET_TIERS),
        bind!("streets", STREET_STYLES, StyleGround),
        bind!("streets", HOLDING_USES, HoldingSite<'static>),
        bind!("streets", TRADES, SignatureGround, TradeSite<'static>),
        bind!("streets", PREMISES, InstitutionSite<'static>),
        bind!("streets", SERVICES),
        bind!("towns", SIZES),
        bind!("towns", STREET_CLASSES),
        bind!("towns", USES),
        bind!("towns", BUILDING_FUNCTIONS),
        bind!("maps", PROFILES),
        bind!("maps", HEX_SIZES),
        bind!("maps", LAYERS),
        bind!("maps", VIEW_PRESETS),
        bind!("maps", FEATURE_KINDS),
        bind!("maps", PROMINENCE),
        bind!("maps", LANDMARKS),
        bind!("maps", atlas_names::CULTURES),
    ]
    .into_iter()
}

#[pyfunction]
pub fn catalogue_items(py: Python<'_>) -> PyResult<String> {
    py.detach(|| {
        let rows = registry()
            .map(|entry| (entry.describe)())
            .collect::<Result<Vec<_>, _>>()
            .map_err(PyValueError::new_err)?;
        serde_json::to_string(&rows).map_err(|e| PyValueError::new_err(e.to_string()))
    })
}

#[pyfunction]
pub fn catalogue_weights(
    py: Python<'_>,
    catalogue: &str,
    inputs: &str,
    values: &str,
) -> PyResult<Weights> {
    py.detach(|| {
        let entry = registry()
            .find(|entry| entry.id == catalogue)
            .ok_or_else(|| {
                PyValueError::new_err(format!("{catalogue} is not weighed by {inputs}"))
            })?;
        (entry.weigh)(inputs, values).map_err(PyValueError::new_err)
    })
}
