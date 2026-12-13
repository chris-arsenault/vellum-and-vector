//! Later outcome owners share the candidate, lineage and parent revisions used by geology.
use crate::{
    chance::Chance,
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
mod crafts;
mod living;
mod local;
mod physical;
mod provenance;
mod society;
mod upstream;
pub use upstream::Upstream;

/// A generation stage of a map, the owners it runs and whether it has been run.
#[derive(Clone, Debug, Serialize, ts_rs::TS)]
pub struct StageStatus {
    pub name: String,
    pub owners: Vec<String>,
    pub run: bool,
}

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

fn inherit_parent_product(parent: &Geology, candidate: &mut Candidate<Product>, owner: ProcessId) {
    let owner = owner.owner();
    if let Some(revision) = parent.products.get(owner) {
        candidate
            .checkpoint
            .products
            .insert(owner.into(), revision.clone());
        candidate.checkpoint.stored.remove(owner);
        candidate.checkpoint.persisted.remove(owner);
    } else if let Some(stored) = parent.stored.get(owner) {
        candidate
            .checkpoint
            .stored
            .insert(owner.into(), stored.clone());
    }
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
        pub fn canonical_controls(owner: ProcessId, value: Value) -> Result<Value, String> {
            match owner {
                $(ProcessId::$id => serde_json::from_value::<$controls>(value)
                    .and_then(serde_json::to_value)
                    .map_err(|e| format!("{} settings: {e}", owner.owner())),)+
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
    pub fn inherited_magic_settings(
        &self,
    ) -> Result<std::collections::BTreeMap<ProcessId, crate::processes::ProcessSettings>, String>
    {
        let mut child = std::collections::BTreeMap::new();
        if self
            .settings
            .processes
            .get(&MagicSources::ID)
            .and_then(|s| s.controls.as_ref())
            .is_some()
        {
            let mut sources = self.controls::<MagicSources>()?;
            sources.requests.clear();
            sources.pins.clear();
            child.insert(
                MagicSources::ID,
                crate::processes::ProcessSettings {
                    roll: 0,
                    controls: Some(serde_json::to_value(sources).map_err(|e| e.to_string())?),
                },
            );
        }
        // A refined region keeps each craft's strength and extent, not the parent's
        // protected ground or requests.
        for craft in [
            FireCraft::ID,
            AuroraCraft::ID,
            PressureCraft::ID,
            SaltCraft::ID,
            GreenwoodCraft::ID,
            VeilCraft::ID,
            BarrowCraft::ID,
            HallowedCraft::ID,
        ] {
            let Some(value) = self
                .settings
                .processes
                .get(&craft)
                .and_then(|s| s.controls.clone())
            else {
                continue;
            };
            let parent: CraftControls = serde_json::from_value(value).map_err(|e| e.to_string())?;
            let inherited = CraftControls {
                strength: parent.strength,
                extent: parent.extent,
                ..Default::default()
            };
            child.insert(
                craft,
                crate::processes::ProcessSettings {
                    roll: 0,
                    controls: Some(serde_json::to_value(inherited).map_err(|e| e.to_string())?),
                },
            );
        }
        Ok(child)
    }
    /// The stages after geology this map runs, in order, each with the owners it runs.
    pub fn process_stages(&self) -> Vec<(&'static str, Vec<ProcessId>)> {
        let mut stages: Vec<(&'static str, Vec<ProcessId>)> = vec![];
        for spec in ProcessId::after_geology() {
            if self.strategy(spec, false).is_none() && self.strategy(spec, true).is_none() {
                continue;
            }
            let id = spec.entry.key;
            match stages.last_mut() {
                Some((name, owners)) if *name == spec.stage => owners.push(id),
                _ => stages.push((spec.stage, vec![id])),
            }
        }
        stages
    }
    /// Maximum number of post-geology stages eligible to run given the parent map's
    /// completed products. Prevents refined children of an incomplete parent from silently
    /// generating later stages without parent products.
    pub fn parent_stage_limit(&self) -> usize {
        let stages = self.process_stages();
        let Some(parent) = self.parent else {
            return stages.len();
        };
        let mut allowed = 0;
        for (stage_name, owners) in &stages {
            let ready = match *stage_name {
                "Urban composition" | "Street composition" => {
                    parent.has_product(ProcessId::Settlements)
                }
                _ => owners.iter().all(|&id| {
                    let parent_runs = id.item().strategy(None, false, false).is_some()
                        || id.item().strategy(None, true, false).is_some();
                    !parent_runs || parent.has_product(id)
                }),
            };
            if !ready {
                break;
            }
            allowed += 1;
        }
        allowed
    }
    /// Every stage of this map in the order it runs, and whether it has been run.
    pub fn stages(&self) -> Vec<StageStatus> {
        let geology = StageStatus {
            name: if self.settings.local.is_some() {
                "Local geology"
            } else {
                "Continental geology"
            }
            .into(),
            owners: ProcessId::GEOLOGY.map(|p| p.owner().into()).into(),
            run: true,
        };
        let later = self
            .process_stages()
            .into_iter()
            .enumerate()
            .map(|(i, (name, owners))| StageStatus {
                name: name.into(),
                owners: owners.into_iter().map(|p| p.owner().into()).collect(),
                run: i < self.settings.through,
            });
        std::iter::once(geology).chain(later).collect()
    }
    /// The number of stages after geology that a change to `owner` leaves run: the stage
    /// that owns it stays, every later one returns to pending. Geology leaves none.
    pub fn reach_after_change(&self, owner: ProcessId) -> usize {
        let index = self
            .process_stages()
            .iter()
            .position(|(_, owners)| owners.contains(&owner));
        index.map_or(0, |i| (i + 1).min(self.settings.through))
    }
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
    /// Reuse each accepted product while its selected strategy, inputs, settings and roll agree.
    /// A scale without a strategy can still read the corresponding pinned parent revision.
    pub fn generate_processes(
        &self,
        k: &dyn SpatialKernel,
        candidate: &mut Candidate<Product>,
    ) -> Result<(), String> {
        let lineage = Lineage::of_world(self.settings.seed).refined(
            &serde_json::to_vec(&(self.frame, self.footprint)).map_err(|e| e.to_string())?,
        );
        let mut run = CandidateInputs {
            lineage,
            climate: None,
            ecology: None,
        };
        let mut effective_height = None;
        let district = self.captured_district(k)?;
        let stages = self.process_stages();
        for spec in ProcessId::after_geology() {
            let id = spec.entry.key;
            let stage = stages.iter().position(|(name, _)| *name == spec.stage);
            let parent_id = self.parent.and_then(|g| g.revision_id(id));
            let Some(strategy) = self.strategy(spec, district) else {
                if let Some(parent) = self.parent {
                    inherit_parent_product(parent, candidate, id);
                }
                continue;
            };
            // Generation pauses after each stage; a stage not yet run has no products.
            if stage.is_none_or(|i| i >= self.settings.through) {
                candidate.withdraw(id);
                continue;
            }
            if spec.on_worked_ground {
                effective_height = ensure_effective_height(k, &mut candidate.checkpoint, id)?;
            }
            let settings = self.settings.processes.get(&id);
            let seed = Chance::named(self.settings.seed, id.owner())
                .about(&lineage.area.to_bytes())
                .nth(settings.map_or(0, |s| s.roll) as i32)
                .seed() as u32;
            let mut instructions = lineage.made(
                id.owner().as_bytes(),
                &serde_json::to_vec(&(
                    self.settings.scale,
                    self.settings.geography,
                    self.settings.local,
                    settings.and_then(|s| s.controls.as_ref()),
                ))
                .map_err(|e| e.to_string())?,
            );
            let declarations: Vec<_> = self
                .settings
                .instructions
                .declarations
                .iter()
                .filter(|d| d.outcome.owner() == id)
                .collect();
            if !declarations.is_empty() {
                let bytes = serde_json::to_vec(&declarations).map_err(|e| e.to_string())?;
                instructions = atlas_map::Id::v5(instructions, &bytes);
            }
            let inherited_working_land = (id == Cover::ID && self.settings.local.is_some())
                .then(|| self.parent?.revision_id(WorkingLand::ID))
                .flatten();
            let inputs: Vec<_> = parent_id
                .into_iter()
                .chain(inherited_working_land)
                .chain(
                    spec.reads
                        .iter()
                        .filter_map(|&owner| match (owner, effective_height) {
                            (ProcessId::Elevation, Some(id)) => Some(id),
                            _ => candidate.checkpoint.revision_id(owner),
                        }),
                )
                .collect();
            if candidate.checkpoint.origin_of(id).is_some_and(|o| {
                o.strategy == strategy
                    && o.seed == u64::from(seed)
                    && o.instructions == instructions
                    && o.inputs == inputs
            }) {
                continue;
            }
            // Fault in ONLY the upstream products this process declares among its reads.
            candidate.checkpoint.ensure_reads_for(id)?;
            if matches!(id, Thermal::ID | Ocean::ID | Wind::ID | Moisture::ID) {
                candidate.checkpoint.ensure_geology_loaded()?;
            }
            let outcome = self
                .produce_outcome(k, &candidate.checkpoint, id, u64::from(seed), &mut run)
                .map_err(|err| format!("{} ({strategy}): {err}", spec.entry.name))?;
            let notices = outcome_notices(&outcome);
            let origin = Origin {
                owner: id.owner().into(),
                producer: id.owner().into(),
                strategy: strategy.into(),
                seed: u64::from(seed),
                instructions,
                inputs,
                notices,
                change: Change::Whole,
                base: None,
                cause: None,
            };
            candidate.install(
                vec![Revision::create(
                    origin,
                    Product::Geography(Arc::new(outcome)),
                )?],
                |_| Ok(()),
            )?;
        }
        Ok(())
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
    use crate::geology::Settings;

    fn stage(settings: &Settings) -> Stage<'_> {
        Stage {
            frame: atlas_map::Bounds(0., 0., 1e6, 5e5),
            footprint: None,
            parent: None,
            settings,
        }
    }

    #[test]
    fn a_world_lists_geology_then_its_later_stages_in_order_and_pauses_after_geology() {
        let settings = Settings::default();
        let stages = stage(&settings).stages();
        let names: Vec<_> = stages.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names[..4],
            [
                "Continental geology",
                "Magic foundations",
                "Climate",
                "Hydrology"
            ]
        );
        assert!(!names.contains(&"Street composition"), "{names:?}");
        assert!(stages[0].run);
        assert!(stages[1..].iter().all(|s| !s.run));
    }

    #[test]
    fn a_change_keeps_its_own_stage_and_returns_later_stages_to_pending() {
        let settings = Settings {
            through: 5,
            ..Default::default()
        };
        let s = stage(&settings);
        // Climate is the second stage after geology.
        assert_eq!(s.reach_after_change(Wind::ID), 2);
        assert_eq!(s.reach_after_change(ProcessId::LandmassTopology), 0);
        // A stage not yet run leaves the reach as it was.
        let early = Settings {
            through: 1,
            ..Default::default()
        };
        assert_eq!(stage(&early).reach_after_change(Biomes::ID), 1);
    }

    #[test]
    fn geology_products_precede_all_post_geology_processes() {
        let first_later = ProcessId::after_geology().next().unwrap().entry.key;
        assert!(ProcessId::GEOLOGY.iter().all(|&g| g < first_later));
        assert!(WaterNetwork::ID < NaturalRegions::ID);
        assert!(Soils::ID > NaturalRegions::ID);
    }

    #[test]
    fn geographic_amendments_skip_targets_whose_stage_has_not_run() {
        let k = atlas_gis::geometry::NativeGeos::new(0.01).unwrap();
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

    #[test]
    fn parent_stage_limit_caps_child_progression_to_completed_parent_stages() {
        let dummy_rev = |owner: ProcessId| {
            std::sync::Arc::new(
                crate::stage::Revision::create(
                    crate::stage::Origin {
                        notices: Default::default(),
                        owner: owner.owner().into(),
                        producer: owner.owner().into(),
                        strategy: "test".into(),
                        seed: 1,
                        instructions: atlas_map::Id::NIL,
                        inputs: vec![],
                        base: None,
                        cause: None,
                        change: crate::stage::Change::Whole,
                    },
                    crate::geology::Product::Geography(std::sync::Arc::new(Outcome::Past(
                        WorldPast::default(),
                    ))),
                )
                .unwrap(),
            )
        };
        let settings = Settings::default();
        // World (no parent): all stages eligible.
        let world_stage = stage(&settings);
        assert_eq!(
            world_stage.parent_stage_limit(),
            world_stage.process_stages().len()
        );

        // Geology-only parent: child cannot advance past Geology (limit == 0).
        let mut parent = Geology::default();
        let child = Stage {
            frame: atlas_map::Bounds(0., 0., 200_000., 200_000.),
            footprint: None,
            parent: Some(&parent),
            settings: &settings,
        };
        assert_eq!(child.parent_stage_limit(), 0);

        // Parent completes Magic foundations: child limit advances to 1.
        parent.products.insert(
            ProcessId::MagicSources.owner().into(),
            dummy_rev(ProcessId::MagicSources),
        );
        let child = Stage {
            frame: atlas_map::Bounds(0., 0., 200_000., 200_000.),
            footprint: None,
            parent: Some(&parent),
            settings: &settings,
        };
        assert_eq!(child.parent_stage_limit(), 1);

        // Parent also completes Climate: child limit advances to 2.
        for id in [
            ProcessId::WorldPast,
            ProcessId::Wind,
            ProcessId::OceanCirculation,
            ProcessId::Temperature,
            ProcessId::Moisture,
        ] {
            parent.products.insert(id.owner().into(), dummy_rev(id));
        }
        let child = Stage {
            frame: atlas_map::Bounds(0., 0., 200_000., 200_000.),
            footprint: None,
            parent: Some(&parent),
            settings: &settings,
        };
        assert_eq!(child.parent_stage_limit(), 2);
    }
}
