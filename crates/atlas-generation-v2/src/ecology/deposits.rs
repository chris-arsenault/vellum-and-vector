//! Mineralized ore veins, alluvial placer gravels, closed-basin salt fields, peat bogs,
//! and continental-shelf fishing banks: the `Deposits` [`Family`] of [`crate::resolution`].
//!
//! Internal [`Resources`] records keep every place-level substrate, timber, forage, and
//! hazard rating for downstream Civilization siting and economy, while [`Deposits`]
//! resolves only the **5** bounded `"resources"` vector feature kinds (`mineral-vein`,
//! `placer`, `evaporite`, `peat`, `fish`) across world, regional, and local map scales —
//! anchoring macro mining districts and banks while localizing prospectable lodes, river
//! gravel bars, salt pans, peat cuttings, and nearshore shoals and decomposing macro
//! mining districts into `PartOf` high-grade ore veins.
use super::{
    class_name, id_seed, BodyKind, Commodity, Domain, NaturalRegions, Place, ResourceControls,
    ResourceKind, ResourceSite, Soils, SupportKind,
};
use crate::{
    chance::{Chance, Noise},
    forming::{corridor, halo},
    resolution::{
        draw_weighed, resolve, Articulation, Authority, Body, BodyZone, CarrierAnchor,
        Distribution, DistributionSpec, Effect, Family, FamilyKey, Occurrence, Radii, RoleSet,
        Salience, Search, Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{intersects, xy, Point},
    stage::ProcessFeature,
    store::geometry_bounds,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{
    spatial::{AreaMask, Overlay, SpatialIndex, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use atlas_materials::{Crust, Setting};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{f64::consts::PI, rc::Rc};

const DEPOSIT_TRACT_KIND: &str = "deposit-tract";
const DEPOSIT_BUDGET_SHARE: f64 = 0.008;
const DEPOSIT_CONCENTRATION: f64 = 0.84;
const DEPOSIT_CLUSTERING: f64 = 0.42;
const DEPOSIT_SPACING_SHARE: f64 = 0.18;
const MIN_DEPOSIT_SPACING_M: f64 = 1_100.0;
const DEPOSIT_CONSTITUENT_SHARE: f64 = 0.12;
const SITE_CANDIDATES: usize = 8;

/// Morphological resource deposit form in [`DEPOSIT_FORMS`].
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum DepositForm {
    MineralVein,
    PlacerBar,
    SaltField,
    PeatBog,
    FishingBank,
}

/// Catalogue properties of one [`DepositForm`] in [`DEPOSIT_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DepositFormFacts {
    #[serde(flatten)]
    pub entry: Entry<DepositForm>,
    pub published_kind: &'static str,
    pub decomposes: bool,
    pub marine: bool,
    pub ribbon: bool,
    pub elongation: f64,
}

impl DepositForm {
    pub const ALL: [Self; 5] = [
        Self::MineralVein,
        Self::PlacerBar,
        Self::SaltField,
        Self::PeatBog,
        Self::FishingBank,
    ];
}

impl CatalogueKey for DepositForm {
    type Item = DepositFormFacts;
    fn catalogue() -> &'static Catalogue<DepositFormFacts> {
        &DEPOSIT_FORMS
    }
}
impl Closed for DepositForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for DepositFormFacts {
    type Key = DepositForm;
    fn entry(&self) -> &Entry<DepositForm> {
        &self.entry
    }
}

/// Geological, hydrological, soil, and shelf conditions weighed when drawing a [`DepositForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DepositSetting {
    pub hard_rock_fault: f64,
    pub alluvial_drainage: f64,
    pub arid_basin: f64,
    pub waterlogged_organic: f64,
    pub marine_shelf: f64,
    pub great: f64,
}

impl Inputs for DepositSetting {
    fn typical() -> Self {
        Self {
            hard_rock_fault: 0.45,
            alluvial_drainage: 0.35,
            arid_basin: 0.15,
            waterlogged_organic: 0.2,
            marine_shelf: 0.0,
            great: 0.35,
        }
    }
}

impl Weighed<DepositSetting> for DepositFormFacts {
    fn weight(&self, at: &DepositSetting) -> f64 {
        if at.marine_shelf > 0.5 {
            return if self.entry.key == DepositForm::FishingBank {
                at.marine_shelf * (0.45 + 0.75 * at.great)
            } else {
                0.0
            };
        }
        match self.entry.key {
            DepositForm::MineralVein => {
                if at.hard_rock_fault < 0.12 {
                    0.0
                } else {
                    at.hard_rock_fault.powf(1.2) * (0.45 + 0.75 * at.great)
                }
            }
            DepositForm::PlacerBar => {
                if at.alluvial_drainage < 0.15 {
                    0.0
                } else {
                    at.alluvial_drainage
                        * (0.35 + 0.65 * at.hard_rock_fault)
                        * (1.1 - 0.5 * at.great)
                }
            }
            DepositForm::SaltField => {
                if at.arid_basin < 0.25 {
                    0.0
                } else {
                    at.arid_basin.powf(1.4) * (0.4 + 0.6 * at.great)
                }
            }
            DepositForm::PeatBog => {
                if at.waterlogged_organic < 0.22 {
                    0.0
                } else {
                    at.waterlogged_organic.powf(1.3) * (1.0 - 0.35 * at.great).max(0.25)
                }
            }
            DepositForm::FishingBank => 0.0,
        }
    }
}

/// Authored catalogue of multi-scale resource deposit forms.
pub static DEPOSIT_FORMS: Catalogue<DepositFormFacts> = Catalogue {
    id: "depositForms",
    name: "Resource deposit forms",
    about: "Mineralized ore veins, alluvial placer gravels, closed-basin salt fields, peat bogs, and continental-shelf fishing banks.",
    items: &[
        DepositFormFacts {
            entry: Entry::new(DepositForm::MineralVein, "Mineral vein").about(
                "Hydrothermal lode, porphyry stock, magmatic seam, or mining district along crustal structures.",
            ),
            published_kind: "mineral-vein",
            decomposes: true,
            marine: false,
            ribbon: true,
            elongation: 4.8,
        },
        DepositFormFacts {
            entry: Entry::new(DepositForm::PlacerBar, "Placer gravels").about(
                "Heavy-mineral alluvial gravel bar concentrated in downstream river bends.",
            ),
            published_kind: "placer",
            decomposes: false,
            marine: false,
            ribbon: true,
            elongation: 3.6,
        },
        DepositFormFacts {
            entry: Entry::new(DepositForm::SaltField, "Salt field").about(
                "Closed-basin evaporite pan or crystalline brine deposit.",
            ),
            published_kind: "evaporite",
            decomposes: false,
            marine: false,
            ribbon: false,
            elongation: 1.5,
        },
        DepositFormFacts {
            entry: Entry::new(DepositForm::PeatBog, "Peat bog").about(
                "Deep waterlogged organic peat bed accumulated in cool, poorly drained hollows.",
            ),
            published_kind: "peat",
            decomposes: false,
            marine: false,
            ribbon: false,
            elongation: 1.6,
        },
        DepositFormFacts {
            entry: Entry::new(DepositForm::FishingBank, "Fishing bank").about(
                "Productive continental-shelf shoal, upwelling ground, or estuarine fishery.",
            ),
            published_kind: "fish",
            decomposes: false,
            marine: true,
            ribbon: false,
            elongation: 1.9,
        },
    ],
};

/// Persisted domain payload for one `Deposits` subject.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositDomain {
    pub form: DepositForm,
    pub place_id: Id,
    pub place_km2: f64,
    pub source_id: Id,
    pub commodity: Option<Commodity>,
    pub species: Option<Id>,
    pub setting: Option<Setting>,
    pub grade: f64,
    pub access: f64,
    pub burial_m: f64,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub bearing_rad: f64,
    #[serde(default)]
    pub is_tract: bool,
}

