//! Declarative trade-goods catalogue.
//!
//! Adding a new traded good is one item in [`GOODS`] with its transport horizon, load
//! value, sector, staple flag, and Veil-door safety — replacing scattered `match` arms.
use crate::ecology::ResourceKind;
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use crate::materials::Commodity;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The broad trade a place lives by, as its local maps read it.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Trade {
    Grain,
    Livestock,
    Timber,
    Ore,
    Fish,
    Hunting,
    Peat,
    Water,
    Transport,
    Craft,
    Service,
}

/// Economic class of a traded good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum GoodCategory {
    Staple,
    Bulk,
    Manufactured,
    Wild,
    Luxury,
    Magic,
}

/// A kind of traded good, an item of [`GOODS`].
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Good {
    Grain,
    Livestock,
    Fish,
    Fruit,
    Caps,
    Timber,
    Stone,
    Fuel,
    Salt,
    Metal,
    Gems,
    Cloth,
    Tools,
    Arms,
    Ships,
    Furs,
    AntlerHorn,
    Dyes,
    Wine,
    MonsterSpoils,
    Remedies,
    Relics,
    Cores,
    Crystals,
    Brine,
    Sap,
    Charges,
}

pub const GOOD_COUNT: usize = 27;

/// Economic facts for one [`Good`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GoodFacts {
    #[serde(flatten)]
    pub entry: Entry<Good>,
    pub category: GoodCategory,
    pub sector: Trade,
    /// Road-equivalent journey cost (m) over which gravity demand decays by `1/e`.
    pub reach_m: f64,
    /// Load value relative to one load of grain (`1.0`).
    pub value: f64,
    /// Whether this good can cross a paired Veil door.
    pub door_safe: bool,
    /// Whether this good feeds town residents directly as a food staple.
    pub staple: bool,
}
impl CatalogueItem for GoodFacts {
    type Key = Good;
    fn entry(&self) -> &Entry<Good> {
        &self.entry
    }
}
impl CatalogueKey for Good {
    type Item = GoodFacts;
    fn catalogue() -> &'static Catalogue<GoodFacts> {
        &GOODS
    }
}
impl Closed for Good {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// Transport horizons (road-equivalent metres): bulk stone/timber move locally, staples
/// travel a few days by cart or far by river/sea, durable wares travel regionally, and
/// luxuries, relics, monster spoils and magical goods cross continents.
const BULK_REACH_M: f64 = 90_000.;
const STAPLE_REACH_M: f64 = 180_000.;
const WARE_REACH_M: f64 = 450_000.;
const LONG_REACH_M: f64 = 1_400_000.;

use Good::*;
use GoodCategory as Cat;

/// A good that crosses Veil doors and is no food staple.
const fn good(
    entry: Entry<Good>,
    category: Cat,
    sector: Trade,
    reach_m: f64,
    value: f64,
) -> GoodFacts {
    GoodFacts {
        entry,
        category,
        sector,
        reach_m,
        value,
        door_safe: true,
        staple: false,
    }
}
/// A food staple that crosses Veil doors.
const fn staple(entry: Entry<Good>, sector: Trade, value: f64) -> GoodFacts {
    GoodFacts {
        staple: true,
        ..good(entry, Cat::Staple, sector, STAPLE_REACH_M, value)
    }
}

pub static GOODS: Catalogue<GoodFacts> = Catalogue {
    id: "good",
    name: "Trade goods",
    about: "The goods settlements make, carry and trade: how far each travels, what a load \
            is worth, the trade it belongs to and whether it crosses a Veil door.",
    items: &[
        staple(Entry::new(Grain, "Grain"), Trade::Grain, 1.0),
        staple(Entry::new(Livestock, "Livestock"), Trade::Livestock, 1.5),
        staple(Entry::new(Fish, "Fish"), Trade::Fish, 1.1),
        staple(Entry::new(Fruit, "Fruit"), Trade::Grain, 1.5),
        staple(
            Entry::new(Caps, "Fungal caps").about("Caps gathered from fungal forest and mire."),
            Trade::Grain,
            1.0,
        ),
        good(
            Entry::new(Timber, "Timber"),
            Cat::Bulk,
            Trade::Timber,
            BULK_REACH_M,
            0.6,
        ),
        good(
            Entry::new(Stone, "Stone"),
            Cat::Bulk,
            Trade::Ore,
            BULK_REACH_M,
            0.6,
        ),
        good(
            Entry::new(Fuel, "Fuel"),
            Cat::Bulk,
            Trade::Peat,
            BULK_REACH_M,
            0.6,
        ),
        good(
            Entry::new(Salt, "Salt"),
            Cat::Manufactured,
            Trade::Ore,
            WARE_REACH_M,
            2.0,
        ),
        good(
            Entry::new(Metal, "Metal"),
            Cat::Manufactured,
            Trade::Ore,
            WARE_REACH_M,
            4.0,
        ),
        good(
            Entry::new(Gems, "Gems"),
            Cat::Luxury,
            Trade::Ore,
            LONG_REACH_M,
            20.0,
        ),
        good(
            Entry::new(Cloth, "Cloth"),
            Cat::Manufactured,
            Trade::Craft,
            WARE_REACH_M,
            4.0,
        ),
        good(
            Entry::new(Tools, "Tools"),
            Cat::Manufactured,
            Trade::Craft,
            WARE_REACH_M,
            4.0,
        ),
        good(
            Entry::new(Arms, "Arms"),
            Cat::Manufactured,
            Trade::Craft,
            WARE_REACH_M,
            6.0,
        ),
        good(
            Entry::new(Ships, "Ships"),
            Cat::Manufactured,
            Trade::Timber,
            WARE_REACH_M,
            7.5,
        ),
        good(
            Entry::new(Furs, "Furs"),
            Cat::Wild,
            Trade::Hunting,
            LONG_REACH_M,
            8.0,
        ),
        good(
            Entry::new(AntlerHorn, "Antler and horn"),
            Cat::Wild,
            Trade::Hunting,
            LONG_REACH_M,
            6.5,
        ),
        good(
            Entry::new(Dyes, "Dyes"),
            Cat::Luxury,
            Trade::Craft,
            LONG_REACH_M,
            8.0,
        ),
        good(
            Entry::new(Wine, "Wine"),
            Cat::Luxury,
            Trade::Grain,
            LONG_REACH_M,
            7.0,
        ),
        good(
            Entry::new(MonsterSpoils, "Monster spoils"),
            Cat::Luxury,
            Trade::Hunting,
            LONG_REACH_M,
            14.0,
        ),
        good(
            Entry::new(Remedies, "Remedies"),
            Cat::Luxury,
            Trade::Craft,
            LONG_REACH_M,
            11.0,
        ),
        good(
            Entry::new(Relics, "Relics"),
            Cat::Luxury,
            Trade::Service,
            LONG_REACH_M,
            16.0,
        ),
        good(
            Entry::new(Cores, "Fire cores").about("Banked Fire cores."),
            Cat::Magic,
            Trade::Craft,
            LONG_REACH_M,
            12.0,
        ),
        good(
            Entry::new(Crystals, "Aurora crystals").about("Aurora's crystals."),
            Cat::Magic,
            Trade::Craft,
            LONG_REACH_M,
            12.0,
        ),
        good(
            Entry::new(Brine, "Brine")
                .about("Raked brine for oaths and the preserving of the dead."),
            Cat::Magic,
            Trade::Craft,
            LONG_REACH_M,
            12.0,
        ),
        good(
            Entry::new(Sap, "Greenwood sap").about("Greenwood's healing water and sap."),
            Cat::Magic,
            Trade::Water,
            LONG_REACH_M,
            12.0,
        ),
        GoodFacts {
            door_safe: false,
            ..good(
                Entry::new(Charges, "Pressure charges")
                    .about("Pressure's charges, carried by divers; they cannot cross Veil doors."),
                Cat::Magic,
                Trade::Craft,
                LONG_REACH_M,
                12.0,
            )
        },
    ],
};

impl Good {
    pub const ALL: [Self; GOOD_COUNT] = [
        Grain,
        Livestock,
        Fish,
        Fruit,
        Caps,
        Timber,
        Stone,
        Fuel,
        Salt,
        Metal,
        Gems,
        Cloth,
        Tools,
        Arms,
        Ships,
        Furs,
        AntlerHorn,
        Dyes,
        Wine,
        MonsterSpoils,
        Remedies,
        Relics,
        Cores,
        Crystals,
        Brine,
        Sap,
        Charges,
    ];

    /// Map an upstream published resource site to its primary traded [`Good`].
    pub fn from_resource(kind: ResourceKind, commodity: Option<Commodity>) -> Option<Self> {
        Some(match (kind, commodity) {
            (_, Some(Commodity::Gems)) => Gems,
            (_, Some(Commodity::Iron | Commodity::BaseMetal | Commodity::PreciousMetal)) => Metal,
            (_, Some(Commodity::Coal | Commodity::Peat)) | (ResourceKind::Peat, _) => Fuel,
            (_, Some(Commodity::Salt)) | (ResourceKind::Evaporite, _) => Salt,
            (_, Some(Commodity::BuildingStone | Commodity::Clay | Commodity::SandGravel)) => Stone,
            (ResourceKind::Quarry | ResourceKind::Clay | ResourceKind::Gravel, _) => Stone,
            (ResourceKind::MineralVein | ResourceKind::Placer, _) => Metal,
            (ResourceKind::Timber, _) => Timber,
            (ResourceKind::Game, _) => Furs,
            (ResourceKind::Fish, _) => Fish,
            (ResourceKind::FungalHarvest, _) => Caps,
            (ResourceKind::Venom, _) => MonsterSpoils,
            _ => return None,
        })
    }
}
