//! What each building is for, its size, who lives in it and how many storeys it has.
use super::Size;
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a building is for, published as its `buildingFunction`.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum BuildingFunction {
    Residential,
    Civic,
    Economic,
}
#[derive(Serialize, JsonSchema)]
pub struct BuildingFunctionFacts {
    #[serde(flatten)]
    pub entry: Entry<BuildingFunction>,
}
impl CatalogueItem for BuildingFunctionFacts {
    type Key = BuildingFunction;
    fn entry(&self) -> &Entry<BuildingFunction> {
        &self.entry
    }
}
impl CatalogueKey for BuildingFunction {
    type Item = BuildingFunctionFacts;
    fn catalogue() -> &'static Catalogue<BuildingFunctionFacts> {
        &BUILDING_FUNCTIONS
    }
}
impl Closed for BuildingFunction {
    const KEYS: &'static [Self] = &[Self::Residential, Self::Civic, Self::Economic];
    fn ordinal(self) -> usize {
        self as usize
    }
}
pub static BUILDING_FUNCTIONS: Catalogue<BuildingFunctionFacts> = Catalogue {
    id: "building-function",
    name: "Building functions",
    about: "Whether a building houses people, serves the place or earns its keep.",
    items: &[
        BuildingFunctionFacts {
            entry: Entry::new(BuildingFunction::Residential, "Residential"),
        },
        BuildingFunctionFacts {
            entry: Entry::new(BuildingFunction::Civic, "Civic"),
        },
        BuildingFunctionFacts {
            entry: Entry::new(BuildingFunction::Economic, "Economic"),
        },
    ],
};

