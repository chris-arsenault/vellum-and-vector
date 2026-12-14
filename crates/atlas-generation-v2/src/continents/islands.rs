//! Coastal shelf islands, barrier islands, oceanic chain islets, and offshore skerries: the
//! `Islands` [`Family`] of [`crate::resolution`].
//!
//! Each mainland shoreline opens a 1D coastal shelf [`Distribution`] measured in square kilometres
//! of offshore island and skerry ground (with zero fixed island-count clamps). Macro shelf-chain
//! and oceanic-track islands claim their area first; [`resolve`] localizes barrier islands on
//! smooth shores and rocky islands along rugged headlands, articulates canonical [`Landmass`]
//! polygons **once** so elevation and coastlines see real dry land, and decomposes islands into
//! `PartOf` offshore skerries as `ScaleContext` refines.
use super::*;
use crate::{
    resolution::{
        draw_weighed, organize_on_network, project_onto_line, resolve, sample_line_fraction,
        Articulation, Authority, Body, BodyZone, CarrierAnchor, Distribution, DistributionSpec,
        Effect, Family, FamilyKey, NetworkOrganizeSpec, NetworkSegment, Occupied, Occurrence,
        Radii, RoleSet, Salience, Search, SemanticRelation, Site, Subject, SubjectSet,
    },
    spatial::{contains, edge_distance, intersects, Boundary, Point},
    store::geometry_bounds,
};
use atlas_catalogue::{
    Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Span, Weighed,
};
use atlas_map::{
    spatial::{Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{f64::consts::PI, sync::Arc};

// ---------------------------------------------------------------------------
// 1. Catalogue of Island Forms (`ISLAND_FORMS`)
// ---------------------------------------------------------------------------

/// Morphological habit of an offshore island, barrier bar, volcanic isle, or coastal skerry.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum IslandForm {
    ContinentalIsle,
    BarrierIsle,
    VolcanicIsle,
    Skerry,
}

/// Catalogue properties of one [`IslandForm`] in [`ISLAND_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IslandFormFacts {
    #[serde(flatten)]
    pub entry: Entry<IslandForm>,
    pub stands_alone: bool,
    pub landmark: bool,
    pub shore_parallel: bool,
    pub decomposes_skerries: bool,
    pub elongation: f64,
    pub offshore_multiples: Span,
}

impl IslandForm {
    pub const ALL: [Self; 4] = [
        Self::ContinentalIsle,
        Self::BarrierIsle,
        Self::VolcanicIsle,
        Self::Skerry,
    ];
}

impl CatalogueKey for IslandForm {
    type Item = IslandFormFacts;
    fn catalogue() -> &'static Catalogue<IslandFormFacts> {
        &ISLAND_FORMS
    }
}
impl Closed for IslandForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for IslandFormFacts {
    type Key = IslandForm;
    fn entry(&self) -> &Entry<IslandForm> {
        &self.entry
    }
}

/// Physical coastal and bathymetric readings weighed when drawing an [`IslandForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IslandSetting {
    /// Local coastal ruggedness in `[0, 1]` from shore forms and coastal noise.
    pub ruggedness: f64,
    /// Normalized offshore distance relative to shelf width in `[0, 1]`.
    pub offshore_share: f64,
    /// Volcanic hotspot or oceanic arc track affinity in `[0, 1]`.
    pub volcanic_track: f64,
    /// Normalized island area share `area / (area + GREAT_ISLAND_KM2)` in `[0, 1]`.
    pub great: f64,
}

impl Inputs for IslandSetting {
    fn typical() -> Self {
        Self {
            ruggedness: 0.5,
            offshore_share: 0.4,
            volcanic_track: 0.0,
            great: 0.45,
        }
    }
}

impl Weighed<IslandSetting> for IslandFormFacts {
    fn weight(&self, at: &IslandSetting) -> f64 {
        match self.entry.key {
            IslandForm::ContinentalIsle => {
                at.great * (0.45 + 0.95 * at.ruggedness) * (1. - 0.65 * at.volcanic_track)
            }
            IslandForm::BarrierIsle => {
                let nearshore = (0.42 - at.offshore_share).max(0.) / 0.42;
                at.great
                    * (1.05 - 1.15 * at.ruggedness).max(0.)
                    * nearshore
                    * (1. - 0.85 * at.volcanic_track)
            }
            IslandForm::VolcanicIsle => at.volcanic_track * (0.35 + 1.15 * at.great),
            IslandForm::Skerry => (1. - at.great) * (0.35 + 1.15 * at.ruggedness),
        }
    }
}

