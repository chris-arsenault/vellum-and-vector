//! The kind of map a record or a layer belongs to, and the hex sizes a real-scale map is
//! drawn at.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    World,
    Region,
    Local,
    Site,
    Interior,
}
impl Profile {
    /// Real-scale maps take their cell size from a chosen hex size, not from a fixed area.
    pub fn real_scale(self) -> bool {
        matches!(self, Self::Local | Self::Site | Self::Interior)
    }
}
/// The hex sizes a real-scale map can be drawn at, measured across flats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, ts_rs::TS)]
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
impl HexSize {
    pub const ALL: [Self; 6] = [
        Self::OneAndHalfMetres,
        Self::ThreeMetres,
        Self::TenMetres,
        Self::ThirtyMetres,
        Self::HundredMetres,
        Self::ThreeHundredMetres,
    ];
    pub fn across_flats(self) -> f64 {
        match self {
            Self::OneAndHalfMetres => 1.5,
            Self::ThreeMetres => 3.0,
            Self::TenMetres => 10.0,
            Self::ThirtyMetres => 30.0,
            Self::HundredMetres => 100.0,
            Self::ThreeHundredMetres => 300.0,
        }
    }
    /// The familiar tabletop size in feet, for display beside the metres.
    pub fn feet(self) -> f64 {
        match self {
            Self::OneAndHalfMetres => 5.0,
            Self::ThreeMetres => 10.0,
            Self::TenMetres => 30.0,
            Self::ThirtyMetres => 100.0,
            Self::HundredMetres => 330.0,
            Self::ThreeHundredMetres => 1000.0,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::OneAndHalfMetres => "1.5m",
            Self::ThreeMetres => "3m",
            Self::TenMetres => "10m",
            Self::ThirtyMetres => "30m",
            Self::HundredMetres => "100m",
            Self::ThreeHundredMetres => "300m",
        }
    }
}
