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
use atlas_catalogue::{
    Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Span, Weighed,
};
use atlas_chance::profile::lay;
use atlas_map::{
    spatial::{Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{f64::consts::PI, sync::Arc};

// ---------------------------------------------------------------------------
// 1. Catalogue of Offshore Island Forms (`ISLAND_FORMS`)
// ---------------------------------------------------------------------------

/// Morphological habit of an offshore shelf island, volcanic island, coral reef island, or
/// outer shelf islet.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum IslandForm {
    ContinentalIsle,
    SoundForelandIsle,
    PeninsulaKeyChain,
    VolcanicIsle,
    CoralAtollIsle,
    OuterIslet,
}

/// Catalogue properties of one [`IslandForm`] in [`ISLAND_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IslandFormFacts {
    #[serde(flatten)]
    pub entry: Entry<IslandForm>,
    pub stands_alone: bool,
    pub landmark: bool,
    pub oceanic_margin: bool,
    pub satellite_chain: Option<ChainForm>,
    pub elongation: f64,
    pub offshore_multiples: Span,
}

impl IslandForm {
    pub const ALL: [Self; 6] = [
        Self::ContinentalIsle,
        Self::SoundForelandIsle,
        Self::PeninsulaKeyChain,
        Self::VolcanicIsle,
        Self::CoralAtollIsle,
        Self::OuterIslet,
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

/// Physical coastal, thermal, and bathymetric readings weighed when drawing an [`IslandForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IslandSetting {
    /// Local coastal ruggedness in `[0, 1]` from shore forms and coastal noise.
    pub ruggedness: f64,
    /// Normalized offshore distance across the outer shelf in `[0, 1]`.
    pub offshore_share: f64,
    /// Volcanic hotspot or back-arc affinity in `[0, 1]`.
    pub volcanic_track: f64,
    /// Warm-water reef suitability in `[0, 1]` derived from sea-level air temperature.
    pub warmth: f64,
    /// Normalized island size share `area / (area + GREAT_ISLAND_KM2)` in `[0, 1]`.
    pub great: f64,
    /// Convexity of the adjacent mainland cape or peninsula tip in `[0, 1]`.
    #[serde(default)]
    pub cape_curvature: f64,
}

impl Inputs for IslandSetting {
    fn typical() -> Self {
        Self {
            ruggedness: 0.5,
            offshore_share: 0.55,
            volcanic_track: 0.15,
            warmth: 0.4,
            great: 0.45,
            cape_curvature: 0.25,
        }
    }
}

impl Weighed<IslandSetting> for IslandFormFacts {
    fn weight(&self, at: &IslandSetting) -> f64 {
        match self.entry.key {
            IslandForm::ContinentalIsle => {
                at.great
                    * (0.35 + 0.65 * at.offshore_share)
                    * (0.45 + 0.95 * at.ruggedness)
                    * (1. - 0.55 * at.volcanic_track)
            }
            IslandForm::SoundForelandIsle => {
                let near_sound = (1. - at.offshore_share * 1.15).clamp(0., 1.);
                at.great
                    * near_sound
                    * (0.55 + 0.65 * (1. - at.cape_curvature))
                    * (1. - 0.50 * at.volcanic_track)
            }
            IslandForm::PeninsulaKeyChain => {
                let cape = ((at.cape_curvature - 0.18) / 0.82).clamp(0., 1.);
                cape * (0.40 + 0.85 * at.great) * (0.45 + 0.85 * at.warmth + 0.35 * at.ruggedness)
            }
            IslandForm::VolcanicIsle => {
                (0.12 * at.offshore_share + 0.88 * at.volcanic_track) * (0.35 + 1.15 * at.great)
            }
            IslandForm::CoralAtollIsle => {
                let reef_warmth = ((at.warmth - 0.55) / 0.45).clamp(0., 1.);
                reef_warmth
                    * (0.35 + 0.65 * at.offshore_share)
                    * (0.30 + 0.85 * at.great)
                    * (1.1 - 0.5 * at.ruggedness)
            }
            IslandForm::OuterIslet => {
                (1. - at.great) * (0.40 + 0.85 * at.ruggedness + 0.35 * at.offshore_share)
            }
        }
    }
}

pub static ISLAND_FORMS: Catalogue<IslandFormFacts> = Catalogue {
    id: "islandForms",
    name: "Island forms",
    about: "Offshore continental shelf islands, sound-enclosing foreland islands, peninsula-tip \
        key chains, volcanic islands, warm-water coral islands, and outer shelf islets.",
    items: &[
        IslandFormFacts {
            entry: Entry::new(IslandForm::ContinentalIsle, "Continental shelf island").about(
                "A detached crustal block or drowned ridge summit standing out on the \
                 continental shelf beyond the mainland surf and skerry belt.",
            ),
            stands_alone: true,
            landmark: true,
            oceanic_margin: false,
            satellite_chain: Some(ChainForm::DrownedArchipelago),
            elongation: 1.72,
            offshore_multiples: Span::new(2.4, 5.0),
        },
        IslandFormFacts {
            entry: Entry::new(
                IslandForm::SoundForelandIsle,
                "Sound-enclosing foreland island",
            )
            .about(
                "An elongated shore-parallel moraine or cordilleran island hugging close off a \
                 mainland bight to enclose a broad inland sound, with forked tail spits or \
                 inner gulf islets and outer barrier bars.",
            ),
            stands_alone: true,
            landmark: true,
            oceanic_margin: false,
            satellite_chain: Some(ChainForm::BarrierChain),
            elongation: 4.85,
            offshore_multiples: Span::new(0.28, 0.82),
        },
        IslandFormFacts {
            entry: Entry::new(IslandForm::PeninsulaKeyChain, "Peninsula-tip key chain").about(
                "A sweeping bowed arc of stepping-stone coral keys, moraine shoal islands, or \
                 plunging ridge peaks trailing seaward off a mainland cape or peninsula tip.",
            ),
            stands_alone: true,
            landmark: true,
            oceanic_margin: false,
            satellite_chain: Some(ChainForm::BarrierChain),
            elongation: 3.60,
            offshore_multiples: Span::new(0.45, 1.45),
        },
        IslandFormFacts {
            entry: Entry::new(IslandForm::VolcanicIsle, "Volcanic island").about(
                "A steep oceanic or back-arc volcanic island emerging from deep water, \
                 flanked by satellite vents along its trend.",
            ),
            stands_alone: true,
            landmark: true,
            oceanic_margin: true,
            satellite_chain: Some(ChainForm::VolcanicArc),
            elongation: 1.25,
            offshore_multiples: Span::new(3.0, 6.0),
        },
        IslandFormFacts {
            entry: Entry::new(IslandForm::CoralAtollIsle, "Coral reef island").about(
                "A low carbonate island or reef-rimmed cay in warm seas, surrounded by a \
                 ring of reef motus and passes.",
            ),
            stands_alone: true,
            landmark: true,
            oceanic_margin: true,
            satellite_chain: Some(ChainForm::AtollRing),
            elongation: 1.85,
            offshore_multiples: Span::new(2.8, 5.8),
        },
        IslandFormFacts {
            entry: Entry::new(IslandForm::OuterIslet, "Outer shelf islet").about(
                "A solitary offshore rocky islet, outer bank cay, or satellite island \
                 flanking a larger offshore island group.",
            ),
            stands_alone: true,
            landmark: false,
            oceanic_margin: false,
            satellite_chain: None,
            elongation: 1.52,
            offshore_multiples: Span::new(2.4, 5.0),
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

fn closed_oval(center: Point, (rx, ry): (f64, f64), bearing: f64, step: f64) -> Geometry {
    let pts = oval(center, (rx, ry), bearing, step);
    let mut ring: Vec<Position> = pts.into_iter().map(Position::XY).collect();
    if let Some(&first) = ring.first() {
        ring.push(first);
    }
    Geometry::Polygon {
        coordinates: vec![ring],
    }
}

/// Organic Long-Island / Euboea sound-enclosing foreland polygon: gently bowed elongated
/// spine that optionally splits at its eastern/distal end into twin North & South Forks
/// enclosing an inner Peconic-style bay.
fn sound_foreland_polygon(
    center: Point,
    (rx, ry): (f64, f64),
    bearing: f64,
    step: f64,
    forked: bool,
    roll: Chance,
) -> Geometry {
    let (sin_b, cos_b) = bearing.sin_cos();
    let bend_amp = ry
        * roll.between([0., 0.], [0.14, 0.34])
        * if roll.happens([0., 1.], 0.5) { 1. } else { -1. };
    let fork_dir = if roll.happens([1., 0.], 0.5) { 1. } else { -1. };
    let n_half = ((2.2 * rx / step.max(8.)).ceil() as usize).clamp(18, 96);
    let to_world = |u: f64, v: f64| -> Position {
        let bow = bend_amp * (1. - u * u);
        let x = u * rx;
        let y = v * ry + bow;
        Position::xy(
            center[0] + x * cos_b - y * sin_b,
            center[1] + x * sin_b + y * cos_b,
        )
    };
    let mut ring = Vec::with_capacity(n_half * 4 + 8);
    // Upper (sound-facing) shore from -1.0 to +1.0
    for i in 0..=n_half {
        let u = -1.0 + 2.0 * (i as f64 / n_half as f64);
        let env = (1. - u * u).max(0.).sqrt();
        let taper = 1.0 - 0.18 * (u * fork_dir).max(0.);
        ring.push(to_world(u, env * taper));
    }
    if forked {
        // Indent an inner Peconic-style bay between North Fork and South Fork on the distal end!
        let n_bay = (n_half / 3).max(8);
        let bay_depth = roll.between([2., 0.], [0.34, 0.54]);
        for j in 1..n_bay {
            let s = j as f64 / n_bay as f64;
            let ang = PI * s; // 0 (North Fork tip) -> pi/2 (bay head) -> pi (South Fork tip)
            let u_fork = 1.0 - bay_depth * ang.sin();
            let v_fork = 0.42 * ang.cos();
            ring.push(to_world(u_fork * fork_dir, v_fork * fork_dir));
        }
    }
    // Lower (ocean-facing) shore back from +1.0 to -1.0
    for i in (0..=n_half).rev() {
        let u = -1.0 + 2.0 * (i as f64 / n_half as f64);
        let env = (1. - u * u).max(0.).sqrt();
        let taper = 1.0 - 0.14 * (u * fork_dir).max(0.);
        ring.push(to_world(u, -env * taper));
    }
    if let Some(&first) = ring.first() {
        ring.push(first);
    }
    Geometry::Polygon {
        coordinates: vec![ring],
    }
}

/// Multi-generator peninsula-tip stepping-stone key chain (`Florida Keys` ribbon & cross-bar
/// coral keys in warm seas, `Cape-Shoal` cuspate moraine islands in cool seas, or craggy
/// fault-strait peak islands off rugged mountainous capes).
fn peninsula_key_chain_geometry(
    kernel: &dyn SpatialKernel,
    center: Point,
    (rx, ry): (f64, f64),
    bearing: f64,
    step: f64,
    (warmth, ruggedness): (f64, f64),
    roll: Chance,
) -> Result<Option<Geometry>, String> {
    let (sin_b, cos_b) = bearing.sin_cos();
    let bow_sign = if roll.happens([0., 0.], 0.5) { 1. } else { -1. };
    let bow_amp = rx * roll.between([0., 1.], [0.22, 0.42]) * bow_sign;
    let mut parts = Vec::new();

    if warmth > 0.52 && ruggedness < 0.62 {
        // Warm-water Florida Keys habit: long shore-parallel Upper Key ribbons + tidal-pass
        // Middle Keys + NW-SE cross-arc oolite Lower Keys!
        let n_keys = 6 + roll.one_of([1., 0.], 5);
        for k in 0..n_keys {
            let kr = roll.nth(20 + k as i32);
            let s = (k as f64 + 0.45) / n_keys as f64;
            let u = -0.92 + 1.84 * s;
            let v_arc = bow_amp * (1. - u * u) / ry.max(1.);
            let tangent_ang = bearing + (-2. * bow_amp * u / rx.max(1.)).atan();
            let cross_bar = s > 0.62;
            let key_ang = if cross_bar {
                tangent_ang + 0.5 * PI + kr.signed([0., 0.]) * 0.16
            } else {
                tangent_ang + kr.signed([0., 0.]) * 0.08
            };
            let c_pt = [
                center[0] + (u * rx) * cos_b - (v_arc * ry) * sin_b,
                center[1] + (u * rx) * sin_b + (v_arc * ry) * cos_b,
            ];
            let k_rx = if cross_bar {
                (ry * kr.between([1., 0.], [0.42, 0.72])).max(step * 2.)
            } else {
                ((rx / n_keys as f64) * kr.between([1., 1.], [0.72, 1.12])).max(step * 2.4)
            };
            let k_ry = (ry * kr.between([2., 0.], [0.16, 0.28])).max(step * 1.4);
            parts.push(closed_oval(c_pt, (k_rx, k_ry), key_ang, step));
        }
    } else if ruggedness < 0.52 {
        // Glaciated / outwash Cape-Shoal habit (Martha's Vineyard, Nantucket & Elizabeth Isles)
        let n_shoal = 3 + roll.one_of([3., 0.], 3);
        for k in 0..n_shoal {
            let kr = roll.nth(40 + k as i32);
            let s = (k as f64 + 0.4) / n_shoal as f64;
            let u = -0.85 + 1.70 * s;
            let v_off = (bow_amp / ry.max(1.)) * (1. - u * u) + kr.signed([0., 0.]) * 0.35;
            let c_pt = [
                center[0] + (u * rx) * cos_b - (v_off * ry) * sin_b,
                center[1] + (u * rx) * sin_b + (v_off * ry) * cos_b,
            ];
            let scale_k = if k + 2 >= n_shoal { 1.15 } else { 0.55 };
            let k_rx = (ry * scale_k * kr.between([1., 0.], [0.75, 1.35])).max(step * 2.2);
            let k_ry = (ry * scale_k * kr.between([1., 1.], [0.45, 0.82])).max(step * 1.6);
            parts.push(closed_oval(
                c_pt,
                (k_rx, k_ry),
                bearing + kr.signed([2., 0.]) * 0.45,
                step,
            ));
        }
    } else {
        // Rugged Tectonic Cape & Fault-Strait Peak Chain (Peloponnese-Kythera / Aleutian cape tail)
        let n_peaks = 4 + roll.one_of([5., 0.], 4);
        for k in 0..n_peaks {
            let kr = roll.nth(60 + k as i32);
            let s = (k as f64 + 0.4) / n_peaks as f64;
            let u = -0.88 + 1.76 * s;
            let v_arc = (bow_amp / ry.max(1.)) * (1. - u * u);
            let c_pt = [
                center[0] + (u * rx) * cos_b - (v_arc * ry) * sin_b,
                center[1] + (u * rx) * sin_b + (v_arc * ry) * cos_b,
            ];
            let taper = 1.12 - 0.52 * s;
            let k_rx =
                ((rx / n_peaks as f64) * taper * kr.between([1., 0.], [0.62, 1.05])).max(step * 2.);
            let k_ry = (ry * 0.48 * taper * kr.between([1., 1.], [0.65, 1.10])).max(step * 1.6);
            parts.push(closed_oval(
                c_pt,
                (k_rx, k_ry),
                bearing + kr.signed([2., 0.]) * 0.25,
                step,
            ));
        }
    }
    kernel.union_all(&parts)
}

/// Channel-breached lagoon-ring coral atoll (`3..7` curved motu reef cays enclosing a lagoon).
fn atoll_ring_geometry(
    kernel: &dyn SpatialKernel,
    center: Point,
    (rx, ry): (f64, f64),
    bearing: f64,
    step: f64,
    roll: Chance,
) -> Result<Option<Geometry>, String> {
    let (sin_b, cos_b) = bearing.sin_cos();
    let n_motu = 4 + roll.one_of([0., 0.], 4);
    let base_a = roll.angle([0., 1.]);
    let mut parts = Vec::with_capacity(n_motu);
    for k in 0..n_motu {
        let mr = roll.nth(80 + k as i32);
        let a_mid = base_a + 2. * PI * (k as f64 / n_motu as f64) + mr.signed([0., 0.]) * 0.16;
        let span_a = (2. * PI / n_motu as f64) * mr.between([1., 0.], [0.44, 0.74]);
        let rim_w = mr.between([1., 1.], [0.16, 0.26]);
        let n_seg = 10usize;
        let mut ring = Vec::with_capacity(n_seg * 2 + 3);
        let to_world = |r_mult: f64, ang: f64| -> Position {
            let lx = rx * r_mult * ang.cos();
            let ly = ry * r_mult * ang.sin();
            Position::xy(
                center[0] + lx * cos_b - ly * sin_b,
                center[1] + lx * sin_b + ly * cos_b,
            )
        };
        for i in 0..=n_seg {
            let f = i as f64 / n_seg as f64;
            let ang = a_mid - 0.5 * span_a + f * span_a;
            let pinch = 1.0 - 0.35 * (2. * f - 1.).powi(4);
            ring.push(to_world(1.0 + 0.5 * rim_w * pinch, ang));
        }
        for i in (0..=n_seg).rev() {
            let f = i as f64 / n_seg as f64;
            let ang = a_mid - 0.5 * span_a + f * span_a;
            let pinch = 1.0 - 0.35 * (2. * f - 1.).powi(4);
            ring.push(to_world((1.0 - 0.5 * rim_w * pinch).max(0.55), ang));
        }
        if let Some(&first) = ring.first() {
            ring.push(first);
        }
        parts.push(Geometry::Polygon {
            coordinates: vec![ring],
        });
    }
    let _ = step;
    kernel.union_all(&parts)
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
            let shelf_width_m = (mass_span * 0.05)
                .min(ctx.scale.span_m * 0.14)
                .max(ctx.scale.detail_m * 8.);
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
                .resample_trace(
                    &clipped,
                    (shelf_width_m * 0.22).max(ctx.scale.resolve_m),
                    None,
                )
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
            let spacing_m = (SHELF_SPACING_SHARE * shore.length_m)
                .max(self.scale.resolve_m * 1.4)
                .min(self.scale.span_m * 0.22);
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
        let base_geom = match d.form {
            IslandForm::SoundForelandIsle => {
                let forked = rugged < 0.58 && roll.happens([0., 0.], 0.72);
                sound_foreland_polygon(
                    center,
                    (d.rx_m, d.ry_m),
                    eff_bearing,
                    step,
                    forked,
                    roll.nth(1),
                )
            }
            IslandForm::PeninsulaKeyChain => match peninsula_key_chain_geometry(
                self.kernel,
                center,
                (d.rx_m, d.ry_m),
                eff_bearing,
                step,
                (warmth, rugged),
                roll.nth(2),
            )? {
                Some(g) => g,
                None => closed_oval(center, (d.rx_m, d.ry_m), eff_bearing, step),
            },
            IslandForm::CoralAtollIsle if d.ry_m > self.scale.detail_m * 4.2 => {
                match atoll_ring_geometry(
                    self.kernel,
                    center,
                    (d.rx_m, d.ry_m),
                    eff_bearing,
                    step,
                    roll.nth(3),
                )? {
                    Some(g) => g,
                    None => closed_oval(center, (d.rx_m, d.ry_m), eff_bearing, step),
                }
            }
            _ => closed_oval(center, (d.rx_m, d.ry_m), eff_bearing, step),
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
        let head_m = (0.42 * ry).max(self.scale.detail_m * 1.2);
        let least_m = (0.14 * ry).max(self.scale.detail_m * 0.9);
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
