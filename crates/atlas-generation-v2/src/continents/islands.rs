//! Offshore continental-shelf islands, volcanic islands, coral reef islands, and outer shelf
//! islets: the `Islands` [`Family`] of [`crate::resolution`].
//!
//! Nearshore barrier bars, strandflat skerries, and headland sea stacks belong to mainland
//! [`super::coast_form::COAST_FORMS`] (`shaped.bodies`). This family owns offshore islands
//! standing seaward of that surf and skerry belt: it sites occurrences by rough spatial
//! intensity and water clearance (without closed-sum area accounting), shapes every articulated
//! island's shoreline from a smooth oval through [`super::coast_form::COAST_FORMS`] with
//! persisted [`CoastReach`]es so finer child maps refine its shores continuously, and
//! decomposes larger islands into satellite islets laid by [`super::chain_form::CHAIN_FORMS`].
use super::chain_form::ChainForm;
use super::*;
use crate::{
    landforms::edifice_form::oval,
    resolution::{
        draw_weighed, project_onto_line, resolve, sample_line_fraction, Articulation, Authority,
        Body, BodyZone, CarrierAnchor, Distribution, DistributionSpec, Effect, Family, FamilyKey,
        Occurrence, Radii, RoleSet, Salience, Search, Site, Subject, SubjectSet,
    },
    spatial::{contains, edge_distance, intersects, Boundary, Point},
    store::geometry_bounds,
};
use atlas_catalogue::Closed;
#[cfg(test)]
use atlas_catalogue::Weighed;
pub use atlas_chance::forms::island_form::{
    IslandForm, IslandFormFacts, IslandSetting, ISLAND_FORMS,
};
use atlas_chance::profile::lay;
use atlas_map::{
    spatial::{Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use serde::{Deserialize, Serialize};
use std::{f64::consts::PI, sync::Arc};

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
}

pub struct IslandContext<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub world: WorldFrame,
    pub boundary: Option<&'a Boundary>,
    pub parent: Option<&'a SubjectSet<IslandDomain>>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub world_seed: u64,
    pub roughness: f64,
    pub fragmentation: f64,
    pub has_parent: bool,
    pub causes: &'a dyn CoastCauses,
}

// ---------------------------------------------------------------------------
// 3. The `Islands` Family
// ---------------------------------------------------------------------------

const OFFSHORE_SHELF: &str = "offshore-shelf";
const SHELF_INTENSITY_SHARE: f64 = 0.048;
const SHELF_CONCENTRATION: f64 = 0.54;
const SHELF_CLUSTERING: f64 = 0.62;
const SHELF_SPACING_SHARE: f64 = 0.032;
const GREAT_ISLAND_KM2: f64 = 8.0;
const SATELLITE_CONSTITUENT_SHARE: f64 = 0.18;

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
    volcanic_noise: crate::chance::Noise,
    existing_land: Vec<(Id, Bounds, std::rc::Rc<dyn atlas_map::spatial::AreaMask>)>,
    boundary: Option<&'a Boundary>,
    scale: ScaleContext,
    seed: u64,
    world_seed: u64,
    roughness: f64,
    fragmentation: f64,
    has_parent: bool,
    causes: &'a dyn CoastCauses,
    shores: Vec<MainlandShore>,
}

