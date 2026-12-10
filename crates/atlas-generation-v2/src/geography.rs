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
    processes::{ProcessPanel, ProcessSpec, PROCESSES},
    stage::{Candidate, Change, Origin, ProcessFeature, Revision},
    street::{
        AccessNetwork, HoldingControls, Holdings, LocalWorks, Premises, PremisesControls,
        ServiceControls, StreetControls,
    },
    urban::{CityLayout, CityProgram, LayoutControls, ProgramControls},
};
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

fn is_earthwork_owner(id: &str) -> bool {
    matches!(
        id,
        "rivers-lakes"
            | "magic-fire"
            | "magic-aurora"
            | "magic-pressure"
            | "magic-salt"
            | "magic-greenwood"
            | "magic-veil"
            | "magic-barrows"
            | "magic-hallowed"
            | "settlements"
            | "regional-ways"
            | "city-layout"
            | "street-layout"
            | "local-holdings"
            | "local-works"
    )
}

fn ensure_effective_height(
    k: &dyn SpatialKernel,
    checkpoint: &mut Geology,
    spec_id: &str,
) -> Result<Option<atlas_map::Id>, String> {
    for prev in PROCESSES.iter().take_while(|p| p.id != spec_id) {
        if checkpoint.has_product(prev.id) && is_earthwork_owner(prev.id) {
            checkpoint.ensure_loaded(prev.id)?;
        }
    }
    checkpoint.ensure_loaded(crate::geology::HEIGHT)?;
    Ok(checkpoint
        .terrain_revisions(k)?
        .into_iter()
        .rfind(|r| order(&r.origin.producer) < order(spec_id))
        .map(|r| r.id))
}

