//! Exhaustive curated persistent container dispatch for every V2 product ([ADR 0026]).
//!
//! Every `Product` and every `Outcome` variant persists through one of the four curated
//! containers (`SpatialSet`, `SpatialGraph`, `TiledField`, `KeyedTable`/`Document`). There is
//! no opaque catch-all serializer; adding a new `Outcome` requires choosing a container here.
pub mod civilization_urban;
pub mod geology_climate;
pub mod hydrology_ecology_magic;

use super::{
    ledger::{StoredProduct, TerrainContext},
    ByteStore, ContainerKind,
};
use crate::{
    civilization::{Economy, WorldChronicle},
    crafts::{
        AuroraCraft, BarrowCraft, FireCraft, GreenwoodCraft, HallowedCraft, PressureCraft,
        SaltCraft, VeilCraft,
    },
    geography::Outcome,
    geology::{Product, FORMS, HEIGHT, LAND, ROCK},
    notables::Notables,
    past::WorldPast,
    stage::Revision,
    urban::CityProgram,
};
use atlas_map::Bounds;
use std::sync::Arc;

/// Container kind chosen by each V2 product (exhaustive across all 43 products).
pub fn container_kind(product: &Product) -> ContainerKind {
    match product {
        Product::Land(_) | Product::Rock(_) | Product::Forms(_) => ContainerKind::SpatialSet,
        Product::Height(_) => ContainerKind::Document,
        Product::Geography(outcome) => outcome_container_kind(outcome),
    }
}

pub fn outcome_container_kind(outcome: &Outcome) -> ContainerKind {
    match outcome {
        Outcome::Wind(_) | Outcome::Temperature(_) | Outcome::Moisture(_) => {
            ContainerKind::TiledField
        }
        Outcome::Currents(_) | Outcome::Drainage(_) | Outcome::Ways(_) | Outcome::Streets(_) => {
            ContainerKind::SpatialGraph
        }
        Outcome::Sources(_)
        | Outcome::Ice(_)
        | Outcome::Fire(_)
        | Outcome::Aurora(_)
        | Outcome::Pressure(_)
        | Outcome::Salt(_)
        | Outcome::Greenwood(_)
        | Outcome::Veil(_)
        | Outcome::Barrows(_)
        | Outcome::Hallowed(_)
        | Outcome::Regions(_)
        | Outcome::Biomes(_)
        | Outcome::Cover(_)
        | Outcome::Fauna(_)
        | Outcome::Resources(_)
        | Outcome::Families(_)
        | Outcome::Cultures(_)
        | Outcome::Settlements(_)
        | Outcome::WorkingLand(_)
        | Outcome::Realms(_)
        | Outcome::Places(_)
        | Outcome::CityLayout(_)
        | Outcome::Holdings(_)
        | Outcome::Premises(_)
        | Outcome::Services(_) => ContainerKind::SpatialSet,
        Outcome::Soils(_) | Outcome::Biota(_) => ContainerKind::KeyedTable,
        Outcome::Past(_)
        | Outcome::Chronicle(_)
        | Outcome::Economy(_)
        | Outcome::Notables(_)
        | Outcome::CityProgram(_) => ContainerKind::Document,
    }
}

pub fn write_product(
    store: &dyn ByteStore,
    key: &str,
    product: &Product,
) -> Result<ContainerKind, String> {
    match product {
        Product::Land(c) => geology_climate::write_continents(store, key, c),
        Product::Rock(s) => geology_climate::write_structure(store, key, s),
        Product::Forms(l) => geology_climate::write_landforms(store, key, l),
        Product::Height(t) => geology_climate::write_terrain(store, key, t),
        Product::Geography(outcome) => write_outcome(store, key, outcome),
    }
}

