use crate::{
    continents::{CoastControls, Continents, Landmass},
    elevation::{HeightAnchor, Terrain},
    landforms::{Form, FormControls, Landforms},
    spatial::{span, valid},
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
    pub local: Option<LocalScale>,
    pub seed: i32,
    pub rolls: [u32; 4],
    pub coasts: CoastControls,
    pub structure: StructureControls,
    pub landforms: FormControls,
    pub roughness: f64,
    pub instructions: Instructions,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            local: None,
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
                .and_then(|_| base.products.get(p.product))
                .map_or_else(
                    || {
                        u64::from(
                            crate::chance::Chance::named(s.seed, p.product)
                                .nth(s.rolls[i] as i32)
                                .seed() as u32,
                        )
                    },
                    |r| r.origin.seed,
                );
            let origin = Origin {
                owner: p.product.into(),
                producer: p.product.into(),
                strategy: strategies[i - start].into(),
                seed,
                instructions: self.instruction(i)?,
                inputs: self
                    .parent
                    .and_then(|parent| parent.products.get(p.product))
                    .map(|r| vec![r.id])
                    .unwrap_or_default(),
                base: None,
                cause: if i == 0 {
                    s.instructions.adopted_coasts.as_ref().map(|m| m.revision)
                } else {
                    None
                },
                change: Change::Whole,
            };
            if base.products.get(p.product).is_none_or(|r| {
                r.origin.seed != seed
                    || r.origin.instructions != origin.instructions
                    || r.origin.strategy != origin.strategy
                    || !r.origin.inputs.starts_with(&origin.inputs)
            }) {
                changed.push(p.product);
            }
            origins.push(origin);
        }
        let available: Vec<_> = candidate
            .checkpoint
            .products
            .keys()
            .map(String::as_str)
            .collect();
        for owner in schedule(&PROCESSES[start..], &available, &changed)? {
            let i = PROCESSES.iter().position(|p| p.product == owner).unwrap();
            let mut origin = origins[i - start].clone();
            for input in PROCESSES[i].reads {
                origin.inputs.push(candidate.checkpoint.products[*input].id);
            }
            let value = self.produce(kernel, &candidate.checkpoint, i, origin.seed)?;
            candidate.install(vec![Revision::create(origin, value)?], |_| Ok(()))?;
        }
        Ok(candidate)
    }
    fn continents(&self, k: &dyn SpatialKernel, seed: u64) -> Result<Product, String> {
        let s = self.settings;
        let pins = &s.instructions;
        let mut continents = if pins.adopted_coasts.is_some() {
            Continents { land: vec![] }
        } else if let Some(p) = self.parent {
            p.land()?
                .region(k, self.frame, self.footprint, seed, s.coasts.roughness)?
        } else {
            Continents::world(k, self.frame, seed, &s.coasts, &pins.land)?
        };
        if self.parent.is_some() || pins.adopted_coasts.is_some() {
            continents.adopt(k, &pins.land)?;
        }
        if !pins.heights.is_empty() || !pins.forms.is_empty() {
            let index = continents.index(k)?;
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
                    p.rock()?.region(
                        k,
                        (self.frame, edge()?.as_ref()),
                        g.land()?,
                        seed,
                        s.structure,
                    )?
                } else {
                    Structure::world(k, self.frame, g.land()?, seed, s.structure)?
                };
                rock.adopt(k, &pins.provinces, g.land()?)?;
                Product::Rock(Arc::new(rock))
            }
            2 => {
                let mut forms = if s.local.is_some() {
                    let p = self.parent.ok_or("Local landforms need a parent")?;
                    Landforms::local(k, self.frame, edge()?.as_ref(), p, seed, s.landforms)?
                } else if let Some(p) = self.parent {
                    p.forms()?
                        .region(self.frame, edge()?.as_ref(), seed, g.rock()?, s.landforms)?
                } else {
                    Landforms::world(k, g.rock()?, seed, s.landforms, &pins.forms)?
                };
                for pin in &pins.forms {
                    forms.forms.retain(|f| f.id != pin.id);
                    forms.forms.push(pin.clone());
                }
                Product::Forms(Arc::new(forms))
            }
            _ => Product::Height(Arc::new(Terrain {
                constructed: true,
                local: s.local.is_some(),
                frame: self.frame,
                footprint: self.footprint.cloned(),
                wavelength: span(self.frame) * 0.55,
                belt_width: if s.local.is_some() {
                    None
                } else {
                    let world = self
                        .parent
                        .map(|p| p.terrain().map(|t| t.world_frame()))
                        .transpose()?
                        .unwrap_or(self.frame);
                    Some((span(world) * 0.045).min(135_000.))
                },
                seed,
                roughness: s.roughness,
                continents: g.land()?.clone(),
                structure: g.rock()?.clone(),
                forms: g.forms()?.clone(),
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