fn inherit_parent_product(parent: &Geology, candidate: &mut Candidate<Product>, owner: &str) {
    if let Some(revision) = parent.products.get(owner) {
        candidate
            .checkpoint
            .products
            .insert(owner.into(), revision.clone());
        candidate.checkpoint.stored.remove(owner);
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

fn order(owner: &str) -> usize {
    PROCESSES
        .iter()
        .position(|p| p.id == owner)
        .expect("registered outcome owner")
}
/// Whether `prod_owner` runs before process index `cutoff`: geology products (not in
/// `PROCESSES`) always precede every post-geology process.
fn precedes(prod_owner: &str, cutoff: usize) -> bool {
    PROCESSES
        .iter()
        .position(|p| p.id == prod_owner)
        .is_none_or(|pos| pos < cutoff)
}
struct CandidateInputs {
    lineage: Lineage,
    climate: Option<crate::climate::ClimateDomain>,
    ecology: Option<living::EcologyCache>,
}

/// Each owner selects its own serializable representation and authoring controls.
pub trait Owned: Sized {
    const ID: &'static str;
    type Controls: Default + Serialize + DeserializeOwned;
    fn get(checkpoint: &Geology) -> Option<&Self>;
    fn require(checkpoint: &Geology) -> Result<&Self, String> {
        Self::get(checkpoint).ok_or_else(|| format!("Missing upstream revision for {}", Self::ID))
    }
}

macro_rules! outcomes {
    ($($variant:ident($ty:ty, $controls:ty) => $id:literal),+ $(,)?) => {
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
            const ID: &'static str = $id;
            type Controls = $controls;
            fn get(checkpoint: &Geology) -> Option<&Self> {
                match &checkpoint.products.get($id)?.value {
                    Product::Geography(product) => match product.as_ref() {
                        Outcome::$variant(value) => Some(value),
                        _ => None,
                    },
                    _ => None,
                }
            }
        })+
        fn defaults(owner: &str) -> Result<Value, String> {
            match owner {
                $($id => serde_json::to_value(<$controls>::default()).map_err(|e| e.to_string()),)+
                _ => Err(format!("Unknown generation process {owner}")),
            }
        }
        pub fn canonical_controls(owner: &str, value: Value) -> Result<Value, String> {
            match owner {
                $($id => serde_json::from_value::<$controls>(value)
                    .and_then(serde_json::to_value).map_err(|e| format!("{} settings: {e}", $id)),)+
                _ => Err(format!("Unknown generation process {owner}")),
            }
        }
    };
}
outcomes! {
    Sources(MagicSources, SourceControls) => "magic-sources",
    Past(WorldPast, PastControls) => "world-past",
    Temperature(Thermal, ThermalControls) => "temperature",
    Currents(Ocean, CurrentControls) => "ocean-circulation",
    Wind(Wind, WindControls) => "wind",
    Moisture(Moisture, MoistureControls) => "moisture",
    Ice(IceGeography, IceControls) => "ice",
    Drainage(WaterNetwork, WaterControls) => "rivers-lakes",
    Families(LanguageFamilies, LanguageControls) => "language-families",
    Fire(FireCraft, CraftControls) => "magic-fire",
    Aurora(AuroraCraft, CraftControls) => "magic-aurora",
    Pressure(PressureCraft, CraftControls) => "magic-pressure",
    Salt(SaltCraft, CraftControls) => "magic-salt",
    Regions(NaturalRegions, RegionControls) => "natural-regions",
    Soils(Soils, SoilControls) => "soils",
    Biomes(Biomes, BiomeControls) => "biomes",
    Greenwood(GreenwoodCraft, CraftControls) => "magic-greenwood",
    Veil(VeilCraft, CraftControls) => "magic-veil",
    Biota(Biota, BiotaControls) => "biogeography",
    Cover(Cover, CoverControls) => "surface-cover",
    Fauna(Wildlife, FaunaControls) => "fauna",
    Resources(Resources, ResourceControls) => "resources",
    Chronicle(WorldChronicle, ChronicleControls) => "world-chronicle",
    Settlements(Settlements, SettlementControls) => "settlements",
    WorkingLand(WorkingLand, LandUseControls) => "productive-land",
    Economy(Economy, EconomyControls) => "economy",
    Cultures(Cultures, CultureControls) => "cultures",
    Realms(Realms, RealmControls) => "realms",
    Ways(RegionalWays, WayControls) => "regional-ways",
    Places(RegionalPlaces, PlaceControls) => "regional-places",
    Barrows(BarrowCraft, CraftControls) => "magic-barrows",
    Hallowed(HallowedCraft, CraftControls) => "magic-hallowed",
    Notables(Notables, NotableControls) => "notables",
    CityProgram(CityProgram, ProgramControls) => "city-program",
    CityLayout(CityLayout, LayoutControls) => "city-layout",
    Streets(AccessNetwork, StreetControls) => "street-layout",
    Holdings(Holdings, HoldingControls) => "local-holdings",
    Premises(Premises, PremisesControls) => "premises",
    Services(LocalWorks, ServiceControls) => "local-works",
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
    ) -> Result<std::collections::BTreeMap<String, crate::processes::ProcessSettings>, String> {
        let mut child = std::collections::BTreeMap::new();
        if self
            .settings
            .processes
            .get(MagicSources::ID)
            .and_then(|s| s.controls.as_ref())
            .is_some()
        {
            let mut sources = self.controls::<MagicSources>()?;
            sources.requests.clear();
            sources.pins.clear();
            child.insert(
                MagicSources::ID.into(),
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
                .get(craft)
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
                craft.into(),
                crate::processes::ProcessSettings {
                    roll: 0,
                    controls: Some(serde_json::to_value(inherited).map_err(|e| e.to_string())?),
                },
            );
        }
        Ok(child)
    }
    /// The stages after geology this map runs, in order, each with the owners it runs.
    pub fn process_stages(&self) -> Vec<(&'static str, Vec<&'static str>)> {
        let mut stages: Vec<(&'static str, Vec<&'static str>)> = vec![];
        for spec in PROCESSES {
            if self.strategy(spec, false).is_none() && self.strategy(spec, true).is_none() {
                continue;
            }
            match stages.last_mut() {
                Some((name, owners)) if *name == spec.stage => owners.push(spec.id),
                _ => stages.push((spec.stage, vec![spec.id])),
            }
        }
        stages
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
            owners: [
                crate::geology::LAND,
                crate::geology::ROCK,
                crate::geology::FORMS,
                crate::geology::HEIGHT,
            ]
            .map(String::from)
            .into(),
            run: true,
        };
        let later = self
            .process_stages()
            .into_iter()
            .enumerate()
            .map(|(i, (name, owners))| StageStatus {
                name: name.into(),
                owners: owners.into_iter().map(String::from).collect(),
                run: i < self.settings.through,
            });
        std::iter::once(geology).chain(later).collect()
    }
    /// The number of stages after geology that a change to `owner` leaves run: the stage
    /// that owns it stays, every later one returns to pending. Geology leaves none.
    pub fn reach_after_change(&self, owner: &str) -> usize {
        let index = self
            .process_stages()
            .iter()
            .position(|(_, owners)| owners.contains(&owner));
        index.map_or(0, |i| (i + 1).min(self.settings.through))
    }
    fn strategy(&self, spec: &ProcessSpec, district: bool) -> Option<&'static str> {
        spec.strategy(
            self.settings.local,
            self.parent.is_some() || self.settings.instructions.adopted_region,
            district,
        )
    }
    pub fn panels(&self, g: &Geology) -> Result<Vec<ProcessPanel>, String> {
        PROCESSES
            .iter()
            .filter_map(|spec| {
                let origin = g.origin_of(spec.id)?;
                let strategy = [false, true]
                    .into_iter()
                    .filter_map(|district| self.strategy(spec, district))
                    .find(|&s| s == origin.strategy)?;
                let controls = self
                    .settings
                    .processes
                    .get(spec.id)
                    .and_then(|s| s.controls.clone());
                Some(
                    controls
                        .map_or_else(|| defaults(spec.id), Ok)
                        .map(|controls| ProcessPanel {
                            owner: spec.id.into(),
                            name: spec.name.into(),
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
            .get(T::ID)
            .and_then(|s| s.controls.as_ref())
        {
            Some(value) => serde_json::from_value(value.clone())
                .map_err(|e| format!("{} controls: {e}", T::ID)),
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
        for spec in PROCESSES {
            let stage = stages.iter().position(|(name, _)| *name == spec.stage);
            let parent_id = self.parent.and_then(|g| g.revision_id(spec.id));
            let Some(strategy) = self.strategy(spec, district) else {
                if let Some(parent) = self.parent {
                    inherit_parent_product(parent, candidate, spec.id);
                }
                continue;
            };
            // Generation pauses after each stage; a stage not yet run has no products.
            if stage.is_none_or(|i| i >= self.settings.through) {
                candidate.withdraw(spec.id);
                continue;
            }
            if matches!(
                spec.id,
                "rivers-lakes"
                    | "magic-manifestations"
                    | "soils"
                    | "city-program"
                    | "local-holdings"
                    | "local-works"
            ) {
                effective_height = ensure_effective_height(k, &mut candidate.checkpoint, spec.id)?;
            }
            let settings = self.settings.processes.get(spec.id);
            let seed = Chance::named(self.settings.seed, spec.id)
                .about(&lineage.area.to_bytes())
                .nth(settings.map_or(0, |s| s.roll) as i32)
                .seed() as u32;
            let mut instructions = lineage.made(
                spec.id.as_bytes(),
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
                .filter(|d| d.outcome.owner() == spec.id)
                .collect();
            if !declarations.is_empty() {
                let bytes = serde_json::to_vec(&declarations).map_err(|e| e.to_string())?;
                instructions = atlas_map::Id::v5(instructions, &bytes);
            }
            let inherited_working_land = (spec.id == Cover::ID && self.settings.local.is_some())
                .then(|| self.parent?.revision_id(WorkingLand::ID))
                .flatten();
            let inputs: Vec<_> = parent_id
                .into_iter()
                .chain(inherited_working_land)
                .chain(
                    spec.reads
                        .iter()
                        .filter_map(|owner| match (*owner, effective_height) {
                            (crate::geology::HEIGHT, Some(id)) => Some(id),
                            _ => candidate.checkpoint.revision_id(owner),
                        }),
                )
                .collect();
            if candidate.checkpoint.origin_of(spec.id).is_some_and(|o| {
                o.strategy == strategy
                    && o.seed == u64::from(seed)
                    && o.instructions == instructions
                    && o.inputs == inputs
            }) {
                continue;
            }
            // Fault in ONLY the upstream products declared in `ProcessSpec::reads` for this process.
            candidate.checkpoint.ensure_reads_for(spec.id)?;
            if matches!(spec.id, Thermal::ID | Ocean::ID | Wind::ID | Moisture::ID) {
                candidate.checkpoint.ensure_geology_loaded()?;
            }
            let outcome = self
                .produce_outcome(k, &candidate.checkpoint, spec.id, u64::from(seed), &mut run)
                .map_err(|err| format!("{} ({strategy}): {err}", spec.name))?;
            let notices = outcome_notices(&outcome);
            let origin = Origin {
                owner: spec.id.into(),
                producer: spec.id.into(),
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
        id: &str,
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
            _ => Err(format!("Missing owner implementation for {id}")),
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
        assert_eq!(s.reach_after_change(crate::geology::LAND), 0);
        // A stage not yet run leaves the reach as it was.
        let early = Settings {
            through: 1,
            ..Default::default()
        };
        assert_eq!(stage(&early).reach_after_change(Biomes::ID), 1);
    }

    #[test]
    fn geology_products_precede_all_post_geology_processes() {
        assert!(precedes(crate::geology::LAND, 0));
        assert!(precedes(crate::geology::HEIGHT, 0));
        let eco = order(NaturalRegions::ID);
        assert!(precedes(WaterNetwork::ID, eco));
        assert!(!precedes(Soils::ID, eco));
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
                owner: WorkingLand::ID.into(),
                producer: WorkingLand::ID.into(),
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
            .insert(WorkingLand::ID.into(), std::sync::Arc::new(rev));
        // Cover has not run yet (geology-only stage): must return empty, not panic.
        let revisions = g.geographic_amendments(&k, None).unwrap();
        assert!(revisions.is_empty());
    }
}