fn write_outcome(
    store: &dyn ByteStore,
    key: &str,
    outcome: &Outcome,
) -> Result<ContainerKind, String> {
    use civilization_urban as cu;
    use hydrology_ecology_magic as hem;
    match outcome {
        Outcome::Wind(w) => geology_climate::write_wind(store, key, w),
        Outcome::Temperature(t) => geology_climate::write_thermal(store, key, t),
        Outcome::Moisture(m) => geology_climate::write_moisture(store, key, m),
        Outcome::Currents(o) => geology_climate::write_ocean(store, key, o),
        Outcome::Sources(m) => hem::write_magic_sources(store, key, m),
        Outcome::Ice(i) => hem::write_ice(store, key, i),
        Outcome::Drainage(w) => hem::write_water(store, key, w),
        Outcome::Fire(FireCraft(c))
        | Outcome::Aurora(AuroraCraft(c))
        | Outcome::Pressure(PressureCraft(c))
        | Outcome::Salt(SaltCraft(c))
        | Outcome::Greenwood(GreenwoodCraft(c))
        | Outcome::Veil(VeilCraft(c))
        | Outcome::Barrows(BarrowCraft(c))
        | Outcome::Hallowed(HallowedCraft(c)) => hem::write_craft(store, key, c),
        Outcome::Regions(r) => hem::write_regions(store, key, r),
        Outcome::Soils(s) => hem::write_soils(store, key, s),
        Outcome::Biomes(b) => hem::write_biomes(store, key, b),
        Outcome::Biota(b) => hem::write_biota(store, key, b),
        Outcome::Cover(c) => hem::write_cover(store, key, c),
        Outcome::Fauna(w) => hem::write_wildlife(store, key, w),
        Outcome::Resources(r) => hem::write_resources(store, key, r),
        Outcome::Families(l) => cu::write_languages(store, key, l),
        Outcome::Cultures(c) => cu::write_cultures(store, key, c),
        Outcome::Settlements(s) => cu::write_settlements(store, key, s),
        Outcome::WorkingLand(w) => cu::write_working_land(store, key, w),
        Outcome::Realms(r) => cu::write_realms(store, key, r),
        Outcome::Ways(w) => cu::write_ways(store, key, w),
        Outcome::Places(p) => cu::write_places(store, key, p),
        Outcome::CityLayout(c) => cu::write_city_layout(store, key, c),
        Outcome::Streets(a) => cu::write_streets(store, key, a),
        Outcome::Holdings(h) => cu::write_holdings(store, key, h),
        Outcome::Premises(p) => cu::write_premises(store, key, p),
        Outcome::Services(s) => cu::write_services(store, key, s),
        Outcome::Past(p) => cu::write_past(store, key, p),
        Outcome::Chronicle(c) => cu::write_chronicle(store, key, c),
        Outcome::Economy(e) => cu::write_economy(store, key, e),
        Outcome::Notables(n) => cu::write_notables(store, key, n),
        Outcome::CityProgram(p) => cu::write_city_program(store, key, p),
    }
}

pub fn load_product(
    store: Arc<dyn ByteStore>,
    stored: &StoredProduct,
    slice: Option<Bounds>,
    reattach: Option<TerrainContext>,
) -> Result<Revision<Product>, String> {
    let key = stored.pack.key.clone();
    let value = match stored.origin.owner.as_str() {
        LAND => Product::Land(Arc::new(geology_climate::load_continents(
            store, key, slice,
        )?)),
        ROCK => Product::Rock(Arc::new(geology_climate::load_structure(
            store, key, slice,
        )?)),
        FORMS => Product::Forms(Arc::new(geology_climate::load_landforms(
            store, key, slice,
        )?)),
        HEIGHT => {
            let ctx = reattach.ok_or("Missing geology context for Terrain")?;
            Product::Height(Arc::new(geology_climate::load_terrain(store, key, ctx)?))
        }
        owner => Product::Geography(Arc::new(load_outcome(owner, store, key, slice)?)),
    };
    Ok(Revision {
        id: stored.id,
        origin: stored.origin.clone(),
        value,
    })
}

