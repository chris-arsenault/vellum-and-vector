//! Settlement plan vocabulary shared by generation and authoring (ADR 0016): how big a place
//! is, street classes and their widths, building uses with their footprints, occupants and
//! storeys, plot sizes, and house numbering along a street. Generation lays towns with these
//! rules and the town tools apply the same rules to what a creator adds.
mod addresses;
mod uses;

pub use addresses::{
    address, numbers, numbers_around, same_street, AddressMatch, AddressQuery, Side,
};
pub use uses::{
    BuildingFunction, BuildingFunctionFacts, Footprint, Occupants, Storeys, Use, UseFacts,
    BUILDING_FUNCTIONS, USES,
};

use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How big a place is, read from its people. Village, town and city are one kind at
/// different density (ADR 0016).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
pub enum Size {
    Farmstead,
    Hamlet,
    Village,
    Town,
    City,
}
/// A value for each size of place.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub struct BySize<T> {
    pub farmstead: T,
    pub hamlet: T,
    pub village: T,
    pub town: T,
    pub city: T,
}
impl<T: Copy> BySize<T> {
    /// The same value at every size.
    pub const fn all(value: T) -> Self {
        Self {
            farmstead: value,
            hamlet: value,
            village: value,
            town: value,
            city: value,
        }
    }
    pub fn of(&self, size: Size) -> T {
        match size {
            Size::Farmstead => self.farmstead,
            Size::Hamlet => self.hamlet,
            Size::Village => self.village,
            Size::Town => self.town,
            Size::City => self.city,
        }
    }
}
/// Frontage and depth of an ordinary plot in metres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub struct Plot {
    pub frontage: f64,
    pub depth: f64,
}
#[derive(Serialize, JsonSchema)]
pub struct SizeFacts {
    #[serde(flatten)]
    pub entry: Entry<Size>,
    /// People at or above which a place counts as this size.
    pub people: f64,
    /// The longest water a place of this size bridges; a street meets wider water and ends.
    pub bridge_span: f64,
    pub plot: Plot,
    /// Ground left between a building's front and its plot's street edge.
    pub setback: f64,
    /// The share of a plot's frontage a building fills at most.
    pub fill: f64,
    /// People to a household; city households crowd more into each house.
    pub household: f64,
    /// How deep a house runs back from its street.
    pub house_depth: f64,
    /// Storeys of a building whose height follows the place.
    pub storeys: u32,
}
impl CatalogueItem for SizeFacts {
    type Key = Size;
    fn entry(&self) -> &Entry<Size> {
        &self.entry
    }
}
impl CatalogueKey for Size {
    type Item = SizeFacts;
    fn catalogue() -> &'static Catalogue<SizeFacts> {
        &SIZES
    }
}
impl Closed for Size {
    const KEYS: &'static [Self] = &[
        Self::Farmstead,
        Self::Hamlet,
        Self::Village,
        Self::Town,
        Self::City,
    ];
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl Size {
    /// The size a place of this many people counts as.
    pub fn of(people: f64) -> Self {
        SIZES
            .iter()
            .rev()
            .find(|size| people >= size.people)
            .map_or(Self::Farmstead, CatalogueItem::key)
    }
}
pub static SIZES: Catalogue<SizeFacts> = Catalogue {
    id: "settlement-size",
    name: "Settlement sizes",
    about: "How big a place is, read from its people, and the plots, streets and bridges \
            a place of that size lays.",
    items: &[
        SizeFacts {
            entry: Entry::new(Size::Farmstead, "farmstead"),
            people: 0.0,
            bridge_span: 12.0,
            plot: Plot {
                frontage: 30.0,
                depth: 40.0,
            },
            setback: 4.0,
            fill: 0.5,
            household: 5.0,
            house_depth: 7.0,
            storeys: 1,
        },
        SizeFacts {
            entry: Entry::new(Size::Hamlet, "hamlet"),
            people: 30.0,
            bridge_span: 12.0,
            plot: Plot {
                frontage: 20.0,
                depth: 35.0,
            },
            setback: 4.0,
            fill: 0.55,
            household: 5.0,
            house_depth: 7.0,
            storeys: 1,
        },
        SizeFacts {
            entry: Entry::new(Size::Village, "village"),
            people: 150.0,
            bridge_span: 30.0,
            plot: Plot {
                frontage: 14.0,
                depth: 30.0,
            },
            setback: 2.0,
            fill: 0.7,
            household: 5.0,
            house_depth: 7.0,
            storeys: 1,
        },
        SizeFacts {
            entry: Entry::new(Size::Town, "town"),
            people: 1_000.0,
            bridge_span: 80.0,
            plot: Plot {
                frontage: 8.0,
                depth: 24.0,
            },
            setback: 0.3,
            fill: 0.96,
            household: 5.0,
            house_depth: 9.0,
            storeys: 2,
        },
        SizeFacts {
            entry: Entry::new(Size::City, "city"),
            people: 8_000.0,
            bridge_span: 160.0,
            plot: Plot {
                frontage: 6.0,
                depth: 20.0,
            },
            setback: 0.3,
            fill: 0.96,
            household: 6.0,
            house_depth: 9.0,
            storeys: 3,
        },
    ],
};

