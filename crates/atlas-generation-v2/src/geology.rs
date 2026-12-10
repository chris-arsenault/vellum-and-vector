use crate::{
    continents::{CoastControls, Continents, Landmass},
    elevation::{HeightAnchor, Terrain},
    landforms::{Form, FormControls, Landforms},
    spatial::valid,
    stage::{schedule, Candidate, Change, Checkpoint, Origin, Process, Revision},
    structure::{Province, Structure, StructureControls},
};
use atlas_map::{spatial::SpatialKernel, Bounds, Id};
use atlas_publication::identity::Lineage;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const LAND: &str = "landmass-topology";
pub const ROCK: &str = "geological-provinces";
pub const FORMS: &str = "landform-definitions";
pub const HEIGHT: &str = "elevation";
const PROCESSES: [Process; 4] = [
    Process {
        product: LAND,
        reads: &[],
    },
    Process {
        product: ROCK,
        reads: &[LAND],
    },
    Process {
        product: FORMS,
        reads: &[LAND, ROCK],
    },
    Process {
        product: HEIGHT,
        reads: &[LAND, ROCK, FORMS],
    },
];
const WORLD: [&str; 4] = [
    "world-composition",
    "continental-provinces",
    "macro-landforms",
    "macro-relief",
];
const REGION: [&str; 4] = [
    "regional-coast",
    "regional-structure",
    "regional-landforms",
    "regional-relief",
];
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
    pub processes: std::collections::BTreeMap<String, crate::processes::ProcessSettings>,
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
    if g.products.get(FORMS).map(|p| p.id) != Some(amendment.base) {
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
    let revise = |owner: &str| {
        let previous = &g.products[owner];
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
            ..revise(FORMS)
        },
        Product::Forms(forms.clone()),
    )?;
    let mut elevation = revise(HEIGHT);
    for input in &mut elevation.inputs {
        if *input == g.products[FORMS].id {
            *input = form_revision.id;
        }
    }
    let terrain = Terrain {
        forms,
        ..(**g.terrain()?).clone()
    };
    let height_revision = Revision::create(elevation, Product::Height(Arc::new(terrain)))?;
    candidate.install(vec![form_revision, height_revision], |products| {
        if !products[HEIGHT].origin.inputs.contains(&products[FORMS].id) {
            return Err("Terrain must consume the edited landform revision".into());
        }
        Ok(())
    })?;
    Ok(support)
}
impl Geology {
    fn value(&self, key: &str) -> Result<&Product, String> {
        self.products
            .get(key)
            .map(|r| &r.value)
            .ok_or_else(|| format!("Missing geology product {key}"))
    }
    pub fn land(&self) -> Result<&Arc<Continents>, String> {
        match self.value(LAND)? {
            Product::Land(p) => Ok(p),
            _ => Err("Invalid land revision".into()),
        }
    }
    pub fn rock(&self) -> Result<&Arc<Structure>, String> {
        match self.value(ROCK)? {
            Product::Rock(p) => Ok(p),
            _ => Err("Invalid structure revision".into()),
        }
    }
    pub fn forms(&self) -> Result<&Arc<Landforms>, String> {
        match self.value(FORMS)? {
            Product::Forms(p) => Ok(p),
            _ => Err("Invalid landform revision".into()),
        }
    }
    pub fn terrain(&self) -> Result<&Arc<Terrain>, String> {
        match self.value(HEIGHT)? {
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
    pub fn ensure_loaded(&mut self, owner: &str) -> Result<(), String> {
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
        let reattach = if owner == HEIGHT {
            self.ensure_loaded(LAND)?;
            self.ensure_loaded(ROCK)?;
            self.ensure_loaded(FORMS)?;
            Some(crate::store::ledger::TerrainContext {
                continents: self.land()?.clone(),
                structure: self.rock()?.clone(),
                forms: self.forms()?.clone(),
                parent: backing.parent_terrain.clone(),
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
        Ok(())
    }
    /// Ensure the four core geology products (`LAND`, `ROCK`, `FORMS`, `HEIGHT`) are loaded.
    pub fn ensure_geology_loaded(&mut self) -> Result<(), String> {
        for owner in [LAND, ROCK, FORMS, HEIGHT] {
            self.ensure_loaded(owner)?;
        }
        Ok(())
    }
    /// Load only the upstream products declared in `ProcessSpec::reads` for `owner`.
    pub fn ensure_reads_for(&mut self, owner: &str) -> Result<(), String> {
        let Some(spec) = crate::processes::PROCESSES.iter().find(|s| s.id == owner) else {
            return Ok(());
        };
        for &dep in spec.reads {
            self.ensure_loaded(dep)?;
        }
        Ok(())
    }
    /// Fault in every remaining lazy product (used before full-map GIS publication or preview).
    pub fn ensure_all_loaded(&mut self) -> Result<(), String> {
        let keys: Vec<String> = [LAND, ROCK, FORMS, HEIGHT]
            .into_iter()
            .map(str::to_owned)
            .chain(
                self.stored
                    .keys()
                    .filter(|k| !crate::store::ledger::is_geology_owner(k))
                    .cloned(),
            )
            .collect();
        for key in keys {
            self.ensure_loaded(&key)?;
        }
        Ok(())
    }
}
pub struct Stage<'a> {
    pub frame: Bounds,
    pub footprint: Option<&'a atlas_map::RegionGeometry>,
    pub parent: Option<&'a Geology>,
    pub settings: &'a Settings,
}
impl Stage<'_> {
    pub fn instruction(&self, i: usize) -> Result<Id, String> {
        let s = self.settings;
        let pins = &s.instructions;
        let bytes = match i {
            0 => serde_json::to_vec(&(&s.coasts, &pins.land, &pins.adopted_coasts)),
            1 => serde_json::to_vec(&(&s.structure, &pins.provinces)),
            2 => serde_json::to_vec(&(&s.landforms, &pins.forms)),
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
            .filter(|d| d.outcome.owner() == PROCESSES[i].product)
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
        let (start, strategies): (usize, &[_]) = if s.local.is_some() {
            let parent = self
                .parent
                .ok_or("Local geology needs an accepted parent")?;
            for owner in [LAND, ROCK] {
                let revision = parent
                    .products
                    .get(owner)
                    .ok_or("Missing inherited geology")?;
                candidate
                    .checkpoint
                    .products
                    .insert(owner.into(), revision.clone());
            }
            (2, &["local-landforms", "local-terrain"])
        } else if self.parent.is_some() || s.instructions.adopted_region {
            (0, &REGION)
        } else {
            (0, &WORLD)
        };
        let mut origins = vec![];
        let mut changed = vec![];
        for (i, p) in PROCESSES.iter().enumerate().skip(start) {
            // An unchanged roll keeps the actual seed pinned in the accepted product.
            let seed = previous_settings
                .filter(|old| old.seed == s.seed && old.rolls[i] == s.rolls[i])
                .and_then(|_| base.origin_of(p.product))
                .map_or_else(
                    || {
                        u64::from(
                            crate::chance::Chance::named(s.seed, p.product)
                                .nth(s.rolls[i] as i32)
                                .seed() as u32,
                        )
                    },
                    |o| o.seed,
                );
            let origin = Origin {
                notices: Default::default(),
                owner: p.product.into(),
                producer: p.product.into(),
                strategy: strategies[i - start].into(),
                seed,
                instructions: self.instruction(i)?,
                inputs: self
                    .parent
                    .and_then(|parent| parent.revision_id(p.product))
                    .map(|id| vec![id])
                    .unwrap_or_default(),
                base: None,
                cause: if i == 0 {
                    s.instructions.adopted_coasts.as_ref().map(|m| m.revision)
                } else {
                    None
                },
                change: Change::Whole,
            };
            if base.origin_of(p.product).is_none_or(|o| {
                o.seed != seed
                    || o.instructions != origin.instructions
                    || o.strategy != origin.strategy
                    || !o.inputs.starts_with(&origin.inputs)
            }) {
                changed.push(p.product);
            }
            origins.push(origin);
        }
        let available: Vec<String> = candidate
            .checkpoint
            .products
            .keys()
            .chain(candidate.checkpoint.stored.keys())
            .cloned()
            .collect();
        let available_refs: Vec<&str> = available.iter().map(String::as_str).collect();
        for owner in schedule(&PROCESSES[start..], &available_refs, &changed)? {
            let i = PROCESSES.iter().position(|p| p.product == owner).unwrap();
            let mut origin = origins[i - start].clone();
            for input in PROCESSES[i].reads {
                candidate.checkpoint.ensure_loaded(input)?;
                origin.inputs.push(candidate.checkpoint.products[*input].id);
            }
            let mut value = self.produce(kernel, &candidate.checkpoint, i, origin.seed)?;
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
    /// The relief wavelength and the lateral reach of tectonic belts. A region reads
    /// the same relief as its world at a finer sampling distance, so its hills are the
    /// parent's hills with more detail; local maps scale relief to their own ground.
    fn relief_scales(&self) -> Result<(f64, Option<f64>), String> {
        let s = self.settings;
        if s.local.is_some() {
            return Ok((s.scale.measures(self.frame, s.local).length(0.55), None));
        }
        let world = s.scale.measures(self.world_frame()?, None);
        Ok((world.length(0.55), Some(world.length(0.045).min(135_000.))))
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
    fn continents(&self, k: &dyn SpatialKernel, seed: u64) -> Result<Product, String> {
        let s = self.settings;
        let pins = &s.instructions;
        let mut continents = if pins.adopted_coasts.is_some() {
            Continents { land: vec![] }
        } else if let Some(p) = self.parent {
            let parent = p.land()?;
            let images = self
                .coordinates()?
                .width()
                .map(|w| parent.in_chart(k, self.frame, w, false))
                .transpose()?;
            images.as_ref().unwrap_or(parent).region(
                k,
                self.frame,
                self.footprint,
                seed,
                s.coasts.roughness,
                s.scale,
            )?
        } else {
            Continents::at_scale(k, self.coordinates()?, seed, &s.coasts, &pins.land, s.scale)?
        };
        if self.parent.is_some() || pins.adopted_coasts.is_some() {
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
        i: usize,
        seed: u64,
    ) -> Result<Product, String> {
        let s = self.settings;
        let pins = &s.instructions;
        let edge = || {
            self.footprint
                .map(|f| crate::spatial::Boundary::new(k, f))
                .transpose()
        };
        Ok(match i {
            0 => self.continents(k, seed)?,
            1 => {
                let mut rock = if let Some(p) = self.parent {
                    let parent = p.rock()?;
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
                if self.parent.is_some() {
                    rock.regional_islands(k, g.land()?, seed, s)?;
                }
                rock.adopt(k, &pins.provinces, g.land()?)?;
                Product::Rock(Arc::new(rock))
            }
            2 => {
                let mut forms = if s.local.is_some() {
                    let p = self.parent.ok_or("Local landforms need a parent")?;
                    Landforms::local(k, self.frame, edge()?.as_ref(), p, seed, s)?
                } else if let Some(p) = self.parent {
                    let parent = p.forms()?;
                    let images = self
                        .coordinates()?
                        .width()
                        .map(|w| parent.in_chart(self.frame, w, false));
                    images.as_ref().unwrap_or(parent).region(
                        self.frame,
                        edge()?.as_ref(),
                        seed,
                        g.rock()?,
                        s.landforms,
                    )?
                } else {
                    Landforms::world(k, g.rock()?, seed, s.landforms, &pins.forms)?
                };
                if s.local.is_none() {
                    forms.resolve(s.scale, s.local);
                }
                for pin in &pins.forms {
                    forms.forms.retain(|f| f.id != pin.id);
                    forms.forms.push(pin.clone());
                }
                Product::Forms(Arc::new(forms))
            }
            _ => Product::Height(Arc::new(Terrain {
                earthworks: vec![],
                sampling_metres: Some(s.scale.measures(self.frame, s.local).spacing),
                adaptive_multiplier: Some(s.scale.adaptive_multiplier(s.local)),
                geography: s.geography,
                constructed: true,
                local: s.local.is_some(),
                frame: self.frame,
                footprint: self.footprint.cloned(),
                wavelength: self.relief_scales()?.0,
                belt_width: self.relief_scales()?.1,
                seed,
                roughness: s.roughness,
                continents: g.land()?.clone(),
                structure: g.rock()?.clone(),
                forms: g.forms()?.clone(),
                grades: if s.local.is_some() {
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
                parent: self.parent.map(|p| p.terrain().cloned()).transpose()?,
            })),
        })
    }
}
