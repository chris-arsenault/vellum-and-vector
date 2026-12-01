//! Later outcome owners share the candidate, lineage and parent revisions used by geology.
use crate::{
    chance::Chance,
    civilization::{
        CultureControls, Cultures, Economy, EconomyControls, LandUseControls, PlaceControls,
        RealmControls, Realms, RegionalPlaces, RegionalWays, SettlementControls, Settlements,
        WayControls, WorkingLand,
    },
    climate::{
        CurrentControls, Moisture, MoistureControls, Ocean, Thermal, ThermalControls, Wind,
        WindControls,
    },
    ecology::{
        BiomeControls, Biomes, Cover, CoverControls, ResourceControls, Resources, SoilControls,
        Soils,
    },
    geology::{Geology, Product, Stage},
    hydrology::{IceControls, IceGeography, WaterControls, WaterNetwork},
    magic_foundations::{MagicSources, SourceControls},
    manifestations::{ManifestationControls, Manifestations},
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
mod living;
mod local;
mod physical;
mod provenance;
mod society;

fn order(owner: &str) -> usize {
    PROCESSES
        .iter()
        .position(|p| p.id == owner)
        .expect("registered outcome owner")
}
struct CandidateInputs {
    lineage: Lineage,
    climate: Option<physical::ClimateInputs>,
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
    Temperature(Thermal, ThermalControls) => "temperature",
    Currents(Ocean, CurrentControls) => "ocean-circulation",
    Wind(Wind, WindControls) => "wind",
    Moisture(Moisture, MoistureControls) => "moisture",
    Ice(IceGeography, IceControls) => "ice",
    Drainage(WaterNetwork, WaterControls) => "rivers-lakes",
    Manifestations(Manifestations, ManifestationControls) => "magic-manifestations",
    Soils(Soils, SoilControls) => "soils",
    Biomes(Biomes, BiomeControls) => "biomes",
    Cover(Cover, CoverControls) => "surface-cover",
    Resources(Resources, ResourceControls) => "resources",
    Settlements(Settlements, SettlementControls) => "settlements",
    WorkingLand(WorkingLand, LandUseControls) => "productive-land",
    Economy(Economy, EconomyControls) => "economy",
    Cultures(Cultures, CultureControls) => "cultures",
    Realms(Realms, RealmControls) => "realms",
    Ways(RegionalWays, WayControls) => "regional-ways",
    Places(RegionalPlaces, PlaceControls) => "regional-places",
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
            Self::Temperature(_) | Self::Moisture(_) => vec![],
            Self::Currents(x) => x.features(),
            Self::Wind(x) => x.features(),
            Self::Ice(x) => x.features(),
            Self::Drainage(x) => x.features(),
            Self::Manifestations(x) => x.features(),
            Self::Soils(x) => x.features(),
            Self::Biomes(x) => x.features(),
            Self::Cover(x) => x.features(),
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
        if self
            .settings
            .processes
            .get(Manifestations::ID)
            .and_then(|s| s.controls.as_ref())
            .is_some()
        {
            let inherited = ManifestationControls {
                domains: self.controls::<Manifestations>()?.domains,
                ..Default::default()
            };
            child.insert(
                Manifestations::ID.into(),
                crate::processes::ProcessSettings {
                    roll: 0,
                    controls: Some(serde_json::to_value(inherited).map_err(|e| e.to_string())?),
                },
            );
        }
        Ok(child)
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
                let revision = g.products.get(spec.id)?;
                let strategy = [false, true]
                    .into_iter()
                    .filter_map(|district| self.strategy(spec, district))
                    .find(|&s| s == revision.origin.strategy)?;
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
                            notices: revision.origin.notices.values().cloned().collect(),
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
        };
        let mut effective_height = None;
        let district = self.captured_district(k)?;
        for spec in PROCESSES {
            if matches!(
                spec.id,
                "rivers-lakes"
                    | "magic-manifestations"
                    | "soils"
                    | "city-program"
                    | "local-holdings"
                    | "local-works"
            ) {
                effective_height = candidate
                    .checkpoint
                    .terrain_revisions(k)?
                    .into_iter()
                    .rfind(|r| order(&r.origin.producer) < order(spec.id))
                    .map(|r| r.id);
            }
            let parent = self.parent.and_then(|g| g.products.get(spec.id));
            let Some(strategy) = self.strategy(spec, district) else {
                if let Some(revision) = parent {
                    candidate
                        .checkpoint
                        .products
                        .insert(spec.id.into(), revision.clone());
                }
                continue;
            };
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
                .then(|| self.parent?.products.get(WorkingLand::ID))
                .flatten();
            let inputs: Vec<_> = parent
                .iter()
                .map(|r| r.id)
                .chain(inherited_working_land.map(|r| r.id))
                .chain(
                    spec.reads
                        .iter()
                        .filter_map(|owner| match (*owner, effective_height) {
                            (crate::geology::HEIGHT, Some(id)) => Some(id),
                            _ => candidate.checkpoint.products.get(*owner).map(|r| r.id),
                        }),
                )
                .collect();
            if candidate.checkpoint.products.get(spec.id).is_some_and(|r| {
                r.origin.strategy == strategy
                    && r.origin.seed == u64::from(seed)
                    && r.origin.instructions == instructions
                    && r.origin.inputs == inputs
            }) {
                continue;
            }
            let outcome = self
                .produce_outcome(k, &candidate.checkpoint, spec.id, u64::from(seed), &mut run)
                .map_err(|err| format!("{} ({strategy}): {err}", spec.name))?;
            let notices = match &outcome {
                Outcome::Sources(s) => s
                    .notices
                    .iter()
                    .map(|n| (n.request, n.reason.clone()))
                    .collect(),
                Outcome::Manifestations(s) => s.notices.clone(),
                Outcome::Drainage(s) => s.notices.clone(),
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
            };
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
        match id {
            MagicSources::ID => Ok(Outcome::Sources(MagicSources::generate(
                k,
                g.terrain()?,
                seed,
                &self.controls::<MagicSources>()?,
                self.parent.and_then(MagicSources::get),
            )?)),
            Thermal::ID | Ocean::ID | Wind::ID | Moisture::ID => {
                if run.climate.is_none() {
                    run.climate = Some(physical::ClimateInputs::new(k, g, self.settings.scale)?);
                }
                run.climate.as_ref().unwrap().generate(k, self, g, id, seed)
            }
            IceGeography::ID | WaterNetwork::ID => self.water(k, g, id, seed, lineage),
            Manifestations::ID => living::manifestations(k, self, g, seed),
            Soils::ID | Biomes::ID | Cover::ID | Resources::ID => {
                living::ecology(k, self, g, id, seed, lineage)
            }
            Settlements::ID
            | WorkingLand::ID
            | Economy::ID
            | Cultures::ID
            | Realms::ID
            | RegionalWays::ID
            | RegionalPlaces::ID => society::civilization(k, self, g, id, seed, lineage),
            CityProgram::ID
            | CityLayout::ID
            | AccessNetwork::ID
            | Holdings::ID
            | Premises::ID
            | LocalWorks::ID => self.local_outcome(k, g, id, seed, lineage),
            _ => Err(format!("Missing owner implementation for {id}")),
        }
    }
}
