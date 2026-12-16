//! Indexed inputs for the terrain, water and soil kernels. Python owns the
//! catalogue and computes the values before building the native library.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug)]
pub struct RockProperties {
    pub name: &'static str,
    pub hardness: f64,
    pub permeability: f64,
    pub bedding: f64,
    pub jointing: f64,
    pub solubility: f64,
    pub resistance: f64,
    pub competence: f64,
    pub massive_cliff: f64,
    pub fracture_slot: f64,
    pub carries_fire: f64,
    pub soil_yield: f64,
    pub weathered_texture: f64,
    pub bases: f64,
    pub salt: f64,
    pub mafic: bool,
    pub calcareous: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub undercutting: f64,
    pub travertine: f64,
}

#[derive(Clone, Copy, Debug)]
pub enum Arrangement {
    Bands { repeat_m: f64 },
    Bodies { scale_m: f64 },
}

/// The relief a crust's setting raises. Mountain building raises the rugged ridged
/// country of a metamorphic belt; eruption the cones of a lava field; long wear leaves a
/// shield's worn knobs, and a subsiding basin only gentle swells on its beds. This is the
/// setting's, not its rocks': the hardest quartzite in a basin stands no higher than the
/// beds around it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SettingRelief {
    /// Base height above the shore datum (m).
    pub base_m: f64,
    /// Height of the broad swells (m).
    pub swells_m: f64,
    /// Height of the hills (m).
    pub hills_m: f64,
    /// Share of the swells that is ridged rather than rolling, nought to one.
    pub ridged: f64,
}
impl SettingRelief {
    /// No relief at all: the start of a blend.
    pub const NONE: Self = Self {
        base_m: 0.,
        swells_m: 0.,
        hills_m: 0.,
        ridged: 0.,
    };
    /// This relief with `other` added at `weight`.
    pub fn plus(self, other: Self, weight: f64) -> Self {
        Self {
            base_m: self.base_m + weight * other.base_m,
            swells_m: self.swells_m + weight * other.swells_m,
            hills_m: self.hills_m + weight * other.hills_m,
            ridged: self.ridged + weight * other.ridged,
        }
    }
}

#[derive(Debug)]
pub struct CrustProperties {
    pub marine: bool,
    pub arrangement: Arrangement,
    pub intervals: &'static [(f64, Rock)],
    pub relief: SettingRelief,
    pub grain: f64,
    pub escarpment_exposure: f64,
}

include!("bedrock_data.rs");

impl Rock {
    pub fn properties(self) -> &'static RockProperties {
        &ROCK_PROPERTIES[self as usize]
    }

    pub fn over(self, lower: Self) -> Contact {
        let (undercutting, travertine) = CONTACTS[self as usize][lower as usize];
        Contact {
            undercutting,
            travertine,
        }
    }
}

impl Crust {
    pub fn properties(self) -> &'static CrustProperties {
        &CRUST_PROPERTIES[self as usize]
    }
}
