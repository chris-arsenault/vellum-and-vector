use crate::{
    continents::{CoastControls, Continents, Landmass},
    elevation::{HeightAnchor, Terrain},
    landforms::{Form, FormControls, Landforms},
    processes::ProcessId,
    spatial::valid,
    stage::{Candidate, Change, Checkpoint, Origin, Revision},
    structure::{Province, Structure, StructureControls},
};
use atlas_catalogue::Closed;
use atlas_map::{spatial::SpatialKernel, Bounds, Id};
use atlas_publication::identity::Lineage;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use ProcessId::{Elevation, GeologicalProvinces, LandformDefinitions, LandmassTopology};
/// Local geology shares its owners across outdoor map kinds. Ground and street
/// publications keep the creator's chosen hex size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum LocalScale {
    City,
    Street {
        hex_size: atlas_publication::profile::HexSize,
    },
    Ground {
        hex_size: atlas_publication::profile::HexSize,
    },
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Instructions {
    pub declarations: Vec<crate::intent::GeographicIntent>,
    /// Instructions carried by the captured parent products, already realized at parent scale.
    pub inherited: Vec<crate::intent::GeographicIntent>,
    pub adopted_coasts: Option<atlas_map::MapRef>,
    pub adopted_region: bool,
    pub land: Vec<Arc<Landmass>>,
    pub provinces: Vec<Arc<Province>>,
    pub forms: Vec<Arc<Form>>,
    pub heights: Vec<HeightAnchor>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Per-owner rerolls and authoring settings for stages downstream of geology.
    pub processes: std::collections::BTreeMap<ProcessId, crate::processes::ProcessSettings>,
    pub scale: crate::scale::Scale,
    #[serde(default)]
    pub geography: Option<crate::scale::Geography>,
    pub local: Option<LocalScale>,
    pub seed: i32,
    pub rolls: [u32; 4],
    pub coasts: CoastControls,
    pub structure: StructureControls,
    pub landforms: FormControls,
    pub roughness: f64,
    pub instructions: Instructions,
    /// How many stages after geology have been run. Generation pauses after each
    /// stage; a stage beyond this has no products until it is run.
    pub through: usize,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            through: 0,
            processes: Default::default(),
            local: None,
            scale: Default::default(),
            geography: Some(Default::default()),
            seed: 42,
            rolls: [0; 4],
            coasts: Default::default(),
            structure: Default::default(),
            landforms: Default::default(),
            roughness: 0.65,
            instructions: Default::default(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Product {
    Land(Arc<Continents>),
    Rock(Arc<Structure>),
    Forms(Arc<Landforms>),
    Height(Arc<Terrain>),
    Geography(Arc<crate::geography::Outcome>),
}
pub type Geology = Checkpoint<Product>;

/// Parent product owners read by `owner` when `owner` runs or inherits on a child map.
pub fn parent_reads_of(owner: ProcessId, local: Option<LocalScale>) -> Vec<ProcessId> {
    use ProcessId as P;
    match owner {
        P::LandmassTopology => {
            if local.is_some() {
                vec![P::LandmassTopology]
            } else {
                vec![
                    P::LandmassTopology,
                    P::GeologicalProvinces,
                    P::Elevation,
                    P::MagicPressure,
                    P::MagicAurora,
                ]
            }
        }
        P::GeologicalProvinces => vec![P::GeologicalProvinces],
        P::LandformDefinitions => {
            if local.is_some() {
                vec![
                    P::LandmassTopology,
                    P::GeologicalProvinces,
                    P::LandformDefinitions,
                    P::Elevation,
                ]
            } else {
                vec![P::LandformDefinitions, P::Elevation]
            }
        }
        P::Elevation => {
            let mut deps = vec![P::Elevation];
            for facts in P::after_geology() {
                if facts.earthworks {
                    deps.push(facts.entry.key);
                }
            }
            deps
        }
        P::Biogeography => vec![P::Biogeography, P::NaturalRegions],
        P::SurfaceCover if local.is_some() => {
            vec![P::SurfaceCover, P::ProductiveLand, P::Settlements]
        }
        P::StreetLayout | P::LocalHoldings | P::Premises | P::LocalWorks => {
            let mut deps = vec![P::CityLayout];
            if let Some(pr) = owner.item().parent_read {
                if !deps.contains(&pr) {
                    deps.push(pr);
                }
            }
            deps
        }
        other => match other.item().parent_read {
            Some(pr) => vec![pr],
            None => vec![other],
        },
    }
}
pub struct FormAmendment<'a> {
    pub producer: &'a str,
    pub base: Id,
    pub cause: Id,
    pub instructions: Id,
}
/// Adopt an edited landform and revise its dependent terrain together. The caller
/// can discard the candidate without touching either accepted product.
pub fn amend_form(
    candidate: &mut Candidate<Product>,
    replacement: Form,
    amendment: FormAmendment<'_>,
) -> Result<Bounds, String> {
    let g = &candidate.checkpoint;
    if g.products.get(LandformDefinitions.owner()).map(|p| p.id) != Some(amendment.base) {
        return Err("The landform amendment is based on an earlier product".into());
    }
    let mut forms = (**g.forms()?).clone();
    let slot = forms
        .forms
        .iter_mut()
        .find(|f| f.id == replacement.id)
        .ok_or("Unknown landform")?;
    if slot.pinned && amendment.producer != "author" {
        return Err("The landform has an explicit author pin".into());
    }
    let a = slot.support();
    let b = replacement.support();
    let support = Bounds(a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3));
    *slot = Arc::new(replacement);
    let forms = Arc::new(forms);
    let revise = |owner: ProcessId| {
        let previous = &g.products[owner.owner()];
        Origin {
            producer: amendment.producer.into(),
            base: Some(previous.id),
            cause: Some(amendment.cause),
            change: Change::Local(support),
            ..previous.origin.clone()
        }
    };
    let form_revision = Revision::create(
        Origin {
            instructions: amendment.instructions,
            ..revise(LandformDefinitions)
        },
        Product::Forms(forms.clone()),
    )?;
    let mut elevation = revise(Elevation);
    for input in &mut elevation.inputs {
        if *input == g.products[LandformDefinitions.owner()].id {
            *input = form_revision.id;
        }
    }
    let terrain = Terrain {
        forms,
        ..(**g.terrain()?).clone()
    };
    let height_revision = Revision::create(elevation, Product::Height(Arc::new(terrain)))?;
    candidate.install(vec![form_revision, height_revision], |products| {
        if !products[Elevation.owner()]
            .origin
            .inputs
            .contains(&products[LandformDefinitions.owner()].id)
        {
            return Err("Terrain must consume the edited landform revision".into());
        }
        Ok(())
    })?;
    Ok(support)
}
impl Geology {
    fn value(&self, key: ProcessId) -> Result<&Product, String> {
        self.products
            .get(key.owner())
            .map(|r| &r.value)
            .ok_or_else(|| format!("Missing geology product {}", key.owner()))
    }
    pub fn land(&self) -> Result<&Arc<Continents>, String> {
        match self.value(LandmassTopology)? {
            Product::Land(p) => Ok(p),
            _ => Err("Invalid land revision".into()),
        }
    }
    pub fn rock(&self) -> Result<&Arc<Structure>, String> {
        match self.value(GeologicalProvinces)? {
            Product::Rock(p) => Ok(p),
            _ => Err("Invalid structure revision".into()),
        }
    }
    pub fn forms(&self) -> Result<&Arc<Landforms>, String> {
        match self.value(LandformDefinitions)? {
            Product::Forms(p) => Ok(p),
            _ => Err("Invalid landform revision".into()),
        }
    }
    pub fn terrain(&self) -> Result<&Arc<Terrain>, String> {
        match self.value(Elevation)? {
            Product::Height(p) => Ok(p),
            _ => Err("Invalid elevation revision".into()),
        }
    }
    /// Number of products currently loaded into memory (excluding still-lazy manifest entries).
    pub fn loaded_count(&self) -> usize {
        self.products.len()
    }
    /// Restrict future lazy product faults on this checkpoint to chunks intersecting `bounds`.
    pub fn set_slice_bounds(&mut self, bounds: Bounds) {
        if let Some(backing) = self.backing.as_mut() {
            Arc::make_mut(backing).slice_bounds = Some(bounds);
        }
    }
    /// Fault in a single product revision from [`crate::store::ByteStore`] if it is still lazy.
    pub fn ensure_loaded(&mut self, process: ProcessId) -> Result<(), String> {
        let owner = process.owner();
        if self.products.contains_key(owner) {
            return Ok(());
        }
        let Some(stored) = self.stored.get(owner).cloned() else {
            return Ok(());
        };
        let backing = self
            .backing
            .clone()
            .ok_or_else(|| format!("Missing ByteStore backing for lazy product {owner}"))?;
        let reattach = if process == Elevation {
            self.ensure_loaded(LandmassTopology)?;
            self.ensure_loaded(GeologicalProvinces)?;
            self.ensure_loaded(LandformDefinitions)?;
            let sidecar =
                crate::store::products::geology_climate::parent_surface_key(&stored.pack.key);
            let has_sidecar = backing.store.exists(&sidecar)?;
            let parent = if has_sidecar {
                None
            } else {
                match &backing.parent_terrain {
                    Some(t) => Some(t.clone()),
                    None => match &backing.parent_terrain_loader {
                        Some(loader) => loader()?,
                        None => None,
                    },
                }
            };
            Some(crate::store::ledger::TerrainContext {
                continents: self.land()?.clone(),
                structure: self.rock()?.clone(),
                forms: self.forms()?.clone(),
                parent,
                slice_bounds: backing.slice_bounds,
            })
        } else {
            None
        };
        let rev = crate::store::ledger::load_product_pack(
            backing.store.clone(),
            &stored,
            backing.slice_bounds,
            reattach,
        )?;
        self.products.insert(owner.to_owned(), Arc::new(rev));
        self.stored.remove(owner);
        self.persisted.insert(owner.to_owned(), stored.pack.key);
        Ok(())
    }
    /// Ensure the four geology products are loaded.
    pub fn ensure_geology_loaded(&mut self) -> Result<(), String> {
        for owner in ProcessId::GEOLOGY {
            self.ensure_loaded(owner)?;
        }
        Ok(())
    }
    /// Load only the upstream products the process declares among its reads.
    pub fn ensure_reads_for(&mut self, owner: ProcessId) -> Result<(), String> {
        for &dep in owner.item().reads {
            self.ensure_loaded(dep)?;
        }
        Ok(())
    }
    /// Fault in every remaining lazy product (used before full-map GIS publication or preview).
    pub fn ensure_all_loaded(&mut self) -> Result<(), String> {
        let mut owners = ProcessId::GEOLOGY.to_vec();
        for key in self.stored.keys() {
            let owner = ProcessId::of(key)
                .ok_or_else(|| format!("Unknown generation product owner {key}"))?;
            if !owner.is_geology() {
                owners.push(owner);
            }
        }
        for owner in owners {
            self.ensure_loaded(owner)?;
        }
        Ok(())
    }
}
/// Where a parent's crafts remake its shores: steam where Fire meets Pressure on a
/// coast, a breach where Aurora meets it, crystal where Aurora's charged ice lies.
fn craft_shores(
    k: &dyn SpatialKernel,
    parent: &Geology,
    world: crate::scale::WorldFrame,
) -> Result<Option<crate::continents::CraftShores>, String> {
    use crate::crafts::{AuroraCraft, PressureCraft};
    use crate::geography::Owned;
    let pressure = PressureCraft::get(parent);
    let aurora = AuroraCraft::get(parent);
    let grounds = wonder_grounds(pressure.map(|c| &c.0), aurora.map(|c| &c.0));
    if grounds.is_empty() {
        return Ok(None);
    }
    crate::continents::CraftShores::new(k, &grounds, world).map(Some)
}

