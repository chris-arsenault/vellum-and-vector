//! What the ground is made of and what each material does, independent of any generator.
//!
//! Seven catalogues in the `atlas-catalogue` contract, each item owning its kind's facts
//! and the methods that read them; a kind reaches its item through `Closed::item`:
//!
//! - [`Craft`]: the seven magics, each acting through its own medium; some rocks are made
//!   by one.
//! - [`Commodity`] with [`Setting`]: what the ground yields, the geological settings its
//!   systems form in, the districts they take, how far placers travel and how deep each
//!   lies.
//! - [`Rock`]: the bedrock kinds, ported from the historical generator's rock catalogue,
//!   with the mineral facts that decide the soil each weathers into.
//! - [`Crust`]: the kind of crust a province is made of, the rocks it holds and how they
//!   lie, and how it wears into relief and passes water.
//! - [`Deposit`]: what water, ice, wind and the sea laid over the rock.
//! - [`SoilKind`] with [`Soil`]: the soils those make and how each is told from its
//!   properties.
mod commodity;
mod craft;
mod crust;
mod deposit;
mod rock;
mod soil;

pub use commodity::{
    Commodity, CommodityFacts, District, Setting, SettingFacts, COMMODITIES, SETTINGS,
};
pub use craft::{Craft, CraftFacts, CRAFTS};
pub use crust::{Arrangement, Crust, CrustFacts, SettingRelief, CRUSTS};
pub use deposit::{Deposit, DepositFacts, DEPOSITS};
pub use rock::{Family, Rock, RockFacts, ROCKS};
pub use soil::{
    Notable, Parent, SlopePosition, Soil, SoilKind, SoilKindFacts, WaterSource, SOIL_KINDS,
};