impl<'a> Islands<'a> {
    fn new(continents: &Continents, ctx: &IslandContext<'a>) -> Result<Self, String> {
        let pad = ctx.scale.span_m * 0.15;
        let search_box = Bounds(
            ctx.scale.frame.0 - pad,
            ctx.scale.frame.1 - pad,
            ctx.scale.frame.2 + pad,
            ctx.scale.frame.3 + pad,
        );
        let coast_pad = ctx.scale.span_m * 0.30;
        let coast_box = Bounds(
            ctx.scale.frame.0 - coast_pad,
            ctx.scale.frame.1 - coast_pad,
            ctx.scale.frame.2 + coast_pad,
            ctx.scale.frame.3 + coast_pad,
        );
        let coast = if ctx.has_parent {
            let mut local_land = Vec::with_capacity(continents.land.len());
            for m in &continents.land {
                let mb = ctx.kernel.bounds(&m.geometry)?;
                if !intersects(mb, coast_box) {
                    continue;
                }
                if let Some(clipped_g) = ctx
                    .kernel
                    .clip_by_rect(&m.geometry, coast_box)?
                    .and_then(atlas_map::regions::polygon)
                {
                    local_land.push(Arc::new(Landmass {
                        geometry: clipped_g,
                        reaches: Vec::new(),
                        ..(**m).clone()
                    }));
                }
            }
            Continents {
                land: local_land,
                islands: SubjectSet::default(),
            }
            .index_in(ctx.kernel, Some(ctx.world))?
        } else {
            continents.index_in(ctx.kernel, Some(ctx.world))?
        };
        let shore_forms = ShoreForms::of(continents);
        let has_reaches = continents.land.iter().any(|m| !m.reaches.is_empty());
        let rugged_noise =
            Chance::for_seed(ctx.world_seed, "island.coast.character").noise(140_000., 3);
        let volcanic_noise =
            Chance::for_seed(ctx.world_seed, "island.volcanic.affinity").noise(260_000., 2);
        let mut existing_land = Vec::with_capacity(continents.land.len());
        let mut shores = Vec::new();
        for mass in &continents.land {
            let mb = ctx.kernel.bounds(&mass.geometry)?;
            if intersects(mb, search_box) {
                let check_geom = if ctx.has_parent {
                    ctx.kernel
                        .clip_by_rect(&mass.geometry, coast_box)?
                        .and_then(atlas_map::regions::polygon)
                        .unwrap_or_else(|| mass.geometry.clone())
                } else {
                    mass.geometry.clone()
                };
                let cb = ctx.kernel.bounds(&check_geom)?;
                existing_land.push((mass.id, cb, ctx.kernel.prepare_area(&check_geom)?));
            }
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
            let shelf_width_m = (mass_span * 0.05).min(ctx.scale.span_m * 0.14);
            // Strip tiny nearshore `shaped.bodies` skerries before extracting the mainland shore
            // so hundreds of skerry rings neither inflate `shore.length_m` nor bloat line sampling.
            let polys = polygons(&mass.geometry)?;
            let mut mainland_parts = Vec::new();
            let mut largest_part: Option<(f64, Vec<Vec<Position>>)> = None;
            for poly in polys {
                if let Some(outer) = poly.first() {
                    let mut x0 = f64::INFINITY;
                    let mut y0 = f64::INFINITY;
                    let mut x1 = f64::NEG_INFINITY;
                    let mut y1 = f64::NEG_INFINITY;
                    for p in outer {
                        let pt = xy(*p);
                        x0 = x0.min(pt[0]);
                        y0 = y0.min(pt[1]);
                        x1 = x1.max(pt[0]);
                        y1 = y1.max(pt[1]);
                    }
                    let p_span = (x1 - x0).max(y1 - y0);
                    if p_span >= shelf_width_m {
                        mainland_parts.push(poly.clone());
                    }
                    if largest_part.as_ref().is_none_or(|(best, _)| p_span > *best) {
                        largest_part = Some((p_span, poly.clone()));
                    }
                }
            }
            if mainland_parts.is_empty() {
                if let Some((_, p)) = largest_part {
                    mainland_parts.push(p);
                }
            }
            let mainland_mass = Landmass {
                geometry: Geometry::MultiPolygon {
                    coordinates: mainland_parts,
                },
                reaches: Vec::new(),
                ..(**mass).clone()
            };
            let Some(raw_coast) = mainland_mass.coastline(ctx.kernel, ctx.world)? else {
                continue;
            };
            let clipped = if ctx.has_parent {
                ctx.kernel
                    .clip_by_rect(&raw_coast, search_box)?
                    .unwrap_or(raw_coast)
            } else {
                raw_coast
            };
            // Measure and sample along the outer shelf trend rather than every fine fjord
            // inlet so fractal shore length neither inflates shelf area nor pulls samples inland.
            let shelf_line = ctx
                .kernel
                .resample_trace(&clipped, shelf_width_m * 0.22, None)
                .unwrap_or(clipped);
            let length_m = ctx.kernel.length(&shelf_line)?;
            if length_m <= 50. {
                continue;
            }
            shores.push(MainlandShore {
                mainland: mass.id,
                bounds: geometry_bounds(&shelf_line),
                line: shelf_line,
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
            volcanic_noise,
            existing_land,
            boundary: ctx.boundary,
            scale: ctx.scale,
            seed: ctx.seed,
            world_seed: ctx.world_seed,
            roughness: ctx.roughness,
            fragmentation: ctx.fragmentation,
            has_parent: ctx.has_parent,
            causes: ctx.causes,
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

    fn warmth_at(&self, p: Point) -> f64 {
        // Sea-level air during the last great cold ranges roughly from -30 C to +20 C;
        // coral reefs thrive in the warmest tropical waters (>= +8 C even in the cold).
        self.causes
            .cold(p)
            .map_or(0.35, |c| ((c + 18.) / 34.).clamp(0., 1.))
    }

    /// Convexity in `[0, 1]` of the nearest mainland coastline around `p`, peaking where a
    /// mainland peninsula or cape turns sharply with open sea around its tip.
    fn cape_curvature_at(&self, p: Point) -> f64 {
        let mut best = 0.0_f64;
        for shore in &self.shores {
            let pad = shore.shelf_width_m * 2.2;
            let sb = Bounds(
                shore.bounds.0 - pad,
                shore.bounds.1 - pad,
                shore.bounds.2 + pad,
                shore.bounds.3 + pad,
            );
            if !contains(sb, p) {
                continue;
            }
            let Some((_, frac, off_m)) = project_onto_line(&shore.line, p) else {
                continue;
            };
            if off_m > pad {
                continue;
            }
            let df = (shore.shelf_width_m * 0.55 / shore.length_m.max(1.)).clamp(0.01, 0.14);
            let Some((p0, t0)) = sample_line_fraction(&shore.line, (frac - df).clamp(0., 1.))
            else {
                continue;
            };
            let Some((pm, _)) = sample_line_fraction(&shore.line, frac) else {
                continue;
            };
            let Some((p1, t1)) = sample_line_fraction(&shore.line, (frac + df).clamp(0., 1.))
            else {
                continue;
            };
            let dot = (t0[0] * t1[0] + t0[1] * t1[1]).clamp(-1., 1.);
            let turn = (0.5 * (1. - dot)).sqrt(); // sin(delta_theta / 2) in [0, 1]
                                                  // Verify convex peninsula (midpoint bulges seaward toward `p` relative to chord midpoint)
            let chord_mid = [0.5 * (p0[0] + p1[0]), 0.5 * (p0[1] + p1[1])];
            let bulge = [pm[0] - chord_mid[0], pm[1] - chord_mid[1]];
            let bl = bulge[0].hypot(bulge[1]);
            if bl > 1e-3 {
                let to_sea = [p[0] - pm[0], p[1] - pm[1]];
                if bulge[0] * to_sea[0] + bulge[1] * to_sea[1] > 0. {
                    best = best.max((turn * 1.45).clamp(0., 1.));
                }
            }
        }
        best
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
        for (id, b, mask) in &self.existing_land {
            if *id == self_id || !intersects(cb, *b) {
                continue;
            }
            if mask.intersection(candidate)?.is_some() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Estimate the unit vector pointing seaward (toward deeper open water, away from the
    /// nearest mainland shore) at `p`.
    fn seaward_normal(&self, p: Point, step_m: f64) -> Option<Point> {
        let h = step_m.max(40.);
        let dx = self.coast.distance([p[0] + h, p[1]]).ok()?
            - self.coast.distance([p[0] - h, p[1]]).ok()?;
        let dy = self.coast.distance([p[0], p[1] + h]).ok()?
            - self.coast.distance([p[0], p[1] - h]).ok()?;
        // `coast.distance` decreases (becomes more negative) seaward, so `[-dx, -dy]` points out to sea.
        let len = dx.hypot(dy);
        (len > 1e-4).then(|| [-dx / len, -dy / len])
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
        if facts.satellite_chain.is_some() {
            radii = radii.with_constituents(SATELLITE_CONSTITUENT_SHARE * extent_m);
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
        (mainland, bearing_rad): (Id, f64),
        (at, anchor): (Point, CarrierAnchor),
        (rx_m, ry_m): (f64, f64),
    ) -> Occurrence<IslandDomain> {
        let roll = Chance::for_seed(self.world_seed, "island.occurrence").about(&id.to_bytes());
        let jitter_scale = match facts.entry.key {
            IslandForm::SoundForelandIsle => 0.14,
            IslandForm::PeninsulaKeyChain => 0.24,
            _ => 0.45,
        };
        let jitter = roll.signed([0., 0.]) * jitter_scale;
        let extent_m = 2. * ry_m;
        let mut radii = Radii::of_extent(extent_m);
        if facts.satellite_chain.is_some() {
            radii = radii.with_constituents(SATELLITE_CONSTITUENT_SHARE * extent_m);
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
                bearing_rad: bearing_rad + jitter,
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
            let spacing_m = SHELF_SPACING_SHARE * shore.length_m;
            let shelf_area_km2 = shore.length_m * shore.shelf_width_m / 1e6;
            let activity = (0.30 + 0.70 * self.roughness) * (0.45 + 0.85 * self.fragmentation);
            let intensity_km2 = SHELF_INTENSITY_SHARE * activity * shelf_area_km2;
            if intensity_km2 <= 0. {
                continue;
            }
            out.push(DistributionSpec {
                id: Id::v5(shore.mainland, b"offshore-shelf"),
                kind: OFFSHORE_SHELF.into(),
                distribution: Distribution::new(shore.line.clone(), intensity_km2, spacing_m)
                    .with_uncertainty(shore.shelf_width_m * 1.35)
                    .with_character(SHELF_CONCENTRATION, SHELF_CLUSTERING),
                anchor: CarrierAnchor::Free,
                domain: IslandDomain::shelf(shore.mainland, self.roughness),
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<IslandDomain>, magnitude: f64) -> Radii {
        let (_, ry) = island_radii(magnitude, 1.7);
        Radii::of_extent(2. * ry)
    }

    fn sites(&self, search: &Search<'_, IslandDomain>) -> Result<Vec<Site>, String> {
        let (at, within_m) = (search.at, search.within_m);
        // Stay seaward of the mainland nearshore surf and skerry belt owned by COAST_FORMS.
        let clear_m = (self.scale.detail_m * 2.6).max(24.);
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
            for step in -1..=1 {
                let frac = (nearest + (step as f64 * 0.28 * within_m) / shore.length_m.max(1.))
                    .clamp(0., 1.);
                let Some((shore_pt, tangent)) = sample_line_fraction(&shore.line, frac) else {
                    continue;
                };
                let bearing = tangent[1].atan2(tangent[0]);
                let normal = [-tangent[1], tangent[0]];
                let rugged = self.coastal_ruggedness(shore_pt);
                for side in [-1.0_f64, 1.0_f64] {
                    // Inner sound-enclosing band (`0.24`) plus outer shelf bands (`0.58`, `0.96`).
                    for mult in [0.24, 0.58, 0.96] {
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
        let volcanic_track = (0.5 + 0.5 * self.volcanic_noise.signed(site.point))
            .powi(2)
            .clamp(0., 1.);
        let cape_curvature = self.cape_curvature_at(site.point);
        let setting = IslandSetting {
            ruggedness,
            offshore_share: (water_dist / shelf_ref).clamp(0., 1.),
            volcanic_track,
            warmth: self.warmth_at(site.point),
            great: magnitude / (magnitude + GREAT_ISLAND_KM2),
            cape_curvature,
        };
        let facts = draw_weighed(&ISLAND_FORMS, self.world_seed, "island.form", id, &setting)
            .unwrap_or(IslandForm::OuterIslet.item());
        let var_roll = Chance::for_seed(self.world_seed, "island.elongation").about(&id.to_bytes());
        let elong = facts.elongation * var_roll.between([0., 0.], [0.85, 1.24]);
        let (rx_m, ry_m) = island_radii(magnitude, elong);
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
        // Shore-parallel sound-enclosing islands and key chains check short-axis water clearance
        // at their locus (plus full polygon intersection against all existing land below), allowing
        // Long-Island / Florida-Keys standoff without overlapping mainland shores!
        let clear_m = match d.form {
            IslandForm::SoundForelandIsle | IslandForm::PeninsulaKeyChain => {
                (d.ry_m * 1.18).max(self.scale.detail_m * 1.8)
            }
            _ => (max_r * 1.35).max(self.scale.detail_m * 2.0),
        };
        if !self.clear_water(center, clear_m)? {
            return Ok(Articulation::default());
        }
        let step = (self.scale.detail_m / 2.).max(8.).min(d.ry_m / 4.).max(4.);
        let roll = Chance::for_seed(self.world_seed, "island.articulate")
            .about(&subject.place_id.to_bytes());
        let rugged = self.coastal_ruggedness(center);
        let warmth = self.warmth_at(center);
        // Align SoundForelandIsle shore-parallel with `+v` facing the enclosed mainland sound,
        // and angle PeninsulaKeyChain gently seaward so trailing keys never stab back into the cape!
        let mut eff_bearing = d.bearing_rad;
        if matches!(
            d.form,
            IslandForm::SoundForelandIsle | IslandForm::PeninsulaKeyChain
        ) {
            if let Some(sea) = self.seaward_normal(center, d.ry_m * 0.5) {
                // If `+v = [-sin(b), cos(b)]` faces `-sea` (toward mainland sound), then
                // `sin(b) = sea[0], cos(b) = -sea[1]` -> `b = atan2(sea[0], -sea[1])`.
                let mut shore_par = sea[0].atan2(-sea[1]);
                if d.bearing_rad.cos() * shore_par.cos() + d.bearing_rad.sin() * shore_par.sin()
                    < 0.
                {
                    // Flip by pi only for key chains; SoundForelandIsle keeps `+v` toward mainland sound
                    if d.form == IslandForm::PeninsulaKeyChain {
                        shore_par += PI;
                    }
                }
                eff_bearing = if d.form == IslandForm::SoundForelandIsle {
                    shore_par + roll.signed([9., 0.]) * 0.09
                } else {
                    let sea_ang = sea[1].atan2(sea[0]);
                    // Blend shore-parallel with seaward drift so the key chain sweeps out to sea
                    let vx = 0.74 * shore_par.cos() + 0.38 * sea_ang.cos();
                    let vy = 0.74 * shore_par.sin() + 0.38 * sea_ang.sin();
                    vy.atan2(vx)
                };
                subject.domain.bearing_rad = eff_bearing;
            }
        }
        let d = &subject.domain;
        let spec = atlas_chance::forms::island::Outline {
            centre: center,
            radii: (d.rx_m, d.ry_m),
            bearing: eff_bearing,
            step,
            warmth,
            ruggedness: rugged,
        };
        let mut parts: Vec<_> = d
            .form
            .outline(spec, roll)
            .into_iter()
            .map(|ring| Geometry::Polygon {
                coordinates: vec![ring.into_iter().map(Position::XY).collect()],
            })
            .collect();
        let base_geom = if parts.len() == 1 {
            parts.remove(0)
        } else {
            let Some(geometry) = self.kernel.union_all(&parts)? else {
                return Ok(Articulation::default());
            };
            geometry
        };
        let facts = d.form.item();
        let origin = if facts.oceanic_margin {
            let dir = [d.bearing_rad.cos(), d.bearing_rad.sin()];
            LandOrigin::OceanicIsland {
                track: vec![
                    [center[0] - dir[0] * d.rx_m, center[1] - dir[1] * d.rx_m],
                    [center[0] + dir[0] * d.rx_m, center[1] + dir[1] * d.rx_m],
                ],
                radius: max_r,
            }
        } else {
            LandOrigin::ShelfChain {
                mainland: d.mainland,
            }
        };
        let raw_mass = Arc::new(Landmass {
            id: subject.place_id,
            origin,
            geometry: base_geom,
            pinned: subject.authority.locks_position(),
            reaches: Vec::new(),
        });
        let coast_cx = CoastContext {
            world_seed: self.world_seed,
            roughness: d.roughness,
            scale: self.scale,
            coarsest_m: d.ry_m,
            causes: self.causes,
        };
        let shaped_mass = Continents::shape_island(
            self.kernel,
            raw_mass,
            self.scale.frame,
            self.boundary,
            self.seed,
            &coast_cx,
        )?;
        let Ok(canonical) = self.kernel.canonical(&shaped_mass.geometry) else {
            return Ok(Articulation::default());
        };
        if !self.clear_of_existing_land(&canonical, subject.place_id)? {
            return Ok(Articulation::default());
        }
        subject.geometry = canonical.clone();
        let mass = Arc::new(Landmass {
            geometry: canonical.clone(),
            ..(*shaped_mass).clone()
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
        let Some(chain_form) = whole.domain.form.item().satellite_chain else {
            return Ok(Vec::new());
        };
        let center = whole.locus_point();
        let rx = whole.domain.rx_m;
        let ry = whole.domain.ry_m;
        let strike = whole.domain.bearing_rad;
        let roll = Chance::for_seed(self.world_seed, "island.satellites")
            .about(&whole.place_id.to_bytes());
        let strength = (whole.domain.roughness / CoastControls::default().roughness).max(0.5);
        let plan = chain_form.item().plan(strength);
        let step = (ry * 0.25).max(16.);
        let (course, closed) = if plan.closed || chain_form == ChainForm::DrownedArchipelago {
            (oval(center, (rx * 1.65, ry * 1.65), strike, step), true)
        } else {
            let dir = [strike.cos(), strike.sin()];
            let normal = [-dir[1], dir[0]];
            let arc: Vec<Point> = (-8..=8)
                .map(|k| {
                    let t = f64::from(k) / 8.;
                    let bow = 0.25 * ry * (1. - t * t);
                    [
                        center[0] + dir[0] * (t * rx * 2.4) + normal[0] * bow,
                        center[1] + dir[1] * (t * rx * 2.4) + normal[1] * bow,
                    ]
                })
                .collect();
            (arc, false)
        };
        let head_m = 0.42 * ry;
        let least_m = 0.14 * ry;
        let laid = lay(&course, closed, &plan.chain, head_m, least_m, roll);
        let islet_facts = IslandForm::OuterIslet.item();
        let (sin_b, cos_b) = strike.sin_cos();
        let mut parts = Vec::new();
        for (n, body) in laid.into_iter().enumerate() {
            let dx = body.centre[0] - center[0];
            let dy = body.centre[1] - center[1];
            // Transform into the parent island's ellipse coordinates to keep clear of its shore.
            let along = (dx * cos_b + dy * sin_b) / (rx * 1.25).max(1.);
            let across = (-dx * sin_b + dy * cos_b) / (ry * 1.25).max(1.);
            if along.hypot(across) < 1.0 {
                continue;
            }
            let s_rx = (body.long / 2.).max(6.);
            let s_ry = (body.wide / 2.).max(6.);
            let clear = (s_rx.max(s_ry) * 1.45).max(self.scale.detail_m * 1.8);
            if !self.clear_water(body.centre, clear)? {
                continue;
            }
            parts.push(self.build_occurrence(
                islet_facts,
                Id::v5(whole.place_id, &(n as u64).to_le_bytes()),
                (whole.domain.mainland, body.bearing),
                (
                    body.centre,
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

    fn accounted_budget(&self, _: &Subject<IslandDomain>) -> f64 {
        // Rough spatial intensity + water clearance govern offshore island density; do not
        // chase closed-sum square-kilometre subtraction against macro island chains.
        0.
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
        let mut resolved = resolve(&family, ctx.kernel, ctx.scale, ctx.parent, known)?;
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
        // Keep inherited island subjects aligned with their refined Landmass shorelines.
        let mut refreshed = false;
        for record in &mut resolved.records {
            if record.inherited && record.subject.articulated {
                if let Some(mass) = self.land.iter().find(|m| m.id == record.subject.place_id) {
                    record.subject.geometry = mass.geometry.clone();
                    record.subject.roles.body =
                        Some(Body::new(mass.geometry.clone(), record.subject.domain.ry_m));
                    refreshed = true;
                }
            }
        }
        if refreshed {
            resolved.set = SubjectSet::from_subjects(
                resolved.records.into_iter().map(|r| r.subject).collect(),
            );
        }
        self.islands = resolved.set;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::past::GreatCold;
    use atlas_map::regions::rectangle;
    use atlas_spatial::geometry::NativeGeos;

    fn map_of(frame: Bounds, finest_m: f64) -> ScaleContext {
        ScaleContext::from_lengths(frame, finest_m, 1, false, true)
    }

    #[test]
    fn offshore_islands_take_coast_form_reaches_and_decompose_via_chain_forms() {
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
        let cold = GreatCold::default();
        let causes = WorldCauses {
            world: world_frame,
            great_cold: &cold,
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
                scale: map_of(frame, 1_200.),
                seed: 37,
                world_seed: 37,
                roughness: 0.65,
                fragmentation: 0.6,
                has_parent: false,
                causes: &causes,
            })
            .unwrap();
        assert!(
            coarse_land.land.len() > 1,
            "offshore shelf localizes and articulates real Landmass islands"
        );
        let articulated_islands: Vec<_> = coarse_land.land[1..].to_vec();
        assert!(
            articulated_islands.iter().all(|m| !m.reaches.is_empty()),
            "every articulated offshore island carries COAST_FORMS reaches"
        );
        let parent_islands: Vec<_> = coarse_land
            .island_subjects()
            .into_iter()
            .filter(|s| !s.is_distribution())
            .collect();
        assert!(!parent_islands.is_empty());

        let fine_ctx = CoastContext {
            world_seed: 37,
            roughness: 0.65,
            scale: map_of(frame, 120.),
            coarsest_m: 1_200.,
            causes: &causes,
        };
        let fine_land = coarse_land.region(&k, frame, None, 37, &fine_ctx).unwrap();
        for isle in &parent_islands {
            assert!(
                fine_land.island_subject(isle.place_id).is_some(),
                "inherited island place_id persists on finer coast maps"
            );
        }
        assert!(
            fine_land.land.len() > coarse_land.land.len(),
            "finer coast map refines island reaches and lays satellite islets via CHAIN_FORMS"
        );
    }

    #[test]
    fn physical_context_weighs_sound_foreland_and_peninsula_key_chain_generators() {
        let w = |f: IslandForm, s: &IslandSetting| f.item().weight(s);
        let near_sound = IslandSetting {
            ruggedness: 0.42,
            offshore_share: 0.12,
            volcanic_track: 0.05,
            warmth: 0.35,
            great: 0.78,
            cape_curvature: 0.08,
        };
        let warm_cape = IslandSetting {
            ruggedness: 0.25,
            offshore_share: 0.32,
            volcanic_track: 0.05,
            warmth: 0.88,
            great: 0.65,
            cape_curvature: 0.85,
        };
        assert!(
            w(IslandForm::SoundForelandIsle, &near_sound)
                > w(IslandForm::ContinentalIsle, &near_sound),
            "near-mainland embayment setting favors Long-Island / Salish sound-enclosing foreland islands"
        );
        assert!(
            w(IslandForm::PeninsulaKeyChain, &warm_cape)
                > w(IslandForm::ContinentalIsle, &warm_cape),
            "high-curvature warm peninsula tip favors Florida-Keys trailing key chains"
        );
    }
}