/// The ground each wonder works on a coast. Steam and a breach work where their meeting
/// wore the coast back: the meeting lies on the worn shore, inland of the coast the
/// continents drew, and the land it wore away reaches that coast. Crystal works wherever
/// Aurora's charged ice lies.
fn wonder_grounds<'a>(
    pressure: Option<&'a crate::crafts::CraftProduct>,
    aurora: Option<&'a crate::crafts::CraftProduct>,
) -> Vec<(
    crate::continents::coast_form::Wonder,
    &'a atlas_map::Geometry,
    f64,
)> {
    use crate::continents::coast_form::Wonder;
    use crate::crafts::{LandscapeKind, Reaction, WorldChange};
    let mut grounds = Vec::new();
    if let Some(p) = pressure {
        let meetings: std::collections::BTreeMap<Id, (Wonder, f64)> = p
            .meetings
            .iter()
            .filter_map(|m| match m.reaction {
                Reaction::SteamShore => Some((m.id, (Wonder::Steam, m.strength))),
                Reaction::BreachedCoast => Some((m.id, (Wonder::Breach, m.strength))),
                _ => None,
            })
            .collect();
        for change in &p.changes {
            if let WorldChange::Coast { cause, geometry } = change {
                if let Some(&(wonder, strength)) = meetings.get(cause) {
                    grounds.push((wonder, geometry, strength));
                }
            }
        }
    }
    for l in aurora.iter().flat_map(|c| &c.landscapes) {
        if l.kind == LandscapeKind::ChargedIce {
            grounds.push((Wonder::Crystal, &l.geometry, l.strength));
        }
    }
    grounds
}