pub static ISLAND_FORMS: Catalogue<IslandFormFacts> = Catalogue {
    id: "islandForms",
    name: "Island forms",
    about: "Continental shelf islands, lowland barrier islands, volcanic chain islands, and rocky coastal skerries.",
    items: &[
        IslandFormFacts {
            entry: Entry::new(IslandForm::ContinentalIsle, "Continental shelf island").about(
                "A drowned ridge summit or detached shelf block off an indented mainland coast.",
            ),
            stands_alone: true,
            landmark: true,
            shore_parallel: false,
            decomposes_skerries: true,
            elongation: 1.65,
            offshore_multiples: Span::new(2.2, 4.6),
        },
        IslandFormFacts {
            entry: Entry::new(IslandForm::BarrierIsle, "Barrier island").about(
                "A low wave-built sand island or spit running parallel to a gentle coastal plain.",
            ),
            stands_alone: true,
            landmark: true,
            shore_parallel: true,
            decomposes_skerries: false,
            elongation: 2.25,
            offshore_multiples: Span::new(1.8, 2.8),
        },
        IslandFormFacts {
            entry: Entry::new(IslandForm::VolcanicIsle, "Volcanic island").about(
                "A steep oceanic or arc edifice emerging from deep water along a volcanic track.",
            ),
            stands_alone: true,
            landmark: true,
            shore_parallel: false,
            decomposes_skerries: true,
            elongation: 1.22,
            offshore_multiples: Span::new(2.4, 5.2),
        },
        IslandFormFacts {
            entry: Entry::new(IslandForm::Skerry, "Coastal skerry").about(
                "A rocky offshore islet, reef, or sea stack flanking headlands and larger islands.",
            ),
            stands_alone: true,
            landmark: false,
            shore_parallel: false,
            decomposes_skerries: false,
            elongation: 1.48,
            offshore_multiples: Span::new(1.9, 4.2),
        },
    ],
};

// ---------------------------------------------------------------------------
// 2. Persisted Domain Payload (`IslandDomain`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IslandDomain {
    pub form: IslandForm,
    pub mainland: Id,
    pub rx_m: f64,
    pub ry_m: f64,
    pub bearing_rad: f64,
    pub roughness: f64,
}

impl IslandDomain {
    fn shelf(mainland: Id, roughness: f64) -> Self {
        Self {
            form: IslandForm::ContinentalIsle,
            mainland,
            rx_m: 0.,
            ry_m: 0.,
            bearing_rad: 0.,
            roughness,
        }
    }

    fn ground_km2(&self) -> f64 {
        PI * self.rx_m * self.ry_m / 1e6
    }
}

pub struct IslandContext<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub world: WorldFrame,
    pub boundary: Option<&'a Boundary>,
    pub parent: Option<&'a SubjectSet<IslandDomain>>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub roughness: f64,
    pub fragmentation: f64,
    pub has_parent: bool,
}

// ---------------------------------------------------------------------------
// 3. The `Islands` Family
// ---------------------------------------------------------------------------

const OFFSHORE_SHELF: &str = "offshore-shelf";
const SHELF_ISLAND_SHARE: f64 = 0.055;
const SHELF_CONCENTRATION: f64 = 0.54;
const SHELF_CLUSTERING: f64 = 0.62;
const SHELF_SPACING_SHARE: f64 = 0.028;
const MIN_SHELF_SPACING_M: f64 = 140.;
const MAX_SHELF_SPACING_M: f64 = 45_000.;
const GREAT_ISLAND_KM2: f64 = 8.0;
const SKERRY_CONSTITUENT_SHARE: f64 = 0.16;
const SKERRY_RADIUS_SHARES: [f64; 2] = [0.14, 0.28];

struct MainlandShore {
    mainland: Id,
    line: Geometry,
    length_m: f64,
    shelf_width_m: f64,
    bounds: Bounds,
}

fn island_radii(area_km2: f64, elongation: f64) -> (f64, f64) {
    let e = elongation.max(1.);
    let ry = (area_km2.max(0.) * 1e6 / (PI * e)).sqrt().max(6.);
    (ry * e, ry)
}

