//! Later outcome owners share the candidate, lineage and parent revisions used by geology.
use crate::{
    civilization::{
        ChronicleControls, CultureControls, Cultures, Economy, EconomyControls, LandUseControls,
        PlaceControls, RealmControls, Realms, RegionalPlaces, RegionalWays, SettlementControls,
        Settlements, WayControls, WorkingLand, WorldChronicle,
    },
    climate::{
        CurrentControls, Moisture, MoistureControls, Ocean, Thermal, ThermalControls, Wind,
        WindControls,
    },
    crafts::{
        AuroraCraft, BarrowCraft, CraftControls, FireCraft, GreenwoodCraft, HallowedCraft,
        PressureCraft, SaltCraft, VeilCraft,
    },
    ecology::{
        BiomeControls, Biomes, Biota, BiotaControls, Cover, CoverControls, FaunaControls,
        NaturalRegions, RegionControls, ResourceControls, Resources, SoilControls, Soils, Wildlife,
    },
    geology::{Geology, Product, Stage},
    hydrology::{IceControls, IceGeography, WaterControls, WaterNetwork},
    languages::{LanguageControls, LanguageFamilies},
    magic_foundations::{MagicSources, SourceControls},
    notables::{NotableControls, Notables},
    past::{PastControls, WorldPast},
    processes::{ProcessFacts, ProcessId, ProcessPanel, PROCESSES},
    stage::{Candidate, Change, Origin, ProcessFeature, Revision},
    street::{
        AccessNetwork, HoldingControls, Holdings, LocalWorks, Premises, PremisesControls,
        ServiceControls, StreetControls,
    },
    urban::{CityLayout, CityProgram, LayoutControls, ProgramControls},
};
use atlas_catalogue::Closed;
use atlas_map::spatial::SpatialKernel;
use atlas_publication::identity::Lineage;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
mod amendments;
pub mod batch;
mod crafts;
mod living;
mod local;
mod physical;
mod provenance;
mod society;
mod upstream;
pub use upstream::Upstream;

fn ensure_effective_height(
    k: &dyn SpatialKernel,
    checkpoint: &mut Geology,
    process: ProcessId,
) -> Result<Option<atlas_map::Id>, String> {
    for prev in PROCESSES.iter().take_while(|p| p.entry.key < process) {
        if prev.earthworks && checkpoint.has_product(prev.entry.key) {
            checkpoint.ensure_loaded(prev.entry.key)?;
        }
    }
    checkpoint.ensure_loaded(ProcessId::Elevation)?;
    Ok(checkpoint
        .terrain_revisions(k)?
        .into_iter()
        .rfind(|r| process_of(&r.origin.producer) < process)
        .map(|r| r.id))
}

fn inherit_parent_product(
    parent: &Geology,
    candidate: &mut Candidate<Product>,
    owner: ProcessId,
) -> Result<(), String> {
    let key = owner.owner();
    let revision = if let Some(rev) = parent.products.get(key) {
        rev.clone()
    } else if let Some(stored) = parent.stored.get(key) {
        let backing = parent
            .backing
            .as_ref()
            .ok_or_else(|| format!("Missing ByteStore backing for inherited product {key}"))?;
        Arc::new(crate::store::ledger::load_product_pack(
            backing.store.clone(),
            stored,
            backing.slice_bounds,
            None,
        )?)
    } else {
        return Ok(());
    };
    candidate.checkpoint.products.insert(key.into(), revision);
    candidate.checkpoint.stored.remove(key);
    candidate.checkpoint.persisted.remove(key);
    Ok(())
}

fn outcome_notices(outcome: &Outcome) -> std::collections::BTreeMap<atlas_map::Id, String> {
    match outcome {
        Outcome::Sources(s) => s
            .notices
            .iter()
            .map(|n| (n.request, n.reason.clone()))
            .collect(),
        Outcome::Fire(FireCraft(s))
        | Outcome::Aurora(AuroraCraft(s))
        | Outcome::Pressure(PressureCraft(s))
        | Outcome::Salt(SaltCraft(s))
        | Outcome::Greenwood(GreenwoodCraft(s))
        | Outcome::Veil(VeilCraft(s))
        | Outcome::Barrows(BarrowCraft(s))
        | Outcome::Hallowed(HallowedCraft(s)) => s.notices.clone(),
        Outcome::Drainage(s) => s.notices.clone(),
        Outcome::Chronicle(s) => s.notices.clone(),
        Outcome::Streets(s) => s
            .unmet
            .iter()
            .map(|id| (*id, format!("No accessible approach for {id}")))
            .collect(),
        Outcome::Premises(p) => p
            .unplaced
            .iter()
            .filter(|(_, n)| **n > 0)
            .map(|(id, n)| {
                (
                    *id,
                    format!("{n} residents exceed the available building capacity in {id}"),
                )
            })
            .collect(),
        _ => Default::default(),
    }
}

