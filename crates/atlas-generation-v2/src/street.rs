//! Street-scale access, holdings, premises and locally supported public works.
use crate::{
    chance::Chance,
    civilization::{Affiliation, LandUse, Settlement, Trade, WorkingLand},
    crafts::Craft,
    forming::{self, Extent as FormExtent, Ground as FormGround, Seed, Style, Swell},
    geography::Upstream,
    spatial::{xy, Point},
    stage::ProcessFeature,
    urban::{
        self, CityLayout, CityProgram, CivicOrder, Demand, DistrictTrait, EconomicRole,
        OrderPosture, ProgramControls, SocialCharacter, UrbanInputs, WorkKind,
    },
};
use atlas_map::{
    regions::polygon,
    spatial::{BoundsIndex, Overlay, Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use atlas_publication::identity::Lineage;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

mod access;
mod catalogue;
mod grading;
mod grower;
mod holdings;
mod millrace;
mod network;
mod parcels;
mod premises;
mod services;
mod siting;
pub use access::*;
pub use catalogue::*;
pub use grading::*;
pub use holdings::*;
pub use millrace::*;
pub use premises::*;
pub use services::*;

#[derive(Clone, Copy, Debug, Default)]
pub struct StreetGround {
    pub woodland: f64,
    pub fertility: f64,
    pub hazard: f64,
}
pub struct StreetInputs<'a> {
    pub urban: &'a UrbanInputs<'a>,
    pub working_land: &'a WorkingLand,
    pub layout: Option<&'a CityLayout>,
    pub program: Option<&'a CityProgram>,
    pub lineage: Lineage,
    pub ground: &'a dyn Fn(Point) -> Result<StreetGround, String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Neighborhood {
    pub id: Id,
    pub district: Option<Id>,
    pub settlement: Id,
    pub tract: Option<Id>,
    pub geometry: Geometry,
    pub demand: Demand,
    pub census: Option<u64>,
    pub wealth: f64,
    pub culture: Option<Id>,
    pub faith: Option<Id>,
    pub farm: Option<LandUse>,
    #[serde(default = "default_civic_order")]
    pub civic_order: CivicOrder,
    #[serde(default = "default_order_posture")]
    pub posture: OrderPosture,
    #[serde(default)]
    pub role: Option<EconomicRole>,
    #[serde(default)]
    pub social: Option<SocialCharacter>,
    #[serde(default)]
    pub traits: Vec<DistrictTrait>,
    #[serde(default)]
    pub practised_craft: Option<Craft>,
    #[serde(default)]
    pub style: StreetStyle,
}

fn default_civic_order() -> CivicOrder {
    CivicOrder::CouncilOfElders
}
fn default_order_posture() -> OrderPosture {
    atlas_catalogue::Closed::item(CivicOrder::CouncilOfElders).posture
}

struct SettlementContext {
    wealth: f64,
    culture: Option<Id>,
    faith: Option<Id>,
    civic_order: CivicOrder,
    posture: OrderPosture,
    practised_craft: Option<Craft>,
}

struct NeighborhoodDraft<'a> {
    id: Id,
    district: Option<Id>,
    tract: Option<Id>,
    shape: &'a Geometry,
    demand: Demand,
    census: Option<u64>,
    farm: Option<LandUse>,
    role: Option<EconomicRole>,
    social: Option<SocialCharacter>,
    traits: Vec<DistrictTrait>,
}