/// Compact planning data. No geometry or numerical buffers leave this process.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inputs {
    pub frame: Bounds,
    pub world_frame: Bounds,
    pub seed: i32,
    pub rolls: [u32; 4],
    pub old_seed: Option<i32>,
    pub old_rolls: Option<[u32; 4]>,
    pub local: Option<&'static str>,
    pub parent: Option<std::collections::BTreeMap<ProcessId, Id>>,
    pub adopted_region: bool,
    pub adopted_revision: Option<Id>,
    pub instructions: std::collections::BTreeMap<ProcessId, Id>,
    pub base: std::collections::BTreeMap<ProcessId, Origin>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    World,
    Regional,
    Local,
    Adopted,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Kernel {
    Coast,
    Provinces,
    Forms {
        reference_prominence: f64,
        families: Vec<crate::resolution::FamilyKey>,
    },
    Relief {
        wavelength: f64,
        belt_width: Option<f64>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operation {
    pub kernel: Kernel,
    pub owner: ProcessId,
    pub source: Source,
    pub reads: Vec<ProcessId>,
    pub origin: Origin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub inherit: Vec<ProcessId>,
    pub operations: Vec<Operation>,
}

pub type Planner = fn(Inputs) -> Result<Plan, String>;

pub struct Stage<'a> {
    pub frame: Bounds,
    pub footprint: Option<&'a atlas_map::RegionGeometry>,
    pub parent: Option<&'a Geology>,
    pub settings: &'a Settings,
}
impl Stage<'_> {
    /// The identity of the author controls a geology process runs with.
    pub fn instruction(&self, process: ProcessId) -> Result<Id, String> {
        let s = self.settings;
        let pins = &s.instructions;
        let bytes = match process {
            LandmassTopology => serde_json::to_vec(&(
                &s.coasts,
                &pins.land,
                &pins.adopted_coasts,
                &self.great_cold()?,
            )),
            GeologicalProvinces => serde_json::to_vec(&(&s.structure, &pins.provinces)),
            LandformDefinitions => serde_json::to_vec(&(&s.landforms, &pins.forms)),
            _ => serde_json::to_vec(&(s.roughness, &pins.heights)),
        }
        .map_err(|e| e.to_string())?;
        let mut bytes = bytes;
        bytes.extend(
            serde_json::to_vec(&(s.scale, s.geography, s.local)).map_err(|e| e.to_string())?,
        );
        let declarations = pins
            .declarations
            .iter()
            .filter(|d| d.outcome.owner() == process)
            .collect::<Vec<_>>();
        if !declarations.is_empty() {
            bytes.extend(serde_json::to_vec(&declarations).map_err(|e| e.to_string())?);
        }
        let lineage = Lineage::of_world(s.seed).refined(
            &serde_json::to_vec(&(self.frame, self.footprint)).map_err(|e| e.to_string())?,
        );
        Ok(lineage.made(b"author controls", &bytes))
    }
    pub fn generate(
        &self,
        kernel: &dyn SpatialKernel,
        base: &Geology,
        previous_settings: Option<&Settings>,
        planner: Planner,
    ) -> Result<Candidate<Product>, String> {
        if !valid(self.frame) {
            return Err("Invalid geology frame".into());
        }
        let s = self.settings;
        s.geography.map(|g| g.validate()).transpose()?;
        if !s.roughness.is_finite() || s.roughness < 0. {
            return Err("Terrain roughness must be finite and nonnegative".into());
        }
        if ![
            s.structure.activity,
            s.structure.diversity,
            s.coasts.roughness,
            s.landforms.asymmetry,
            s.landforms.rarity,
            s.landforms.density,
        ]
        .iter()
        .all(|n| (0.0..=1.0).contains(n))
            || !(0.05..=1.).contains(&s.structure.spacing)
            || !s.structure.orientation.is_finite()
            || !(s.landforms.width > 0.
                && s.landforms.width.is_finite()
                && s.landforms.prominence > 0.
                && s.landforms.prominence.is_finite())
        {
            return Err("Choose valid geological controls for this candidate".into());
        }
        for pin in &s.instructions.heights {
            pin.validate()?;
        }
        let mut candidate = base.branch();
        let mut instructions = std::collections::BTreeMap::new();
        let mut prior = std::collections::BTreeMap::new();
        for owner in ProcessId::GEOLOGY {
            instructions.insert(owner, self.instruction(owner)?);
            if let Some(origin) = base.origin_of(owner) {
                prior.insert(owner, origin.clone());
            }
        }
        let plan = planner(Inputs {
            frame: self.frame,
            world_frame: self.world_frame()?,
            seed: s.seed,
            rolls: s.rolls,
            old_seed: previous_settings.map(|old| old.seed),
            old_rolls: previous_settings.map(|old| old.rolls),
            local: s.local.map(|kind| match kind {
                LocalScale::City => "city",
                LocalScale::Street { .. } => "street",
                LocalScale::Ground { .. } => "ground",
            }),
            parent: self.parent.map(|g| {
                ProcessId::ALL
                    .iter()
                    .filter_map(|&p| g.revision_id(p).map(|id| (p, id)))
                    .collect()
            }),
            adopted_region: s.instructions.adopted_region,
            adopted_revision: s.instructions.adopted_coasts.as_ref().map(|m| m.revision),
            instructions,
            base: prior,
        })?;
        for owner in plan.inherit {
            let key = owner.owner();
            let revision = if let Some(rev) = self.parent.and_then(|p| p.revision(owner)) {
                rev.clone()
            } else if let Some((parent, stored)) =
                self.parent.and_then(|p| p.stored.get(key).map(|s| (p, s)))
            {
                let backing = parent.backing.as_ref().ok_or_else(|| {
                    format!("Missing ByteStore backing for inherited geology {key}")
                })?;
                Arc::new(crate::store::ledger::load_product_pack(
                    backing.store.clone(),
                    stored,
                    backing.slice_bounds,
                    None,
                )?)
            } else {
                return Err("Missing inherited geology".into());
            };
            candidate.checkpoint.products.insert(key.into(), revision);
            candidate.checkpoint.stored.remove(key);
            candidate.checkpoint.persisted.remove(key);
        }
        for Operation {
            kernel: operation,
            owner,
            source,
            reads,
            mut origin,
        } in plan.operations
        {
            if !owner.is_geology() || origin.owner != owner.owner() || reads != owner.item().reads {
                return Err("Invalid geological operation".into());
            }
            for input in reads {
                candidate.checkpoint.ensure_loaded(input)?;
                origin.inputs.push(
                    candidate
                        .checkpoint
                        .revision_id(input)
                        .ok_or("Missing geology input")?,
                );
            }
            let mut value = self.produce(
                kernel,
                &candidate.checkpoint,
                operation,
                source,
                origin.seed,
            )?;
            origin.notices = self.realize_declarations(
                kernel,
                &candidate.checkpoint,
                &mut value,
                owner,
                origin.seed,
            )?;
            candidate.install(vec![Revision::create(origin, value)?], |_| Ok(()))?;
        }
        Ok(candidate)
    }
    /// The frame of the whole world this map belongs to.
    fn world_frame(&self) -> Result<Bounds, String> {
        Ok(self
            .parent
            .map(|p| p.terrain().map(|t| t.world_frame()))
            .transpose()?
            .unwrap_or(self.frame))
    }
    fn coordinates(&self) -> Result<crate::scale::WorldFrame, String> {
        Ok(crate::scale::WorldFrame {
            bounds: self
                .parent
                .map(|p| p.terrain().map(|t| t.world_frame()))
                .transpose()?
                .unwrap_or(self.frame),
            geography: self.settings.geography,
        })
    }
    fn scale_context(&self) -> Result<crate::scale::ScaleContext, String> {
        let s = self.settings;
        let parent_least = self
            .parent
            .map(|p| {
                p.terrain().map(|t| {
                    crate::scale::ScaleContext::of(
                        t.frame,
                        s.scale,
                        t.local.then_some(LocalScale::City),
                        t.has_parent(),
                        None,
                    )
                    .least_region_km2
                })
            })
            .transpose()?;
        Ok(crate::scale::ScaleContext::of(
            self.frame,
            s.scale,
            s.local,
            self.parent.is_some(),
            parent_least,
        ))
    }
    /// The great cold the world's shores knew, from the authored past and climate,
    /// which run after geology and read the same controls.
    fn great_cold(&self) -> Result<crate::past::GreatCold, String> {
        fn read<T: serde::de::DeserializeOwned + Default>(
            s: &Settings,
            id: ProcessId,
        ) -> Result<T, String> {
            s.processes
                .get(&id)
                .and_then(|p| p.controls.clone())
                .map_or(Ok(T::default()), |v| {
                    serde_json::from_value(v).map_err(|e| format!("{} controls: {e}", id.owner()))
                })
        }
        Ok(crate::past::GreatCold {
            past: read(self.settings, ProcessId::WorldPast)?,
            thermal: read(self.settings, ProcessId::Temperature)?,
        })
    }
    fn continents(
        &self,
        k: &dyn SpatialKernel,
        source: Source,
        seed: u64,
    ) -> Result<Product, String> {
        let s = self.settings;
        let pins = &s.instructions;
        let great_cold = self.great_cold()?;
        let mut continents = if source == Source::Adopted {
            Continents::default()
        } else if source == Source::Regional {
            let p = self.parent.ok_or("Expected a coast parent")?;
            let parent = p.land()?;
            let world = self.coordinates()?;
            let terrain = p.terrain()?;
            let parent_finest_m = terrain.detail().finest_in(self.frame);
            let provinces = &p.rock()?.provinces;
            let causes = crate::continents::ParentCauses {
                world,
                great_cold: &great_cold,
                terrain: terrain.evaluator(k)?,
                provinces,
                locator: crate::structure::ProvinceLocator::new(k, provinces)?.wrapping(world),
                fidelity: parent_finest_m,
                crafts: craft_shores(k, p, world)?,
            };
            let context = crate::continents::CoastContext {
                world_seed: s.seed as u64,
                roughness: s.coasts.roughness,
                scale: self.scale_context()?,
                coarsest_m: parent_finest_m,
                causes: &causes,
            };
            let images = world
                .width()
                .map(|w| parent.in_chart(k, self.frame, w, false))
                .transpose()?;
            images.as_ref().unwrap_or(parent).region(
                k,
                self.frame,
                self.footprint,
                seed,
                &context,
            )?
        } else {
            Continents::at_scale(
                k,
                self.coordinates()?,
                seed,
                &s.coasts,
                &pins.land,
                s.scale,
                &great_cold,
            )?
        };
        if matches!(source, Source::Regional | Source::Adopted) {
            continents.adopt_in(k, &pins.land, self.coordinates()?.width())?;
        }
        if !pins.heights.is_empty() || !pins.forms.is_empty() {
            let index = continents.index_for(k, self.coordinates()?, self.frame)?;
            for h in &pins.heights {
                if index.distance(h.point)?.signum() != h.height.signum() {
                    return Err("This coastline conflicts with a pinned height".into());
                }
            }
            for f in &pins.forms {
                if !f.kind.supports_shore_distance(index.distance(f.center)?) {
                    return Err(
                        "This coastline conflicts with the setting of a pinned landform".into(),
                    );
                }
            }
        }
        Ok(Product::Land(Arc::new(continents)))
    }
    fn produce(
        &self,
        k: &dyn SpatialKernel,
        g: &Geology,
        operation: Kernel,
        source: Source,
        seed: u64,
    ) -> Result<Product, String> {
        let s = self.settings;
        let pins = &s.instructions;
        let edge = || {
            self.footprint
                .map(|f| crate::spatial::Boundary::new(k, f))
                .transpose()
        };
        Ok(match operation {
            Kernel::Coast => self.continents(k, source, seed)?,
            Kernel::Provinces => {
                let mut rock = if source == Source::Regional {
                    let p = self.parent.ok_or("Expected a province parent")?;
                    let parent = p.rock()?;
                    let ctx = self.scale_context()?;
                    let images = self
                        .coordinates()?
                        .width()
                        .map(|w| parent.in_chart(k, self.frame, w, false))
                        .transpose()?;
                    images.as_ref().unwrap_or(parent).region(
                        k,
                        self.frame,
                        edge()?.as_ref(),
                        g.land()?,
                        seed,
                        s.structure,
                        s.scale,
                        ctx,
                    )?
                } else {
                    Structure::at_scale(
                        k,
                        self.coordinates()?,
                        g.land()?,
                        seed,
                        s.structure,
                        s.scale,
                    )?
                };
                if source == Source::Regional {
                    rock.regional_islands(k, g.land()?, seed, s)?;
                }
                rock.adopt(k, &pins.provinces, g.land()?)?;
                Product::Rock(Arc::new(rock))
            }
            Kernel::Forms {
                reference_prominence,
                families,
            } => {
                let ctx = self.scale_context()?;
                let mut forms = if source == Source::Local {
                    let p = self.parent.ok_or("Local landforms need a parent")?;
                    Landforms::local(k, self.frame, edge()?.as_ref(), p, seed, s)?
                } else if source == Source::Regional {
                    let p = self.parent.ok_or("Expected a landform parent")?;
                    let world = self.coordinates()?;
                    let parent = p.forms()?;
                    let images = world.width().map(|w| parent.in_chart(self.frame, w, false));
                    images.as_ref().unwrap_or(parent).region(
                        k,
                        self.frame,
                        edge()?.as_ref(),
                        Some(g.land()?),
                        seed,
                        g.rock()?,
                        world,
                        s.landforms,
                        ctx,
                    )?
                } else {
                    Landforms::world(k, g.rock()?, seed, s.landforms, &pins.forms)?
                };
                if source != Source::Local {
                    if self.parent.is_some() {
                        forms.resolve_in_frame(self.frame, ctx.resolve_m);
                    } else {
                        forms.resolve(ctx.resolve_m);
                    }
                }
                let refinement = match self.parent {
                    Some(p) => Some(crate::landforms::Refinement {
                        frame: self.frame,
                        parent_finest_m: p.terrain()?.detail().finest_in(self.frame),
                    }),
                    None => None,
                };
                forms.shape_rims(k, s.seed as u64, ctx.detail_m, refinement)?;
                for pin in &pins.forms {
                    forms.forms.retain(|f| f.id != pin.id);
                    forms.forms.push(pin.clone());
                }
                let world_coords = self.coordinates()?;
                let boundary = edge()?;
                let land_src = if source == Source::Local {
                    self.parent.ok_or("Local landforms need a parent")?.land()?
                } else {
                    g.land()?
                };
                let coasts = land_src.index_for(k, world_coords, self.frame)?;
                let rock_src = if source == Source::Local {
                    self.parent.ok_or("Local landforms need a parent")?.rock()?
                } else {
                    g.rock()?
                };
                let rock_shifted = world_coords
                    .width()
                    .filter(|_| self.parent.is_some())
                    .map(|w| rock_src.in_chart(k, self.frame, w, false))
                    .transpose()?;
                let active_rock = rock_shifted.as_ref().unwrap_or(rock_src);
                let local_clipped_rock = if source == Source::Local {
                    let tile_m = 16_000.0_f64;
                    let tx0 = (self.frame.0 / tile_m).floor() * tile_m;
                    let ty0 = (self.frame.1 / tile_m).floor() * tile_m;
                    let tx1 = ((self.frame.2 / tile_m).ceil() * tile_m).max(tx0 + tile_m);
                    let ty1 = ((self.frame.3 / tile_m).ceil() * tile_m).max(ty0 + tile_m);
                    let clip_box = Bounds(tx0, ty0, tx1, ty1);
                    let mut clipped_provs = Vec::new();
                    for p in &active_rock.provinces {
                        if p.crust.item().marine {
                            clipped_provs.push(p.clone());
                            continue;
                        }
                        if let Some(geom) = k
                            .clip_by_rect(&p.geometry, clip_box)?
                            .and_then(atlas_map::regions::polygon)
                        {
                            let area = k.area(&geom)?;
                            if area > 0. {
                                let tile_tag = [
                                    (tx0 as i64).to_le_bytes().as_slice(),
                                    (ty0 as i64).to_le_bytes().as_slice(),
                                ]
                                .concat();
                                let mut sub = (**p).clone();
                                if geom != p.geometry {
                                    sub.id = Id::v5(p.id, &tile_tag);
                                    sub.center = crate::spatial::xy(k.interior_position(&geom)?);
                                    sub.length = area.sqrt();
                                    sub.geometry = geom;
                                }
                                clipped_provs.push(Arc::new(sub));
                            }
                        }
                    }
                    Some(Structure {
                        provinces: clipped_provs,
                        belts: active_rock.belts.clone(),
                    })
                } else {
                    None
                };
                let effective_rock = local_clipped_rock.as_ref().unwrap_or(active_rock);
                let parent_forms_shifted = if let Some(p) = self.parent {
                    let pf = p.forms()?;
                    let shifted = world_coords
                        .width()
                        .map(|w| pf.in_chart(self.frame, w, false));
                    Some(shifted.unwrap_or_else(|| (**pf).clone()))
                } else {
                    None
                };
                let protected: Vec<([f64; 2], f64)> = self
                    .parent
                    .map(|p| {
                        p.terrain().map(|t| {
                            t.anchors
                                .iter()
                                .map(|a| (a.point, a.radius))
                                .collect::<Vec<_>>()
                        })
                    })
                    .transpose()?
                    .unwrap_or_default()
                    .into_iter()
                    .chain(pins.heights.iter().map(|a| (a.point, a.radius)))
                    .collect();
                let great_cold = self.great_cold()?;
                let cold_shift_c =
                    great_cold.air_c(0.0) - crate::past::GreatCold::default().air_c(0.0);
                use crate::resolution::FamilyKey;
                for family in families {
                    match family {
                        FamilyKey::Orogens => {
                            forms.resolve_orogens(crate::landforms::OrogenContext {
                                kernel: k,
                                structure: effective_rock,
                                world: world_coords,
                                coasts: Some(&coasts),
                                boundary: boundary.as_ref(),
                                parent: parent_forms_shifted.as_ref().map(|pf| &pf.orogens),
                                scale: ctx,
                                seed,
                                controls: s.landforms,
                                roughness: s.roughness,
                                cold_shift_c,
                                has_parent: self.parent.is_some(),
                            })?
                        }
                        FamilyKey::Escarpments => {
                            forms.resolve_escarpments(crate::landforms::EscarpmentContext {
                                kernel: k,
                                structure: effective_rock,
                                world: world_coords,
                                coasts: Some(&coasts),
                                boundary: boundary.as_ref(),
                                parent: parent_forms_shifted.as_ref().map(|pf| &pf.escarpments),
                                scale: ctx,
                                seed,
                                controls: s.landforms,
                                reference_prominence,
                                protected_points: &protected,
                                has_parent: self.parent.is_some(),
                            })?
                        }
                        FamilyKey::Volcanics => {
                            forms.resolve_volcanics(crate::landforms::VolcanicContext {
                                kernel: k,
                                structure: effective_rock,
                                coasts: Some(&coasts),
                                boundary: boundary.as_ref(),
                                parent: parent_forms_shifted.as_ref().map(|pf| &pf.volcanics),
                                scale: ctx,
                                seed,
                                controls: s.landforms,
                            })?
                        }
                        FamilyKey::Impacts => {
                            forms.resolve_impacts(crate::landforms::ImpactContext {
                                kernel: k,
                                structure: effective_rock,
                                coasts: Some(&coasts),
                                boundary: boundary.as_ref(),
                                parent: parent_forms_shifted.as_ref().map(|pf| &pf.impacts),
                                scale: ctx,
                                seed,
                                controls: s.landforms,
                                has_parent: self.parent.is_some(),
                            })?
                        }
                        _ => return Err("Unsupported geological family".into()),
                    }
                }
                forms.sync_subject_outlines();
                Product::Forms(Arc::new(forms))
            }
            Kernel::Relief {
                wavelength,
                belt_width,
            } => {
                let forms = g.forms()?.clone();
                let world_frame = self.world_frame()?;
                let overridden_pins: std::collections::BTreeSet<Id> =
                    pins.forms.iter().map(|f| f.id).collect();
                let captured_parent = match self.parent {
                    Some(p) => {
                        let parent_eff = p.effective_terrain(k)?;
                        Some(Terrain::capture_parent(
                            k,
                            &parent_eff,
                            self.frame,
                            source != Source::Local,
                            &overridden_pins,
                        )?)
                    }
                    None => None,
                };
                Product::Height(Arc::new(Terrain {
                    earthworks: vec![],
                    sampling_metres: Some(s.scale.measures(self.frame, s.local).resolve_m),
                    adaptive_multiplier: Some(s.scale.adaptive_multiplier(s.local)),
                    geography: s.geography,
                    constructed: true,
                    local: source == Source::Local,
                    frame: self.frame,
                    world_frame: Some(world_frame),
                    footprint: self.footprint.cloned(),
                    wavelength,
                    belt_width,
                    seed,
                    roughness: s.roughness,
                    continents: g.land()?.clone(),
                    structure: g.rock()?.clone(),
                    forms,
                    grades: if source == Source::Local {
                        vec![]
                    } else {
                        self.parent
                            .map(|p| p.terrain().map(|t| t.grades.clone()))
                            .transpose()?
                            .unwrap_or_default()
                    },
                    anchors: self
                        .parent
                        .map(|p| p.terrain().map(|t| t.anchors.clone()))
                        .transpose()?
                        .unwrap_or_default()
                        .into_iter()
                        .chain(pins.heights.iter().copied())
                        .collect(),
                    captured_parent,
                    parent: None,
                }))
            }
        })
    }
}

