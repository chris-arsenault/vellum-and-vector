//! Craft power anchors, corridors, and localized magical sites: the `MagicLoci` [`Family`]
//! of [`crate::resolution`].
//!
//! Macro craft anchors (`active-vein`, `charged-ice`, `storm-track`, `brine-seep`,
//! `barrow-heath`, `deepwood`, `door`, `warded`) claim their physical footprint while
//! craft-conditioned swaths open aggregate [`Distribution`]s measured in square kilometres of
//! craft-resonant ground. [`resolve`] localizes individual loci from [`LOCAL_MAGIC_SITES`] across
//! scales, articulates terrain-hugging formations and physical earthworks **once**, decomposes
//! macro anchors into `PartOf` fissures, rime spires, tide wells, glass veins, barrows, hollows,
//! and way-shrines, and radiates [`EffectMedium::CraftAura`] across map borders via `Presences`.
use super::{
    areal_overlay,
    catalogue::{FormationShape, LocalMagicGround, LocalMagicSite, LocalSite, LOCAL_MAGIC_SITES},
    unit, Ground, Landscape, LandscapeKind, Tear,
};
use crate::{
    chance::Chance,
    forming::{corridor, halo, plume, shore, Carry, Edge},
    resolution::{
        draw_weighed, resolve, Articulation, Authority, Body, BodyZone, CarrierAnchor,
        Distribution, DistributionSpec, EarthworkPiece, Effect, EffectMedium, Family, FamilyKey,
        Occurrence, Radii, RoleSet, Salience, Search, SemanticRelation, Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{intersects, xy, Point},
    stage::ProcessFeature,
    store::geometry_bounds,
};
use atlas_catalogue::Closed;
use atlas_map::{
    spatial::{Overlay, SpatialKernel},
    Geometry, Id, Position,
};
use atlas_materials::Craft;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::f64::consts::PI;

const CRAFT_TRACT_KIND: &str = "craft-locus-tract";
const LOCUS_GROUND_SHARE: f64 = 0.018;
const LOCUS_CONCENTRATION: f64 = 0.76;
const LOCUS_CLUSTERING: f64 = 0.34;
const LOCUS_SPACING_SHARE: f64 = 0.11;
const MIN_LOCUS_SPACING_M: f64 = 60.;
const LOCUS_SEARCH_SHARE: f64 = 0.18;
const LOCUS_CONSTITUENT_SHARE: f64 = 0.09;
const MIN_LOCUS_LN_KM2: f64 = -6.5;
const MAX_LOCUS_LN_KM2: f64 = 7.5;
const SITE_CANDIDATES: usize = 8;

/// Persisted domain payload for one `MagicLoci` subject.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MagicLocusDomain {
    pub craft: Craft,
    pub barrows: bool,
    pub published_kind: String,
    pub rule: String,
    pub site: Option<LocalMagicSite>,
    pub source_id: Id,
    pub carrier_id: Id,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub bearing_rad: f64,
    pub strength: f64,
    pub reach_m: f64,
    pub partner_door: Option<Id>,
    #[serde(default = "default_true")]
    pub in_frame: bool,
}

fn default_true() -> bool {
    true
}

impl MagicLocusDomain {
    fn tract(craft: Craft, barrows: bool, source_id: Id, strength: f64, reach_m: f64) -> Self {
        Self {
            craft,
            barrows,
            published_kind: CRAFT_TRACT_KIND.into(),
            rule: "ground".into(),
            site: None,
            source_id,
            carrier_id: source_id,
            half_length_m: 0.,
            half_width_m: 0.,
            bearing_rad: 0.,
            strength,
            reach_m,
            partner_door: None,
            in_frame: true,
        }
    }

    fn ground_km2(&self) -> f64 {
        PI * self.half_length_m * self.half_width_m / 1e6
    }
}

/// Physical earthworks, mirrored raster site, and published feature returned once on `articulate`.
pub struct MagicLocusGround {
    pub place_id: Id,
    pub local_site: Option<LocalSite>,
    pub earthworks: Vec<EarthworkPiece>,
}

pub(super) struct MagicLocusContext<'a> {
    pub ground: &'a Ground<'a>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub craft: Craft,
    pub barrows: bool,
    pub strength_control: f64,
    pub extent_control: f64,
    pub landscapes: &'a [Landscape],
    pub tears: &'a [Tear],
    pub faults: Vec<Geometry>,
    pub water_geoms: Vec<Geometry>,
    pub ice_geoms: Vec<Geometry>,
    pub wind_at: &'a dyn Fn(Point) -> Option<Point>,
    pub rival_strength_at: &'a dyn Fn(Point) -> Result<f64, String>,
    pub parent: Option<&'a SubjectSet<MagicLocusDomain>>,
}