/// A street's class, published as its `roadClass`.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum StreetClass {
    /// A way as it runs through the built place.
    #[serde(rename = "mainStreet")]
    Main,
    /// The same way beyond the built edge, out through the fields.
    Road,
    Street,
    Lane,
    Alley,
}
#[derive(Serialize, JsonSchema)]
pub struct StreetClassFacts {
    /// Keyed by the published `roadClass`; named in plain words, for history labels.
    #[serde(flatten)]
    pub entry: Entry<StreetClass>,
    /// The naming work term a street of this class is named with.
    pub work: &'static str,
    /// The full width in metres of a street of this class.
    pub width: BySize<f64>,
}
impl CatalogueItem for StreetClassFacts {
    type Key = StreetClass;
    fn entry(&self) -> &Entry<StreetClass> {
        &self.entry
    }
}
impl CatalogueKey for StreetClass {
    type Item = StreetClassFacts;
    fn catalogue() -> &'static Catalogue<StreetClassFacts> {
        &STREET_CLASSES
    }
}
impl Closed for StreetClass {
    const KEYS: &'static [Self] = &[
        Self::Main,
        Self::Road,
        Self::Street,
        Self::Lane,
        Self::Alley,
    ];
    fn ordinal(self) -> usize {
        self as usize
    }
}
const fn street(
    key: StreetClass,
    name: &'static str,
    work: &'static str,
    width: BySize<f64>,
) -> StreetClassFacts {
    StreetClassFacts {
        entry: Entry::new(key, name),
        work,
        width,
    }
}
/// Widths of a way that is narrower in a small place than in a town or city.
const fn town_wider(small: f64, town: f64) -> BySize<f64> {
    BySize {
        farmstead: small,
        hamlet: small,
        village: small,
        town,
        city: town,
    }
}
pub static STREET_CLASSES: Catalogue<StreetClassFacts> = Catalogue {
    id: "street-class",
    name: "Street classes",
    about: "The classes of way a settlement lays, each with its width by the size of place.",
    items: &[
        street(
            StreetClass::Main,
            "main street",
            "street",
            BySize {
                farmstead: 4.0,
                hamlet: 4.0,
                village: 6.0,
                town: 8.0,
                city: 10.0,
            },
        ),
        street(StreetClass::Road, "road", "road", town_wider(4.0, 5.0)),
        street(
            StreetClass::Street,
            "street",
            "street",
            town_wider(5.0, 6.0),
        ),
        street(StreetClass::Lane, "lane", "lane", BySize::all(3.5)),
        street(StreetClass::Alley, "alley", "lane", BySize::all(2.5)),
    ],
};

/// A bridge's deck is this much wider than the street it carries, and reaches this far onto
/// each bank, in metres.
pub const BRIDGE_MARGIN: f64 = 1.0;
pub const BRIDGE_LANDING: f64 = 2.0;
/// Ground left between a street's edge and a plot.
pub const VERGE: f64 = 0.5;
/// A building's width along its street and depth back from it, fitted to a plot of this
/// frontage and depth.
pub fn fitted(use_: Use, size: Size, frontage: f64, depth: f64) -> (f64, f64) {
    let (wide, deep) = use_.item().footprint(size);
    (wide.min(frontage * size.item().fill), deep.min(depth * 0.8))
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_catalogue::check_closed;
    #[test]
    fn street_classes_round_trip_and_widen_with_the_place() {
        assert_eq!(check_closed::<StreetClass>(), Ok(()));
        assert_eq!(StreetClass::from_id("mainStreet"), Some(StreetClass::Main));
        assert_eq!(StreetClass::from_id("trail"), None);
        let width = |class: StreetClass, size| class.item().width.of(size);
        assert_eq!(width(StreetClass::Main, Size::Village), 6.0);
        assert_eq!(width(StreetClass::Main, Size::City), 10.0);
        assert_eq!(width(StreetClass::Lane, Size::City), 3.5);
        assert_eq!(StreetClass::Alley.item().work, "lane");
        assert_eq!(StreetClass::Main.item().name(), "main street");
    }
    #[test]
    fn a_place_takes_its_size_from_its_people() {
        assert_eq!(check_closed::<Size>(), Ok(()));
        assert_eq!(Size::of(0.0), Size::Farmstead);
        assert_eq!(Size::of(29.0), Size::Farmstead);
        assert_eq!(Size::of(150.0), Size::Village);
        assert_eq!(Size::of(7_999.0), Size::Town);
        assert_eq!(Size::of(1e6), Size::City);
    }
    #[test]
    fn buildings_fit_their_plot() {
        let (wide, deep) = fitted(Use::House, Size::Village, 14.0, 30.0);
        assert!((wide - 9.8).abs() < 1e-9 && deep == 7.0);
        assert_eq!(fitted(Use::Inn, Size::Village, 30.0, 30.0), (14.0, 12.0));
        assert_eq!(fitted(Use::Temple, Size::Town, 30.0, 20.0), (12.0, 16.0));
    }
}