/// The process a product's owner text names.
///
/// # Panics
/// When the text names no process: every product is made by one.
fn process_of(owner: &str) -> ProcessId {
    ProcessId::of(owner).unwrap_or_else(|| panic!("{owner} is not a registered process"))
}
struct CandidateInputs {
    lineage: Lineage,
    climate: Option<crate::climate::ClimateDomain>,
    ecology: Option<living::EcologyCache>,
}

/// Each owner selects its own serializable representation and authoring controls.
pub trait Owned: Sized {
    const ID: ProcessId;
    type Controls: Default + Serialize + DeserializeOwned;
    fn get(checkpoint: &Geology) -> Option<&Self>;
    fn require(checkpoint: &Geology) -> Result<&Self, String> {
        Self::get(checkpoint)
            .ok_or_else(|| format!("Missing upstream revision for {}", Self::ID.owner()))
    }
}

macro_rules! outcomes {
    ($($variant:ident($ty:ty, $controls:ty) => $id:ident),+ $(,)?) => {
        #[derive(Clone, Debug, Serialize, Deserialize)]
        pub enum Outcome {
            $($variant($ty)),+
        }
        impl Outcome {
            /// The product itself, for a reader that names its type.
            fn product(&self) -> &dyn std::any::Any {
                match self {
                    $(Self::$variant(value) => value),+
                }
            }
        }
        $(impl Owned for $ty {
            const ID: ProcessId = ProcessId::$id;
            type Controls = $controls;
            fn get(checkpoint: &Geology) -> Option<&Self> {
                match &checkpoint.revision(ProcessId::$id)?.value {
                    Product::Geography(product) => match product.as_ref() {
                        Outcome::$variant(value) => Some(value),
                        _ => None,
                    },
                    _ => None,
                }
            }
        })+
        fn defaults(owner: ProcessId) -> Result<Value, String> {
            match owner {
                $(ProcessId::$id => serde_json::to_value(<$controls>::default())
                    .map_err(|e| e.to_string()),)+
                _ => Err(format!("{} has no authoring controls", owner.owner())),
            }
        }
    };
}
outcomes! {
    Sources(MagicSources, SourceControls) => MagicSources,
    Past(WorldPast, PastControls) => WorldPast,
    Temperature(Thermal, ThermalControls) => Temperature,
    Currents(Ocean, CurrentControls) => OceanCirculation,
    Wind(Wind, WindControls) => Wind,
    Moisture(Moisture, MoistureControls) => Moisture,
    Ice(IceGeography, IceControls) => Ice,
    Drainage(WaterNetwork, WaterControls) => RiversLakes,
    Families(LanguageFamilies, LanguageControls) => LanguageFamilies,
    Fire(FireCraft, CraftControls) => MagicFire,
    Aurora(AuroraCraft, CraftControls) => MagicAurora,
    Pressure(PressureCraft, CraftControls) => MagicPressure,
    Salt(SaltCraft, CraftControls) => MagicSalt,
    Regions(NaturalRegions, RegionControls) => NaturalRegions,
    Soils(Soils, SoilControls) => Soils,
    Biomes(Biomes, BiomeControls) => Biomes,
    Greenwood(GreenwoodCraft, CraftControls) => MagicGreenwood,
    Veil(VeilCraft, CraftControls) => MagicVeil,
    Biota(Biota, BiotaControls) => Biogeography,
    Cover(Cover, CoverControls) => SurfaceCover,
    Fauna(Wildlife, FaunaControls) => Fauna,
    Resources(Resources, ResourceControls) => Resources,
    Chronicle(WorldChronicle, ChronicleControls) => WorldChronicle,
    Settlements(Settlements, SettlementControls) => Settlements,
    WorkingLand(WorkingLand, LandUseControls) => ProductiveLand,
    Economy(Economy, EconomyControls) => Economy,
    Cultures(Cultures, CultureControls) => Cultures,
    Realms(Realms, RealmControls) => Realms,
    Ways(RegionalWays, WayControls) => RegionalWays,
    Places(RegionalPlaces, PlaceControls) => RegionalPlaces,
    Barrows(BarrowCraft, CraftControls) => MagicBarrows,
    Hallowed(HallowedCraft, CraftControls) => MagicHallowed,
    Notables(Notables, NotableControls) => Notables,
    CityProgram(CityProgram, ProgramControls) => CityProgram,
    CityLayout(CityLayout, LayoutControls) => CityLayout,
    Streets(AccessNetwork, StreetControls) => StreetLayout,
    Holdings(Holdings, HoldingControls) => LocalHoldings,
    Premises(Premises, PremisesControls) => Premises,
    Services(LocalWorks, ServiceControls) => LocalWorks,
}