#[cfg(test)]
mod wonder_shores {
    use super::*;
    use crate::continents::coast_form::Wonder;
    use crate::continents::CraftShores;
    use crate::crafts::{CraftProduct, Meeting, Reaction, WorldChange};
    use atlas_map::regions::rectangle;

    /// Steam meets on the worn shore, inland of the coast the continents drew; the land
    /// it wore away reaches that coast, so a point on the coast reads its steam.
    #[test]
    fn steam_works_on_the_coast_its_meeting_wore_back() {
        let k = atlas_spatial::geometry::NativeGeos::new(0.01).unwrap();
        let km = 1_000.;
        // Land west of x = 100 km; the meeting lies 20 km inland, the worn band runs
        // from it out to the coast.
        let meeting = Id::from_name("steam meeting");
        let pressure = CraftProduct {
            meetings: vec![Meeting {
                id: meeting,
                first: Id::from_name("vein"),
                second: Id::from_name("crush"),
                reaction: Reaction::SteamShore,
                geometry: rectangle(Bounds(70. * km, 40. * km, 80. * km, 60. * km)),
                strength: 0.6,
            }],
            changes: vec![
                WorldChange::Coast {
                    cause: meeting,
                    geometry: rectangle(Bounds(70. * km, 40. * km, 100. * km, 60. * km)),
                },
                WorldChange::Coast {
                    cause: Id::from_name("some other wear"),
                    geometry: rectangle(Bounds(70. * km, 0., 100. * km, 20. * km)),
                },
            ],
            ..CraftProduct::default()
        };
        let world = crate::scale::WorldFrame {
            bounds: Bounds(0., 0., 200. * km, 100. * km),
            geography: None,
        };
        let grounds = wonder_grounds(Some(&pressure), None);
        assert_eq!(
            grounds.len(),
            1,
            "only the steam meeting's wear is a wonder ground"
        );
        let shores = CraftShores::new(&k, &grounds, world).unwrap();
        let on_coast = shores.at([100. * km, 50. * km]).unwrap();
        assert!(
            on_coast.steam > 0.5,
            "the coast reads the steam: {on_coast:?}"
        );
        assert_eq!(on_coast.of(Wonder::Breach), 0.);
        let elsewhere = shores.at([100. * km, 10. * km]).unwrap();
        assert_eq!(elsewhere.steam, 0., "other wear is not steam");
    }
}
