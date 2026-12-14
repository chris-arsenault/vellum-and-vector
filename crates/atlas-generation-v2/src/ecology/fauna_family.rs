//! Grazing herd grounds, seasonal migration corridors, coastal and wetland breeding
//! colonies, and apex territorial lairs: the `Fauna` [`Family`] of [`crate::resolution`].
//!
//! Macro food-web simulation (`Wildlife`) computes trophic prey/predator capacities across
//! every natural region and ecological body (`Held`, `WildRange`, `Lair`). [`Fauna`]
//! resolves the **4** bounded `"wildlife"` feature kinds (`herd-range`, `migration-route`,
//! `colony`, `lair`) across world, regional, and local scales — keeping macro migrations
//! and legendary apex lairs anchored while progressively localizing regional rookeries,
//! spawning colonies, local herd grounds, and lesser territorial lairs on finer maps.
use super::{
    class_name, id_seed, species_record, Biota, Domain, FaunaControls, Held, Kingdom, Lair,
    NaturalRegions, RangeKind, Role, Season, Species, SupportKind, WildRange,
};
use crate::{
    chance::{Chance, Noise},
    forming::halo,
    resolution::{
        draw_weighed, resolve, Articulation, Authority, Body, CarrierAnchor, Distribution,
        DistributionSpec, Effect, Family, FamilyKey, Occurrence, Radii, RoleSet, Salience, Search,
        Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{intersects, xy, Point},
    stage::ProcessFeature,
    store::geometry_bounds,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{
    spatial::{AreaMask, Overlay, Predicate, SpatialIndex, SpatialKernel},
    Geometry, Id, Position,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{f64::consts::PI, rc::Rc};

const FAUNA_TRACT_KIND: &str = "fauna-tract";
const FAUNA_BUDGET_SHARE: f64 = 0.18;
const FAUNA_CONCENTRATION: f64 = 0.78;
const FAUNA_CLUSTERING: f64 = 0.30;
const FAUNA_SPACING_SHARE: f64 = 0.085;
const MIN_FAUNA_SPACING_M: f64 = 120.0;
const SITE_CANDIDATES: usize = 8;

/// Morphological wildlife feature form in [`FAUNA_FORMS`].
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum FaunaForm {
    HerdGround,
    MigrationCorridor,
    BreedingColony,
    ApexLair,
}

/// Catalogue properties of one [`FaunaForm`] in [`FAUNA_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaunaFormFacts {
    #[serde(flatten)]
    pub entry: Entry<FaunaForm>,
    pub published_kind: &'static str,
    pub point_locus: bool,
    pub linear_corridor: bool,
    pub elongation: f64,
}

impl FaunaForm {
    pub const ALL: [Self; 4] = [
        Self::HerdGround,
        Self::MigrationCorridor,
        Self::BreedingColony,
        Self::ApexLair,
    ];
}

impl CatalogueKey for FaunaForm {
    type Item = FaunaFormFacts;
    fn catalogue() -> &'static Catalogue<FaunaFormFacts> {
        &FAUNA_FORMS
    }
}
impl Closed for FaunaForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for FaunaFormFacts {
    type Key = FaunaForm;
    fn entry(&self) -> &Entry<FaunaForm> {
        &self.entry
    }
}

/// Trophic habitat signals weighed when localizing a [`FaunaForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaunaSetting {
    pub open_forage: f64,
    pub seasonal_swing: f64,
    pub coastal_or_wet: f64,
    pub crag_or_cover_shelter: f64,
    pub apex_prey: f64,
    pub great: f64,
}

impl Inputs for FaunaSetting {
    fn typical() -> Self {
        Self {
            open_forage: 0.55,
            seasonal_swing: 0.35,
            coastal_or_wet: 0.3,
            crag_or_cover_shelter: 0.4,
            apex_prey: 0.35,
            great: 0.4,
        }
    }
}

impl Weighed<FaunaSetting> for FaunaFormFacts {
    fn weight(&self, at: &FaunaSetting) -> f64 {
        match self.entry.key {
            FaunaForm::HerdGround => {
                if at.open_forage < 0.12 {
                    0.0
                } else {
                    at.open_forage * (0.45 + 0.75 * at.great)
                }
            }
            FaunaForm::MigrationCorridor => {
                if at.seasonal_swing < 0.28 || at.open_forage < 0.15 {
                    0.0
                } else {
                    0.55 * at.seasonal_swing * at.open_forage * (0.35 + 0.85 * at.great)
                }
            }
            FaunaForm::BreedingColony => {
                if at.coastal_or_wet < 0.18 {
                    0.0
                } else {
                    at.coastal_or_wet.powf(1.2) * (1.15 - 0.55 * at.great).max(0.2)
                }
            }
            FaunaForm::ApexLair => {
                if at.apex_prey < 0.12 || at.crag_or_cover_shelter < 0.15 {
                    0.0
                } else {
                    0.65 * at.apex_prey
                        * at.crag_or_cover_shelter
                        * (1.1 - 0.45 * at.great).max(0.25)
                }
            }
        }
    }
}