impl Outcome {
    pub fn features(&self) -> Vec<ProcessFeature> {
        match self {
            Self::Sources(s) => s.features().collect(),
            Self::Past(_)
            | Self::Families(_)
            | Self::Chronicle(_)
            | Self::Temperature(_)
            | Self::Moisture(_) => {
                vec![]
            }
            Self::Wind(x) => x.features(),
            Self::Currents(x) => x.features(),
            Self::Ice(x) => x.features(),
            Self::Drainage(x) => x.features(),
            Self::Fire(x) => x.features(),
            Self::Aurora(x) => x.features(),
            Self::Pressure(x) => x.features(),
            Self::Salt(x) => x.features(),
            Self::Greenwood(x) => x.features(),
            Self::Veil(x) => x.features(),
            Self::Barrows(x) => x.features(),
            Self::Hallowed(x) => x.features(),
            Self::Notables(x) => x.features(),
            Self::Regions(x) => x.features(),
            Self::Soils(x) => x.features(),
            Self::Biomes(x) => x.features(),
            Self::Biota(x) => x.features(),
            Self::Cover(x) => x.features(),
            Self::Fauna(x) => x.features(),
            Self::Resources(x) => x.features(),
            Self::Settlements(x) => x.features(),
            Self::WorkingLand(x) => x.features(),
            Self::Economy(x) => x.features(),
            Self::Cultures(x) => x.features(),
            Self::Realms(x) => x.features(),
            Self::Ways(x) => x.features(),
            Self::Places(x) => x.features(),
            Self::CityProgram(x) => x.features(),
            Self::CityLayout(x) => x.features(),
            Self::Streets(x) => x.features(),
            Self::Holdings(x) => x.features(),
            Self::Premises(x) => x.features(),
            Self::Services(x) => x.features(),
        }
    }
}
impl Stage<'_> {
    fn strategy(&self, spec: &ProcessFacts, district: bool) -> Option<&'static str> {
        spec.strategy(
            self.settings.local,
            self.parent.is_some() || self.settings.instructions.adopted_region,
            district,
        )
    }
    pub fn panels(&self, g: &Geology) -> Result<Vec<ProcessPanel>, String> {
        ProcessId::after_geology()
            .filter_map(|spec| {
                let id = spec.entry.key;
                let origin = g.origin_of(id)?;
                let strategy = [false, true]
                    .into_iter()
                    .filter_map(|district| self.strategy(spec, district))
                    .find(|&s| s == origin.strategy)?;
                let controls = self
                    .settings
                    .processes
                    .get(&id)
                    .and_then(|s| s.controls.clone());
                Some(
                    controls
                        .map_or_else(|| defaults(id), Ok)
                        .map(|controls| ProcessPanel {
                            owner: id.owner().into(),
                            name: spec.entry.name.into(),
                            stage: spec.stage.into(),
                            strategy: strategy.into(),
                            controls,
                            notices: origin.notices.values().cloned().collect(),
                        }),
                )
            })
            .collect()
    }

    fn controls<T: Owned>(&self) -> Result<T::Controls, String> {
        match self
            .settings
            .processes
            .get(&T::ID)
            .and_then(|s| s.controls.as_ref())
        {
            Some(value) => serde_json::from_value(value.clone())
                .map_err(|e| format!("{} controls: {e}", T::ID.owner())),
            None => Ok(Default::default()),
        }
    }
    fn produce_outcome(
        &self,
        k: &dyn SpatialKernel,
        g: &Geology,
        id: ProcessId,
        seed: u64,
        run: &mut CandidateInputs,
    ) -> Result<Outcome, String> {
        let lineage = run.lineage;
        // A process reads upstream products only as its spec declares them.
        let up = Upstream::resolve(id, g);
        match id {
            WorldPast::ID => Ok(Outcome::Past(WorldPast::draw(
                seed,
                &self.controls::<WorldPast>()?,
                self.parent.and_then(WorldPast::get),
            )?)),
            MagicSources::ID => Ok(Outcome::Sources(MagicSources::generate(
                k,
                g.terrain()?,
                seed,
                &self.controls::<MagicSources>()?,
                self.parent.and_then(MagicSources::get),
            )?)),
            Thermal::ID | Ocean::ID | Wind::ID | Moisture::ID => {
                if run.climate.is_none() {
                    run.climate = Some(physical::climate_domain(k, g, self.settings.scale)?);
                }
                self.climate(k, run.climate.as_ref().unwrap(), &up, seed)
            }
            IceGeography::ID | WaterNetwork::ID => self.water(k, g, &up, seed, lineage),
            LanguageFamilies::ID => crafts::languages(k, self, g, &up, seed, lineage),
            FireCraft::ID
            | AuroraCraft::ID
            | PressureCraft::ID
            | SaltCraft::ID
            | GreenwoodCraft::ID
            | VeilCraft::ID
            | BarrowCraft::ID
            | HallowedCraft::ID => crafts::craft(k, self, g, &up, seed, lineage),
            NaturalRegions::ID
            | Soils::ID
            | Biomes::ID
            | Biota::ID
            | Cover::ID
            | Wildlife::ID
            | Resources::ID => living::ecology(k, self, g, &up, seed, run),
            WorldChronicle::ID => society::chronicle(k, self, g, &up, seed, lineage),
            Cultures::ID => society::cultures(k, self, g, &up, seed, lineage),
            Settlements::ID => society::settlements(k, self, g, &up, seed, lineage),
            WorkingLand::ID => society::working_land(k, self, g, &up, seed, lineage),
            Economy::ID => society::economy(k, self, g, &up, seed, lineage),
            Realms::ID => society::realms(k, self, g, &up, seed, lineage),
            RegionalWays::ID => society::ways(k, self, g, &up, seed, lineage),
            RegionalPlaces::ID => society::places(k, self, g, &up, seed, lineage),
            Notables::ID => society::notables(self, g, &up),
            CityProgram::ID
            | CityLayout::ID
            | AccessNetwork::ID
            | Holdings::ID
            | Premises::ID
            | LocalWorks::ID => self.local_outcome(k, g, &up, seed, lineage),
            _ => Err(format!("Missing owner implementation for {}", id.owner())),
        }
    }
}

