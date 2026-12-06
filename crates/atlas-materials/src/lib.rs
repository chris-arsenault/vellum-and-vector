//! What the ground is made of and what each material does, independent of any generator.
//!
//! Five catalogues, each owning its kinds' facts and the functions that read them:
//!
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
mod crust;
mod deposit;
mod rock;
mod soil;

pub use commodity::{Commodity, CommodityFacts, District, Setting};
pub use crust::{Arrangement, Crust, CrustFacts};
pub use deposit::{Deposit, DepositFacts};
pub use rock::{Family, Magic, Rock, RockFacts};
pub use soil::{Notable, Parent, SlopePosition, Soil, SoilKind, SoilKindFacts, WaterSource};