impl DepositDomain {
    fn ground_km2(&self) -> f64 {
        PI * self.half_length_m * self.half_width_m / 1e6
    }
}

pub(super) struct DepositContext<'a> {
    pub d: &'a Domain<'a>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub controls: &'a ResourceControls,
    pub natural: &'a NaturalRegions,
    pub soils: &'a Soils,
    pub sites: &'a [ResourceSite],
    pub parent: Option<&'a SubjectSet<DepositDomain>>,
}

struct Deposits<'a> {
    d: &'a Domain<'a>,
    scale: ScaleContext,
    seed: u64,
    controls: &'a ResourceControls,
    natural: &'a NaturalRegions,
    places_index: super::Places<'a>,
    soils: &'a Soils,
    outline_mask: Rc<dyn AreaMask>,
    land_mask: Option<Rc<dyn AreaMask>>,
    rivers: Vec<Geometry>,
    river_index: Box<dyn SpatialIndex + 'a>,
}

fn deposit_axes(budget_km2: f64, elongation: f64) -> (f64, f64) {
    let area_m2 = (budget_km2.max(0.) * 1e6).max(36.);
    let hw = (area_m2 / (PI * elongation.max(1.))).sqrt().max(3.);
    let hl = hw * elongation.max(1.);
    (hl, hw)
}