/// Authored catalogue of multi-scale wildlife feature forms.
pub static FAUNA_FORMS: Catalogue<FaunaFormFacts> = Catalogue {
    id: "faunaForms",
    name: "Wildlife range and lair forms",
    about: "Grazing herd grounds, seasonal migration corridors, coastal and wetland breeding colonies, and apex lairs.",
    items: &[
        FaunaFormFacts {
            entry: Entry::new(FaunaForm::HerdGround, "Herd ground").about(
                "Open grazing, browsing, or fungal-foraging ground supporting massed herds.",
            ),
            published_kind: "herd-range",
            point_locus: false,
            linear_corridor: false,
            elongation: 1.55,
        },
        FaunaFormFacts {
            entry: Entry::new(FaunaForm::MigrationCorridor, "Migration corridor").about(
                "Seasonal overland or flyway movement route linking summer and winter grounds.",
            ),
            published_kind: "migration-route",
            point_locus: false,
            linear_corridor: true,
            elongation: 5.5,
        },
        FaunaFormFacts {
            entry: Entry::new(FaunaForm::BreedingColony, "Breeding colony").about(
                "Sea-cliff rookery, offshore haul-out, marsh nesting colony, or river spawning reach.",
            ),
            published_kind: "colony",
            point_locus: false,
            linear_corridor: false,
            elongation: 1.35,
        },
        FaunaFormFacts {
            entry: Entry::new(FaunaForm::ApexLair, "Apex lair").about(
                "Discrete den, eyrie, or cavern lair of a territorial predator or rare bestiary creature.",
            ),
            published_kind: "lair",
            point_locus: true,
            linear_corridor: false,
            elongation: 1.0,
        },
    ],
};

/// Persisted domain payload for one `Fauna` subject.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaunaDomain {
    pub form: FaunaForm,
    pub region_id: Id,
    pub region_km2: f64,
    pub species: Id,
    pub lineage: Option<Id>,
    pub prey: Vec<Id>,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub bearing_rad: f64,
    pub abundance: f64,
    pub salience: f64,
    pub favoured: bool,
    #[serde(default)]
    pub waypoints: Vec<Point>,
    #[serde(default)]
    pub is_tract: bool,
}

impl FaunaDomain {
    fn ground_km2(&self) -> f64 {
        PI * self.half_length_m * self.half_width_m / 1e6
    }
}

pub(super) struct FaunaContext<'a> {
    pub d: &'a Domain<'a>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub controls: &'a FaunaControls,
    pub natural: &'a NaturalRegions,
    pub biota: &'a Biota,
    pub ranges: &'a [WildRange],
    pub lairs: &'a [Lair],
    pub held: &'a [Held],
    pub parent: Option<&'a SubjectSet<FaunaDomain>>,
}

struct Fauna<'a> {
    d: &'a Domain<'a>,
    terrain: crate::elevation::Evaluator<'a>,
    scale: ScaleContext,
    seed: u64,
    controls: &'a FaunaControls,
    natural: &'a NaturalRegions,
    region_index_spatial: Box<dyn SpatialIndex + 'a>,
    biota: &'a Biota,
    held: &'a [Held],
    outline_mask: Rc<dyn AreaMask>,
    land_mask: Option<Rc<dyn AreaMask>>,
    exclusions: Vec<Geometry>,
    exclusion_index: Box<dyn SpatialIndex + 'a>,
}

fn fauna_axes(budget_km2: f64, elongation: f64) -> (f64, f64) {
    let area_m2 = (budget_km2.max(0.) * 1e6).max(64.);
    let hw = (area_m2 / (PI * elongation.max(1.))).sqrt().max(5.);
    let hl = hw * elongation.max(1.);
    (hl, hw)
}

