//! Declarative trade-goods catalogue.
//!
//! Adding a new traded good is one row in [`GOODS`] with its transport horizon, load
//! value, sector, staple flag, and Veil-door safety — replacing scattered `match` arms.
use crate::ecology::ResourceKind;
use atlas_materials::Commodity;
use serde::{Deserialize, Serialize};

/// The broad trade a place lives by, as its local maps read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GoodCategory {
    Staple,
    Bulk,
    Manufactured,
    Wild,
    Luxury,
    Magic,
}

/// A kind of traded good, backed by the declarative [`GOODS`] table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
    /// Banked Fire cores.
    Cores,
    /// Aurora's crystals.
    Crystals,
    /// Raked brine for oaths and the preserving of the dead.
    Brine,
    /// Greenwood's healing water and sap.
    Sap,
    /// Pressure's charges, carried by divers (cannot cross Veil doors).
    Charges,
}

pub const GOOD_COUNT: usize = 27;

/// Declarative economic facts for one [`Good`].
#[derive(Clone, Copy, Debug)]
pub struct GoodFacts {
    pub good: Good,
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

/// Transport horizons (road-equivalent metres): bulk stone/timber move locally, staples
/// travel a few days by cart or far by river/sea, durable wares travel regionally, and
/// luxuries, relics, monster spoils and magical goods cross continents.
const BULK_REACH_M: f64 = 90_000.;
const STAPLE_REACH_M: f64 = 180_000.;
const WARE_REACH_M: f64 = 450_000.;
const LONG_REACH_M: f64 = 1_400_000.;

use Good::*;
use GoodCategory as Cat;

pub const GOODS: [GoodFacts; GOOD_COUNT] = [
    GoodFacts {
        good: Grain,
        category: Cat::Staple,
        sector: Trade::Grain,
        reach_m: STAPLE_REACH_M,
        value: 1.0,
        door_safe: true,
        staple: true,
    },
    GoodFacts {
        good: Livestock,
        category: Cat::Staple,
        sector: Trade::Livestock,
        reach_m: STAPLE_REACH_M,
        value: 1.5,
        door_safe: true,
        staple: true,
    },
    GoodFacts {
        good: Fish,
        category: Cat::Staple,
        sector: Trade::Fish,
        reach_m: STAPLE_REACH_M,
        value: 1.1,
        door_safe: true,
        staple: true,
    },
    GoodFacts {
        good: Fruit,
        category: Cat::Staple,
        sector: Trade::Grain,
        reach_m: STAPLE_REACH_M,
        value: 1.5,
        door_safe: true,
        staple: true,
    },
    GoodFacts {
        good: Caps,
        category: Cat::Staple,
        sector: Trade::Grain,
        reach_m: STAPLE_REACH_M,
        value: 1.0,
        door_safe: true,
        staple: true,
    },
    GoodFacts {
        good: Timber,
        category: Cat::Bulk,
        sector: Trade::Timber,
        reach_m: BULK_REACH_M,
        value: 0.6,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Stone,
        category: Cat::Bulk,
        sector: Trade::Ore,
        reach_m: BULK_REACH_M,
        value: 0.6,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Fuel,
        category: Cat::Bulk,
        sector: Trade::Peat,
        reach_m: BULK_REACH_M,
        value: 0.6,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Salt,
        category: Cat::Manufactured,
        sector: Trade::Ore,
        reach_m: WARE_REACH_M,
        value: 2.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Metal,
        category: Cat::Manufactured,
        sector: Trade::Ore,
        reach_m: WARE_REACH_M,
        value: 4.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Gems,
        category: Cat::Luxury,
        sector: Trade::Ore,
        reach_m: LONG_REACH_M,
        value: 20.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Cloth,
        category: Cat::Manufactured,
        sector: Trade::Craft,
        reach_m: WARE_REACH_M,
        value: 4.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Tools,
        category: Cat::Manufactured,
        sector: Trade::Craft,
        reach_m: WARE_REACH_M,
        value: 4.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Arms,
        category: Cat::Manufactured,
        sector: Trade::Craft,
        reach_m: WARE_REACH_M,
        value: 6.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Ships,
        category: Cat::Manufactured,
        sector: Trade::Timber,
        reach_m: WARE_REACH_M,
        value: 7.5,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Furs,
        category: Cat::Wild,
        sector: Trade::Hunting,
        reach_m: LONG_REACH_M,
        value: 8.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: AntlerHorn,
        category: Cat::Wild,
        sector: Trade::Hunting,
        reach_m: LONG_REACH_M,
        value: 6.5,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Dyes,
        category: Cat::Luxury,
        sector: Trade::Craft,
        reach_m: LONG_REACH_M,
        value: 8.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Wine,
        category: Cat::Luxury,
        sector: Trade::Grain,
        reach_m: LONG_REACH_M,
        value: 7.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: MonsterSpoils,
        category: Cat::Luxury,
        sector: Trade::Hunting,
        reach_m: LONG_REACH_M,
        value: 14.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Remedies,
        category: Cat::Luxury,
        sector: Trade::Craft,
        reach_m: LONG_REACH_M,
        value: 11.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Relics,
        category: Cat::Luxury,
        sector: Trade::Service,
        reach_m: LONG_REACH_M,
        value: 16.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Cores,
        category: Cat::Magic,
        sector: Trade::Craft,
        reach_m: LONG_REACH_M,
        value: 12.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Crystals,
        category: Cat::Magic,
        sector: Trade::Craft,
        reach_m: LONG_REACH_M,
        value: 12.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Brine,
        category: Cat::Magic,
        sector: Trade::Craft,
        reach_m: LONG_REACH_M,
        value: 12.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Sap,
        category: Cat::Magic,
        sector: Trade::Water,
        reach_m: LONG_REACH_M,
        value: 12.0,
        door_safe: true,
        staple: false,
    },
    GoodFacts {
        good: Charges,
        category: Cat::Magic,
        sector: Trade::Craft,
        reach_m: LONG_REACH_M,
        value: 12.0,
        door_safe: false,
        staple: false,
    },
];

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

    pub fn facts(self) -> &'static GoodFacts {
        &GOODS[self as usize]
    }

    pub fn reach_m(self) -> f64 {
        self.facts().reach_m
    }

    pub fn value(self) -> f64 {
        self.facts().value
    }

    pub fn sector(self) -> Trade {
        self.facts().sector
    }

    pub fn door_safe(self) -> bool {
        self.facts().door_safe
    }

    pub fn is_staple(self) -> bool {
        self.facts().staple
    }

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