impl StreetInputs<'_> {
    fn neighborhoods(&self, seed: u64) -> Result<Vec<Neighborhood>, String> {
        let u = self.urban;
        let k = u.kernel;
        let mut result = Vec::new();
        for s in &u.settlements.centers {
            let ctx = self.settlement_context(s, seed)?;
            if let Some(layout) = self.layout {
                self.add_district_areas(s, layout, &ctx, &mut result)?;
            } else {
                self.add_standalone_areas(s, &ctx, seed, &mut result)?;
            }
        }
        let _ = k;
        Ok(result)
    }

    fn settlement_context(&self, s: &Settlement, seed: u64) -> Result<SettlementContext, String> {
        let u = self.urban;
        let market = u.economy.livelihoods.iter().find(|m| m.settlement == s.id);
        let wealth = market.map_or(s.development, |m| m.prosperity);
        let affiliation = |kind| {
            let members = match kind {
                Affiliation::Faith => &s.community.faiths,
                _ => &s.community.peoples,
            };
            members
                .iter()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|x| x.0)
        };
        let charter = if let Some(ch) = self.program.and_then(|p| p.charter(s.id)) {
            ch.clone()
        } else {
            let r = (u.kernel.area(&s.envelope)?.max(1.) / std::f64::consts::PI).sqrt();
            urban::character::charter(u, s, r, &ProgramControls::default(), seed)?
        };
        Ok(SettlementContext {
            wealth,
            culture: affiliation(Affiliation::Culture),
            faith: affiliation(Affiliation::Faith),
            civic_order: charter.civic_order,
            posture: charter.posture,
            practised_craft: charter.practised_craft.map(|c| c.craft),
        })
    }

    fn push_area(
        &self,
        s: &Settlement,
        ctx: &SettlementContext,
        draft: NeighborhoodDraft<'_>,
        out: &mut Vec<Neighborhood>,
    ) -> Result<(), String> {
        let k = self.urban.kernel;
        let Some(g) = k
            .overlay(draft.shape, self.urban.selection, Overlay::Intersection)?
            .and_then(polygon)
        else {
            return Ok(());
        };
        let kept_area = k.area(&g)?;
        if kept_area < 1. {
            return Ok(());
        }
        let full_area = k.area(draft.shape)?.max(kept_area);
        let share = (kept_area / full_area).clamp(0., 1.);
        let census = draft.census.and_then(|pop| {
            if share >= 0.999 {
                Some(pop)
            } else if share >= 0.02 {
                Some(((pop as f64) * share).round() as u64)
            } else {
                None
            }
        });
        out.push(Neighborhood {
            id: draft.id,
            district: draft.district,
            settlement: s.id,
            tract: draft.tract,
            geometry: g,
            demand: draft.demand,
            census,
            wealth: ctx.wealth,
            culture: ctx.culture,
            faith: ctx.faith,
            farm: draft.farm,
            civic_order: ctx.civic_order,
            posture: ctx.posture,
            role: draft.role,
            social: draft.social,
            traits: draft.traits,
            practised_craft: ctx.practised_craft,
            style: StreetStyle::default(),
        });
        Ok(())
    }

    fn add_district_areas(
        &self,
        s: &Settlement,
        layout: &CityLayout,
        ctx: &SettlementContext,
        out: &mut Vec<Neighborhood>,
    ) -> Result<(), String> {
        for d in layout.districts.iter().filter(|d| d.settlement == s.id) {
            let prog = self
                .program
                .and_then(|p| p.districts.iter().find(|pd| pd.id == d.id));
            let role = prog.map(|p| p.role);
            let social = prog.map(|p| p.social);
            let traits: Vec<DistrictTrait> = prog
                .map(|p| p.traits.iter().map(|t| t.kind).collect())
                .unwrap_or_default();
            let mut tracts = layout
                .tracts
                .iter()
                .filter(|t| t.district == d.id)
                .peekable();
            if tracts.peek().is_none() {
                self.push_area(
                    s,
                    ctx,
                    NeighborhoodDraft {
                        id: d.id,
                        district: Some(d.id),
                        tract: None,
                        shape: &d.geometry,
                        demand: d.demand,
                        census: d.population,
                        farm: None,
                        role,
                        social,
                        traits: traits.clone(),
                    },
                    out,
                )?;
            }
            for t in tracts {
                self.push_area(
                    s,
                    ctx,
                    NeighborhoodDraft {
                        id: t.id,
                        district: Some(d.id),
                        tract: Some(t.id),
                        shape: &t.geometry,
                        demand: t.demand,
                        census: t.population,
                        farm: None,
                        role,
                        social,
                        traits: traits.clone(),
                    },
                    out,
                )?;
            }
        }
        Ok(())
    }

    fn add_standalone_areas(
        &self,
        s: &Settlement,
        ctx: &SettlementContext,
        seed: u64,
        out: &mut Vec<Neighborhood>,
    ) -> Result<(), String> {
        let u = self.urban;
        let k = u.kernel;
        let market = u.economy.livelihoods.iter().find(|m| m.settlement == s.id);
        let industry =
            market.is_some_and(|m| matches!(m.trade, Trade::Craft | Trade::Ore | Trade::Timber));
        let commerce = market.is_some_and(|m| matches!(m.trade, Trade::Transport | Trade::Service));
        let core = standalone_core_body(u, s, seed)?;
        let g_center = (u.ground)(s.center)?;
        let arid_boost = 0.14 * (g_center.aridity - 0.5).max(0.);
        let pop_density = s.census.map_or(0.24, |pop| {
            (((pop.max(12) as f64).ln() - 2.5) / 5.4).clamp(0.10, 0.70)
        });
        let density = (0.64 * pop_density + 0.36 * s.development.clamp(0.08, 0.9) + arid_boost)
            .clamp(0.10, 0.74);
        let openness =
            (1. - ctx.posture.fortification * 0.5) * (0.55 + 0.45 * ctx.posture.use_mixing);
        let d = Demand {
            housing: 0.82,
            work: if industry { 0.88 } else { 0.36 },
            trade: if commerce { 0.88 } else { 0.24 },
            civic: (0.14 + 0.14 * ctx.posture.citadel_focus).clamp(0.10, 0.38),
            green: (0.48 - 0.22 * g_center.aridity).clamp(0.15, 0.62),
            access: 0.45,
            density,
            permeability: (0.46 + 0.24 * openness).clamp(0.35, 0.78),
        };
        self.push_area(
            s,
            ctx,
            NeighborhoodDraft {
                id: s.id,
                district: None,
                tract: None,
                shape: &core,
                demand: d,
                census: s.census,
                farm: None,
                role: None,
                social: None,
                traits: vec![],
            },
            out,
        )?;
        for f in self
            .working_land
            .tracts
            .iter()
            .filter(|f| f.settlement == s.id)
        {
            if let Some(shape) = k
                .overlay(&f.geometry, &core, Overlay::Difference)?
                .and_then(polygon)
            {
                self.push_area(
                    s,
                    ctx,
                    NeighborhoodDraft {
                        id: f.id,
                        district: None,
                        tract: Some(f.id),
                        shape: &shape,
                        demand: Demand {
                            density: 0.12,
                            green: 0.85,
                            work: 0.72,
                            ..d
                        },
                        census: None,
                        farm: Some(f.use_kind),
                        role: None,
                        social: None,
                        traits: vec![],
                    },
                    out,
                )?;
            }
        }
        Ok(())
    }
}