/// Map a macro [`LandscapeKind`] to its bounded published anchor `(kind, rule, decomposes)`,
/// or `None` when the landscape serves solely as an internal atmospheric/ecological substrate
/// and aggregate locus distribution carrier.
pub(super) fn anchor_of_landscape(
    kind: LandscapeKind,
) -> Option<(&'static str, &'static str, bool)> {
    match kind {
        LandscapeKind::ActiveVein => Some(("active-vein", "vein", true)),
        LandscapeKind::ChargedIce => Some(("charged-ice", "field", true)),
        LandscapeKind::StormTrack => Some(("storm-track", "deviation", true)),
        LandscapeKind::BrineSeep => Some(("brine-seep", "ground", true)),
        LandscapeKind::BarrowHeath => Some(("barrow-heath", "ground", true)),
        LandscapeKind::Deepwood => Some(("deepwood", "stand", true)),
        LandscapeKind::Door => Some(("door", "door", false)),
        LandscapeKind::WardInterior => Some(("warded", "ring", true)),
        _ => None,
    }
}

fn default_site_for(craft: Craft, barrows: bool) -> LocalMagicSite {
    if barrows {
        return LocalMagicSite::Barrow;
    }
    match craft {
        Craft::Fire => LocalMagicSite::ThermalFissure,
        Craft::Aurora => LocalMagicSite::RimeSpire,
        Craft::Pressure => LocalMagicSite::TideWell,
        Craft::Salt => LocalMagicSite::GlassVein,
        Craft::Greenwood => LocalMagicSite::WhisperGrove,
        Craft::Veil => LocalMagicSite::ThinSpot,
        Craft::Hallowed => LocalMagicSite::WayShrine,
    }
}

fn shape_elongation(shape: FormationShape) -> f64 {
    match shape {
        FormationShape::FaultCorridor => 6.8,
        FormationShape::CoastStrip => 3.0,
        FormationShape::ValleySeep | FormationShape::WindPlume => 2.5,
        FormationShape::TerrainContour => 1.35,
    }
}

fn locus_axes(ground_km2: f64, elongation: f64) -> (f64, f64) {
    let e = elongation.max(1.);
    let hw = (ground_km2.max(0.) * 1e6 / (PI * e)).sqrt().max(6.);
    (hw * e, hw)
}

fn oval_reach(dir: Point, strike_rad: f64, along_m: f64, across_m: f64) -> f64 {
    let (sin, cos) = strike_rad.sin_cos();
    let (on, off) = (dir[0] * cos + dir[1] * sin, dir[1] * cos - dir[0] * sin);
    along_m * across_m / (across_m * on).hypot(along_m * off).max(f64::MIN_POSITIVE)
}

struct MagicLoci<'a> {
    ground: &'a Ground<'a>,
    scale: ScaleContext,
    seed: u64,
    craft: Craft,
    barrows: bool,
    strength_control: f64,
    extent_control: f64,
    landscapes: &'a [Landscape],
    faults: Vec<Geometry>,
    water_geoms: Vec<Geometry>,
    ice_geoms: Vec<Geometry>,
    wind_at: &'a dyn Fn(Point) -> Option<Point>,
    rival_strength_at: &'a dyn Fn(Point) -> Result<f64, String>,
}