impl Fauna<'_> {
    fn kernel(&self) -> &dyn SpatialKernel {
        self.d.k
    }

    fn holds_frame(&self, p: Point) -> bool {
        let f = self.d.frame;
        p[0] >= f.0 && p[0] <= f.2 && p[1] >= f.1 && p[1] <= f.3
    }

    fn region_index(&self, id: Id) -> Option<usize> {
        self.natural.regions.iter().position(|r| r.id == id)
    }

    fn species_of(&self, id: Id) -> Option<&Species> {
        self.biota.species.iter().find(|s| s.id == id)
    }

    fn choose_species_for(
        &self,
        region_id: Id,
        form: FaunaForm,
    ) -> Option<(Id, Option<Id>, Vec<Id>)> {
        let mut best: Option<(&Species, f64)> = None;
        for h in self.held.iter().filter(|h| h.region == region_id) {
            let Some(sp) = self.species_of(h.species) else {
                continue;
            };
            if sp.kingdom != Kingdom::Animal {
                continue;
            }
            let fit = match form {
                FaunaForm::HerdGround => {
                    if matches!(sp.role, Role::Grazer | Role::Browser | Role::Fungivore) {
                        h.standing * 1.4
                    } else {
                        0.0
                    }
                }
                FaunaForm::MigrationCorridor => {
                    if sp.season != Season::Resident {
                        h.standing * 1.5
                    } else if matches!(sp.role, Role::Grazer | Role::Browser) {
                        h.standing * 0.45
                    } else {
                        0.0
                    }
                }
                FaunaForm::BreedingColony => {
                    if h.kind == RangeKind::Colony || h.kind == RangeKind::Foraging {
                        h.standing * 1.6
                    } else if sp.tolerance.wet {
                        h.standing * 0.7
                    } else {
                        0.0
                    }
                }
                FaunaForm::ApexLair => {
                    if matches!(sp.role, Role::Predator | Role::Scavenger) {
                        h.standing * (0.6 + 0.4 * sp.size_m.ln_1p())
                    } else {
                        0.0
                    }
                }
            };
            if fit > 0. && best.is_none_or(|(_, b)| fit > b) {
                best = Some((sp, fit));
            }
        }
        let (sp, _) = best.or_else(|| {
            self.held
                .iter()
                .filter(|h| h.region == region_id)
                .filter_map(|h| {
                    let sp = self.species_of(h.species)?;
                    (sp.kingdom == Kingdom::Animal).then_some((sp, h.standing))
                })
                .max_by(|a, b| a.1.total_cmp(&b.1))
        })?;
        let prey: Vec<Id> = if matches!(sp.role, Role::Predator | Role::Scavenger) {
            self.held
                .iter()
                .filter(|h| h.region == region_id && h.species != sp.id)
                .filter_map(|h| {
                    let p = self.species_of(h.species)?;
                    (p.kingdom == Kingdom::Animal
                        && !matches!(p.role, Role::Predator | Role::Scavenger))
                    .then_some(p.id)
                })
                .take(3)
                .collect()
        } else {
            Vec::new()
        };
        let lineage = sp.counted.as_ref().map(|_| sp.id);
        Some((sp.id, lineage, prey))
    }

    fn setting_for_region(&self, reg_idx: usize, great: f64) -> FaunaSetting {
        let reg = &self.natural.regions[reg_idx];
        let cond = &reg.conditions;
        let has_colony = self.held.iter().any(|h| {
            h.region == reg.id && matches!(h.kind, RangeKind::Colony | RangeKind::Foraging)
        });
        let has_pred = self.held.iter().any(|h| {
            h.region == reg.id
                && self
                    .species_of(h.species)
                    .is_some_and(|s| matches!(s.role, Role::Predator | Role::Scavenger))
        });
        let open_forage = self
            .held
            .iter()
            .filter(|h| h.region == reg.id && h.kind == RangeKind::HerdRange)
            .map(|h| h.standing)
            .fold(0.2, f64::max)
            .clamp(0., 1.);
        let seasonal_swing = ((cond.air.seasonal_range_c / 28.).max(cond.air.seasonal_contrast)
            * self.controls.migration)
            .clamp(0., 1.);
        let coastal_or_wet: f64 = (if cond.coast_km > 0. { 0.7 } else { 0. })
            + (if has_colony { 0.45 } else { 0. })
            + (cond.floodplain + cond.lake) * 0.85;
        let coastal_or_wet = coastal_or_wet.clamp(0., 1.);
        let crag_or_cover_shelter =
            ((cond.slope * 2.2).max((cond.high_m - cond.low_m) / 900.) + 0.25).clamp(0., 1.);
        let apex_prey = if has_pred {
            (0.35 + 0.65 * open_forage).clamp(0., 1.)
        } else {
            0.05
        };
        FaunaSetting {
            open_forage,
            seasonal_swing,
            coastal_or_wet,
            crag_or_cover_shelter,
            apex_prey,
            great: great.clamp(0., 1.),
        }
    }

    fn known_range(&self, r: &WildRange) -> Result<Option<Subject<FaunaDomain>>, String> {
        let form = match r.kind {
            RangeKind::HerdRange => FaunaForm::HerdGround,
            RangeKind::MigrationRoute => FaunaForm::MigrationCorridor,
            RangeKind::Colony => FaunaForm::BreedingColony,
            _ => return Ok(None),
        };
        let b = self.kernel().bounds(&r.geometry)?;
        let dx = (b.2 - b.0).abs().max(1.);
        let dy = (b.3 - b.1).abs().max(1.);
        let floor_m = self.scale.finest_m.max(4.);
        let half_length_m = (0.5 * dx.max(dy)).max(floor_m);
        let half_width_m = if form == FaunaForm::MigrationCorridor {
            (0.08 * half_length_m).max(floor_m * 1.5)
        } else {
            let area = self.kernel().area(&r.geometry)?.max(1.);
            (area / (PI * half_length_m)).clamp(floor_m, half_length_m)
        };
        let at = xy(self.kernel().interior_position(&r.geometry)?);
        let waypoints = match &r.geometry {
            Geometry::LineString { coordinates } => coordinates.iter().map(|&p| xy(p)).collect(),
            _ => Vec::new(),
        };
        let (reg_id, reg_km2) = self
            .natural
            .places(self.kernel())?
            .at(at)?
            .map_or((r.id, 100.), |p| {
                let (_, km2, id) = self.natural.shape(p);
                (id, km2)
            });
        let salience = if form == FaunaForm::MigrationCorridor {
            Salience::Subordinate
        } else {
            Salience::Landmark
        };
        let radii = Radii::of_extent(2. * half_width_m).with_localize(2. * half_length_m);
        let roles = RoleSet::default()
            .with_locus(at, 0.)
            .with_body(Body::new(r.geometry.clone(), half_width_m));
        Ok(Some(
            Subject::new(
                r.id,
                form.item().published_kind,
                r.geometry.clone(),
                FaunaDomain {
                    form,
                    region_id: reg_id,
                    region_km2: reg_km2,
                    species: r.species,
                    lineage: None,
                    prey: r.prey.clone(),
                    half_length_m,
                    half_width_m,
                    bearing_rad: if dx >= dy { 0. } else { 0.5 * PI },
                    abundance: r.abundance,
                    salience: r.abundance,
                    favoured: false,
                    waypoints,
                    is_tract: false,
                },
            )
            .with_roles(roles)
            .with_radii(radii)
            .with_articulated(true)
            .with_authority(Authority::Generated)
            .with_salience(salience),
        ))
    }

    fn known_lair(&self, l: &Lair) -> Result<Option<Subject<FaunaDomain>>, String> {
        if l.holder != Kingdom::Animal {
            return Ok(None);
        }
        let b = self.kernel().bounds(&l.geometry)?;
        let territory_r =
            (0.25 * ((b.2 - b.0).abs() + (b.3 - b.1).abs())).max(self.scale.finest_m * 3.);
        let (reg_id, reg_km2) = self
            .natural
            .places(self.kernel())?
            .at(l.at)?
            .map_or((l.id, 100.), |p| {
                let (_, km2, id) = self.natural.shape(p);
                (id, km2)
            });
        let pt_geom = Geometry::Point {
            coordinates: Position::XY(l.at),
        };
        let radii = Radii::of_extent(2. * territory_r).with_localize(2. * territory_r);
        let roles = RoleSet::default()
            .with_locus(l.at, 0.)
            .with_body(Body::new(l.geometry.clone(), territory_r));
        Ok(Some(
            Subject::new(
                l.id,
                "lair",
                pt_geom,
                FaunaDomain {
                    form: FaunaForm::ApexLair,
                    region_id: reg_id,
                    region_km2: reg_km2,
                    species: l.species,
                    lineage: Some(l.lineage),
                    prey: l.prey.clone(),
                    half_length_m: territory_r,
                    half_width_m: territory_r,
                    bearing_rad: 0.,
                    abundance: 1.,
                    salience: l.salience,
                    favoured: l.favoured,
                    waypoints: Vec::new(),
                    is_tract: false,
                },
            )
            .with_roles(roles)
            .with_radii(radii)
            .with_articulated(true)
            .with_authority(Authority::Generated)
            .with_salience(Salience::Landmark),
        ))
    }
}

