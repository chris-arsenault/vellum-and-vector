//! What the ground is made of and what each material does, independent of any generator.
//!
//! Rock and crust keys index numerical inputs supplied by atlas.generation.materials.
//! The other five catalogues use the atlas-catalogue contract.
//!
//! - [`Craft`]: the seven magics, each acting through its own medium; some rocks are made
//!   by one.
//! - [`Commodity`] with [`Setting`]: what the ground yields, the geological settings its
//!   systems form in, the districts they take, how far placers travel and how deep each
//!   lies.
//! - [`Deposit`]: what water, ice, wind and the sea laid over the rock.
//! - [`SoilKind`] with [`Soil`]: the soils those make and how each is told from its
//!   properties.
mod bedrock;
mod commodity;
mod craft;
mod deposit;
mod soil;

pub use bedrock::{Arrangement, Crust, Rock, SettingRelief};
pub use commodity::{
    Commodity, CommodityFacts, District, Setting, SettingFacts, COMMODITIES, SETTINGS,
};
pub use craft::{Craft, CraftFacts, OpenCrafts, CRAFTS};
pub use deposit::{Deposit, DepositFacts, DEPOSITS};
pub use soil::{
    Notable, Parent, SlopePosition, Soil, SoilKind, SoilKindFacts, WaterSource, SOIL_KINDS,
};