impl Deposits<'_> {
    fn kernel(&self) -> &dyn SpatialKernel {
        self.d.k
    }

    fn holds_frame(&self, p: Point) -> bool {
        let f = self.d.frame;
        p[0] >= f.0 && p[0] <= f.2 && p[1] >= f.1 && p[1] <= f.3
    }

    fn place_by_id(&self, target: Id) -> Option<Place> {
        self.natural
            .every_place()
            .find(|&p| self.natural.shape(p).2 == target)
    }

    fn nearest_river(&self, p: Point, within_m: f64) -> Option<(usize, f64, f64)> {
        let search = Bounds(
            p[0] - within_m,
            p[1] - within_m,
            p[0] + within_m,
            p[1] + within_m,
        );
        let hits = self.river_index.distances(search, Position::XY(p)).ok()?;
        let &(idx, dist) = hits.first().filter(|&&(_, d)| d <= within_m)?;
        Some((idx, dist, line_bearing_near(&self.rivers[idx], p)))
    }

    fn setting_for_place(&self, place: Place, pt: Point, great: f64) -> DepositSetting {
        if let Place::Body(b) = place {
            if self.natural.bodies[b].kind == BodyKind::Sea {
                return DepositSetting {
                    hard_rock_fault: 0.0,
                    alluvial_drainage: 0.0,
                    arid_basin: 0.0,
                    waterlogged_organic: 0.0,
                    marine_shelf: (0.45 + 0.55 * self.controls.fish).clamp(0., 1.),
                    great: great.clamp(0., 1.),
                };
            }
        }
        let cond = self.natural.conditions(place);
        let catena = self.soils.catena(self.natural, place);
        let crust = match place {
            Place::Region(r) => self.natural.regions[r].character.crust,
            Place::Body(b) => self.natural.bodies[b]
                .region
                .and_then(|r| self.natural.regions.get(r as usize))
                .and_then(|r| r.character.crust),
        };
        let crust_mineral = match crust {
            Some(Crust::Volcanic | Crust::Shield) => 0.85,
            Some(Crust::Metamorphic) => 0.76,
            Some(Crust::Sedimentary | Crust::ShelfSediment) => 0.55,
            _ => 0.35,
        };
        let hard_rock_fault = (crust_mineral * (0.45 + 1.1 * cond.slope).min(1.25)).clamp(0., 1.);
        let river_reach = (0.14 * self.scale.span_m).max(300.);
        let river_near = self
            .nearest_river(pt, river_reach)
            .map_or(0., |(_, d, _)| (1. - d / river_reach).clamp(0., 1.));
        let alluvial_drainage =
            (0.65 * river_near + 0.35 * (cond.floodplain * 4.0).min(1.)).clamp(0., 1.);
        let salinity = catena.dominant().map_or(0., |s| s.salinity);
        let organic = catena
            .dominant()
            .map_or(0., |s| (s.organic * s.anaerobic).sqrt());
        let arid_basin = (salinity.max((0.32 - cond.air.moisture()).max(0.) * 2.4)).clamp(0., 1.);
        let waterlogged_organic = (organic
            * (1.2 - (cond.air.summer_c() - 18.).max(0.) / 14.).clamp(0.2, 1.))
        .clamp(0., 1.);
        DepositSetting {
            hard_rock_fault,
            alluvial_drainage,
            arid_basin,
            waterlogged_organic,
            marine_shelf: 0.0,
            great: great.clamp(0., 1.),
        }
    }

    fn commodity_for(&self, form: DepositForm, place: Place, draw: &Chance) -> Option<Commodity> {
        match form {
            DepositForm::SaltField => Some(Commodity::Salt),
            DepositForm::PeatBog => Some(Commodity::Peat),
            DepositForm::FishingBank => None,
            DepositForm::PlacerBar => Some(Commodity::PreciousMetal),
            DepositForm::MineralVein => {
                let crust = match place {
                    Place::Region(r) => self.natural.regions[r].character.crust,
                    Place::Body(b) => self.natural.bodies[b]
                        .region
                        .and_then(|r| self.natural.regions.get(r as usize))
                        .and_then(|r| r.character.crust),
                };
                let u = draw.unit([9., 0.]);
                Some(match crust {
                    Some(Crust::Volcanic) => {
                        if u < 0.42 {
                            Commodity::BaseMetal
                        } else if u < 0.78 {
                            Commodity::PreciousMetal
                        } else {
                            Commodity::Sulphur
                        }
                    }
                    Some(Crust::Shield | Crust::Metamorphic) => {
                        if u < 0.48 {
                            Commodity::Iron
                        } else if u < 0.76 {
                            Commodity::PreciousMetal
                        } else {
                            Commodity::Gems
                        }
                    }
                    Some(Crust::Sedimentary | Crust::ShelfSediment) => {
                        if u < 0.58 {
                            Commodity::Coal
                        } else {
                            Commodity::Iron
                        }
                    }
                    _ => {
                        if u < 0.45 {
                            Commodity::Iron
                        } else if u < 0.85 {
                            Commodity::BaseMetal
                        } else {
                            Commodity::PreciousMetal
                        }
                    }
                })
            }
        }
    }

    fn known_site(&self, s: &ResourceSite) -> Result<Option<Subject<DepositDomain>>, String> {
        if !s.pinned {
            return Ok(None);
        }
        let form = match s.kind {
            ResourceKind::MineralVein => DepositForm::MineralVein,
            ResourceKind::Placer => DepositForm::PlacerBar,
            ResourceKind::Evaporite => DepositForm::SaltField,
            ResourceKind::Peat => DepositForm::PeatBog,
            ResourceKind::Fish => DepositForm::FishingBank,
            _ => return Ok(None),
        };
        let facts = form.item();
        let b = self.kernel().bounds(&s.geometry)?;
        let dx = (b.2 - b.0).abs().max(1.);
        let dy = (b.3 - b.1).abs().max(1.);
        let floor_m = self.scale.detail_m.max(3.);
        let half_length_m = (0.5 * dx.max(dy)).max(floor_m * 1.5);
        let half_width_m = match &s.geometry {
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => {
                let area = self.kernel().area(&s.geometry)?.max(1.);
                (area / (PI * half_length_m)).clamp(floor_m, half_length_m)
            }
            _ => (half_length_m / facts.elongation).max(floor_m),
        };
        let at = xy(self.kernel().interior_position(&s.geometry)?);
        let (place_id, place_km2) = self.places_index.at(at)?.map_or((s.source, 100.), |p| {
            let (_, km2, id) = self.natural.shape(p);
            (id, km2)
        });
        let extent_m = 2. * half_width_m;
        let mut radii = Radii::of_extent(extent_m).with_localize(2. * half_length_m);
        if facts.decomposes {
            radii = radii.with_constituents((DEPOSIT_CONSTITUENT_SHARE * extent_m).max(20.));
        }
        let articulated = matches!(
            s.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        );
        let mut roles = RoleSet::default().with_locus(at, 0.);
        if articulated {
            roles = roles.with_body(Body::new(s.geometry.clone(), half_width_m));
        }
        Ok(Some(
            Subject::new(
                s.id,
                facts.published_kind,
                s.geometry.clone(),
                DepositDomain {
                    form,
                    place_id,
                    place_km2,
                    source_id: s.source,
                    commodity: s.commodity,
                    species: s.species,
                    setting: s.setting,
                    grade: s.grade,
                    access: s.access,
                    burial_m: s.burial_m,
                    half_length_m,
                    half_width_m,
                    bearing_rad: if dx >= dy { 0. } else { 0.5 * PI },
                    is_tract: false,
                },
            )
            .with_roles(roles)
            .with_radii(radii)
            .with_articulated(articulated)
            .with_authority(Authority::Generated)
            .with_salience(Salience::Subordinate),
        ))
    }
}