fn load_outcome(
    owner: &str,
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Outcome, String> {
    use civilization_urban as cu;
    use hydrology_ecology_magic as hem;
    match owner {
        "wind" => Ok(Outcome::Wind(geology_climate::load_wind(
            store, key, slice,
        )?)),
        "temperature" => Ok(Outcome::Temperature(geology_climate::load_thermal(
            store, key, slice,
        )?)),
        "moisture" => Ok(Outcome::Moisture(geology_climate::load_moisture(
            store, key, slice,
        )?)),
        "ocean-circulation" => Ok(Outcome::Currents(geology_climate::load_ocean(
            store, key, slice,
        )?)),
        "magic-sources" => Ok(Outcome::Sources(hem::load_magic_sources(
            store, key, slice,
        )?)),
        "ice" => Ok(Outcome::Ice(hem::load_ice(store, key, slice)?)),
        "rivers-lakes" => Ok(Outcome::Drainage(hem::load_water(store, key, slice)?)),
        "magic-fire" => Ok(Outcome::Fire(FireCraft(hem::load_craft(
            store, key, slice,
        )?))),
        "magic-aurora" => Ok(Outcome::Aurora(AuroraCraft(hem::load_craft(
            store, key, slice,
        )?))),
        "magic-pressure" => Ok(Outcome::Pressure(PressureCraft(hem::load_craft(
            store, key, slice,
        )?))),
        "magic-salt" => Ok(Outcome::Salt(SaltCraft(hem::load_craft(
            store, key, slice,
        )?))),
        "magic-greenwood" => Ok(Outcome::Greenwood(GreenwoodCraft(hem::load_craft(
            store, key, slice,
        )?))),
        "magic-veil" => Ok(Outcome::Veil(VeilCraft(hem::load_craft(
            store, key, slice,
        )?))),
        "magic-barrows" => Ok(Outcome::Barrows(BarrowCraft(hem::load_craft(
            store, key, slice,
        )?))),
        "magic-hallowed" => Ok(Outcome::Hallowed(HallowedCraft(hem::load_craft(
            store, key, slice,
        )?))),
        "natural-regions" => Ok(Outcome::Regions(hem::load_regions(store, key, slice)?)),
        "soils" => Ok(Outcome::Soils(hem::load_soils(store, key)?)),
        "biomes" => Ok(Outcome::Biomes(hem::load_biomes(store, key, slice)?)),
        "biogeography" => Ok(Outcome::Biota(hem::load_biota(store, key)?)),
        "surface-cover" => Ok(Outcome::Cover(hem::load_cover(store, key, slice)?)),
        "fauna" => Ok(Outcome::Fauna(hem::load_wildlife(store, key, slice)?)),
        "resources" => Ok(Outcome::Resources(hem::load_resources(store, key, slice)?)),
        "language-families" => Ok(Outcome::Families(cu::load_languages(store, key, slice)?)),
        "cultures" => Ok(Outcome::Cultures(cu::load_cultures(store, key, slice)?)),
        "settlements" => Ok(Outcome::Settlements(cu::load_settlements(
            store, key, slice,
        )?)),
        "productive-land" => Ok(Outcome::WorkingLand(cu::load_working_land(
            store, key, slice,
        )?)),
        "realms" => Ok(Outcome::Realms(cu::load_realms(store, key, slice)?)),
        "regional-ways" => Ok(Outcome::Ways(cu::load_ways(store, key, slice)?)),
        "regional-places" => Ok(Outcome::Places(cu::load_places(store, key, slice)?)),
        "city-layout" => Ok(Outcome::CityLayout(cu::load_city_layout(
            store, key, slice,
        )?)),
        "street-layout" => Ok(Outcome::Streets(cu::load_streets(store, key, slice)?)),
        "local-holdings" => Ok(Outcome::Holdings(cu::load_holdings(store, key, slice)?)),
        "premises" => Ok(Outcome::Premises(cu::load_premises(store, key, slice)?)),
        "local-works" => Ok(Outcome::Services(cu::load_services(store, key, slice)?)),
        "world-past" => Ok(Outcome::Past(cu::load_document::<WorldPast>(store, key)?)),
        "world-chronicle" => Ok(Outcome::Chronicle(cu::load_document::<WorldChronicle>(
            store, key,
        )?)),
        "economy" => Ok(Outcome::Economy(cu::load_document::<Economy>(store, key)?)),
        "notables" => Ok(Outcome::Notables(cu::load_document::<Notables>(
            store, key,
        )?)),
        "city-program" => Ok(Outcome::CityProgram(cu::load_document::<CityProgram>(
            store, key,
        )?)),
        unknown => Err(format!("Unknown generation product owner {unknown}")),
    }
}