/// A building's use, published as its `use`. A workshop names its trade.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Use {
    House,
    Shop,
    #[serde(rename = "workshop")]
    Craftshop,
    Barn,
    Inn,
    Tavern,
    Smithy,
    Temple,
    Hall,
    MarketHall,
    Mill,
    Warehouse,
    Keep,
    Barracks,
    Bakery,
    Weaver,
    Cooper,
    Tannery,
    Pottery,
    Carpenter,
    Butcher,
    Chandler,
    Mason,
    Brewery,
}
/// How a building of a use stands on its plot.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub enum Footprint {
    /// It fills its plot's frontage, a house deep.
    Row,
    /// It stands this wide along its street and this deep back from it, in metres.
    Set { wide: f64, deep: f64 },
}
/// Who lives in a building of a use.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub enum Occupants {
    /// A household of the place.
    Household,
    /// This many people on average.
    People(f64),
}
/// How many storeys a building of a use has.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub enum Storeys {
    /// As many as the place's buildings have.
    OfThePlace,
    Fixed(u32),
}
#[derive(Serialize, JsonSchema)]
pub struct UseFacts {
    /// Keyed by the published `use`; named in plain words, for history labels.
    #[serde(flatten)]
    pub entry: Entry<Use>,
    pub function: BuildingFunction,
    /// The naming work term that names its household or business.
    pub work: &'static str,
    /// Whether a household keeps it, rather than a business.
    pub household: bool,
    /// Its frontage and depth before it is fitted to its plot.
    pub footprint: Footprint,
    pub occupants: Occupants,
    pub storeys: Storeys,
}
impl UseFacts {
    /// Frontage and depth of the building in metres in a place of `size`, before it is
    /// fitted to its plot.
    pub fn footprint(&self, size: Size) -> (f64, f64) {
        match self.footprint {
            Footprint::Row => (f64::INFINITY, size.item().house_depth),
            Footprint::Set { wide, deep } => (wide, deep),
        }
    }
    /// How many people live in it on average in a place of `size`.
    pub fn occupants(&self, size: Size) -> f64 {
        match self.occupants {
            Occupants::Household => size.item().household,
            Occupants::People(people) => people,
        }
    }
    pub fn storeys(&self, size: Size) -> u32 {
        match self.storeys {
            Storeys::OfThePlace => size.item().storeys,
            Storeys::Fixed(storeys) => storeys,
        }
    }
}
impl CatalogueItem for UseFacts {
    type Key = Use;
    fn entry(&self) -> &Entry<Use> {
        &self.entry
    }
}
impl CatalogueKey for Use {
    type Item = UseFacts;
    fn catalogue() -> &'static Catalogue<UseFacts> {
        &USES
    }
}
impl Closed for Use {
    const KEYS: &'static [Self] = &[
        Self::House,
        Self::Shop,
        Self::Craftshop,
        Self::Barn,
        Self::Inn,
        Self::Tavern,
        Self::Smithy,
        Self::Temple,
        Self::Hall,
        Self::MarketHall,
        Self::Mill,
        Self::Warehouse,
        Self::Keep,
        Self::Barracks,
        Self::Bakery,
        Self::Weaver,
        Self::Cooper,
        Self::Tannery,
        Self::Pottery,
        Self::Carpenter,
        Self::Butcher,
        Self::Chandler,
        Self::Mason,
        Self::Brewery,
    ];
    fn ordinal(self) -> usize {
        self as usize
    }
}
/// A business that fills its plot's frontage and houses a household: a shop or workshop.
const fn frontage_trade(key: Use, name: &'static str) -> UseFacts {
    UseFacts {
        entry: Entry::new(key, name),
        function: BuildingFunction::Economic,
        work: "workshop",
        household: false,
        footprint: Footprint::Row,
        occupants: Occupants::Household,
        storeys: Storeys::OfThePlace,
    }
}
use BuildingFunction::{Civic, Economic};
use Footprint::Set;
const ONE: Storeys = Storeys::Fixed(1);
const PLACE: Storeys = Storeys::OfThePlace;
pub static USES: Catalogue<UseFacts> = Catalogue {
    id: "building-use",
    name: "Building uses",
    about: "What a building is for: its footprint, who lives in it and how tall it stands.",
    items: &[
        UseFacts {
            entry: Entry::new(Use::House, "house"),
            function: BuildingFunction::Residential,
            work: "household",
            household: true,
            footprint: Footprint::Row,
            occupants: Occupants::Household,
            storeys: PLACE,
        },
        frontage_trade(Use::Shop, "shop"),
        frontage_trade(Use::Craftshop, "workshop"),
        UseFacts {
            entry: Entry::new(Use::Barn, "barn"),
            function: Economic,
            work: "household",
            household: true,
            footprint: Set {
                wide: 10.0,
                deep: 14.0,
            },
            occupants: Occupants::People(0.0),
            storeys: ONE,
        },
        UseFacts {
            entry: Entry::new(Use::Inn, "inn"),
            function: Economic,
            work: "inn",
            household: false,
            footprint: Set {
                wide: 14.0,
                deep: 12.0,
            },
            occupants: Occupants::People(5.0),
            storeys: PLACE,
        },
        UseFacts {
            entry: Entry::new(Use::Tavern, "tavern"),
            function: Economic,
            work: "tavern",
            household: false,
            footprint: Set {
                wide: 10.0,
                deep: 9.0,
            },
            occupants: Occupants::People(5.0),
            storeys: PLACE,
        },
        UseFacts {
            entry: Entry::new(Use::Smithy, "smithy"),
            function: Economic,
            work: "smithy",
            household: false,
            footprint: Set {
                wide: 10.0,
                deep: 9.0,
            },
            occupants: Occupants::People(5.0),
            storeys: PLACE,
        },
        UseFacts {
            entry: Entry::new(Use::Temple, "temple"),
            function: Civic,
            work: "temple",
            household: false,
            footprint: Set {
                wide: 12.0,
                deep: 24.0,
            },
            occupants: Occupants::People(2.0),
            storeys: ONE,
        },
        UseFacts {
            entry: Entry::new(Use::Hall, "hall"),
            function: Civic,
            work: "hall",
            household: false,
            footprint: Set {
                wide: 16.0,
                deep: 12.0,
            },
            occupants: Occupants::People(2.0),
            storeys: PLACE,
        },
        UseFacts {
            entry: Entry::new(Use::MarketHall, "market hall"),
            function: Economic,
            work: "marketHall",
            household: false,
            footprint: Set {
                wide: 20.0,
                deep: 10.0,
            },
            occupants: Occupants::People(0.0),
            storeys: ONE,
        },
        UseFacts {
            entry: Entry::new(Use::Mill, "mill"),
            function: Economic,
            work: "mill",
            household: false,
            footprint: Set {
                wide: 10.0,
                deep: 10.0,
            },
            occupants: Occupants::People(5.0),
            storeys: ONE,
        },
        UseFacts {
            entry: Entry::new(Use::Warehouse, "warehouse"),
            function: Economic,
            work: "warehouse",
            household: false,
            footprint: Set {
                wide: 16.0,
                deep: 14.0,
            },
            occupants: Occupants::People(0.0),
            storeys: PLACE,
        },
        UseFacts {
            entry: Entry::new(Use::Keep, "keep"),
            function: Civic,
            work: "keep",
            household: false,
            footprint: Set {
                wide: 22.0,
                deep: 22.0,
            },
            occupants: Occupants::People(20.0),
            storeys: Storeys::Fixed(3),
        },
        UseFacts {
            entry: Entry::new(Use::Barracks, "barracks"),
            function: Civic,
            work: "barracks",
            household: false,
            footprint: Set {
                wide: 30.0,
                deep: 12.0,
            },
            occupants: Occupants::People(40.0),
            storeys: PLACE,
        },
        frontage_trade(Use::Bakery, "bakery"),
        frontage_trade(Use::Weaver, "weaver"),
        frontage_trade(Use::Cooper, "cooper"),
        frontage_trade(Use::Tannery, "tannery"),
        frontage_trade(Use::Pottery, "pottery"),
        frontage_trade(Use::Carpenter, "carpenter"),
        frontage_trade(Use::Butcher, "butcher"),
        frontage_trade(Use::Chandler, "chandler"),
        frontage_trade(Use::Mason, "mason"),
        frontage_trade(Use::Brewery, "brewery"),
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_catalogue::check_closed;
    #[test]
    fn uses_round_trip_through_their_published_names() {
        assert_eq!(check_closed::<Use>(), Ok(()));
        assert_eq!(check_closed::<BuildingFunction>(), Ok(()));
        assert_eq!(Use::from_id("bakery"), Some(Use::Bakery));
        assert_eq!(Use::from_id("workshop"), Some(Use::Craftshop));
        assert_eq!(Use::from_id("marketHall"), Some(Use::MarketHall));
        assert_eq!(Use::from_id("castle"), None);
        assert_eq!(Use::MarketHall.item().name(), "market hall");
    }
    #[test]
    fn uses_name_their_keepers_and_house_their_people() {
        assert_eq!(Use::Inn.item().work, "inn");
        assert_eq!(Use::Pottery.item().work, "workshop");
        assert!(Use::House.item().household && Use::Barn.item().household);
        assert!(!Use::Inn.item().household);
        assert_eq!(Use::Inn.item().occupants(Size::Village), 5.0);
        assert_eq!(Use::House.item().occupants(Size::City), 6.0);
        assert_eq!(Use::Inn.item().storeys(Size::Town), 2);
        assert_eq!(Use::Keep.item().storeys(Size::Village), 3);
        assert_eq!(
            Use::House.item().footprint(Size::Town),
            (f64::INFINITY, 9.0)
        );
        assert_eq!(Use::Temple.item().function, BuildingFunction::Civic);
    }
}