/// Shape an organic standalone hamlet/village/small-town core footprint using `forming::form`
/// when `s.envelope` is a large regional blob, avoiding circular town outlines while respecting
/// coasts, wetlands, steep slopes, and incoming approaches.
fn standalone_core_body(
    u: &UrbanInputs<'_>,
    s: &Settlement,
    seed: u64,
) -> Result<Geometry, String> {
    let k = u.kernel;
    let Some(clipped) = k
        .overlay(&s.envelope, u.selection, Overlay::Intersection)?
        .and_then(polygon)
    else {
        return Ok(s.envelope.clone());
    };
    let env_area = k.area(&clipped)?;
    let sel_area = k.area(u.selection)?.max(env_area);
    let pop = s.census.unwrap_or(180).max(16) as f64;
    let raw_r = ((pop * 520. / std::f64::consts::PI).sqrt())
        .clamp(STANDALONE_MIN_RADIUS_M, STANDALONE_MAX_RADIUS_M);
    // Keep a generous organic settlement envelope so continuous intensity decay can feather
    // diffuse lanes and country tracks outward without hitting a hard oval cutoff.
    let target_area = (std::f64::consts::PI * raw_r * raw_r).min((sel_area * 0.60).max(28_000.));
    let target_r = (target_area / std::f64::consts::PI).sqrt().max(65.);
    // Small constructed envelopes (e.g., unit tests or tight authored footprints) stay intact.
    if env_area < 45_000. || (env_area <= target_area * 1.15 && env_area < 85_000.) {
        return Ok(clipped);
    }
    let road_corridors: Vec<Geometry> = u
        .ways
        .segments
        .iter()
        .filter(|w| w.mode.overland())
        .filter_map(|w| k.buffer(&w.geometry, 42.).ok().flatten())
        .collect();
    let road_union = union(k, road_corridors)?;
    let road_mask = road_union.as_ref().map(|g| k.prepare_area(g)).transpose()?;
    let center = if k.relation(&clipped, &pt(s.center), Predicate::Covers)? {
        s.center
    } else {
        xy(k.interior_position(&clipped)?)
    };
    let mesh_m = (target_r / 14.).clamp(14., 42.);
    let sample = |p: Point| -> Result<(f64, f64, bool), String> {
        let h = (u.height)(p)?;
        let g = (u.ground)(p)?;
        let on_road = road_mask
            .as_ref()
            .is_some_and(|m| m.covers(&pt(p)).unwrap_or(false));
        let drag = 1. + 3.2 * g.wetness + 2.5 * g.hazard + 0.45 * g.woodland;
        Ok((h, drag, on_road))
    };
    let favour = |&(h, drag, on_road): &(f64, f64, bool)| -> f64 {
        if h <= 0. {
            return 0.;
        }
        let boost = if on_road { 1.65 } else { 1.0 };
        (boost / drag).clamp(0.05, 1.8)
    };
    let toll = |&(ha, _, _): &(f64, f64, bool), &(hb, _, _): &(f64, f64, bool)| -> f64 {
        if ha <= 0. || hb <= 0. {
            return f64::INFINITY;
        }
        let grade = (hb - ha).abs() / mesh_m.max(1.);
        if grade > 0.55 {
            f64::INFINITY
        } else {
            mesh_m * 10. * grade * grade
        }
    };
    let style = Style {
        purpose: "standalone settlement core",
        seed: seed ^ u64::from_le_bytes(s.id.to_bytes()[..8].try_into().unwrap_or([0; 8])),
        mesh_m,
        detail: None,
        sample: &sample,
        favour: &favour,
        toll: &toll,
        drag: None,
        seeds: vec![Seed {
            at: center,
            cause: Some(s.id),
            km2: target_area * 1e-6,
            reach_m: target_r * 3.0,
        }],
        scattered: None,
        extent: FormExtent::Budget,
        pace: Swell {
            strength: 0.52,
            scale_m: (target_r * 0.55).max(40.),
        },
        warp: Swell {
            strength: (target_r * 0.11).clamp(6., 38.),
            scale_m: (target_r * 0.45).max(36.),
        },
    };
    let places = forming::form(
        k,
        &FormGround {
            area: &clipped,
            parts: &[],
        },
        &style,
    )?;
    if let Some(first) = places.into_iter().next() {
        if let Some(body) = k
            .overlay(&first.geometry, &clipped, Overlay::Intersection)?
            .and_then(polygon)
        {
            if k.area(&body)? > 1_000. {
                return Ok(body);
            }
        }
    }
    Ok(clipped)
}

