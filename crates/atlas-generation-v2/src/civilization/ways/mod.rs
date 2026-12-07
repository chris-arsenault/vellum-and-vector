//! Regional travel and trade routes realized off `Country::survey` and `Network::build`.
//!
//! - **Demand-driven, absolute classes:** sparse multimodal demand accumulates `Trade`
//!   (`Economy`), `Rule` (`Realms` capitals to seats and frontier keeps), `Pilgrimage`
//!   (same-faith towns to sanctuaries), `Market` (`satellite_of` feeders), and authored
//!   `required` pairs, classifying overland routes by absolute `density`-scaled load bands
//!   rather than map-relative quantiles.
//! - **Non-straight overland geometry:** continuous-terrain local-corridor A\* over
//!   [`Terrain::evaluator`] with world-fixed [`crate::chance::Noise`] in the cost field,
//!   polity-driven [`WayStyle`] (from winding herd-following tracks to engineered temple
//!   and imperial straight causeways), trunk-first sharing, [`Wildlife`] lair/danger and
//!   `protected` avoidance, and herd/spring/ruin/valley magnets.
//! - **Exact riverways & wind/current sea lanes:** `RiverRoute` traces published
//!   [`WaterNetwork::reaches`] polylines; `SeaLane` and `Ferry` (`<= 45 km`) run wrap-aware
//!   open-water A\* avoiding land, sea-ice, and storm tracks while steering with [`Wind`],
//!   [`Ocean`] currents, coastal cabotage, and world-fixed ocean-route noise.
//! - **Deduplicated Region refinement:** deterministic endpoint-keyed `Way.id` preserves
//!   parent World routes across the Region boundary, refines overland courses onto Region
//!   terrain, and adds local feeders without duplicating inherited ways.
use super::affiliation::{Form, Realms, Relation};
use super::chronicle::{CorridorKind, PlaceStatus, WorldChronicle};
use super::catalogues::Mode;
use super::livelihood::Economy;
use super::peoples::Cultures;
use super::settlements::{dist_m, Settlement, SettlementRole, Settlements};
use super::*;
use crate::{
    chance::{Chance, Noise},
    climate::{Ocean, Wind},
    continents::Continents,
    crafts::Magic,
    ecology::{NaturalRegions, Resources, Wildlife},
    elevation::Terrain,
    hydrology::{IceGeography, WaterNetwork},
};

mod demand;
mod overland;
#[cfg(test)]
mod tests;
mod water;

/// Maximum open-water route length (m) classified as a strait/bay `Passage::Ferry`
/// instead of an open-water `Passage::SeaLane`.
const FERRY_MAX_M: f64 = 45_000.;
/// World-fixed cost-field noise wavelength (m) for overland and marine route drift.
const OVERLAND_NOISE_SCALE_M: f64 = 120_000.;
const SEA_NOISE_SCALE_M: f64 = 240_000.;
/// Probability that a `TempleDomain` or high-authority `Kingdom` trunk road is laid as a
/// surveyed-straight imperial/sacred causeway.
const SURVEYED_CAUSEWAY_ODDS: f64 = 0.16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Passage {
    Highway,
    Road,
    Track,
    Trail,
    SeaLane,
    RiverRoute,
    Ferry,
    DoorPassage,
}

impl Passage {
    pub fn ground_width_m(self) -> Option<f64> {
        match self {
            Self::Highway => Some(8.),
            Self::Road => Some(5.),
            Self::Track => Some(3.),
            Self::Trail => Some(1.6),
            _ => None,
        }
    }

    /// Whether the way is walked or driven over the ground.
    pub fn overland(self) -> bool {
        self.ground_width_m().is_some()
    }

