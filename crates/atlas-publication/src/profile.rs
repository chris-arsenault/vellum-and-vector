//! The kind of map a record or a layer belongs to, and the hex sizes a real-scale map is
//! drawn at.
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    World,
    Region,
    Local,
    Site,
    Interior,
}
#[derive(Serialize, JsonSchema)]
pub struct ProfileFacts {
    #[serde(flatten)]
    pub entry: Entry<Profile>,
    /// Whether things on the map are their real size: such a map takes its cell size
    /// from a chosen hex size, not from a fixed area.
    pub real_scale: bool,
}
impl CatalogueItem for ProfileFacts {
    type Key = Profile;
    fn entry(&self) -> &Entry<Profile> {
        &self.entry
    }
}
impl CatalogueKey for Profile {
    type Item = ProfileFacts;
    fn catalogue() -> &'static Catalogue<ProfileFacts> {
        &PROFILES
    }
}
impl Closed for Profile {
    const KEYS: &'static [Self] = &[
        Self::World,
        Self::Region,
        Self::Local,
        Self::Site,
        Self::Interior,
    ];
    fn ordinal(self) -> usize {
        self as usize
    }
}
const fn profile(key: Profile, name: &'static str, real_scale: bool) -> ProfileFacts {
    ProfileFacts {
        entry: Entry::new(key, name),
        real_scale,
    }
}
pub static PROFILES: Catalogue<ProfileFacts> = Catalogue {
    id: "map-profile",
    name: "Map profiles",
    about: "The kinds of map a record or a layer belongs to, from a whole world down to the \
            inside of a building.",
    items: &[
        profile(Profile::World, "World", false),
        profile(Profile::Region, "Region", false),
        profile(Profile::Local, "Local", true),
        profile(Profile::Site, "Site", true),
        profile(Profile::Interior, "Interior", true),
    ],
};

/// The hex sizes a real-scale map can be drawn at, measured across flats.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Deserialize,
    Serialize,
    ts_rs::TS,
    JsonSchema,
)]
pub enum HexSize {
    #[serde(rename = "1.5m")]
    OneAndHalfMetres,
    #[serde(rename = "3m")]
    ThreeMetres,
    #[serde(rename = "10m")]
    TenMetres,
    #[serde(rename = "30m")]
    ThirtyMetres,
    #[serde(rename = "100m")]
    HundredMetres,
    #[serde(rename = "300m")]
    ThreeHundredMetres,
}
#[derive(Serialize, JsonSchema)]
pub struct HexSizeFacts {
    #[serde(flatten)]
    pub entry: Entry<HexSize>,
    /// Metres across a hex's flats.
    pub across_flats: f64,
    /// The familiar tabletop size in feet, for display beside the metres.
    pub feet: f64,
}
impl CatalogueItem for HexSizeFacts {
    type Key = HexSize;
    fn entry(&self) -> &Entry<HexSize> {
        &self.entry
    }
}
impl CatalogueKey for HexSize {
    type Item = HexSizeFacts;
    fn catalogue() -> &'static Catalogue<HexSizeFacts> {
        &HEX_SIZES
    }
}
impl Closed for HexSize {
    const KEYS: &'static [Self] = &[
        Self::OneAndHalfMetres,
        Self::ThreeMetres,
        Self::TenMetres,
        Self::ThirtyMetres,
        Self::HundredMetres,
        Self::ThreeHundredMetres,
    ];
    fn ordinal(self) -> usize {
        self as usize
    }
}
const fn hex(key: HexSize, name: &'static str, across_flats: f64, feet: f64) -> HexSizeFacts {
    HexSizeFacts {
        entry: Entry::new(key, name),
        across_flats,
        feet,
    }
}
pub static HEX_SIZES: Catalogue<HexSizeFacts> = Catalogue {
    id: "hex-size",
    name: "Hex sizes",
    about: "The sizes a real-scale map's hexes can be drawn at, measured across flats.",
    items: &[
        hex(HexSize::OneAndHalfMetres, "1.5m", 1.5, 5.0),
        hex(HexSize::ThreeMetres, "3m", 3.0, 10.0),
        hex(HexSize::TenMetres, "10m", 10.0, 30.0),
        hex(HexSize::ThirtyMetres, "30m", 30.0, 100.0),
        hex(HexSize::HundredMetres, "100m", 100.0, 330.0),
        hex(HexSize::ThreeHundredMetres, "300m", 300.0, 1000.0),
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_catalogue::{check_closed, id_of};

    #[test]
    fn profiles_and_hex_sizes_keep_the_contract_and_name_hexes_by_their_ids() {
        assert_eq!(check_closed::<Profile>(), Ok(()));
        assert_eq!(check_closed::<HexSize>(), Ok(()));
        for size in HEX_SIZES.iter() {
            assert_eq!(size.entry.name, id_of(&size.entry.key));
        }
        let real: Vec<Profile> = PROFILES
            .iter()
            .filter(|p| p.real_scale)
            .map(|p| p.entry.key)
            .collect();
        assert_eq!(real, [Profile::Local, Profile::Site, Profile::Interior]);
    }
}