fn pt(p: Point) -> Geometry {
    Geometry::Point {
        coordinates: Position::XY(p),
    }
}
fn line(a: Point, b: Point) -> Geometry {
    Geometry::LineString {
        coordinates: vec![Position::XY(a), Position::XY(b)],
    }
}
fn polyline_geom(pts: &[Point]) -> Geometry {
    Geometry::LineString {
        coordinates: pts.iter().copied().map(Position::XY).collect(),
    }
}
fn polyline_length(pts: &[Point]) -> f64 {
    pts.windows(2).map(|w| distance(w[0], w[1])).sum()
}
fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn between(a: Point, b: Point, t: f64) -> Point {
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
}
fn passage(a: Point, b: Point) -> Geometry {
    if distance(a, b) < 0.01 {
        pt(b)
    } else {
        line(a, b)
    }
}
fn child(parent: Id, key: &str) -> Id {
    Id::v5(parent, key.as_bytes())
}
fn feature(
    id: Id,
    layer: &'static str,
    kind: &str,
    geometry: Geometry,
    attributes: Value,
) -> ProcessFeature {
    ProcessFeature {
        id,
        layer,
        kind: kind.into(),
        geometry,
        attributes,
        subject: Default::default(),
    }
}
fn shares(v: &[f64]) -> Result<(), String> {
    if v.iter().all(|x| (0.0..=1.).contains(x)) {
        Ok(())
    } else {
        Err("Street proportions must be between zero and one".into())
    }
}
fn positive(v: &[f64]) -> Result<(), String> {
    if v.iter().all(|x| x.is_finite() && *x > 0.) {
        Ok(())
    } else {
        Err("Street dimensions must be finite and positive".into())
    }
}
fn cut(
    k: &dyn SpatialKernel,
    g: Geometry,
    obstacle: &Geometry,
) -> Result<Option<Geometry>, String> {
    k.overlay(&g, obstacle, Overlay::Difference)
        .map(|v| v.and_then(polygon))
}
fn parts(g: Geometry) -> Vec<Geometry> {
    match g {
        Geometry::MultiPolygon { coordinates } => coordinates
            .into_iter()
            .map(|coordinates| Geometry::Polygon { coordinates })
            .collect(),
        Geometry::Polygon { .. } => vec![g],
        _ => vec![],
    }
}
fn traces(g: &Geometry, out: &mut Vec<Vec<Point>>) {
    match g {
        Geometry::LineString { coordinates } => {
            out.push(coordinates.iter().copied().map(xy).collect())
        }
        Geometry::MultiLineString { coordinates } => out.extend(
            coordinates
                .iter()
                .map(|v| v.iter().copied().map(xy).collect()),
        ),
        Geometry::GeometryCollection { geometries } => {
            geometries.iter().for_each(|g| traces(g, out))
        }
        _ => (),
    }
}
fn union(k: &dyn SpatialKernel, mut g: Vec<Geometry>) -> Result<Option<Geometry>, String> {
    match g.len() {
        0 => Ok(None),
        1 => Ok(g.pop()),
        _ => k.union_all(&g),
    }
}
fn water(input: &StreetInputs<'_>) -> Result<Vec<(Id, Geometry, f64)>, String> {
    let u = input.urban;
    let k = u.kernel;
    let mut out = Vec::new();
    for r in &u.water.reaches {
        if let Some(bank) = u
            .water
            .landforms
            .iter()
            .find(|f| f.cause == r.id && f.kind == "channel-surface")
        {
            if k.relation(&bank.geometry, u.selection, Predicate::Intersects)? {
                out.push((r.id, bank.geometry.clone(), r.width_m));
            }
            continue;
        }
        if k.relation(&r.geometry, u.selection, Predicate::Intersects)? {
            let surface = match &r.geometry {
                Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => {
                    Some(r.geometry.clone())
                }
                _ => k.buffer(&r.geometry, (r.width_m * 0.5).max(0.5))?,
            };
            if let Some(g) = surface {
                out.push((r.id, g, r.width_m));
            }
        }
    }
    for l in &u.water.lakes {
        if k.relation(&l.geometry, u.selection, Predicate::Intersects)? {
            out.push((l.id, l.geometry.clone(), f64::INFINITY));
        }
    }
    Ok(out)
}
#[cfg(test)]
mod tests;