struct Islands<'a> {
    kernel: &'a dyn SpatialKernel,
    coast: CoastIndex,
    shore_forms: ShoreForms,
    has_reaches: bool,
    rugged_noise: crate::chance::Noise,
    existing_land: Vec<(Id, Bounds, Geometry)>,
    boundary: Option<&'a Boundary>,
    scale: ScaleContext,
    seed: u64,
    roughness: f64,
    fragmentation: f64,
    has_parent: bool,
    shores: Vec<MainlandShore>,
}

impl<'a> Islands<'a> {
    fn new(continents: &Continents, ctx: &IslandContext<'a>) -> Result<Self, String> {
        let coast = continents.index_in(ctx.kernel, Some(ctx.world))?;
        let shore_forms = ShoreForms::of(continents);
        let has_reaches = continents.land.iter().any(|m| !m.reaches.is_empty());
        let rugged_noise =
            Chance::for_seed(ctx.seed, "island.coast.character").noise(140_000., 3);
        let mut existing_land = Vec::with_capacity(continents.land.len());
        let mut shores = Vec::new();
        let pad = ctx.scale.span_m * 0.15;
        let search_box = Bounds(
            ctx.scale.frame.0 - pad,
            ctx.scale.frame.1 - pad,
            ctx.scale.frame.2 + pad,
            ctx.scale.frame.3 + pad,
        );
        for mass in &continents.land {
            let mb = ctx.kernel.bounds(&mass.geometry)?;
            existing_land.push((mass.id, mb, mass.geometry.clone()));
            if matches!(
                mass.origin,
                LandOrigin::ShelfChain { .. } | LandOrigin::OceanicIsland { .. }
            ) || !intersects(mb, search_box)
            {
                continue;
            }
            let mass_span = ctx.kernel.area(&mass.geometry)?.sqrt();
            if mass_span <= 200. {
                continue;
            }
            let Some(raw_coast) = mass.coastline(ctx.kernel, ctx.world)? else {
                continue;
            };
            let clipped = if ctx.has_parent {
                ctx.kernel
                    .clip_by_rect(&raw_coast, search_box)?
                    .unwrap_or(raw_coast)
            } else {
                raw_coast
            };
            let length_m = ctx.kernel.length(&clipped)?;
            if length_m <= 50. {
                continue;
            }
            let shelf_width_m = (mass_span * 0.045)
                .min(ctx.scale.span_m * 0.12)
                .max(ctx.scale.finest_m * 6.);
            shores.push(MainlandShore {
                mainland: mass.id,
                bounds: geometry_bounds(&clipped),
                line: clipped,
                length_m,
                shelf_width_m,
            });
        }
        Ok(Self {
            kernel: ctx.kernel,
            coast,
            shore_forms,
            has_reaches,
            rugged_noise,
            existing_land,
            boundary: ctx.boundary,
            scale: ctx.scale,
            seed: ctx.seed,
            roughness: ctx.roughness,
            fragmentation: ctx.fragmentation,
            has_parent: ctx.has_parent,
            shores,
        })
    }

    fn coastal_ruggedness(&self, p: Point) -> f64 {
        let noise = (0.5 + 0.5 * self.rugged_noise.signed(p)).clamp(0., 1.);
        if self.has_reaches {
            let lowland = self.shore_forms.lowland(p, 2_000., 80_000.);
            let form_rugged = (1. - (lowland - 0.1) / 2.2).clamp(0., 1.);
            0.65 * form_rugged + 0.35 * noise
        } else {
            noise
        }
    }

    fn clear_water(&self, p: Point, clear_m: f64) -> Result<bool, String> {
        if let Some(edge) = self.boundary {
            if edge.inside_distance(p)? <= clear_m {
                return Ok(false);
            }
        } else if (self.has_parent && edge_distance(self.scale.frame, p) <= clear_m)
            || !contains(self.scale.frame, p)
        {
            return Ok(false);
        }
        Ok(self.coast.distance(p)? < -clear_m)
    }