impl Family for Fauna<'_> {
    type Domain = FaunaDomain;
    type Ground = ();
    const KEY: FamilyKey = FamilyKey::Fauna;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<Self::Domain>>, String> {
        let mut out = Vec::new();
        for reg in &self.natural.regions {
            if !intersects(geometry_bounds(&reg.geometry), scale.frame) {
                continue;
            }
            let Some(poly) = atlas_map::regions::polygon(reg.geometry.clone()) else {
                continue;
            };
            let max_standing = self
                .held
                .iter()
                .filter(|h| h.region == reg.id)
                .filter(|h| {
                    self.species_of(h.species)
                        .is_some_and(|s| s.kingdom == Kingdom::Animal)
                })
                .map(|h| h.standing)
                .fold(0., f64::max);
            if max_standing < 0.08 {
                continue;
            }
            let Some((sp_id, _, _)) = self.choose_species_for(reg.id, FaunaForm::HerdGround) else {
                continue;
            };
            let total_km2 = reg.area_km2
                * max_standing
                * FAUNA_BUDGET_SHARE
                * (0.5 + 0.7 * self.controls.abundance);
            if total_km2 <= 0. {
                continue;
            }
            let span_m = (reg.area_km2.max(0.01) * 1e6).sqrt();
            let spacing_m = (FAUNA_SPACING_SHARE * scale.span_m)
                .max(scale.spacing_m * 5.0)
                .max(MIN_FAUNA_SPACING_M);
            let dist_id = self
                .d
                .lineage
                .own("fauna-tract", &format!("{}:fauna", reg.id));
            let distribution = Distribution::new(poly, total_km2, spacing_m)
                .with_uncertainty((0.20 * span_m).max(scale.spacing_m * 1.2))
                .with_character(FAUNA_CONCENTRATION, FAUNA_CLUSTERING);
            out.push(DistributionSpec {
                id: dist_id,
                kind: FAUNA_TRACT_KIND.into(),
                distribution,
                anchor: CarrierAnchor::Free,
                domain: FaunaDomain {
                    form: FaunaForm::HerdGround,
                    region_id: reg.id,
                    region_km2: reg.area_km2,
                    species: sp_id,
                    lineage: None,
                    prey: Vec::new(),
                    half_length_m: 0.,
                    half_width_m: 0.,
                    bearing_rad: 0.,
                    abundance: max_standing,
                    salience: max_standing,
                    favoured: false,
                    waypoints: Vec::new(),
                    is_tract: true,
                },
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<Self::Domain>, magnitude: f64) -> Radii {
        let (hl, hw) = fauna_axes(magnitude, 1.55);
        Radii::of_extent(2. * hw).with_localize(2. * hl)
    }

    fn sites(&self, search: &Search<'_, Self::Domain>) -> Result<Vec<Site>, String> {
        let host = search.distribution.or(search.established);
        let Some(subj) = host else {
            return Ok(Vec::new());
        };
        let reg_idx_opt = self.region_index(subj.domain.region_id);
        let spread = search
            .within_m
            .min(self.scale.span_m * 0.45)
            .max(self.scale.finest_m * 3.);
        let terrain = &self.terrain;
        let scatter = Chance::for_seed(self.seed ^ 0x4641_554e, "fauna.sites")
            .about(&search.at[0].to_bits().to_le_bytes())
            .about(&search.at[1].to_bits().to_le_bytes());
        let mut out = Vec::new();
        for idx in 0..SITE_CANDIDATES {
            let sub = scatter.nth(idx as i32);
            let ang = sub.angle([0., 0.]);
            let rad = spread * sub.unit([1., 0.]).sqrt();
            let pt = [search.at[0] + rad * ang.cos(), search.at[1] + rad * ang.sin()];
            if !self.holds_frame(pt) {
                continue;
            }
            if let Some(target_idx) = reg_idx_opt {
                if !self
                    .region_index_spatial
                    .covering(Position::XY(pt))?
                    .contains(&target_idx)
                {
                    continue;
                }
            }
            if !self
                .exclusion_index
                .covering(Position::XY(pt))?
                .is_empty()
            {
                continue;
            }
            let h = terrain.height(pt, self.d.detail_map().at(pt)).unwrap_or(0.);
            let weight = if search
                .established
                .is_some_and(|s| s.domain.form == FaunaForm::ApexLair)
            {
                0.35 + (h.max(0.) / 1_500.).clamp(0., 1.2)
            } else if search
                .established
                .is_some_and(|s| s.domain.form == FaunaForm::BreedingColony)
            {
                0.35 + (1. - (h.abs() / 180.).clamp(0., 1.))
            } else {
                0.5 + 0.5 * sub.unit([2., 0.])
            };
            out.push(Site {
                point: pt,
                anchor: CarrierAnchor::Free,
                weight,
                bearing_rad: sub.unit([3., 0.]) * PI,
            });
        }
        Ok(out)
    }

    fn localize(
        &self,
        id: Id,
        distribution: &Subject<Self::Domain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<Self::Domain>, String> {
        let dom = &distribution.domain;
        let reg_idx = self.region_index(dom.region_id).unwrap_or(0);
        let great = (magnitude / (dom.region_km2 * 0.15).max(1e-4))
            .sqrt()
            .clamp(0., 1.);
        let setting = if reg_idx < self.natural.regions.len() {
            self.setting_for_region(reg_idx, great)
        } else {
            FaunaSetting::typical()
        };
        let form = draw_weighed(&FAUNA_FORMS, self.seed, "fauna.form", id, &setting)
            .map_or(FaunaForm::HerdGround, |f| f.entry.key);
        let (sp_id, lineage, prey) = self
            .choose_species_for(dom.region_id, form)
            .unwrap_or((dom.species, None, Vec::new()));
        let facts = form.item();
        let (half_length_m, half_width_m) = fauna_axes(magnitude, facts.elongation);
        let radii = Radii::of_extent(2. * half_width_m).with_localize(2. * half_length_m);
        let salience_tier = match form {
            FaunaForm::ApexLair => Salience::Landmark,
            FaunaForm::HerdGround | FaunaForm::BreedingColony if great >= 0.45 => {
                Salience::Landmark
            }
            _ => Salience::Subordinate,
        };
        Ok(Occurrence {
            kind: facts.published_kind.into(),
            at: site.point,
            geometry: Geometry::Point {
                coordinates: Position::XY(site.point),
            },
            anchor: site.anchor,
            stretch: None,
            radii,
            salience: salience_tier,
            domain: FaunaDomain {
                form,
                region_id: dom.region_id,
                region_km2: dom.region_km2,
                species: sp_id,
                lineage,
                prey,
                half_length_m,
                half_width_m,
                bearing_rad: site.bearing_rad,
                abundance: dom.abundance,
                salience: dom.abundance * (0.6 + 0.8 * great),
                favoured: false,
                waypoints: Vec::new(),
                is_tract: false,
            },
        })
    }

    fn settle(&self, subject: &mut Subject<Self::Domain>, site: &Site) -> Result<(), String> {
        if !subject.domain.waypoints.is_empty() {
            return Ok(());
        }
        subject.domain.bearing_rad = site.bearing_rad;
        if matches!(subject.geometry, Geometry::Point { .. }) {
            subject.geometry = Geometry::Point {
                coordinates: Position::XY(site.point),
            };
        }
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<Self::Domain>,
    ) -> Result<Articulation<Self::Ground>, String> {
        let center = subject.locus_point();
        let dom = subject.domain.clone();
        if dom.is_tract || dom.half_length_m <= 0. || !self.holds_frame(center) {
            return Ok(Articulation::default());
        }
        let k = self.kernel();
        let facts = dom.form.item();
        let seed = id_seed(subject.place_id);
        let mesh_m = self
            .scale
            .finest_m
            .max(0.08 * dom.half_width_m)
            .max(4.0);
        let mut edge = self.d.edge(seed, "fauna-range");
        edge.mesh_m = edge.mesh_m.max(mesh_m);
        edge.pull_m = edge.pull_m.max(0.14 * dom.half_width_m);
        edge.scale_m = edge.scale_m.max(0.60 * dom.half_width_m);

        if facts.point_locus {
            let pt_geom = Geometry::Point {
                coordinates: Position::XY(center),
            };
            let territory = halo(k, center, &|_| dom.half_width_m.max(mesh_m), &edge)?
                .unwrap_or_else(|| pt_geom.clone());
            subject.geometry = pt_geom;
            return Ok(Articulation {
                body: Some(Body::new(territory, dom.half_width_m)),
                ground: Vec::new(),
            });
        }

        if facts.linear_corridor {
            let line = if dom.waypoints.len() >= 2 {
                Geometry::LineString {
                    coordinates: dom.waypoints.iter().map(|&p| Position::XY(p)).collect(),
                }
            } else {
                let draw = Chance::for_seed(seed, "migration-trace");
                migration_trace(center, dom.bearing_rad, dom.half_length_m, &draw)
            };
            let Some(clipped) = k.clip_trace(&line, &self.d.outline)? else {
                return Ok(Articulation::default());
            };
            subject.geometry = clipped.clone();
            return Ok(Articulation {
                body: Some(Body::new(clipped, dom.half_width_m)),
                ground: Vec::new(),
            });
        }

        let raw = if matches!(
            subject.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        ) {
            Some(subject.geometry.clone())
        } else {
            let lobe_noise = Noise::new(
                Chance::for_seed(seed, "fauna-halo"),
                (0.85 * dom.half_width_m).max(mesh_m * 4.),
                3,
            );
            halo(
                k,
                center,
                &|dir| {
                    let (s, c) = dom.bearing_rad.sin_cos();
                    let along = dir[0] * c + dir[1] * s;
                    let across = -dir[0] * s + dir[1] * c;
                    let denom = ((along / dom.half_length_m.max(1.)).powi(2)
                        + (across / dom.half_width_m.max(1.)).powi(2))
                    .sqrt()
                    .max(1e-6);
                    let base = 1. / denom;
                    let probe = [center[0] + base * dir[0], center[1] + base * dir[1]];
                    let lobe = 1.0 + 0.22 * lobe_noise.signed(probe);
                    (base * lobe).max(mesh_m)
                },
                &edge,
            )?
        };
        let Some(mut geom) = raw.and_then(atlas_map::regions::polygon) else {
            return Ok(Articulation::default());
        };
        let Some(in_outline) = self
            .outline_mask
            .intersection(&geom)?
            .and_then(atlas_map::regions::polygon)
        else {
            return Ok(Articulation::default());
        };
        geom = in_outline;
        if dom.form == FaunaForm::HerdGround {
            if let Some(ref mask) = self.land_mask {
                let Some(on_land) = mask
                    .intersection(&geom)?
                    .and_then(atlas_map::regions::polygon)
                else {
                    return Ok(Articulation::default());
                };
                geom = on_land;
            }
        }
        let gb = geometry_bounds(&geom);
        for idx in self.exclusion_index.query(gb)? {
            let cut = &self.exclusions[idx];
            if k.relation(&geom, cut, Predicate::Intersects)? {
                match k
                    .overlay(&geom, cut, Overlay::Difference)?
                    .and_then(atlas_map::regions::polygon)
                {
                    Some(rem) => geom = rem,
                    None => return Ok(Articulation::default()),
                }
            }
        }
        subject.geometry = geom.clone();
        Ok(Articulation {
            body: Some(Body::new(geom, dom.half_width_m)),
            ground: Vec::new(),
        })
    }

    fn decompose(
        &self,
        _: &Subject<Self::Domain>,
    ) -> Result<Vec<Occurrence<Self::Domain>>, String> {
        Ok(Vec::new())
    }

    fn effects(&self, _: &Subject<Self::Domain>) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }

    fn effect_footprint(
        &self,
        _: &Subject<Self::Domain>,
        _: &Effect,
    ) -> Result<Option<Geometry>, String> {
        Ok(None)
    }

    fn accounted_budget(&self, subject: &Subject<Self::Domain>) -> f64 {
        if subject.domain.is_tract {
            0.
        } else {
            subject.domain.ground_km2()
        }
    }
}

fn migration_trace(center: Point, bearing_rad: f64, half_length_m: f64, draw: &Chance) -> Geometry {
    let steps = 7usize;
    let step_len = (2. * half_length_m) / (steps - 1) as f64;
    let (s, c) = bearing_rad.sin_cos();
    let mut coords = Vec::with_capacity(steps);
    for i in 0..steps {
        let t = i as f64 - (steps - 1) as f64 * 0.5;
        let bend = (draw.nth(i as i32).unit([1., 0.]) - 0.5) * 0.25 * half_length_m;
        coords.push(Position::XY([
            center[0] + t * step_len * c - bend * s,
            center[1] + t * step_len * s + bend * c,
        ]));
    }
    Geometry::LineString {
        coordinates: coords,
    }
}

pub(super) fn resolve_fauna(ctx: FaunaContext<'_>) -> Result<SubjectSet<FaunaDomain>, String> {
    let k = ctx.d.k;
    let region_shapes: Vec<Geometry> = ctx
        .natural
        .regions
        .iter()
        .map(|r| r.geometry.clone())
        .collect();
    let region_index_spatial = k.index(&region_shapes)?;
    let outline_mask = k.prepare_area(&ctx.d.outline)?;
    let land_mask = super::union(k, &region_shapes)?
        .map(|g| k.prepare_area(&g))
        .transpose()?;
    let exclusions: Vec<Geometry> = ctx
        .d
        .supports(&[SupportKind::Exclusion])
        .filter_map(|s| atlas_map::regions::polygon(s.geometry.clone()))
        .collect();
    let exclusion_index = k.index(&exclusions)?;
    let terrain = ctx.d.terrain.evaluator(k)?;
    let family = Fauna {
        d: ctx.d,
        terrain,
        scale: ctx.scale,
        seed: ctx.seed,
        controls: ctx.controls,
        natural: ctx.natural,
        region_index_spatial,
        biota: ctx.biota,
        held: ctx.held,
        outline_mask,
        land_mask,
        exclusions,
        exclusion_index,
    };
    let mut known = Vec::new();
    for r in ctx.ranges {
        let held = match ctx.parent {
            Some(p) => p.get(r.id)?.is_some(),
            None => false,
        };
        if !held {
            if let Some(subj) = family.known_range(r)? {
                known.push(subj);
            }
        }
    }
    for l in ctx.lairs {
        let held = match ctx.parent {
            Some(p) => p.get(l.id)?.is_some(),
            None => false,
        };
        if !held {
            if let Some(subj) = family.known_lair(l)? {
                known.push(subj);
            }
        }
    }
    let resolved = resolve(&family, k, ctx.scale, ctx.parent, known)?;
    Ok(resolved.set)
}

pub(super) fn fauna_features(
    set: &SubjectSet<FaunaDomain>,
    species: &[Species],
) -> Vec<ProcessFeature> {
    let Ok(subjects) = set.all() else {
        return Vec::new();
    };
    let records = |ids: &[Id]| -> Vec<serde_json::Value> {
        ids.iter()
            .filter_map(|id| species.iter().find(|s| s.id == *id))
            .map(species_record)
            .collect()
    };
    let mut out = Vec::new();
    for subj in subjects {
        if subj.is_distribution() || subj.domain.is_tract {
            continue;
        }
        let dom = &subj.domain;
        let facts = dom.form.item();
        let sp_records = records(&[dom.species]);
        if sp_records.is_empty() {
            continue;
        }
        let geometry = if facts.point_locus {
            Geometry::Point {
                coordinates: Position::XY(subj.locus_point()),
            }
        } else {
            match subj.roles.body.as_ref() {
                Some(b) => b.geometry.clone(),
                None => continue,
            }
        };
        let attributes = if dom.form == FaunaForm::ApexLair {
            json!({
                "salience": dom.salience,
                "species": sp_records,
                "prey": dom.prey,
                "favoured": dom.favoured,
            })
        } else {
            json!({
                "faunaForm": class_name(dom.form),
                "abundance": dom.abundance,
                "prey": dom.prey,
                "species": sp_records,
            })
        };
        out.push(ProcessFeature {
            id: subj.place_id,
            layer: "wildlife",
            kind: facts.published_kind.into(),
            geometry,
            attributes,
            subject: subj.to_meta(),
        });
    }
    out
}

pub(super) fn fauna_instances(set: &SubjectSet<FaunaDomain>) -> Vec<crate::prominence::Instance> {
    let Ok(subjects) = set.all() else {
        return Vec::new();
    };
    subjects
        .into_iter()
        .filter(|s| {
            !s.is_distribution() && !s.domain.is_tract && s.domain.form == FaunaForm::ApexLair
        })
        .map(|s| crate::prominence::Instance {
            id: s.place_id,
            layer: "wildlife".into(),
            kind: "lair".into(),
            class: s.domain.lineage.or(Some(s.domain.species)),
            at: s.locus_point(),
            salience: s.domain.salience,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_catalogue::check_closed;

    #[test]
    fn fauna_forms_catalogue_is_closed_and_emits_only_bounded_wildlife_kinds() {
        assert_eq!(check_closed::<FaunaForm>(), Ok(()));
        let kinds: Vec<&str> = FAUNA_FORMS.iter().map(|f| f.published_kind).collect();
        assert_eq!(
            kinds,
            vec!["herd-range", "migration-route", "colony", "lair"]
        );
        let coastal = FaunaSetting {
            coastal_or_wet: 0.9,
            great: 0.25,
            ..FaunaSetting::typical()
        };
        assert!(FaunaForm::BreedingColony.item().weight(&coastal) > 0.5);
        let crag = FaunaSetting {
            crag_or_cover_shelter: 0.9,
            apex_prey: 0.85,
            ..FaunaSetting::typical()
        };
        assert!(FaunaForm::ApexLair.item().weight(&crag) > 0.35);
    }
}