#[cfg(test)]
mod staging {
    use super::*;
    #[test]
    fn geology_products_precede_all_post_geology_processes() {
        let first_later = ProcessId::after_geology().next().unwrap().entry.key;
        assert!(ProcessId::GEOLOGY.iter().all(|&g| g < first_later));
        assert!(WaterNetwork::ID < NaturalRegions::ID);
        assert!(Soils::ID > NaturalRegions::ID);
    }

    #[test]
    fn geographic_amendments_skip_targets_whose_stage_has_not_run() {
        let k = atlas_spatial::geometry::NativeGeos::new(0.01).unwrap();
        let mut g = Geology::default();
        let mut farms = WorkingLand::default();
        farms.clearings.push(crate::ecology::CoverChange {
            cause: atlas_map::Id::from_name("clearing"),
            footprint: atlas_map::regions::rectangle(atlas_map::Bounds(0., 0., 10., 10.)),
            kind: crate::ecology::CoverKind::Clearing,
        });
        let rev = crate::stage::Revision::create(
            crate::stage::Origin {
                notices: Default::default(),
                owner: WorkingLand::ID.owner().into(),
                producer: WorkingLand::ID.owner().into(),
                strategy: "test".into(),
                seed: 1,
                instructions: atlas_map::Id::NIL,
                inputs: vec![],
                base: None,
                cause: None,
                change: crate::stage::Change::Whole,
            },
            crate::geology::Product::Geography(std::sync::Arc::new(Outcome::WorkingLand(farms))),
        )
        .unwrap();
        g.products
            .insert(WorkingLand::ID.owner().into(), std::sync::Arc::new(rev));
        // Cover has not run yet (geology-only stage): must return empty, not panic.
        let revisions = g.geographic_amendments(&k, None).unwrap();
        assert!(revisions.is_empty());
    }
}