impl<'a> MagicLoci<'a> {
    fn kernel(&self) -> &'a dyn SpatialKernel {
        self.ground.k()
    }

    fn point_geom(p: Point) -> Geometry {
        Geometry::Point {
            coordinates: Position::XY(p),
        }
    }

    fn trace_geom(pts: &[Point]) -> Geometry {
        Geometry::LineString {
            coordinates: pts.iter().copied().map(Position::XY).collect(),
        }
    }

    fn near_any(&self, geoms: &[Geometry], p: Point, within_m: f64) -> Result<bool, String> {
        let pt = Self::point_geom(p);
        for g in geoms {
            if self.kernel().distance(g, &pt)? <= within_m {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn local_ground_at(&self, p: Point, ground_km2: f64) -> Result<LocalMagicGround, String> {
        let site = self.ground.site(p)?;
        let probe_m = (ground_km2.max(1e-3) * 1e6).sqrt().max(600.);
        let fault_near = self.near_any(&self.faults, p, probe_m * 2.5)?;
        let near_water = self.near_any(&self.water_geoms, p, probe_m * 1.8)?;
        let near_ice = self.near_any(&self.ice_geoms, p, probe_m * 2.0)?;
        let coastal = site.coast >= 0. && site.coast <= (probe_m * 2.2).max(900.);
        let wind_speed_m_s = (self.wind_at)(p).map_or(
            site.climate.marine_exposure * 7. + (site.height / 500.).clamp(0., 10.),
            |v| v[0].hypot(v[1]),
        );
        let volcanic_heat = self
            .ground
            .d
            .presences
            .strongest(self.kernel(), EffectMedium::Heat, p)?
            .map_or(0., |(_, h)| h);
        let aura_boost = self
            .ground
            .d
            .presences
            .strongest(self.kernel(), EffectMedium::CraftAura, p)?
            .map_or(0., |(_, a)| a);
        let mut parent_craft_strength = aura_boost;
        let pt = Self::point_geom(p);
        for l in self.landscapes {
            if self.kernel().distance(&l.geometry, &pt)? <= l.reach_m.max(probe_m * 2.) {
                parent_craft_strength = parent_craft_strength.max(l.strength);
            }
        }
        let rival_craft_strength = (self.rival_strength_at)(p)?;
        let ln_area = ground_km2.max(1e-5).ln();
        let great =
            ((ln_area - MIN_LOCUS_LN_KM2) / (MAX_LOCUS_LN_KM2 - MIN_LOCUS_LN_KM2)).clamp(0., 1.);
        Ok(LocalMagicGround {
            craft: self.craft,
            barrows: self.barrows,
            great,
            elevation_m: site.height,
            temperature_c: site.climate.temperature_c,
            rainfall_mm_year: site.climate.rainfall_mm_year,
            wind_speed_m_s,
            aurora_potential: site.climate.aurora_potential,
            permeability: site.permeability,
            volcanic: site.crater || volcanic_heat >= 0.15,
            fault_near,
            basin: site.height < 350. && !coastal,
            coastal,
            near_water,
            near_ice,
            parent_craft_strength,
            rival_craft_strength,
        })
    }

    fn build_occurrence(
        &self,
        site_key: LocalMagicSite,
        source_id: Id,
        (at, anchor): (Point, CarrierAnchor),
        (half_len_m, half_wid_m, bearing_rad): (f64, f64, f64),
        strength: f64,
    ) -> Occurrence<MagicLocusDomain> {
        let facts = site_key.item();
        let extent_m = 2. * half_wid_m;
        let localize_m = (2. * half_len_m).max(extent_m);
        let reach_m = (localize_m * 1.8 * self.extent_control).max(extent_m);
        Occurrence {
            kind: atlas_catalogue::id_of(&site_key),
            at,
            geometry: Self::point_geom(at),
            anchor,
            stretch: None,
            radii: Radii::of_extent(extent_m).with_localize(localize_m),
            salience: Salience::Subordinate,
            domain: MagicLocusDomain {
                craft: self.craft,
                barrows: self.barrows,
                published_kind: atlas_catalogue::id_of(&site_key),
                rule: facts.rule.into(),
                site: Some(site_key),
                source_id,
                carrier_id: source_id,
                half_length_m: half_len_m,
                half_width_m: half_wid_m,
                bearing_rad,
                strength: strength.clamp(0.18, 1.0),
                reach_m,
                partner_door: None,
                in_frame: true,
            },
        }
    }

    fn known_anchor(
        &self,
        l: &Landscape,
        tears: &[Tear],
    ) -> Result<Option<Subject<MagicLocusDomain>>, String> {
        let Some((pub_kind, rule, decomposes)) = anchor_of_landscape(l.kind) else {
            return Ok(None);
        };
        let b = self.kernel().bounds(&l.geometry)?;
        let span_m = (b.2 - b.0).hypot(b.3 - b.1).max(24.);
        let area_m2 = self.kernel().area(&l.geometry).unwrap_or(0.);
        let hw = if area_m2 > 0. {
            (area_m2 / PI).sqrt().max(12.)
        } else {
            (0.25 * span_m).max(12.)
        };
        let hl = (0.5 * span_m).max(hw);
        let center = xy(self.kernel().interior_position(&l.geometry)?);
        let extent_m = 2. * hw;
        let mut radii = Radii::of_extent(extent_m).with_localize(2. * hl);
        if decomposes {
            radii = radii.with_constituents((LOCUS_CONSTITUENT_SHARE * extent_m).max(28.));
        }
        let partner_door = tears.iter().find(|t| t.id == l.id).and_then(|t| t.partner);
        let articulated = matches!(
            l.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        );
        let mut roles = RoleSet::default().with_locus(center, 0.);
        if articulated {
            roles = roles.with_body(Body::new(l.geometry.clone(), hw));
        }
        let named = matches!(pub_kind, "barrow-heath" | "door" | "warded");
        Ok(Some(
            Subject::new(
                l.id,
                pub_kind,
                l.geometry.clone(),
                MagicLocusDomain {
                    craft: self.craft,
                    barrows: self.barrows,
                    published_kind: pub_kind.into(),
                    rule: rule.into(),
                    site: None,
                    source_id: l.source,
                    carrier_id: l.carrier,
                    half_length_m: hl,
                    half_width_m: hw,
                    bearing_rad: 0.,
                    strength: l.strength.clamp(0.15, 1.0),
                    reach_m: l.reach_m.max(extent_m),
                    partner_door,
                    in_frame: true,
                },
            )
            .with_roles(roles)
            .with_radii(radii)
            .with_articulated(articulated)
            .with_authority(Authority::Generated)
            .with_salience(if named {
                Salience::Landmark
            } else {
                Salience::Subordinate
            }),
        ))
    }

    fn shape_locus_geometry(
        &self,
        d: &MagicLocusDomain,
        center: Point,
        edge: &Edge<'_>,
    ) -> Result<Option<Geometry>, String> {
        let k = self.kernel();
        let shape = d
            .site
            .map_or(FormationShape::TerrainContour, |s| s.item().shape);
        let raw = match shape {
            FormationShape::FaultCorridor => {
                let draw = Chance::for_seed(self.seed, "locus.fissure")
                    .about(&center[0].to_bits().to_le_bytes())
                    .about(&center[1].to_bits().to_le_bytes());
                let mut angle = d.bearing_rad;
                let steps = 7usize;
                let step_len = (2. * d.half_length_m) / steps as f64;
                let mut back = Vec::with_capacity(steps / 2 + 1);
                let mut cur = center;
                let mut a_back = angle + PI;
                for idx in 0..(steps / 2) {
                    a_back += (draw.nth(-(idx as i32) - 1).unit([0., 0.]) - 0.5) * 0.65;
                    cur = [
                        cur[0] + step_len * a_back.cos(),
                        cur[1] + step_len * a_back.sin(),
                    ];
                    back.push(cur);
                }
                back.reverse();
                back.push(center);
                cur = center;
                for idx in 0..(steps - steps / 2) {
                    if let Ok(Some(down)) = self.ground.downhill(cur) {
                        let cross = down[1].atan2(down[0]) + 0.5 * PI;
                        let diff = (cross - angle).sin().atan2((cross - angle).cos());
                        angle += 0.25 * diff;
                    }
                    angle += (draw.nth(idx as i32 + 1).unit([1., 0.]) - 0.5) * 0.65;
                    cur = [
                        cur[0] + step_len * angle.cos(),
                        cur[1] + step_len * angle.sin(),
                    ];
                    back.push(cur);
                }
                let line = Self::trace_geom(&back);
                let total = (2. * d.half_length_m).max(1.);
                corridor(
                    k,
                    &line,
                    &|pt, along| {
                        let t = (along / total).clamp(0., 1.);
                        let pinch = 0.45 + 0.75 * draw.unit(pt);
                        d.half_width_m * pinch * (t * PI).sin().powf(0.45).max(0.18)
                    },
                    edge,
                )?
            }
            FormationShape::ValleySeep => {
                let scale_m = d.half_width_m.max(self.scale.finest_m);
                let downhill = |q: Point| self.ground.valley_downhill(q, scale_m);
                plume(
                    k,
                    &[center],
                    &downhill,
                    Carry {
                        reach_m: (2. * d.half_length_m).max(scale_m * 2.5),
                        step_m: (0.4 * d.half_length_m).max(scale_m * 0.5),
                        width_m: d.half_width_m.max(scale_m * 0.8),
                        spread: 0.28,
                    },
                    edge,
                )?
            }
            FormationShape::WindPlume => {
                let wind_fn = |q: Point| Ok((self.wind_at)(q).and_then(unit));
                let carried = plume(
                    k,
                    &[center],
                    &wind_fn,
                    Carry {
                        reach_m: (2. * d.half_length_m).max(self.scale.finest_m * 3.),
                        step_m: (0.4 * d.half_length_m).max(self.scale.finest_m * 0.5),
                        width_m: d.half_width_m.max(self.scale.finest_m * 0.8),
                        spread: 0.32,
                    },
                    edge,
                )?;
                match carried {
                    Some(g) => Some(g),
                    None => halo(
                        k,
                        center,
                        &|dir| oval_reach(dir, d.bearing_rad, d.half_length_m, d.half_width_m),
                        edge,
                    )?,
                }
            }
            FormationShape::CoastStrip => {
                if let Some(land) = self.ground.land() {
                    let band = shore(k, land, &|_, _| d.half_width_m * 1.1, true, edge)?;
                    let focus = halo(k, center, &|_| d.half_length_m * 1.25, edge)?;
                    match (band, focus) {
                        (Some(b), Some(f)) => areal_overlay(k, &b, &f, Overlay::Intersection)?,
                        _ => None,
                    }
                } else {
                    None
                }
            }
            FormationShape::TerrainContour => halo(
                k,
                center,
                &|dir| oval_reach(dir, d.bearing_rad, d.half_length_m, d.half_width_m),
                edge,
            )?,
        };
        match raw {
            Some(ref g) => self.ground.ashore(g),
            None => Ok(None),
        }
    }
}

impl Family for MagicLoci<'_> {
    type Domain = MagicLocusDomain;
    type Ground = MagicLocusGround;
    const KEY: FamilyKey = FamilyKey::MagicLoci;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<MagicLocusDomain>>, String> {
        if self.strength_control <= 0. {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for l in self.landscapes {
            if !intersects(geometry_bounds(&l.geometry), scale.frame) {
                continue;
            }
            let Some(poly) = atlas_map::regions::polygon(l.geometry.clone()) else {
                continue;
            };
            let area_m2 = self.kernel().area(&poly)?;
            if area_m2 <= 0. {
                continue;
            }
            let span_m = area_m2.sqrt();
            let spacing_m = (LOCUS_SPACING_SHARE * span_m).max(MIN_LOCUS_SPACING_M);
            let budget_km2 = LOCUS_GROUND_SHARE
                * self.strength_control.clamp(0.1, 2.0)
                * self.extent_control.clamp(0.2, 2.5)
                * l.strength.clamp(0.15, 1.2)
                * (area_m2 / 1e6);
            if budget_km2 <= 0. {
                continue;
            }
            out.push(DistributionSpec {
                id: Id::v5(l.id, b"magic-locus-tract"),
                kind: CRAFT_TRACT_KIND.into(),
                distribution: Distribution::new(poly, budget_km2, spacing_m)
                    .with_uncertainty((LOCUS_SEARCH_SHARE * span_m).max(scale.spacing_m * 1.2))
                    .with_character(LOCUS_CONCENTRATION, LOCUS_CLUSTERING),
                anchor: CarrierAnchor::Free,
                domain: MagicLocusDomain::tract(
                    self.craft,
                    self.barrows,
                    l.source,
                    l.strength,
                    l.reach_m,
                ),
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<MagicLocusDomain>, magnitude: f64) -> Radii {
        let (hl, hw) = locus_axes(magnitude, 2.0);
        Radii::of_extent(2. * hw).with_localize(2. * hl)
    }

    fn sites(&self, search: &Search<'_, MagicLocusDomain>) -> Result<Vec<Site>, String> {
        let (at, within_m) = (search.at, search.within_m);
        let scatter = Chance::for_seed(self.seed, "magic.loci.sites")
            .about(&at[0].to_bits().to_le_bytes())
            .about(&at[1].to_bits().to_le_bytes());
        let spread = within_m.min(self.scale.span_m * 0.35);
        let mut out = Vec::new();
        for k in 0..SITE_CANDIDATES {
            let draw = scatter.nth(k as i32);
            let a = draw.angle([0., 0.]);
            let r = spread * draw.unit([1., 0.]).sqrt();
            let pt = [at[0] + r * a.cos(), at[1] + r * a.sin()];
            if !self.ground.d.holds(pt) || !self.ground.on_land(pt)? {
                continue;
            }
            let cond = self.local_ground_at(pt, 0.25)?;
            let best_w = LOCAL_MAGIC_SITES
                .iter()
                .map(|f| atlas_catalogue::Weighed::weight(f, &cond))
                .fold(0., f64::max);
            if best_w <= 0.02 {
                continue;
            }
            let bearing = self.ground.downhill(pt)?.map_or_else(
                || draw.angle([2., 0.]),
                |d| d[1].atan2(d[0]) + 0.35 * (a - PI),
            );
            out.push(Site {
                point: pt,
                anchor: CarrierAnchor::Free,
                weight: best_w,
                bearing_rad: bearing,
            });
        }
        Ok(out)
    }

    fn localize(
        &self,
        id: Id,
        distribution: &Subject<MagicLocusDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<MagicLocusDomain>, String> {
        let cond = self.local_ground_at(site.point, magnitude)?;
        let site_key = draw_weighed(&LOCAL_MAGIC_SITES, self.seed, "magic.locus.site", id, &cond)
            .map_or_else(
                || default_site_for(self.craft, self.barrows),
                |f| f.entry.key,
            );
        let (half_len_m, half_wid_m) =
            locus_axes(magnitude, shape_elongation(site_key.item().shape));
        Ok(self.build_occurrence(
            site_key,
            distribution.domain.source_id,
            (site.point, CarrierAnchor::Free),
            (half_len_m, half_wid_m, site.bearing_rad),
            distribution.domain.strength * (0.75 + 0.25 * self.strength_control.clamp(0., 2.)),
        ))
    }

    fn settle(&self, subject: &mut Subject<MagicLocusDomain>, site: &Site) -> Result<(), String> {
        subject.domain.bearing_rad = site.bearing_rad;
        if matches!(subject.geometry, Geometry::Point { .. }) {
            subject.geometry = Self::point_geom(site.point);
        }
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<MagicLocusDomain>,
    ) -> Result<Articulation<MagicLocusGround>, String> {
        let center = subject.locus_point();
        if !self.ground.d.holds(center) || !self.ground.on_land(center)? {
            return Ok(Articulation::default());
        }
        let d = &subject.domain;
        let mesh_m = self.scale.finest_m.max(0.08 * d.half_width_m).max(1.5);
        let edge = Edge::of_map(self.seed ^ 0x4d41_6749, "magic locus", mesh_m);
        let Some(geom) = self.shape_locus_geometry(d, center, &edge)? else {
            return Ok(Articulation::default());
        };
        subject.geometry = geom.clone();
        let body = Body::new(geom.clone(), d.half_width_m);

        let mut earthworks = Vec::new();
        if let Some(site_key) = d.site {
            let share = site_key.item().earthwork_share;
            if share.abs() > 1e-4 {
                let disp = (d.half_width_m * share).clamp(-28., 18.);
                earthworks.push(EarthworkPiece {
                    axis: geom.clone(),
                    radius_m: (0.65 * d.half_width_m).max(8.),
                    displacement_m: disp,
                });
            }
        }

        let local_site = d.site.map(|site| LocalSite {
            id: subject.place_id,
            site,
            evidence: d.source_id,
            point: center,
            geometry: geom,
            strength: d.strength,
            reach_m: d.reach_m,
            reason: site.item().entry.about.into(),
        });
        Ok(Articulation {
            body: Some(body),
            ground: vec![MagicLocusGround {
                place_id: subject.place_id,
                local_site,
                earthworks,
            }],
        })
    }

    fn decompose(
        &self,
        whole: &Subject<MagicLocusDomain>,
    ) -> Result<Vec<Occurrence<MagicLocusDomain>>, String> {
        let already_part = whole
            .relations
            .iter()
            .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }));
        if whole.domain.site.is_some() || whole.domain.published_kind == "door" || already_part {
            return Ok(Vec::new());
        }
        let center = whole.locus_point();
        let hw = whole.domain.half_width_m;
        let roll =
            Chance::for_seed(self.seed, "magic.locus.parts").about(&whole.place_id.to_bytes());
        let site_key = default_site_for(whole.domain.craft, whole.domain.barrows);
        let zone = if whole.domain.published_kind == "warded" {
            BodyZone::Rim
        } else {
            BodyZone::Interior
        };
        let count = if whole.domain.barrows { 3usize } else { 2usize };
        let mut parts = Vec::with_capacity(count);
        for idx in 0..count {
            let draw = roll.nth(idx as i32);
            let az = draw.angle([0., 0.]);
            let radial = if zone == BodyZone::Rim {
                0.94
            } else {
                draw.between([1., 0.], [0.28, 0.76])
            };
            let pt = [
                center[0] + hw * radial * az.cos(),
                center[1] + hw * radial * az.sin(),
            ];
            if !self.ground.d.holds(pt) || !self.ground.on_land(pt)? {
                continue;
            }
            let strike = self.ground.downhill(pt)?.map_or_else(
                || draw.angle([3., 0.]),
                |d| d[1].atan2(d[0]) + (draw.unit([4., 0.]) - 0.5) * 1.4,
            );
            let part_hw = (hw * draw.between([2., 0.], [0.06, 0.12])).max(7.);
            let part_hl = part_hw * shape_elongation(site_key.item().shape);
            parts.push(self.build_occurrence(
                site_key,
                whole.place_id,
                (
                    pt,
                    CarrierAnchor::OnBody {
                        host_id: whole.place_id,
                        zone,
                        azimuth_rad: az,
                        radial_share: radial,
                    },
                ),
                (part_hl, part_hw, strike),
                (whole.domain.strength * 0.9).clamp(0.2, 1.0),
            ));
        }
        Ok(parts)
    }

    fn effects(&self, subject: &Subject<MagicLocusDomain>) -> Result<Vec<Effect>, String> {
        if subject.is_distribution() || subject.domain.strength <= 0.05 {
            return Ok(Vec::new());
        }
        let reach_m = subject
            .domain
            .reach_m
            .max(2.5 * subject.domain.half_length_m)
            .max(250.);
        Ok(vec![Effect::new(
            EffectMedium::CraftAura,
            subject.locus_point(),
            reach_m,
            subject.domain.strength,
        )])
    }

    fn effect_footprint(
        &self,
        subject: &Subject<MagicLocusDomain>,
        effect: &Effect,
    ) -> Result<Option<Geometry>, String> {
        self.kernel()
            .buffer(&Self::point_geom(subject.locus_point()), effect.reach_m)
    }

    fn accounted_budget(&self, subject: &Subject<MagicLocusDomain>) -> f64 {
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

fn build_locus_feature(
    subj: &Subject<MagicLocusDomain>,
    geometry: Geometry,
    tears: &[Tear],
) -> ProcessFeature {
    let d = &subj.domain;
    let tear = tears.iter().find(|t| t.id == subj.place_id);
    let mut subject = subj.to_meta();
    if d.site.is_some_and(|s| s.item().volcanic_boost >= 1.5) && d.source_id != Id::NIL {
        subject = subject.with_relation(SemanticRelation::ManifestationOf { cause: d.source_id });
    }
    let title = d
        .site
        .map_or(d.published_kind.as_str(), |s| s.item().entry.name);
    ProcessFeature {
        id: subj.place_id,
        layer: "magic",
        kind: d.published_kind.clone(),
        geometry,
        attributes: json!({
            "system": d.craft,
            "rule": d.rule,
            "title": title,
            "source": d.source_id,
            "carrier": d.carrier_id,
            "strength": d.strength,
            "reachMetres": d.reach_m,
            "partnerDoor": d.partner_door,
            "tear": tear,
        }),
        subject,
    }
}

pub(super) struct ResolvedMagicLoci {
    pub set: SubjectSet<MagicLocusDomain>,
    pub ground: Vec<MagicLocusGround>,
}

pub(super) fn resolve_magic_loci(ctx: MagicLocusContext<'_>) -> Result<ResolvedMagicLoci, String> {
    let family = MagicLoci {
        ground: ctx.ground,
        scale: ctx.scale,
        seed: ctx.seed,
        craft: ctx.craft,
        barrows: ctx.barrows,
        strength_control: ctx.strength_control,
        extent_control: ctx.extent_control,
        landscapes: ctx.landscapes,
        faults: ctx.faults,
        water_geoms: ctx.water_geoms,
        ice_geoms: ctx.ice_geoms,
        wind_at: ctx.wind_at,
        rival_strength_at: ctx.rival_strength_at,
    };
    let mut known = Vec::new();
    for l in ctx.landscapes {
        let held = match ctx.parent {
            Some(p) => p.get(l.id)?.is_some(),
            None => false,
        };
        if !held {
            if let Some(subj) = family.known_anchor(l, ctx.tears)? {
                known.push(subj);
            }
        }
    }
    let resolved = resolve(&family, ctx.ground.k(), ctx.scale, ctx.parent, known)?;
    let mut subjects = resolved.set.all()?;
    for subj in &mut subjects {
        if subj.is_distribution() {
            continue;
        }
        let geom = subj
            .roles
            .body
            .as_ref()
            .map(|b| &b.geometry)
            .unwrap_or(&subj.geometry);
        if let Some(clipped) = ctx.ground.d.clip(geom)? {
            subj.geometry = clipped.clone();
            if let Some(ref mut body) = subj.roles.body {
                body.geometry = clipped;
            }
            subj.domain.in_frame = true;
        } else {
            subj.domain.in_frame = false;
        }
    }
    Ok(ResolvedMagicLoci {
        set: SubjectSet::from_subjects(subjects),
        ground: resolved.ground,
    })
}

pub(super) fn features_from_locus_set(
    set: &SubjectSet<MagicLocusDomain>,
    tears: &[Tear],
) -> Vec<ProcessFeature> {
    let Ok(all) = set.all() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for subj in all {
        if subj.is_distribution() || !subj.domain.in_frame {
            continue;
        }
        let geom = subj
            .roles
            .body
            .as_ref()
            .map(|b| b.geometry.clone())
            .unwrap_or_else(|| subj.geometry.clone());
        out.push(build_locus_feature(&subj, geom, tears));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crafts::testing;
    use atlas_map::{regions::rectangle, Bounds};
    use atlas_spatial::geometry::NativeGeos;

    #[test]
    fn barrow_heath_decomposes_barrows_with_mound_earthworks_and_radiates_craft_aura() {
        let k = NativeGeos::new(0.01).unwrap();
        let bounds = Bounds(92_000., 92_000., 108_000., 108_000.);
        let mut d = testing::domain(&k, |p| testing::site(p, 180., Default::default()));
        d.bounds = bounds;
        d.outline = rectangle(bounds);
        let g = Ground::new(&d, 73, 400.).unwrap();
        let heath = Landscape {
            id: Id::from_name("old-barrow-heath"),
            source: Id::from_name("ancient-battle"),
            carrier: Id::from_name("ancient-battle"),
            kind: LandscapeKind::BarrowHeath,
            geometry: rectangle(Bounds(96_000., 96_000., 104_000., 104_000.)),
            strength: 0.82,
            reach_m: 12_000.,
        };
        let coarse = resolve_magic_loci(MagicLocusContext {
            ground: &g,
            scale: ScaleContext::from_sampling(d.bounds, 1_200., 1, false, true),
            seed: 73,
            craft: Craft::Salt,
            barrows: true,
            strength_control: 1.0,
            extent_control: 1.0,
            landscapes: std::slice::from_ref(&heath),
            tears: &[],
            faults: vec![],
            water_geoms: vec![],
            ice_geoms: vec![],
            wind_at: &|_| None,
            rival_strength_at: &|_| Ok(0.),
            parent: None,
        })
        .unwrap();

        let presences = crate::resolution::Presences::gather([coarse
            .set
            .presences(FamilyKey::MagicLoci)
            .unwrap()]);
        let off_edge_aura = presences
            .strongest(&k, EffectMedium::CraftAura, [106_500., 100_000.])
            .unwrap();
        assert!(
            off_edge_aura.is_some_and(|(_, s)| s > 0.1),
            "barrow heath must radiate CraftAura beyond its own polygon boundary"
        );

        let fine_g = Ground::new(&d, 73, 120.).unwrap();
        let fine = resolve_magic_loci(MagicLocusContext {
            ground: &fine_g,
            scale: ScaleContext::from_sampling(d.bounds, 80., 1, false, true),
            seed: 73,
            craft: Craft::Salt,
            barrows: true,
            strength_control: 1.0,
            extent_control: 1.0,
            landscapes: std::slice::from_ref(&heath),
            tears: &[],
            faults: vec![],
            water_geoms: vec![],
            ice_geoms: vec![],
            wind_at: &|_| None,
            rival_strength_at: &|_| Ok(0.),
            parent: Some(&coarse.set),
        })
        .unwrap();
        let barrows: Vec<_> = fine
            .set
            .all()
            .unwrap()
            .into_iter()
            .filter(|s| {
                s.kind == "barrow"
                    && s.relations
                        .iter()
                        .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
            })
            .collect();
        assert!(
            !barrows.is_empty(),
            "finer scale must decompose barrow-heath into PartOf barrow mounds"
        );
        assert!(
            fine.ground
                .iter()
                .any(|gr| gr.earthworks.iter().any(|e| e.displacement_m > 0.)),
            "articulated barrows must raise positive mound earthworks"
        );
    }
}
