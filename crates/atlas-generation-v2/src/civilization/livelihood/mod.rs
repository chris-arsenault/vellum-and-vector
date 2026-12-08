//! What places make, need and trade, realized off `Country::survey` and `Network::build`.
//!
//! Backed by the declarative [`crate::civilization::catalogues::goods::GOODS`] catalogue
//! and a sparse off-lattice multimodal [`graph::TradeGraph`] (overland links with Tobler
//! slope + danger, asymmetric downstream/upstream rivers, seafaring-gated coastal hops,
//! Veil doors, and `WorldChronicle.corridors`). Living settlements aggregate supplies from
//! [`WorkingLand`] tracts, published [`Resources`] (including offshore upwelling fishing
//! banks), [`Wildlife`] yields/lairs, [`WorldChronicle`] ruin salvage, river waterpower,
//! and practised [`Magic`] crafts (recording real `Landscape.id`).
pub use super::catalogues::goods::{Good, GoodCategory, GoodFacts, Trade, GOODS, GOOD_COUNT};
use super::catalogues::Mode;
use super::catalogues::{GroundInputs, GroundReader};
use super::chronicle::{PlaceStatus, WorldChronicle};
use super::peoples::Cultures;
use super::provisioning::WorkingLand;
use super::settlements::{Settlement, Settlements};
use super::*;
use crate::{
    crafts::Magic,
    ecology::{Biomes, Biota, Cover, NaturalRegions, Resources, Wildlife},
    hydrology::WaterNetwork,
};

mod graph;
mod ledgers;
#[cfg(test)]
mod tests;
mod trade;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Livelihood {
    pub settlement: Id,
    pub center: Point,
    /// The trade it lives by most.
    pub trade: Trade,
    pub secondary: Trade,
    pub prosperity: f64,
    /// The crafts practised there, and the upstream landscape ID each works on.
    pub practices: Vec<(OpportunityKind, Id)>,
    /// What it sends out and brings in, most first.
    #[serde(default)]
    pub exports: Vec<Good>,
    #[serde(default)]
    pub imports: Vec<Good>,
    /// The goods worth passing through it on others' journeys.
    #[serde(default)]
    pub transit: f64,
}

/// Goods going from one place to another.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exchange {
    pub id: Id,
    pub from: Id,
    pub to: Id,
    pub cargo: Good,
    /// Loads a year, in people's worth of grain.
    pub volume: f64,
    pub mode: Mode,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Economy {
    pub livelihoods: Vec<Livelihood>,
    pub exchanges: Vec<Exchange>,
    /// The worth of goods each link between neighbouring places carries.
    #[serde(default)]
    pub traffic: Vec<(Id, Id, f64)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EconomyControls {
    /// How sharply places specialise in what they make best, toward one.
    pub specialization: f64,
    /// How far goods travel, toward one.
    pub exchange_reach: f64,
    pub prosperity: f64,
    pub inequality: f64,
    /// How much the crafts' goods matter beside ordinary ones, toward one.
    pub magical_craft: f64,
    pub roles: BTreeMap<Id, Trade>,
    pub partners: Vec<(Id, Id)>,
}

impl Default for EconomyControls {
    fn default() -> Self {
        Self {
            specialization: 0.6,
            exchange_reach: 0.5,
            prosperity: 0.5,
            inequality: 0.45,
            magical_craft: 0.6,
            roles: Default::default(),
            partners: vec![],
        }
    }
}

/// Off-lattice upstream inputs for [`Economy::generate`]. Zero `Country::survey` or
/// `StationGrid` references.
pub struct EconomyInputs<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub frame: Bounds,
    pub wrap: Option<f64>,
    pub detail: Detail,
    pub natural: &'a NaturalRegions,
    pub biomes: Option<&'a Biomes>,
    pub cover: Option<&'a Cover>,
    pub wildlife: Option<&'a Wildlife>,
    pub biota: Option<&'a Biota>,
    pub water: &'a WaterNetwork,
    pub resources: &'a Resources,
    pub magic: &'a Magic<'a>,
    pub cultures: &'a Cultures,
    pub chronicle: Option<&'a WorldChronicle>,
    pub settlements: &'a Settlements,
    pub working_land: &'a WorkingLand,
}

pub(super) type Ledger = Vec<[f64; GOOD_COUNT]>;

impl Economy {
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.livelihoods
            .iter()
            .map(|s| {
                let partners = |out: bool| -> Vec<Value> {
                    let mut list: Vec<&Exchange> = self
                        .exchanges
                        .iter()
                        .filter(|e| {
                            if out {
                                e.from == s.settlement
                            } else {
                                e.to == s.settlement
                            }
                        })
                        .collect();
                    list.sort_by(|a, b| b.volume.total_cmp(&a.volume));
                    list.iter()
                        .take(5)
                        .map(|e| {
                            json!({
                                "place": if out { e.to } else { e.from },
                                "good": e.cargo,
                                "by": e.mode,
                            })
                        })
                        .collect()
                };
                feature(
                    child(s.settlement, "livelihood"),
                    "economy",
                    "specialization",
                    point(s.center),
                    json!({
                        "describes": s.settlement,
                        "facts": {
                            "trade": s.trade,
                            "prosperity": (s.prosperity * 100.).round() / 100.,
                            "exports": s.exports,
                            "imports": s.imports,
                            "suppliers": partners(false),
                            "buyers": partners(true),
                        },
                    }),
                )
            })
            .collect()
    }

    pub fn livelihood(&self, settlement: Id) -> Option<&Livelihood> {
        self.livelihoods.iter().find(|l| l.settlement == settlement)
    }

    pub fn generate(
        inputs: &EconomyInputs<'_>,
        seed: u64,
        controls: &EconomyControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[
            controls.specialization,
            controls.exchange_reach,
            controls.prosperity,
            controls.inequality,
            controls.magical_craft,
        ])?;
        let living: Vec<&Settlement> = inputs
            .settlements
            .centers
            .iter()
            .filter(|s| s.status != PlaceStatus::Ruined)
            .collect();
        if living.is_empty() {
            return Ok(Self::default());
        }
        let ground = GroundReader::new(&GroundInputs {
            kernel: inputs.kernel,
            terrain: None,
            natural: inputs.natural,
            biomes: inputs.biomes,
            cover: inputs.cover,
            wildlife: inputs.wildlife,
            magic: inputs.magic,
            water: inputs.water,
        })?;
        let cultures_ix = inputs.cultures.lookup(inputs.kernel)?;
        let net = graph::TradeGraph::build(inputs, &living, &ground, &cultures_ix)?;
        let ledger = ledgers::build_ledgers(inputs, &living, &ground, &cultures_ix, controls)?;
        trade::run_market(&living, net, ledger, &cultures_ix, seed, controls, parent)
    }
}