    pub(crate) fn kind(self) -> &'static str {
        match self {
            Self::Highway => "highway",
            Self::Road => "road",
            Self::Track => "track",
            Self::Trail => "trail",
            Self::SeaLane => "sea-lane",
            Self::RiverRoute => "river-route",
            Self::Ferry => "ferry",
            Self::DoorPassage => "door-passage",
        }
    }

    pub(super) fn mode_group(self) -> u8 {
        match self {
            Self::Highway | Self::Road | Self::Track | Self::Trail => 0,
            Self::RiverRoute => 1,
            Self::SeaLane | Self::Ferry => 2,
            Self::DoorPassage => 3,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Crossing {
    pub water: Id,
    pub point: Point,
    pub ferry: bool,
    #[serde(default)]
    pub bridge: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Way {
    pub id: Id,
    pub from: Id,
    pub to: Id,
    pub geometry: Geometry,
    pub mode: Passage,
    pub use_weight: f64,
    pub crossings: Vec<Crossing>,
    /// Concise causal tags recorded on this route (e.g. `surveyed-causeway`, `lair-detour`,
    /// `herd-track`, `spring-caravan`, `ruin-roadbed`, `wind-and-current`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub causes: Vec<String>,
}

/// Why people make a journey.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Purpose {
    Trade,
    Rule,
    Pilgrimage,
    Market,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Journey {
    pub from: Id,
    pub to: Id,
    #[serde(default = "trade")]
    pub purpose: Purpose,
    /// Metres of level road the journey costs.
    #[serde(default)]
    pub cost: f64,
}

fn trade() -> Purpose {
    Purpose::Trade
}

/// Where a road tops a col.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pass {
    pub id: Id,
    pub point: Point,
    pub height_m: f64,
    pub way: Id,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RegionalWays {
    pub segments: Vec<Way>,
    pub journeys: Vec<Journey>,
    #[serde(default)]
    pub passes: Vec<Pass>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WayControls {
    /// More of the network kept as roads rather than tracks and trails, toward one.
    pub density: f64,
    /// How much rule and pilgrimage travel weigh beside trade, toward one.
    pub travel: f64,
    /// How much trade weighs, toward one.
    pub trade: f64,
    pub required: Vec<(Id, Id)>,
    pub protected: Vec<Geometry>,
    pub pins: Vec<Way>,
}

impl Default for WayControls {
    fn default() -> Self {
        Self {
            density: 0.45,
            travel: 0.5,
            trade: 0.7,
            required: vec![],
            protected: vec![],
            pins: vec![],
        }
    }
}

/// Off-lattice upstream inputs for [`RegionalWays::generate`]. Zero `Country::survey` or
/// `Network::build` references.
pub struct WaysInputs<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub frame: Bounds,
    pub wrap: Option<f64>,
    pub outline: &'a Geometry,
    pub detail: Detail,
    pub mesh_m: f64,
    pub terrain: &'a Terrain,
    pub continents: &'a Continents,
    pub natural: &'a NaturalRegions,
    pub water: &'a WaterNetwork,
    pub ice: Option<&'a IceGeography>,
    pub wind: Option<&'a Wind>,
    pub ocean: Option<&'a Ocean>,
    pub wildlife: Option<&'a Wildlife>,
    pub resources: Option<&'a Resources>,
    pub magic: &'a Magic<'a>,
    pub cultures: &'a Cultures,
    pub chronicle: Option<&'a WorldChronicle>,
    pub settlements: &'a Settlements,
    pub economy: &'a Economy,
    pub realms: &'a Realms,
}

/// Engineering and organic-drift parameters controlling how an overland corridor is laid
/// over the continuous terrain cost surface.
#[derive(Clone, Copy, Debug)]
pub(super) struct WayStyle {
    /// Amplitude of world-fixed `atlas_chance::Noise` in the step cost (`0..1`).
    pub wander: f64,
    /// Tobler slope penalty coefficient (lower = willing to climb straight over ridges).
    pub slope_factor: f64,
    /// River-valley floor cost multiplier (`< 1` hugs valley floors).
    pub valley_bonus: f64,
    /// Wildlife herd-range / migration-route cost multiplier (`< 1` follows herds).
    pub herd_bonus: f64,
    /// True for rare surveyed-straight imperial/sacred highways.
    pub surveyed_straight: bool,
}

impl WayStyle {
    pub(super) fn for_corridor(
        passage: Passage,
        form: Option<Form>,
        key_id: Id,
        draw: Chance,
    ) -> Self {
        let monumental = matches!(form, Some(Form::TempleDomain | Form::Kingdom));
        let surveyed = passage == Passage::Highway
            && monumental
            && draw.about(&key_id.to_bytes()).unit([17., 3.]) < SURVEYED_CAUSEWAY_ODDS;
        if surveyed {
            return Self {
                wander: 0.04,
                slope_factor: 1.25,
                valley_bonus: 0.96,
                herd_bonus: 1.0,
                surveyed_straight: true,
            };
        }
        match (passage, form) {
            (Passage::Highway, Some(Form::TempleDomain)) => Self {
                wander: 0.12,
                slope_factor: 2.3,
                valley_bonus: 0.88,
                herd_bonus: 1.0,
                surveyed_straight: false,
            },
            (Passage::Highway, _) => Self {
                wander: 0.30,
                slope_factor: 3.1,
                valley_bonus: 0.78,
                herd_bonus: 0.96,
                surveyed_straight: false,
            },
            (Passage::Road, Some(Form::Khanate | Form::Chiefdom)) => Self {
                wander: 0.52,
                slope_factor: 3.9,
                valley_bonus: 0.76,
                herd_bonus: 0.74,
                surveyed_straight: false,
            },
            (Passage::Road, _) => Self {
                wander: 0.42,
                slope_factor: 3.8,
                valley_bonus: 0.75,
                herd_bonus: 0.90,
                surveyed_straight: false,
            },
            (Passage::Track | Passage::Trail, Some(Form::Khanate | Form::Chiefdom)) => Self {
                wander: 0.65,
                slope_factor: 4.5,
                valley_bonus: 0.78,
                herd_bonus: 0.70,
                surveyed_straight: false,
            },
            _ => Self {
                wander: 0.55,
                slope_factor: 4.3,
                valley_bonus: 0.78,
                herd_bonus: 0.78,
                surveyed_straight: false,
            },
        }
    }
}

/// Deterministic cross-scale route ID keyed by endpoints and mode group so Region
/// refinement deduplicates parent World ways cleanly instead of drawing them twice.
pub(super) type RealizedWay = Option<(Way, Vec<Pass>)>;
pub(super) type RefinedOverland = (Geometry, Vec<Crossing>, Vec<Pass>);

pub(super) fn stable_way_id(from: Id, to: Id, mode_group: u8) -> Id {
    let (a, b) = if from <= to { (from, to) } else { (to, from) };
    let mut bytes = [0u8; 33];
    bytes[..16].copy_from_slice(&a.to_bytes());
    bytes[16..32].copy_from_slice(&b.to_bytes());
    bytes[32] = mode_group;
    Id::v5(Id::from_name("atlas.regional-way"), &bytes)
}

pub(super) fn corridor_key(from: Id, to: Id, mode_group: u8) -> (Id, Id, u8) {
    if from <= to {
        (from, to, mode_group)
    } else {
        (to, from, mode_group)
    }
}

impl RegionalWays {
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out = Vec::new();
        for w in &self.segments {
            let mut attrs = json!({
                "from": w.from,
                "to": w.to,
                "use": (w.use_weight * 100.).round() / 100.,
                "crossings": w.crossings,
                "widthM": w.mode.ground_width_m(),
            });
            if !w.causes.is_empty() {
                if let Some(map) = attrs.as_object_mut() {
                    map.insert("causes".into(), json!(w.causes));
                }
            }
            out.push(feature(
                w.id,
                "roads",
                w.mode.kind(),
                w.geometry.clone(),
                attrs,
            ));
            for (i, crossing) in w.crossings.iter().enumerate() {
                let kind = if crossing.bridge {
                    "bridge"
                } else if crossing.ferry {
                    "ferry-crossing"
                } else {
                    "ford"
                };
                out.push(feature(
                    child(w.id, &format!("crossing {i}")),
                    "roads",
                    kind,
                    point(crossing.point),
                    json!({"water": crossing.water, "segment": w.id}),
                ));
            }
        }
        for p in &self.passes {
            out.push(feature(
                p.id,
                "roads",
                "pass",
                point(p.point),
                json!({"heightM": p.height_m.round(), "segment": p.way}),
            ));
        }
        out
    }

    pub fn generate(
        inputs: &WaysInputs<'_>,
        seed: u64,
        controls: &WayControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[controls.density, controls.travel, controls.trade])?;
        let draw = Chance::for_seed(seed, "regional ways");
        let overland_noise = Noise::new(draw.nth(1), OVERLAND_NOISE_SCALE_M, 4);
        let sea_noise = Noise::new(draw.nth(2), SEA_NOISE_SCALE_M, 3);
        let surface = overland::OverlandSurface::new(inputs, controls, &overland_noise)?;
        let water_env = water::WaterEnv::new(inputs, &sea_noise);
        let mut trunks = overland::TrunkGrid::new(inputs.mesh_m);
        let mut out = Self::default();
        let mut seen_ids: BTreeSet<Id> = BTreeSet::new();
        let mut seen_keys: BTreeSet<(Id, Id, u8)> = BTreeSet::new();

        // 1. Capture authored pins verbatim.
        for pin in &controls.pins {
            if !seen_ids.insert(pin.id) {
                continue;
            }
            if let Some(geom) = clip_line(inputs.kernel, inputs.outline, &pin.geometry)? {
                trunks.mark_geometry(&geom);
                seen_keys.insert(corridor_key(pin.from, pin.to, pin.mode.mode_group()));
                out.segments.push(Way {
                    geometry: geom,
                    ..pin.clone()
                });
            }
        }

        // 2. Inherit parent World ways entering a Region, refining overland polylines onto
        //    Region terrain while preserving parent IDs, classes, and boundary endpoints.
        if let Some(parent) = parent {
            inherit_parent_ways(
                inputs,
                &surface,
                &mut trunks,
                parent,
                draw,
                &mut seen_ids,
                &mut seen_keys,
                &mut out,
            )?;
        }

        // 3. Collect multimodal demand and realize fresh corridors in descending load order
        //    so heavier trunks lay first and feeders merge into them.
        let plan = demand::build_demand(inputs, controls)?;
        out.journeys = plan.journeys;

        for corr in plan.corridors {
            let key = corridor_key(corr.from, corr.to, corr.mode.mode_group());
            let id = stable_way_id(corr.from, corr.to, corr.mode.mode_group());
            if seen_ids.contains(&id) || seen_keys.contains(&key) {
                continue;
            }
            let realized = match corr.mode {
                m if m.overland() => {
                    let mid = [
                        0.5 * (corr.from_pt[0] + corr.to_pt[0]),
                        0.5 * (corr.from_pt[1] + corr.to_pt[1]),
                    ];
                    let form = inputs
                        .realms
                        .holder(mid)
                        .or_else(|| inputs.realms.holder(corr.from_pt))
                        .map(|p| p.form);
                    let style = WayStyle::for_corridor(m, form, id, draw);
                    overland::realize_overland(
                        inputs,
                        &surface,
                        &mut trunks,
                        id,
                        &corr,
                        style,
                    )?
                }
                Passage::RiverRoute => water::realize_river(inputs, id, &corr)?,
                Passage::SeaLane | Passage::Ferry => {
                    water::realize_sea(inputs, &water_env, id, &corr)?
                }
                Passage::DoorPassage => Some((
                    Way {
                        id,
                        from: corr.from,
                        to: corr.to,
                        geometry: line(&[corr.from_pt, corr.to_pt]),
                        mode: Passage::DoorPassage,
                        use_weight: corr.use_weight,
                        crossings: vec![],
                        causes: vec!["veil-door".into()],
                    },
                    vec![],
                )),
                _ => None,
            };
            let Some((mut w, way_passes)) = realized else {
                continue;
            };
            let Some(clipped) = clip_line(inputs.kernel, inputs.outline, &w.geometry)? else {
                continue;
            };
            w.geometry = clipped;
            seen_ids.insert(w.id);
            seen_keys.insert(key);
            out.passes.extend(way_passes);
            out.segments.push(w);
        }

        Ok(out)
    }
}

#[allow(clippy::too_many_arguments)]
fn inherit_parent_ways(
    inputs: &WaysInputs<'_>,
    surface: &overland::OverlandSurface<'_>,
    trunks: &mut overland::TrunkGrid,
    parent: &RegionalWays,
    draw: Chance,
    seen_ids: &mut BTreeSet<Id>,
    seen_keys: &mut BTreeSet<(Id, Id, u8)>,
    out: &mut RegionalWays,
) -> Result<(), String> {
    for pw in &parent.segments {
        if seen_ids.contains(&pw.id) {
            continue;
        }
        let Some(clipped) = clip_line(inputs.kernel, inputs.outline, &pw.geometry)? else {
            continue;
        };
        let (geom, crossings, passes) = if pw.mode.overland() {
            let form = inputs
                .realms
                .holder(midpoint_of(&clipped))
                .map(|p| p.form);
            let style = WayStyle::for_corridor(pw.mode, form, pw.id, draw);
            let (geom, crossings, passes) = overland::refine_inherited_overland(
                inputs,
                surface,
                trunks,
                pw,
                &clipped,
                style,
            )?;
            let Some(geom) = linear_only(geom) else {
                continue;
            };
            (geom, crossings, passes)
        } else {
            (clipped, vec![], vec![])
        };
        seen_ids.insert(pw.id);
        seen_keys.insert(corridor_key(pw.from, pw.to, pw.mode.mode_group()));
        out.passes.extend(passes);
        out.segments.push(Way {
            geometry: geom,
            crossings,
            ..pw.clone()
        });
    }
    Ok(())
}

pub(super) fn clip_line(
    kernel: &dyn SpatialKernel,
    outline: &Geometry,
    geom: &Geometry,
) -> Result<Option<Geometry>, String> {
    let Some(clean) = linear_only(geom.clone()) else {
        return Ok(None);
    };
    let Some(g) = kernel.overlay(&clean, outline, Overlay::Intersection)? else {
        return Ok(None);
    };
    let lines = linear_only(g);
    Ok(lines)
}

fn clean_line(coordinates: Vec<Position>) -> Option<Vec<Position>> {
    let mut out: Vec<Position> = Vec::with_capacity(coordinates.len());
    for pos in coordinates {
        let p = xy(pos);
        if out.last().is_none_or(|&prev| {
            let q = xy(prev);
            (p[0] - q[0]).hypot(p[1] - q[1]) > 0.05
        }) {
            out.push(pos);
        }
    }
    let len: f64 = out
        .windows(2)
        .map(|w| {
            let (a, b) = (xy(w[0]), xy(w[1]));
            (b[0] - a[0]).hypot(b[1] - a[1])
        })
        .sum();
    (out.len() >= 2 && len > 0.5).then_some(out)
}

fn linear_only(g: Geometry) -> Option<Geometry> {
    let mut parts = vec![];
    match g {
        Geometry::LineString { coordinates } => {
            if let Some(c) = clean_line(coordinates) {
                parts.push(c);
            }
        }
        Geometry::MultiLineString { coordinates } => {
            parts.extend(coordinates.into_iter().filter_map(clean_line));
        }
        Geometry::GeometryCollection { geometries } => {
            for item in geometries {
                match item {
                    Geometry::LineString { coordinates } => {
                        if let Some(c) = clean_line(coordinates) {
                            parts.push(c);
                        }
                    }
                    Geometry::MultiLineString { coordinates } => {
                        parts.extend(coordinates.into_iter().filter_map(clean_line));
                    }
                    _ => {}
                }
            }
        }
        _ => return None,
    }
    match parts.len() {
        0 => None,
        1 => Some(Geometry::LineString {
            coordinates: parts.pop().unwrap(),
        }),
        _ => Some(Geometry::MultiLineString { coordinates: parts }),
    }
}

fn midpoint_of(geom: &Geometry) -> Point {
    let pts: Vec<Point> = crate::spatial::trace_paths(geom)
        .into_iter()
        .flatten()
        .map(xy)
        .collect();
    if pts.is_empty() {
        [0., 0.]
    } else {
        pts[pts.len() / 2]
    }
}

/// Light corner-cutting pass keeping exact start and end coordinates anchored.
pub(super) fn chaikin(pts: &[Point], rounds: usize) -> Vec<Point> {
    let mut line_pts = pts.to_vec();
    for _ in 0..rounds {
        if line_pts.len() < 3 {
            break;
        }
        let mut next = Vec::with_capacity(line_pts.len() * 2);
        next.push(line_pts[0]);
        for w in line_pts.windows(2) {
            next.push([
                0.75 * w[0][0] + 0.25 * w[1][0],
                0.75 * w[0][1] + 0.25 * w[1][1],
            ]);
            next.push([
                0.25 * w[0][0] + 0.75 * w[1][0],
                0.25 * w[0][1] + 0.75 * w[1][1],
            ]);
        }
        next.push(line_pts[line_pts.len() - 1]);
        line_pts = next;
    }
    line_pts
}