impl Family for Deposits<'_> {
    type Domain = DepositDomain;
    type Ground = ();
    const KEY: FamilyKey = FamilyKey::Deposits;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<Self::Domain>>, String> {
        let mut out = Vec::new();
        for place in self.natural.every_place() {
            if let Place::Body(b) = place {
                if !matches!(
                    self.natural.bodies[b].kind,
                    BodyKind::Sea | BodyKind::SaltPan | BodyKind::LakeBed | BodyKind::Volcano
                ) {
                    continue;
                }
            }
            let (geom, area_km2, place_id) = self.natural.shape(place);
            if area_km2 <= 0. || !intersects(geometry_bounds(geom), scale.frame) {
                continue;
            }
            let Some(poly) = atlas_map::regions::polygon(geom.clone()) else {
                continue;
            };
            let at = xy(self.kernel().interior_position(geom)?);
            let setting = self.setting_for_place(place, at, 0.4);
            let potential = setting
                .hard_rock_fault
                .max(setting.alluvial_drainage * 0.75)
                .max(setting.arid_basin)
                .max(setting.waterlogged_organic)
                .max(setting.marine_shelf);
            if potential < 0.16 {
                continue;
            }
            let total_km2 = area_km2
                * potential
                * DEPOSIT_BUDGET_SHARE
                * (0.45 + 0.9 * self.controls.abundance);
            if total_km2 <= 0. {
                continue;
            }
            let span_m = (area_km2.max(0.01) * 1e6).sqrt();
            let spacing_m = (DEPOSIT_SPACING_SHARE * span_m)
                .mul_add(1.15 - 0.55 * self.controls.clustering, 0.)
                .max(MIN_DEPOSIT_SPACING_M);
            let dist_id = self
                .d
                .lineage
                .own("deposit-tract", &format!("{place_id}:deposits"));
            let distribution = Distribution::new(poly, total_km2, spacing_m)
                .with_uncertainty((0.18 * span_m).max(scale.resolve_m * 1.2))
                .with_character(
                    DEPOSIT_CONCENTRATION,
                    (DEPOSIT_CLUSTERING * (0.5 + 0.7 * self.controls.clustering)).clamp(0.1, 0.9),
                );
            let default_form = if setting.marine_shelf > 0.5 {
                DepositForm::FishingBank
            } else {
                DepositForm::MineralVein
            };
            out.push(DistributionSpec {
                id: dist_id,
                kind: DEPOSIT_TRACT_KIND.into(),
                distribution,
                anchor: CarrierAnchor::Free,
                domain: DepositDomain {
                    form: default_form,
                    place_id,
                    place_km2: area_km2,
                    source_id: place_id,
                    commodity: None,
                    species: None,
                    setting: None,
                    grade: potential,
                    access: 0.7,
                    burial_m: 0.,
                    half_length_m: 0.,
                    half_width_m: 0.,
                    bearing_rad: 0.,
                    is_tract: true,
                },
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<Self::Domain>, magnitude: f64) -> Radii {
        let (hl, hw) = deposit_axes(magnitude, 2.5);
        Radii::of_extent(2. * hw).with_localize(2. * hl)
    }

    fn sites(&self, search: &Search<'_, Self::Domain>) -> Result<Vec<Site>, String> {
        let host = search.distribution.or(search.established);
        let Some(subj) = host else {
            return Ok(Vec::new());
        };
        let place_opt = self.place_by_id(subj.domain.place_id);
        let spread = search
            .within_m
            .min(self.scale.span_m * 0.45)
            .max(self.scale.detail_m * 3.);
        let scatter = Chance::for_seed(self.seed ^ 0x4445_504f, "deposit.sites")
            .about(&search.at[0].to_bits().to_le_bytes())
            .about(&search.at[1].to_bits().to_le_bytes());
        let mut out = Vec::new();
        for idx in 0..SITE_CANDIDATES {
            let sub = scatter.nth(idx as i32);
            let ang = sub.angle([0., 0.]);
            let rad = spread * sub.unit([1., 0.]).sqrt();
            let pt = [
                search.at[0] + rad * ang.cos(),
                search.at[1] + rad * ang.sin(),
            ];
            if !self.holds_frame(pt) {
                continue;
            }
            let setting = if let Some(place) = place_opt {
                let hit = self.places_index.at(pt)?;
                if hit != Some(place) {
                    if let Place::Region(r_idx) = place {
                        let in_body_of_reg = match hit {
                            Some(Place::Body(b_idx)) => {
                                self.natural.bodies[b_idx].region == Some(r_idx as u32)
                            }
                            _ => false,
                        };
                        if !in_body_of_reg {
                            continue;
                        }
                    } else {
                        continue;
                    }
                }
                self.setting_for_place(place, pt, 0.35)
            } else {
                DepositSetting::typical()
            };
            let river = self.nearest_river(pt, (0.14 * self.scale.span_m).max(300.));
            let bearing_rad = river.map_or_else(|| sub.unit([2., 0.]) * PI, |(_, _, b)| b);
            let weight = 0.25
                + setting.hard_rock_fault
                + 0.8 * setting.alluvial_drainage
                + 0.9 * setting.arid_basin
                + 0.8 * setting.waterlogged_organic
                + setting.marine_shelf;
            out.push(Site {
                point: pt,
                anchor: CarrierAnchor::Free,
                weight,
                bearing_rad,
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
        let place = self.place_by_id(dom.place_id).unwrap_or(Place::Region(0));
        let great = (magnitude / (dom.place_km2 * 0.04).max(1e-4))
            .sqrt()
            .clamp(0., 1.);
        let setting = if self.place_by_id(dom.place_id).is_some() {
            self.setting_for_place(place, site.point, great)
        } else {
            DepositSetting::typical()
        };
        let form = draw_weighed(&DEPOSIT_FORMS, self.seed, "deposit.form", id, &setting)
            .map_or(dom.form, |f| f.entry.key);
        let facts = form.item();
        let (half_length_m, half_width_m) = deposit_axes(magnitude, facts.elongation);
        let extent_m = 2. * half_width_m;
        let mut radii = Radii::of_extent(extent_m).with_localize(2. * half_length_m);
        if facts.decomposes {
            radii = radii.with_constituents((DEPOSIT_CONSTITUENT_SHARE * extent_m).max(20.));
        }
        let draw = Chance::for_seed(self.seed, "deposit.grade").about(&id.to_bytes());
        let commodity = if self.place_by_id(dom.place_id).is_some() {
            self.commodity_for(form, place, &draw)
        } else {
            Some(Commodity::Iron)
        };
        let grade = (0.35 + 0.65 * draw.unit([4., 0.]) * (0.5 + 0.5 * dom.grade)).clamp(0.15, 1.);
        let burial_m = if form == DepositForm::MineralVein {
            (draw.unit([5., 0.]) - self.controls.exposure).max(0.) * 110.
        } else if form == DepositForm::PlacerBar {
            (draw.unit([5., 0.]) - self.controls.exposure).max(0.) * 6.
        } else {
            0.
        };
        let access = (0.45 + 0.55 * draw.unit([6., 0.])) / (1. + burial_m * 0.06);
        Ok(Occurrence {
            kind: facts.published_kind.into(),
            at: site.point,
            geometry: Geometry::Point {
                coordinates: Position::XY(site.point),
            },
            anchor: site.anchor,
            stretch: None,
            radii,
            salience: Salience::Subordinate,
            domain: DepositDomain {
                form,
                place_id: dom.place_id,
                place_km2: dom.place_km2,
                source_id: dom.place_id,
                commodity,
                species: None,
                setting: None,
                grade,
                access,
                burial_m,
                half_length_m,
                half_width_m,
                bearing_rad: site.bearing_rad,
                is_tract: false,
            },
        })
    }

    fn settle(&self, subject: &mut Subject<Self::Domain>, site: &Site) -> Result<(), String> {
        subject.domain.bearing_rad = site.bearing_rad;
        if subject.domain.form == DepositForm::PlacerBar {
            let reach = (subject.domain.half_length_m * 2.).max(self.scale.detail_m * 3.);
            if let Some((_, _, bearing)) = self.nearest_river(site.point, reach) {
                subject.domain.bearing_rad = bearing;
            }
        }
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
        let mesh_m = self.scale.detail_m.max(0.08 * dom.half_width_m).max(3.0);
        let mut edge = self.d.edge(seed, "deposit-edge");
        edge.mesh_m = edge.mesh_m.max(mesh_m);
        edge.pull_m = edge.pull_m.max(0.12 * dom.half_width_m);
        edge.scale_m = edge.scale_m.max(0.55 * dom.half_width_m);
        let draw = Chance::for_seed(seed, "deposit-body");
        let lobe_noise = Noise::new(
            Chance::for_seed(seed, "deposit-lobe"),
            (0.85 * dom.half_width_m).max(mesh_m * 4.),
            3,
        );

        let raw = if matches!(
            subject.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        ) {
            Some(subject.geometry.clone())
        } else if facts.ribbon {
            let line = strike_trace(center, dom.bearing_rad, dom.half_length_m, &draw);
            let total = (2. * dom.half_length_m).max(1.);
            corridor(
                k,
                &line,
                &|pt, along| {
                    let t = (along / total).clamp(0., 1.);
                    let pinch = 0.85 + 0.35 * lobe_noise.signed(pt);
                    (dom.half_width_m * pinch * (t * PI).sin().powf(0.45).max(0.2))
                        .max(mesh_m * 0.6)
                },
                &edge,
            )?
        } else {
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
        if let Some(ref mask) = self.land_mask {
            if facts.marine {
                if mask.covers(&geom)? {
                    return Ok(Articulation::default());
                }
                if let Some(on_land) = mask.intersection(&geom)? {
                    let Some(in_sea) = k
                        .overlay(&geom, &on_land, Overlay::Difference)?
                        .and_then(atlas_map::regions::polygon)
                    else {
                        return Ok(Articulation::default());
                    };
                    geom = in_sea;
                }
            } else {
                let Some(on_land) = mask
                    .intersection(&geom)?
                    .and_then(atlas_map::regions::polygon)
                else {
                    return Ok(Articulation::default());
                };
                geom = on_land;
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
        whole: &Subject<Self::Domain>,
    ) -> Result<Vec<Occurrence<Self::Domain>>, String> {
        let dom = &whole.domain;
        if dom.is_tract || !dom.form.item().decomposes {
            return Ok(Vec::new());
        }
        let Some(part_extent) = whole.radii.constituent_m else {
            return Ok(Vec::new());
        };
        let center = whole.locus_point();
        let draw =
            Chance::for_seed(self.seed, "deposit.decompose").about(&whole.place_id.to_bytes());
        let count = 2 + (draw.unit([0., 0.]) * 2.5) as usize;
        let facts = DepositForm::MineralVein.item();
        let (s, c) = dom.bearing_rad.sin_cos();
        let mut out = Vec::new();
        for idx in 0..count {
            let sub = draw.nth(idx as i32 + 1);
            let along = (sub.unit([1., 0.]) - 0.5) * 1.4 * dom.half_length_m;
            let across = (sub.unit([2., 0.]) - 0.5) * 0.8 * dom.half_width_m;
            let pt = [
                center[0] + along * c - across * s,
                center[1] + along * s + across * c,
            ];
            if !self.holds_frame(pt) {
                continue;
            }
            if let Some(ref mask) = self.land_mask {
                let pt_geom = Geometry::Point {
                    coordinates: Position::XY(pt),
                };
                if !mask.covers(&pt_geom).unwrap_or(false) {
                    continue;
                }
            }
            let half_width_m = (0.5 * part_extent * (0.75 + 0.55 * sub.unit([3., 0.]))).max(3.);
            let half_length_m = half_width_m * facts.elongation;
            let radii = Radii::of_extent(2. * half_width_m).with_localize(2. * half_length_m);
            let az = (pt[1] - center[1]).atan2(pt[0] - center[0]);
            let radial = ((pt[0] - center[0]).hypot(pt[1] - center[1]) / dom.half_length_m.max(1.))
                .clamp(0.05, 1.);
            out.push(Occurrence {
                kind: facts.published_kind.into(),
                at: pt,
                geometry: Geometry::Point {
                    coordinates: Position::XY(pt),
                },
                anchor: CarrierAnchor::OnBody {
                    host_id: whole.place_id,
                    zone: BodyZone::Interior,
                    azimuth_rad: az,
                    radial_share: radial,
                },
                stretch: None,
                radii,
                salience: Salience::Subordinate,
                domain: DepositDomain {
                    form: DepositForm::MineralVein,
                    place_id: dom.place_id,
                    place_km2: dom.place_km2,
                    source_id: whole.place_id,
                    commodity: dom.commodity,
                    species: None,
                    setting: dom.setting,
                    grade: (dom.grade * (0.95 + 0.25 * sub.unit([4., 0.]))).clamp(0.2, 1.),
                    access: dom.access,
                    burial_m: dom.burial_m * 0.75,
                    half_length_m,
                    half_width_m,
                    bearing_rad: dom.bearing_rad + (sub.unit([5., 0.]) - 0.5) * 0.45,
                    is_tract: false,
                },
            });
        }
        Ok(out)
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

fn strike_trace(center: Point, bearing_rad: f64, half_length_m: f64, draw: &Chance) -> Geometry {
    let steps = 7usize;
    let step_len = (2. * half_length_m) / (steps - 1) as f64;
    let mut coords = Vec::with_capacity(steps);
    let mut angle = bearing_rad;
    let mut cur = [
        center[0] - half_length_m * bearing_rad.cos(),
        center[1] - half_length_m * bearing_rad.sin(),
    ];
    coords.push(Position::XY(cur));
    for i in 1..steps {
        angle += (draw.nth(i as i32).unit([1., 0.]) - 0.5) * 0.45;
        cur = [
            cur[0] + step_len * angle.cos(),
            cur[1] + step_len * angle.sin(),
        ];
        coords.push(Position::XY(cur));
    }
    Geometry::LineString {
        coordinates: coords,
    }
}

fn line_bearing_near(line: &Geometry, p: Point) -> f64 {
    let coords = match line {
        Geometry::LineString { coordinates } => coordinates.as_slice(),
        Geometry::MultiLineString { coordinates } => {
            coordinates.first().map_or(&[][..], Vec::as_slice)
        }
        _ => return 0.,
    };
    if coords.len() < 2 {
        return 0.;
    }
    let mut best = (f64::INFINITY, 0.);
    for pair in coords.windows(2) {
        let a = xy(pair[0]);
        let b = xy(pair[1]);
        let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
        let d2 = (mid[0] - p[0]).powi(2) + (mid[1] - p[1]).powi(2);
        if d2 < best.0 {
            best = (d2, (b[1] - a[1]).atan2(b[0] - a[0]));
        }
    }
    best.1
}

pub(super) fn resolve_deposits(
    ctx: DepositContext<'_>,
) -> Result<SubjectSet<DepositDomain>, String> {
    let k = ctx.d.k;
    let region_shapes: Vec<Geometry> = ctx
        .natural
        .regions
        .iter()
        .map(|r| r.geometry.clone())
        .collect();
    let places_index = ctx.natural.places(k)?;
    let outline_mask = k.prepare_area(&ctx.d.outline)?;
    let land_mask = super::union(k, &region_shapes)?
        .map(|g| k.prepare_area(&g))
        .transpose()?;
    let rivers: Vec<Geometry> = ctx
        .d
        .supports(&[SupportKind::River])
        .map(|s| s.geometry.clone())
        .collect();
    let river_index = k.index(&rivers)?;
    let family = Deposits {
        d: ctx.d,
        scale: ctx.scale,
        seed: ctx.seed,
        controls: ctx.controls,
        natural: ctx.natural,
        places_index,
        soils: ctx.soils,
        outline_mask,
        land_mask,
        rivers,
        river_index,
    };
    let mut known = Vec::new();
    for s in ctx.sites {
        let held = match ctx.parent {
            Some(p) => p.get(s.id)?.is_some(),
            None => false,
        };
        if !held {
            if let Some(subj) = family.known_site(s)? {
                known.push(subj);
            }
        }
    }
    let resolved = resolve(&family, k, ctx.scale, ctx.parent, known)?;
    Ok(resolved.set)
}

pub(super) fn deposit_features(set: &SubjectSet<DepositDomain>) -> Vec<ProcessFeature> {
    let Ok(subjects) = set.all() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for subj in subjects {
        if subj.is_distribution() || subj.domain.is_tract {
            continue;
        }
        let Some(ref body) = subj.roles.body else {
            continue;
        };
        let dom = &subj.domain;
        let facts = dom.form.item();
        out.push(ProcessFeature {
            id: subj.place_id,
            layer: "resources",
            kind: facts.published_kind.into(),
            geometry: body.geometry.clone(),
            attributes: json!({
                "source": dom.source_id,
                "depositForm": class_name(dom.form),
                "grade": (dom.grade * 100.).round() / 100.,
                "accessibility": (dom.access * 100.).round() / 100.,
                "burialMetres": dom.burial_m.round(),
                "commodity": dom.commodity,
                "species": dom.species,
                "setting": dom.setting,
            }),
            subject: subj.to_meta(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_catalogue::check_closed;

    #[test]
    fn deposit_forms_catalogue_is_closed_and_emits_only_five_bounded_resource_kinds() {
        assert_eq!(check_closed::<DepositForm>(), Ok(()));
        let kinds: Vec<&str> = DEPOSIT_FORMS.iter().map(|f| f.published_kind).collect();
        assert_eq!(
            kinds,
            vec!["mineral-vein", "placer", "evaporite", "peat", "fish"]
        );
        let shelf = DepositSetting {
            marine_shelf: 0.9,
            great: 0.5,
            ..DepositSetting::typical()
        };
        assert!(DepositForm::FishingBank.item().weight(&shelf) > 0.5);
        assert_eq!(DepositForm::MineralVein.item().weight(&shelf), 0.0);

        let arc = DepositSetting {
            hard_rock_fault: 0.85,
            alluvial_drainage: 0.7,
            ..DepositSetting::typical()
        };
        assert!(DepositForm::MineralVein.item().weight(&arc) > 0.4);
        assert!(DepositForm::PlacerBar.item().weight(&arc) > 0.2);
    }
}