    fn clear_of_existing_land(&self, candidate: &Geometry, self_id: Id) -> Result<bool, String> {
        let cb = self.kernel.bounds(candidate)?;
        for (id, b, geom) in &self.existing_land {
            if *id == self_id || !intersects(cb, *b) {
                continue;
            }
            if self
                .kernel
                .relation(candidate, geom, Predicate::Intersects)?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn known(&self, mass: &Landmass) -> Result<Option<Subject<IslandDomain>>, String> {
        let (mainland, form) = match &mass.origin {
            LandOrigin::ShelfChain { mainland } => (*mainland, IslandForm::ContinentalIsle),
            LandOrigin::OceanicIsland { .. } => (mass.id, IslandForm::VolcanicIsle),
            _ => return Ok(None),
        };
        let area_m2 = self.kernel.area(&mass.geometry)?;
        if area_m2 <= 0. {
            return Ok(None);
        }
        let center = xy(self.kernel.interior_position(&mass.geometry)?);
        let facts = form.item();
        let (rx_m, ry_m) = island_radii(area_m2 / 1e6, facts.elongation);
        let extent_m = 2. * ry_m;
        let mut radii = Radii::of_extent(extent_m);
        if facts.decomposes_skerries {
            radii = radii.with_constituents(SKERRY_CONSTITUENT_SHARE * extent_m);
        }
        let domain = IslandDomain {
            form,
            mainland,
            rx_m,
            ry_m,
            bearing_rad: 0.,
            roughness: self.roughness,
        };
        let roles = RoleSet::default()
            .with_locus(center, 0.)
            .with_body(Body::new(mass.geometry.clone(), ry_m));
        Ok(Some(
            Subject::new(mass.id, "landmass", mass.geometry.clone(), domain)
                .with_roles(roles)
                .with_radii(radii)
                .with_articulated(true)
                .with_authority(if mass.pinned {
                    Authority::Pinned
                } else {
                    Authority::Generated
                })
                .with_salience(Salience::Landmark),
        ))
    }

    fn build_occurrence(
        &self,
        facts: &IslandFormFacts,
        id: Id,
        (mainland, shore_bearing_rad): (Id, f64),
        (at, anchor): (Point, CarrierAnchor),
        (rx_m, ry_m): (f64, f64),
    ) -> Occurrence<IslandDomain> {
        let roll = Chance::for_seed(self.seed, "island.occurrence").about(&id.to_bytes());
        let jitter = if facts.shore_parallel {
            roll.signed([0., 0.]) * 0.12
        } else {
            roll.signed([0., 0.]) * 0.55
        };
        let extent_m = 2. * ry_m;
        let mut radii = Radii::of_extent(extent_m);
        if facts.decomposes_skerries {
            radii = radii.with_constituents(SKERRY_CONSTITUENT_SHARE * extent_m);
        }
        Occurrence {
            kind: "landmass".into(),
            at,
            geometry: Geometry::Point {
                coordinates: Position::XY(at),
            },
            anchor,
            stretch: None,
            radii,
            salience: if facts.landmark {
                Salience::Landmark
            } else {
                Salience::Subordinate
            },
            domain: IslandDomain {
                form: facts.entry.key,
                mainland,
                rx_m,
                ry_m,
                bearing_rad: shore_bearing_rad + jitter,
                roughness: self.roughness,
            },
        }
    }
}

impl Family for Islands<'_> {
    type Domain = IslandDomain;
    type Ground = Arc<Landmass>;
    const KEY: FamilyKey = FamilyKey::Islands;

    fn distributions(
        &self,
        _: ScaleContext,
    ) -> Result<Vec<DistributionSpec<IslandDomain>>, String> {
        if self.roughness <= 0. && self.fragmentation <= 0. {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for shore in &self.shores {
            let spacing_m = (SHELF_SPACING_SHARE * shore.length_m)
                .clamp(MIN_SHELF_SPACING_M, MAX_SHELF_SPACING_M);
            let shelf_area_km2 = shore.length_m * shore.shelf_width_m / 1e6;
            let activity = (0.30 + 0.70 * self.roughness) * (0.45 + 0.85 * self.fragmentation);
            let budget_km2 = SHELF_ISLAND_SHARE * activity * shelf_area_km2;
            if budget_km2 <= 0. {
                continue;
            }
            out.push(DistributionSpec {
                id: Id::v5(shore.mainland, b"offshore-shelf"),
                kind: OFFSHORE_SHELF.into(),
                distribution: Distribution::new(shore.line.clone(), budget_km2, spacing_m)
                    .with_uncertainty(shore.shelf_width_m * 1.35)
                    .with_character(SHELF_CONCENTRATION, SHELF_CLUSTERING),
                anchor: CarrierAnchor::Free,
                domain: IslandDomain::shelf(shore.mainland, self.roughness),
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<IslandDomain>, magnitude: f64) -> Radii {
        let (_, ry) = island_radii(magnitude, 1.8);
        Radii::of_extent(2. * ry)
    }

    fn sites(&self, search: &Search<'_, IslandDomain>) -> Result<Vec<Site>, String> {
        let (at, within_m) = (search.at, search.within_m);
        let clear_m = (self.scale.finest_m * 1.8).max(8.);
        let window = Bounds(
            at[0] - within_m,
            at[1] - within_m,
            at[0] + within_m,
            at[1] + within_m,
        );
        let mut sites = Vec::new();
        for shore in &self.shores {
            if !intersects(shore.bounds, window) {
                continue;
            }
            let Some((_, nearest, off_m)) = project_onto_line(&shore.line, at) else {
                continue;
            };
            if off_m > within_m * 1.5 {
                continue;
            }
            for step in -2..=2 {
                let frac = (nearest + (step as f64 * 0.22 * within_m) / shore.length_m.max(1.))
                    .clamp(0., 1.);
                let Some((shore_pt, tangent)) = sample_line_fraction(&shore.line, frac) else {
                    continue;
                };
                let bearing = tangent[1].atan2(tangent[0]);
                let normal = [-tangent[1], tangent[0]];
                let rugged = self.coastal_ruggedness(shore_pt);
                for side in [-1.0_f64, 1.0_f64] {
                    for mult in [0.35, 0.65, 0.95] {
                        let offset = shore.shelf_width_m * mult;
                        let pt = [
                            shore_pt[0] + side * normal[0] * offset,
                            shore_pt[1] + side * normal[1] * offset,
                        ];
                        if (pt[0] - at[0]).hypot(pt[1] - at[1]) > within_m
                            || !self.clear_water(pt, clear_m)?
                        {
                            continue;
                        }
                        sites.push(Site {
                            point: pt,
                            anchor: CarrierAnchor::Free,
                            weight: 0.45 + 0.85 * rugged,
                            bearing_rad: bearing,
                        });
                    }
                }
            }
        }
        if self.clear_water(at, clear_m)? {
            let strike = search
                .established
                .or(search.distribution)
                .map_or(0., |s| s.domain.bearing_rad);
            sites.push(Site {
                point: at,
                anchor: CarrierAnchor::Free,
                weight: 0.3,
                bearing_rad: strike,
            });
        }
        Ok(sites)
    }

    fn localize(
        &self,
        id: Id,
        distribution: &Subject<IslandDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<IslandDomain>, String> {
        let ruggedness = self.coastal_ruggedness(site.point);
        let water_dist = (-self.coast.distance(site.point)?).max(0.);
        let shelf_ref = distribution
            .roles
            .distribution
            .as_ref()
            .map_or(10_000., |d| d.uncertainty_m.max(1.));
        let setting = IslandSetting {
            ruggedness,
            offshore_share: (water_dist / shelf_ref).clamp(0., 1.),
            volcanic_track: 0.,
            great: magnitude / (magnitude + GREAT_ISLAND_KM2),
        };
        let facts = draw_weighed(&ISLAND_FORMS, self.seed, "island.form", id, &setting)
            .unwrap_or(IslandForm::Skerry.item());
        let (rx_m, ry_m) = island_radii(magnitude, facts.elongation);
        Ok(self.build_occurrence(
            facts,
            id,
            (distribution.domain.mainland, site.bearing_rad),
            (site.point, CarrierAnchor::Free),
            (rx_m, ry_m),
        ))
    }

    fn settle(&self, subject: &mut Subject<IslandDomain>, site: &Site) -> Result<(), String> {
        subject.geometry = Geometry::Point {
            coordinates: Position::XY(site.point),
        };
        subject.domain.bearing_rad = site.bearing_rad;
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<IslandDomain>,
    ) -> Result<Articulation<Arc<Landmass>>, String> {
        let d = &subject.domain;
        let center = subject.locus_point();
        let max_r = d.rx_m.max(d.ry_m);
        let clear_m = (max_r * 1.45).max(self.scale.finest_m * 1.5);
        if !self.clear_water(center, clear_m)? {
            return Ok(Articulation::default());
        }
        let shape = lobe_at_scale(
            center,
            [d.rx_m, d.ry_m],
            d.bearing_rad,
            self.seed ^ (subject.place_id.0 as u64),
            d.roughness.max(0.42),
            self.scale.finest_m,
        );
        let Ok(canonical) = self.kernel.canonical(&shape) else {
            return Ok(Articulation::default());
        };
        if !self.clear_of_existing_land(&canonical, subject.place_id)? {
            return Ok(Articulation::default());
        }
        subject.geometry = canonical.clone();
        let mass = Arc::new(Landmass {
            id: subject.place_id,
            origin: LandOrigin::ShelfChain {
                mainland: d.mainland,
            },
            geometry: canonical.clone(),
            pinned: subject.authority.locks_position(),
            reaches: Vec::new(),
        });
        Ok(Articulation {
            body: Some(Body::new(canonical, d.ry_m)),
            ground: vec![mass],
        })
    }

    fn decompose(
        &self,
        whole: &Subject<IslandDomain>,
    ) -> Result<Vec<Occurrence<IslandDomain>>, String> {
        let facts = whole.domain.form.item();
        if !facts.decomposes_skerries {
            return Ok(Vec::new());
        }
        let center = whole.locus_point();
        let rx = whole.domain.rx_m;
        let ry = whole.domain.ry_m;
        let strike = whole.domain.bearing_rad;
        let roll = Chance::for_seed(self.seed, "island.skerries").about(&whole.place_id.to_bytes());
        let dir = [strike.cos(), strike.sin()];
        let segments = vec![
            NetworkSegment {
                id: Id::v5(whole.place_id, b"skerry-fore"),
                points: vec![
                    [
                        center[0] + dir[0] * rx * 1.25,
                        center[1] + dir[1] * rx * 1.25,
                    ],
                    [
                        center[0] + dir[0] * rx * 2.35,
                        center[1] + dir[1] * rx * 2.35,
                    ],
                ],
                weight: 1.0,
            },
            NetworkSegment {
                id: Id::v5(whole.place_id, b"skerry-aft"),
                points: vec![
                    [
                        center[0] - dir[0] * rx * 1.25,
                        center[1] - dir[1] * rx * 1.25,
                    ],
                    [
                        center[0] - dir[0] * rx * 2.35,
                        center[1] - dir[1] * rx * 2.35,
                    ],
                ],
                weight: 1.0,
            },
        ];
        let mut host_clear = Occupied::new();
        host_clear.insert_disc(center, rx * 1.15);
        let spacing_m = (0.75 * ry).max(24.);
        let organized = organize_on_network(
            &segments,
            &host_clear,
            &NetworkOrganizeSpec {
                seed: self.seed ^ (whole.place_id.0 as u64),
                purpose: "archipelago skerries",
                sample_step_m: 0.35 * spacing_m,
                along_strike_spacing_m: spacing_m,
                cross_strike_spacing_m: 1.5 * spacing_m,
                junction_boost: 0.1,
                min_score: 0.35,
            },
            &|pt, _| {
                let clear = SKERRY_RADIUS_SHARES[1] * ry * 2.0;
                if !self.clear_water(pt, clear)? {
                    return Ok(0.);
                }
                Ok(0.85)
            },
        )?;
        let skerry_facts = IslandForm::Skerry.item();
        let mut parts = Vec::new();
        for (n, site) in organized.sites.into_iter().enumerate() {
            let sr = roll.nth(20 + n as i32);
            let s_ry = ry * sr.between([0., 0.], SKERRY_RADIUS_SHARES);
            let s_rx = s_ry * skerry_facts.elongation;
            let (dx, dy) = (site.point[0] - center[0], site.point[1] - center[1]);
            parts.push(self.build_occurrence(
                skerry_facts,
                Id::v5(whole.place_id, &(n as u64).to_le_bytes()),
                (whole.domain.mainland, site.strike[1].atan2(site.strike[0])),
                (
                    site.point,
                    CarrierAnchor::OnBody {
                        host_id: whole.place_id,
                        zone: BodyZone::Flank,
                        azimuth_rad: dy.atan2(dx),
                        radial_share: dx.hypot(dy) / rx.max(1.),
                    },
                ),
                (s_rx, s_ry),
            ));
        }
        Ok(parts)
    }

    fn effects(&self, _: &Subject<IslandDomain>) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }

    fn effect_footprint(
        &self,
        _: &Subject<IslandDomain>,
        _: &Effect,
    ) -> Result<Option<Geometry>, String> {
        Ok(None)
    }

    fn accounted_budget(&self, subject: &Subject<IslandDomain>) -> f64 {
        let part = subject
            .relations
            .iter()
            .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }));
        if part {
            0.
        } else {
            subject.domain.ground_km2()
        }
    }
}

impl Continents {
    pub fn island_subject(&self, id: Id) -> Option<Subject<IslandDomain>> {
        self.islands.get(id).ok().flatten()
    }

    pub fn island_subjects(&self) -> Vec<Subject<IslandDomain>> {
        self.islands.all().unwrap_or_default()
    }

    pub fn resolve_islands(&mut self, ctx: IslandContext<'_>) -> Result<(), String> {
        let family = Islands::new(self, &ctx)?;
        let mut known = Vec::new();
        for mass in &self.land {
            let held = match ctx.parent {
                Some(set) => set.get(mass.id)?.is_some(),
                None => false,
            };
            if !held {
                if let Some(subj) = family.known(mass)? {
                    known.push(subj);
                }
            }
        }
        let resolved = resolve(&family, ctx.kernel, ctx.scale, ctx.parent, known)?;
        let mut all_bounds: Vec<Bounds> = self
            .land
            .iter()
            .map(|m| ctx.kernel.bounds(&m.geometry))
            .collect::<Result<_, _>>()?;
        for mass in resolved.ground {
            if self.land.iter().any(|m| m.id == mass.id) {
                continue;
            }
            let mb = ctx.kernel.bounds(&mass.geometry)?;
            let clashes = self.land.iter().enumerate().any(|(i, existing)| {
                intersects(mb, all_bounds[i])
                    && ctx
                        .kernel
                        .relation(&mass.geometry, &existing.geometry, Predicate::Intersects)
                        .unwrap_or(true)
            });
            if !clashes {
                all_bounds.push(mb);
                self.land.push(mass);
            }
        }
        self.islands = resolved.set;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_gis::geometry::NativeGeos;
    use atlas_map::regions::rectangle;

    fn map_of(frame: Bounds, finest_m: f64) -> ScaleContext {
        ScaleContext::from_sampling(frame, finest_m, 1, false, true)
    }

    #[test]
    fn coastal_shelf_localizes_islands_and_decomposes_archipelago_skerries_across_scales() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 240_000., 240_000.);
        let mainland = Arc::new(Landmass {
            id: Id::from_name("west-mainland"),
            origin: LandOrigin::Continental,
            geometry: rectangle(Bounds(10_000., 20_000., 110_000., 220_000.)),
            pinned: false,
            reaches: Vec::new(),
        });
        let world_frame = WorldFrame {
            bounds: frame,
            geography: None,
        };
        let mut coarse_land = Continents {
            land: vec![mainland],
            islands: SubjectSet::default(),
        };
        coarse_land
            .resolve_islands(IslandContext {
                kernel: &k,
                world: world_frame,
                boundary: None,
                parent: None,
                scale: map_of(frame, 1_500.),
                seed: 37,
                roughness: 0.65,
                fragmentation: 0.6,
                has_parent: false,
            })
            .unwrap();
        assert!(
            coarse_land.land.len() > 1,
            "offshore shelf localizes and articulates real Landmass islands"
        );
        let parent_islands: Vec<_> = coarse_land
            .island_subjects()
            .into_iter()
            .filter(|s| !s.is_distribution())
            .collect();
        assert!(!parent_islands.is_empty());

        let mut fine_land = Continents {
            land: coarse_land.land.clone(),
            islands: SubjectSet::default(),
        };
        fine_land
            .resolve_islands(IslandContext {
                kernel: &k,
                world: world_frame,
                boundary: None,
                parent: Some(&coarse_land.islands),
                scale: map_of(frame, 120.),
                seed: 37,
                roughness: 0.65,
                fragmentation: 0.6,
                has_parent: true,
            })
            .unwrap();
        for isle in &parent_islands {
            assert!(
                fine_land.island_subject(isle.place_id).is_some(),
                "inherited island place_id persists on finer coast maps"
            );
        }
        assert!(
            fine_land.land.len() > coarse_land.land.len(),
            "finer coast map articulates smaller shelf islets and PartOf skerries"
        );
    }
}
