use crate::chance::{sampled_band, Chance, Walker};
use crate::{
    spatial::{edge_distance, intersects, Graph, LineIndex, Node, Point},
    structure::{Corridor, Crust, Province, Structure},
};
use atlas_catalogue::Closed;
use atlas_map::{Bounds, Geometry, Id, Position};
use serde::{Deserialize, Serialize};
use std::{f64::consts::PI, sync::Arc};
mod construction;
pub mod edifice_form;
#[cfg(test)]
mod sections_test {
    use super::*;
    #[test]
    fn two_different_crest_heights_join_continuously_across_their_shared_flank() {
        let id = Id::from_name("compound range");
        let mut graph = Graph::drawn(id, &[[0., 0.], [10_000., 0.]], 1.).unwrap();
        let second =
            Graph::drawn(Id::v5(id, b"spur"), &[[0., 2_000.], [10_000., 2_000.]], 1.).unwrap();
        let stations = std::collections::BTreeMap::from([
            (graph.edges[0].id, [1., 1.]),
            (second.edges[0].id, [0.38, 0.38]),
        ]);
        graph.nodes.extend(second.nodes);
        graph.edges.extend(second.edges);
        let form = Form {
            id,
            center: [5000., 0.],
            kind: Shape::Range,
            length: 5000.,
            width: 6000.,
            height: 2500.,
            bearing: 0.,
            asymmetry: 0.,
            pinned: false,
            ridges: graph,
            framework: Some(Framework::Crests { stations }),
        };
        let ridges = form.ridges.index();
        let a = form.sample_profile([5000., 999.], &ridges, 50.);
        let b = form.sample_profile([5000., 1001.], &ridges, 50.);
        assert!(
            a > 1000. && (a - b).abs() < 10.,
            "opposite sides of the join: {a} and {b} m"
        );
    }

    #[test]
    fn regional_landforms_branch_crested_spurs_with_stations_and_add_secondary_forms() {
        use crate::scale::{Quality, Scale, ScaleContext};
        let k = atlas_gis::geometry::NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 200_000., 200_000.);
        let id = Id::from_name("fold-belt");
        let graph = Graph::drawn(
            id,
            &[
                [40_000., 100_000.],
                [100_000., 100_000.],
                [160_000., 100_000.],
            ],
            1.,
        )
        .unwrap();
        let stations: std::collections::BTreeMap<_, _> =
            graph.edges.iter().map(|e| (e.id, [0.9, 0.85])).collect();
        let fold = Form {
            id,
            center: [100_000., 100_000.],
            kind: Shape::FoldBelt,
            length: 120_000.,
            width: 32_000.,
            height: 1_800.,
            bearing: 0.,
            asymmetry: 0.3,
            pinned: false,
            ridges: graph,
            framework: Some(Framework::Crests { stations }),
        };
        let parent_forms = Landforms {
            forms: vec![Arc::new(fold)],
            ..Default::default()
        };
        let structure = Structure {
            provinces: vec![Arc::new(Province {
                pinned: false,
                id: Id::from_name("open-prov"),
                parent: Id::NIL,
                geometry: atlas_map::regions::rectangle(Bounds(
                    10_000., 10_000., 190_000., 190_000.,
                )),
                center: [100_000., 100_000.],
                crust: Crust::Sedimentary,
                bearing: 0.2,
                length: 140_000.,
                corridors: Graph::default(),
            })],
            belts: vec![],
        };
        let scale = Scale {
            quality: Quality::Standard,
            level: 2,
            adaptive: None,
        };
        let ctx = ScaleContext::of(frame, scale, None, true, Some(2_000.));
        let controls = FormControls {
            density: 1.0,
            ..FormControls::default()
        };
        let world = crate::scale::WorldFrame {
            bounds: frame,
            geography: None,
        };
        let refined = parent_forms
            .region(&k, frame, None, None, 13, &structure, world, controls, ctx)
            .unwrap();
        let refined_fold = refined.forms.iter().find(|f| f.id == id).unwrap();
        assert!(
            refined_fold.ridges.edges.len() > 2,
            "expected regional spurs on FoldBelt, got {} edges",
            refined_fold.ridges.edges.len()
        );
        let Some(Framework::Crests { stations }) = &refined_fold.framework else {
            panic!("FoldBelt must retain Crests framework");
        };
        for edge in &refined_fold.ridges.edges {
            assert!(
                stations.contains_key(&edge.id),
                "every spur edge must carry an explicit crest station"
            );
        }
        assert!(
            refined.forms.len() > 1,
            "expected scale-proportioned secondary landforms on open provincial ground"
        );
        for extra in refined.forms.iter().filter(|f| f.id != id) {
            assert!(
                extra.height < controls.prominence * 0.4,
                "Province secondary form height {:.0} m must scale below World prominence",
                extra.height
            );
        }
    }
}
mod escarpments;
mod generative;
mod local;
mod orogens;
pub mod rim_form;
mod rims;
mod skeletons;
mod volcanics;
pub use construction::{volcanic_state, Framework, Rim};
pub use escarpments::{
    CaprockSetting, EscarpmentContext, EscarpmentDomain, EscarpmentForm, EscarpmentFormFacts,
    ESCARPMENT_FORMS,
};
pub use orogens::{
    OrogenContext, OrogenDomain, OrogenForm, OrogenFormFacts, OrogenSetting, OROGEN_FORMS,
};
pub use rims::Refinement;
use skeletons::dome;
pub use volcanics::{
    Edifice, EdificeFacts, VentSetting, VolcanicContext, VolcanicDomain, EDIFICES,
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Range,
    Hill,
    Plateau,
    Basin,
    Valley,
    Volcano,
    Caldera,
    Crater,
    Escarpment,
    Outcrop,
    Ledge,
    SpreadingRidge,
    Transform,
    Trench,
    RiftFloor,
    Seamount,
    FoldBelt,
    FaultBlocks,
    Cuesta,
    StructuralDome,
    Inselberg,
    Mesa,
    ShieldVolcano,
    CinderCone,
    LavaPlateau,
}
impl Shape {
    /// Rising to a summit publication marks.
    pub fn summited(self) -> bool {
        matches!(
            self,
            Self::Range | Self::FoldBelt | Self::FaultBlocks | Self::Volcano | Self::Outcrop
        )
    }
    /// Relief carried on a network of crests whose heights vary from station to station.
    pub fn crested(self) -> bool {
        matches!(
            self,
            Self::Range
                | Self::Hill
                | Self::Escarpment
                | Self::FoldBelt
                | Self::FaultBlocks
                | Self::Cuesta
        )
    }
    /// Crests with a steep face on one side and a long gentle back slope.
    fn tilted(self) -> bool {
        matches!(self, Self::Escarpment | Self::FaultBlocks | Self::Cuesta)
    }
    /// Built by eruption.
    pub fn volcanic(self) -> bool {
        matches!(
            self,
            Self::Volcano
                | Self::Caldera
                | Self::ShieldVolcano
                | Self::CinderCone
                | Self::LavaPlateau
        )
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Range => "range",
            Self::Hill => "hill",
            Self::Plateau => "plateau",
            Self::Basin => "basin",
            Self::Valley => "valley",
            Self::Volcano => "volcano",
            Self::Caldera => "caldera",
            Self::Crater => "crater",
            Self::Escarpment => "escarpment",
            Self::Outcrop => "outcrop",
            Self::Ledge => "ledge",
            Self::SpreadingRidge => "spreading-ridge",
            Self::Transform => "transform",
            Self::Trench => "trench",
            Self::RiftFloor => "rift-floor",
            Self::Seamount => "seamount",
            Self::FoldBelt => "fold-belt",
            Self::FaultBlocks => "fault-block-range",
            Self::Cuesta => "cuesta",
            Self::StructuralDome => "structural-dome",
            Self::Inselberg => "inselberg",
            Self::Mesa => "mesa",
            Self::ShieldVolcano => "shield-volcano",
            Self::CinderCone => "cinder-cone",
            Self::LavaPlateau => "lava-plateau",
        }
    }
    /// Bounded GIS feature kind published to finished maps (`None` for internal-only negative
    /// depression deformations such as `Basin`, `Valley`, `Transform`, and `RiftFloor`).
    pub fn published_kind(self) -> Option<&'static str> {
        match self {
            Self::Range | Self::FoldBelt | Self::FaultBlocks => Some("range"),
            Self::Hill | Self::StructuralDome => Some("hill"),
            Self::Plateau | Self::LavaPlateau => Some("plateau"),
            Self::Escarpment | Self::Cuesta => Some("escarpment"),
            Self::Mesa | Self::Inselberg => Some("mesa"),
            Self::Outcrop | Self::Ledge => Some("outcrop"),
            Self::Volcano => Some("volcano"),
            Self::ShieldVolcano => Some("shield-volcano"),
            Self::Caldera => Some("caldera"),
            Self::CinderCone => Some("cinder-cone"),
            Self::Crater => Some("crater"),
            Self::Seamount => Some("seamount"),
            Self::Trench => Some("trench"),
            Self::SpreadingRidge => Some("spreading-ridge"),
            Self::Basin | Self::Valley | Self::Transform | Self::RiftFloor => None,
        }
    }
    /// Underlying structural habit recorded as an attribute when collapsed into a bounded kind.
    pub fn structural_style(self) -> Option<&'static str> {
        match self {
            Self::FoldBelt => Some("fold-belt"),
            Self::FaultBlocks => Some("fault-block"),
            Self::StructuralDome => Some("structural-dome"),
            Self::Cuesta => Some("cuesta"),
            Self::LavaPlateau => Some("lava-plateau"),
            Self::Inselberg => Some("inselberg"),
            Self::Ledge => Some("ledge"),
            _ => None,
        }
    }
    pub fn supports_shore_distance(self, distance: f64) -> bool {
        match self {
            Self::Seamount | Self::Crater => true,
            Self::SpreadingRidge | Self::Trench | Self::Transform | Self::RiftFloor => {
                distance < 0.
            }
            _ => distance > 0.,
        }
    }
    fn linear(self) -> bool {
        matches!(
            self,
            Self::Range
                | Self::Hill
                | Self::Valley
                | Self::Escarpment
                | Self::Ledge
                | Self::SpreadingRidge
                | Self::Transform
                | Self::Trench
                | Self::RiftFloor
                | Self::FoldBelt
                | Self::FaultBlocks
                | Self::Cuesta
        )
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FormControls {
    pub rarity: f64,
    pub asymmetry: f64,
    pub prominence: f64,
    pub width: f64,
    pub branching: u8,
    pub density: f64,
}
impl Default for FormControls {
    fn default() -> Self {
        Self {
            rarity: 0.35,
            asymmetry: 0.5,
            prominence: 2200.,
            width: 0.32,
            branching: 3,
            density: 0.8,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Form {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<Framework>,
    pub id: Id,
    pub kind: Shape,
    pub center: Point,
    pub bearing: f64,
    pub length: f64,
    pub width: f64,
    #[serde(default)]
    pub asymmetry: f64,
    pub height: f64,
    pub ridges: Graph<f64>,
    pub pinned: bool,
}
impl Form {
    pub fn support(&self) -> Bounds {
        if let Some(Framework::Platform { bounds, .. }) = &self.framework {
            return *bounds;
        }
        let tilt_pad = match self.framework {
            Some(Framework::Sculpted { tilt, .. }) => 1.5 + 0.65 * tilt.abs(),
            _ => 1.35,
        };
        let radius = self.length.max(self.width) * (1. + 0.64 * self.asymmetry).max(tilt_pad);
        let [x, y] = self.center;
        let mut b = Bounds(x - radius, y - radius, x + radius, y + radius);
        for &[x, y] in self.ridges.nodes.values() {
            b = Bounds(
                b.0.min(x - self.width * tilt_pad),
                b.1.min(y - self.width * tilt_pad),
                b.2.max(x + self.width * tilt_pad),
                b.3.max(y + self.width * tilt_pad),
            );
        }
        b
    }
    pub fn geometry(&self) -> Geometry {
        if let Some(Framework::Platform { outline, .. }) = &self.framework {
            return outline.clone();
        }
        if self.kind.linear() && !self.ridges.edges.is_empty() {
            return self.ridges.geometry();
        }
        let (s, c) = self.bearing.sin_cos();
        let mut ring: Vec<_> = (0..48)
            .map(|i| {
                let (a, b) = (2. * PI * i as f64 / 48.).sin_cos();
                let edge = self.edge([b, a]);
                Position::xy(
                    self.center[0] + edge * (self.length * b * c - self.width * a * s),
                    self.center[1] + edge * (self.length * b * s + self.width * a * c),
                )
            })
            .collect();
        ring.push(ring[0]);
        Geometry::Polygon {
            coordinates: vec![ring],
        }
    }
    fn edge(&self, direction: Point) -> f64 {
        let key = self.id.0 as u64;
        1. + self.asymmetry
            * (0.42 * sampled_band(key, direction, 0.57, 0.015)
                + 0.22 * sampled_band(key ^ 772, direction, 0.24, 0.015))
    }
    pub fn resize_width(&mut self, width: f64) {
        if let Some(Framework::Platform { shoulder, .. }) = &mut self.framework {
            *shoulder *= width / self.width;
        }
        self.width = width;
    }
    pub fn redraw(&mut self, points: &[Point]) -> Result<(), String> {
        if points.len() < 2 {
            return Err("Draw the center and axis endpoint or a ridge path".into());
        }
        let a = points[0];
        let b = *points.last().unwrap();
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if length <= 0. {
            return Err("Choose distinct axis endpoints".into());
        }
        if matches!(self.framework, Some(Framework::Platform { .. })) {
            self.framework = None;
        }
        if self.kind.linear() {
            self.ridges = Graph::drawn(self.id, points, 1.)?;
            self.center = points[points.len() / 2];
        } else {
            self.center = a;
        }
        self.bearing = (b[1] - a[1]).atan2(b[0] - a[0]);
        self.length = length;
        Ok(())
    }
    pub(crate) fn ridge_index(&self) -> LineIndex {
        let (stations, fallback) = match &self.framework {
            Some(Framework::Crests { stations }) => (Some(stations), [0.66, 0.48]),
            Some(Framework::Sculpted { stations, .. }) => (Some(stations), [1., 1.]),
            _ => (None, [1., 1.]),
        };
        if let Some(stations) = stations {
            LineIndex::with_stations(self.ridges.edges.iter().filter_map(|e| {
                let st = stations.get(&e.id).copied().unwrap_or(fallback);
                Some((
                    e.id,
                    *self.ridges.nodes.get(&e.from)?,
                    *self.ridges.nodes.get(&e.to)?,
                    st,
                ))
            }))
        } else {
            self.ridges.index()
        }
    }
    pub fn contribution(&self, p: Point, index: &LineIndex) -> f64 {
        self.sample_profile(p, index, 1.)
    }
    pub(crate) fn sample_profile(&self, p: Point, index: &LineIndex, fidelity: f64) -> f64 {
        let (dx, dy) = (p[0] - self.center[0], p[1] - self.center[1]);
        let key = self.id.0 as u64;
        if let Some(Framework::Crests { stations }) = &self.framework {
            // Maximum Lipschitz-bounded warp magnitude is (0.14*0.34 + 0.15*0.11 + 0.14*0.036) < 0.08 * width.
            // Reject points outside reach + max_warp before paying for 12+ noise band evaluations.
            let reach = self.width * 1.5;
            if !index.has_within(p, reach + 0.08 * self.width) {
                return 0.;
            }
            // Multi-scale Lipschitz-bounded warp gated by fidelity: coarse World silhouettes
            // stay fixed while Country/Province/City ridge spines meander organically instead
            // of staying ruler-straight segments.
            let w0 = self.width * 0.34;
            let w1 = self.width * 0.11;
            let w2 = self.width * 0.036;
            let warp_x = 0.14 * w0 * sampled_band(key ^ 0x1357, p, w0, fidelity)
                + 0.15 * w1 * sampled_band(key ^ 0x2468, p, w1, fidelity)
                + 0.14 * w2 * sampled_band(key ^ 0x3579, p, w2, fidelity);
            let warp_y = 0.14 * w0 * sampled_band(key ^ 0x7531, p, w0, fidelity)
                + 0.15 * w1 * sampled_band(key ^ 0x8642, p, w1, fidelity)
                + 0.14 * w2 * sampled_band(key ^ 0x9753, p, w2, fidelity);
            let q = [p[0] + warp_x, p[1] + warp_y];

            let col_mod = 1.
                + 0.16 * sampled_band(key ^ 0x42a1, q, self.width * 0.28, fidelity)
                + 0.09 * sampled_band(key ^ 0x63b2, q, self.width * 0.09, fidelity);
            // Pass 1: collect segments within half_w (fast sqrt, zero noise) and track the
            // highest candidate base. Polynomial smooth_max(a, b, 0.14) is identically `a`
            // whenever `b <= a - 0.14`, so shadowed segments skip both flank-valley noise
            // evaluations completely.
            const SMAX_K: f64 = 0.14;
            let tilted = self.kind.tilted();
            let inv_flank_w = 1. / (self.width * 0.32).max(1e-6);
            let mut stack_buf = [(0.0_f64, 0.0_f64, [0.0_f64; 2]); 16];
            let mut stack_len = 0usize;
            let mut overflow: Vec<(f64, f64, Point)> = Vec::new();
            let mut max_base = 0.0_f64;
            let mut best_stack = 0usize;
            for (edge, stored_st, d, t, normal, foot) in index.sections_with_foot_meta(q, reach) {
                let [a, b] = stored_st
                    .or_else(|| stations.get(&edge).copied())
                    .unwrap_or([0.66, 0.48]);
                let station =
                    (crate::spatial::mix(a, b, crate::spatial::smooth(t)) * col_mod).max(0.05);
                let flank = if tilted {
                    crate::spatial::mix(
                        0.28,
                        1.,
                        crate::spatial::smooth(0.5 + normal * inv_flank_w),
                    )
                } else {
                    1.
                };
                let half_w = (self.width * (0.45 + 0.63 * station) * flank).max(1.);
                let r = (d / half_w).abs();
                if r >= 1. {
                    continue;
                }
                let one_minus_r = 1. - r;
                // (1 - r)^1.5 matches (1 - r)^1.52 within 0.7% using hardware sqrt instead of libm pow.
                let base = station * one_minus_r * one_minus_r.sqrt();
                // Even at maximum valley dissection (0.44), a segment whose undissected base is
                // far below an already-found peak cannot affect smooth_max.
                if base <= max_base * 0.56 - SMAX_K {
                    continue;
                }
                if stack_len < stack_buf.len() {
                    if base > max_base {
                        max_base = base;
                        best_stack = stack_len;
                    }
                    stack_buf[stack_len] = (base, r, foot);
                    stack_len += 1;
                } else {
                    if base > max_base {
                        max_base = base;
                        // Keep the tallest entry in stack_buf[0] so pass 2 evaluates it first.
                        let prev = stack_buf[best_stack];
                        stack_buf[best_stack] = (base, r, foot);
                        overflow.push(prev);
                    } else {
                        overflow.push((base, r, foot));
                    }
                }
            }
            if stack_len == 0 {
                return 0.;
            }
            stack_buf.swap(0, best_stack);
            let mut relief = 0.0_f64;
            for &(base, r, foot) in stack_buf[..stack_len].iter().chain(overflow.iter()) {
                if base <= relief - SMAX_K {
                    continue;
                }
                // Project 75% toward the closest point on the ridge crest so ridged noise forms
                // continuous radiating arêtes and deep carved flank valleys perpendicular to
                // every curved spine and branching spur, with zero jump across vertices.
                let q_proj = [
                    foot[0] + 0.25 * (q[0] - foot[0]),
                    foot[1] + 0.25 * (q[1] - foot[1]),
                ];
                let v1 = 1. - sampled_band(key ^ 0xa11c, q_proj, self.width * 0.20, fidelity).abs();
                let v2 =
                    1. - sampled_band(key ^ 0xb22d, q_proj, self.width * 0.075, fidelity).abs();
                let valley_env =
                    crate::spatial::smooth(r / 0.16) * crate::spatial::smooth((1. - r) / 0.25);
                let dissected = base * (1. - valley_env * (0.28 * (1. - v1) + 0.16 * (1. - v2)));
                relief = smooth_max(relief, dissected, SMAX_K);
            }
            if relief <= 0. {
                return 0.;
            }
            let (s, c) = self.bearing.sin_cos();
            let along = (c * dx + s * dy) / self.length;
            let across = (-s * dx + c * dy) / self.width;
            let grain = sampled_band(key, [dx, dy], self.width * 0.64, fidelity);
            let folded = sampled_band(
                key ^ 995,
                [along * self.length * 0.4, across * self.width],
                self.width * 0.21,
                fidelity,
            );
            // Unlock finer flank ribs, gullies, and buttresses on regional/city zooms
            // without altering coarse World-scale silhouettes.
            let sub_rib = sampled_band(key ^ 0x51a7, [dx, dy], self.width * 0.075, fidelity);
            let crag = sampled_band(key ^ 0x9b31, [dx, dy], self.width * 0.025, fidelity);
            return self.height
                * relief
                * (1. + 0.22 * grain + 0.20 * folded + 0.11 * sub_rib + 0.045 * crag);
        }
        if let Some(Framework::Sculpted {
            polarity,
            wall,
            flat,
            steps,
            tilt,
            stations,
        }) = &self.framework
        {
            return self.sample_sculpted(
                p,
                index,
                fidelity,
                (dx, dy),
                SculptedRef {
                    polarity: *polarity,
                    wall: *wall,
                    flat: *flat,
                    steps: *steps,
                    tilt: *tilt,
                    stations,
                },
            );
        }
        let (s, c) = self.bearing.sin_cos();
        let along = (c * dx + s * dy) / self.length;
        let across = (-s * dx + c * dy) / self.width;
        let (r, grain) = if self.kind.linear() {
            if !index.has_within(p, self.width * 1.31) {
                return 0.;
            }
            let grain = sampled_band(key, [dx, dy], self.width * 0.64, fidelity);
            let r = index
                .nearest(p)
                .map_or(1., |(_, d)| d / (self.width * (1. + 0.30 * grain)));
            (r, grain)
        } else {
            let raw = along.hypot(across);
            let r = if raw == 0. {
                0.
            } else {
                raw / self.edge([along / raw, across / raw])
            };
            if r >= 1. {
                return 0.;
            }
            let grain = sampled_band(key, [dx, dy], self.width * 0.64, fidelity);
            (r, grain)
        };
        if r >= 1. {
            return 0.;
        }
        if let Some(profile) = self.radial_profile([dx, dy], r, across.atan2(along), fidelity) {
            return self.height * profile;
        }
        let peak = (1. - r).powi(2);
        let rim = (-(r - 0.55).powi(2) / 0.018).exp() * (1. - r);
        let theta = across.atan2(along);
        self.height
            * match self.kind {
                Shape::Range
                | Shape::Hill
                | Shape::FoldBelt
                | Shape::FaultBlocks
                | Shape::Cuesta => {
                    peak * (0.72
                        + 0.35 * grain
                        + 0.20 * sampled_band(key ^ 995, [dx, dy], self.width * 0.21, fidelity))
                }
                Shape::Valley => -peak,
                Shape::Escarpment => peak * crate::spatial::smooth(1. + across * 5.),
                Shape::Plateau | Shape::LavaPlateau => {
                    crate::spatial::smooth((1. - r) * 3.2) * (0.86 + 0.12 * grain)
                }
                Shape::StructuralDome => dome(r, theta, grain),
                // A bornhardt: bare rock walls rising abruptly from the plain.
                Shape::Inselberg => {
                    crate::spatial::smooth((1. - r) / 0.35)
                        * (1. - 0.3 * r * r)
                        * (0.9 + 0.2 * grain)
                }
                // Cap rock holds a flat top above cliffs; talus spreads below them.
                Shape::Mesa => {
                    let top = crate::spatial::smooth((0.8 - r) / 0.05);
                    top * (0.95 + 0.05 * grain)
                        + (1. - top) * 0.28 * crate::spatial::smooth((1. - r) / 0.2)
                }
                // Fluid basalt builds a broad low dome with a small summit pit.
                Shape::ShieldVolcano => {
                    (1. - r * r).max(0.).powf(0.9) * (1. + 0.06 * grain)
                        - 0.08 * crate::spatial::smooth((0.07 - r) / 0.03)
                }
                Shape::CinderCone => cinder_cone(key, [dx, dy], r, theta, self.width, fidelity),
                Shape::Basin => -(1. - r * r).powi(2),
                Shape::Volcano => peak,
                Shape::Seamount => peak,
                Shape::SpreadingRidge | Shape::Trench | Shape::RiftFloor | Shape::Transform => {
                    self.ocean_section(p, index, grain)
                }
                Shape::Caldera => {
                    rim * 1.8 + (1. - r) * 0.38 - crate::spatial::smooth((0.52 - r) * 8.) * 0.65
                }
                Shape::Crater => rim * 0.75 - peak,
                Shape::Outcrop => crate::spatial::smooth(1. - r) * (1. + 0.12 * grain),
                Shape::Ledge => {
                    crate::spatial::smooth(1. - r)
                        * (0.3 + 0.7 * crate::spatial::smooth(0.55 + across * 2.))
                }
            }
    }
    fn branch(&mut self, root: Node, bearing: f64, step: f64, seed: u64, steps: u8) {
        self.branch_spur(root, (bearing, step), seed, steps, None);
    }
    fn branch_spur(
        &mut self,
        root: Node,
        (bearing, step): (f64, f64),
        seed: u64,
        steps: u8,
        root_station: Option<f64>,
    ) {
        let mut walker = Walker {
            point: root.position,
            heading: bearing,
        };
        let drift = Chance::for_seed(seed, "landform.ridge.drift").about(&root.id.to_bytes());
        let mut last = root;
        let denom = f64::from(steps.max(1));
        let mut prev_station = root_station;
        for i in 0..steps {
            walker.advance(drift.signed([f64::from(i), 0.]) * 0.4, step);
            let id = Id::v5(last.id, &[seed.to_le_bytes().as_slice(), &[i]].concat());
            let node = Node {
                id,
                position: walker.point,
            };
            let attr = 1. - 0.55 * f64::from(i) / denom;
            self.ridges.connect(last, node.clone(), attr);
            match &mut self.framework {
                Some(Framework::Crests { stations })
                | Some(Framework::Sculpted { stations, .. }) => {
                    if let (Some(base_s), Some(edge)) = (root_station, self.ridges.edges.last()) {
                        let next_s = base_s * (1. - 0.72 * f64::from(i + 1) / denom).max(0.24);
                        stations.insert(edge.id, [prev_station.unwrap_or(base_s), next_s]);
                        prev_station = Some(next_s);
                    }
                }
                _ => (),
            }
            last = node;
        }
    }
    fn sample_sculpted(
        &self,
        p: Point,
        index: &LineIndex,
        fidelity: f64,
        (dx, dy): (f64, f64),
        spec: SculptedRef<'_>,
    ) -> f64 {
        let SculptedRef {
            polarity,
            wall,
            flat,
            steps,
            tilt,
            stations,
        } = spec;
        let key = self.id.0 as u64;
        if !self.ridges.edges.is_empty() {
            let reach = self.width * (1.5 + 0.65 * tilt.abs());
            if !index.has_within(p, reach) {
                return 0.;
            }
            let grain = sampled_band(key, [dx, dy], self.width * 0.64, fidelity);
            let sub_rib = sampled_band(key ^ 0x51a7, [dx, dy], self.width * 0.24, fidelity);
            let relief = index
                .sections_meta(p, reach)
                .map(|(edge, stored_st, d, t, normal)| {
                    let [a, b] = stored_st
                        .or_else(|| stations.get(&edge).copied())
                        .unwrap_or([1., 1.]);
                    let station = crate::spatial::mix(a, b, crate::spatial::smooth(t));
                    let side = if tilt != 0. {
                        (normal / (self.width * 0.25).max(1e-6)).tanh() * tilt
                    } else {
                        0.
                    };
                    let flank = (1. - 0.62 * side).clamp(0.28, 1.65);
                    let denom = (self.width
                        * (0.45 + 0.55 * station)
                        * flank
                        * (1. + 0.20 * grain + 0.09 * sub_rib))
                        .max(1e-6);
                    let r = (d / denom).abs();
                    if r >= 1. {
                        0.
                    } else {
                        station * sculpted_curve(r, wall, flat, steps)
                    }
                })
                .fold(0., f64::max);
            if relief <= 0. {
                return 0.;
            }
            let surface_mod = if polarity < 0. {
                1. + 0.07 * grain + 0.04 * sub_rib
            } else {
                let crag = sampled_band(key ^ 0x9b31, [dx, dy], self.width * 0.09, fidelity);
                1. + 0.14 * grain + 0.08 * sub_rib + 0.035 * crag
            };
            return polarity * self.height * relief * surface_mod;
        }
        let (s, c) = self.bearing.sin_cos();
        let along = (c * dx + s * dy) / self.length;
        let across = (-s * dx + c * dy) / self.width;
        let raw_r = along.hypot(across);
        let mut r = if raw_r == 0. {
            0.
        } else {
            raw_r / self.edge([along / raw_r, across / raw_r])
        };
        if tilt != 0. {
            let side = across.tanh() * tilt;
            r /= (1. - 0.52 * side).clamp(0.35, 1.6);
        }
        if r >= 1.25 {
            return 0.;
        }
        let sub_rib = sampled_band(key ^ 0x51a7, [dx, dy], self.width * 0.24, fidelity);
        let crag = sampled_band(key ^ 0x9b31, [dx, dy], self.width * 0.09, fidelity);
        let r_eff = r / (1. + 0.12 * sub_rib + 0.05 * crag).max(0.4);
        let relief = sculpted_curve(r_eff, wall, flat, steps);
        if relief <= 0. {
            return 0.;
        }
        let grain = sampled_band(key, [dx, dy], self.width * 0.64, fidelity);
        let surface_mod = if polarity < 0. {
            1. + 0.06 * grain
        } else {
            1. + 0.10 * grain + 0.05 * sub_rib
        };
        polarity * self.height * relief * surface_mod
    }
    fn node_station(&self, node_id: Id) -> Option<f64> {
        let stations = match &self.framework {
            Some(Framework::Crests { stations }) | Some(Framework::Sculpted { stations, .. }) => {
                stations
            }
            _ => return None,
        };
        let mut sum = 0.;
        let mut count = 0usize;
        for edge in self.ridges.incident(node_id) {
            if let Some(&[a, b]) = stations.get(&edge.id) {
                sum += if edge.from == node_id { a } else { b };
                count += 1;
            }
        }
        Some(if count > 0 { sum / count as f64 } else { 0.72 })
    }
    fn companions(&self, province: &Province, seed: u64, c: FormControls) -> Vec<Form> {
        let draw = Chance::for_seed(seed, "structural landform assemblage");
        let mut forms: Vec<Form> = Vec::new();
        for edge in &province.corridors.edges {
            let site = draw.about(&edge.to.to_bytes());
            if site.unit([0., 0.]) >= c.density {
                continue;
            }
            let a = province.corridors.nodes[&edge.from];
            let center = province.corridors.nodes[&edge.to];
            let reach = (center[0] - a[0]).hypot(center[1] - a[1]);
            let radius = self.width.min(reach * 1.8) * site.between([1., 0.], [0.48, 1.1]);
            if radius <= 0.
                || forms.iter().any(|f| {
                    (f.center[0] - center[0]).hypot(f.center[1] - center[1]) < f.length + radius
                })
            {
                continue;
            }
            let kind = match edge.attribute {
                Corridor::Margin if province.crust == Crust::Volcanic => {
                    if site.unit([2., 0.]) < c.rarity {
                        Shape::Caldera
                    } else {
                        Shape::Volcano
                    }
                }
                Corridor::Rift => Shape::Basin,
                Corridor::Suture if site.unit([3., 0.]) < 0.45 => Shape::Plateau,
                _ => continue,
            };
            let elongation = if kind == Shape::Basin { 1.8 } else { 1. };
            forms.push(Form {
                framework: None,
                id: Id::v5(edge.id, b"associated landform"),
                center,
                kind,
                bearing: (center[1] - a[1]).atan2(center[0] - a[0]),
                length: radius * elongation,
                width: radius * site.between([4., 0.], [0.65, 1.]),
                asymmetry: c.asymmetry,
                height: c.prominence * site.between([5., 0.], [0.3, 1.25]),
                ridges: Graph::default(),
                pinned: false,
            });
        }
        forms
    }
    /// The landform a province's setting and rock make. Collision makes massifs or,
    /// in bedded rock, fold belts; extension makes rift valleys or fault blocks; quiet
    /// interiors make domes, plateaus, basins with cuestas, and volcanic provinces
    /// shields, cones and lava plateaus.
    fn shape(crust: Crust, corridor: Option<Corridor>, seed: u64, rarity: f64) -> Shape {
        use Shape::*;
        let draw = Chance::for_seed(seed, "landform.kind");
        let roll = draw.indexed(0);
        let options: &[(Shape, f64)] = match (corridor, crust) {
            (Some(Corridor::Margin), _) => &[(Range, 1.)],
            (Some(Corridor::Suture), Crust::Sedimentary) => &[(FoldBelt, 0.7), (Range, 0.3)],
            (Some(Corridor::Suture), _) => &[(Range, 0.65), (FoldBelt, 0.35)],
            (Some(Corridor::Rift), _) => &[(Valley, 0.45), (FaultBlocks, 0.55)],
            (Some(Corridor::Fault), _) => &[(Escarpment, 0.45), (FaultBlocks, 0.35), (Range, 0.2)],
            (None, _) if draw.indexed(1) < rarity * 0.2 => &[(Crater, 1.)],
            (None, Crust::Volcanic) => &[
                (Caldera, 0.12 + 0.5 * rarity),
                (Volcano, 0.35),
                (ShieldVolcano, 0.25),
                (LavaPlateau, 0.3),
            ],
            (None, Crust::Sedimentary) => {
                &[(Basin, 0.4), (Cuesta, 0.3), (Valley, 0.15), (Plateau, 0.15)]
            }
            (None, Crust::Shield) => &[
                (Plateau, 0.45),
                (StructuralDome, 0.3),
                (Basin, 0.15),
                (Escarpment, 0.1),
            ],
            (None, Crust::Metamorphic) => {
                &[(StructuralDome, 0.35), (Range, 0.35), (Escarpment, 0.3)]
            }
            (None, _) => &[(Range, 1.)],
        };
        let total: f64 = options.iter().map(|o| o.1).sum();
        let mut at = roll * total;
        for &(kind, weight) in options {
            if at < weight {
                return kind;
            }
            at -= weight;
        }
        options[options.len() - 1].0
    }
    fn new(p: &Province, seed: u64, c: FormControls) -> Self {
        let corridor = p.corridors.edges.first().map(|e| e.attribute);
        let kind = Self::shape(p.crust, corridor, seed, c.rarity);
        let id = Id::v5(p.id, b"primary landform");
        Self::compose(p, seed, c, kind, id)
    }
    pub(crate) fn declared(
        k: &dyn atlas_map::spatial::SpatialKernel,
        p: &Province,
        seed: u64,
        controls: FormControls,
        kind: Shape,
        id: Id,
    ) -> Result<Self, String> {
        let mut form = Self::compose(p, seed, controls, kind, id);
        construction::framework(k, &mut form, p, seed)?;
        Ok(form)
    }
    fn compose(p: &Province, seed: u64, c: FormControls, kind: Shape, id: Id) -> Self {
        let corridor = p.corridors.edges.first().map(|e| e.attribute);
        let axis = p.corridors.edges.first().map_or(p.bearing, |edge| {
            let a = p.corridors.nodes[&edge.from];
            let b = p.corridors.nodes[&edge.to];
            (b[1] - a[1]).atan2(b[0] - a[0])
        });
        let mut form = Self {
            framework: None,
            id,
            kind,
            center: p.center,
            bearing: axis,
            length: p.length * (0.55 + Chance::for_seed(seed, "landform.length").indexed(0)),
            width: p.length * c.width,
            asymmetry: c.asymmetry,
            height: c.prominence * (0.45 + Chance::for_seed(seed, "landform.height").indexed(0)),
            ridges: Graph::default(),
            pinned: false,
        };
        // A dome rises about a centre rather than along an axis.
        if kind == Shape::StructuralDome {
            form.width = form.length * 0.8;
            form.height *= 0.45;
        }
        if kind.linear() {
            let root = Node {
                id,
                position: p.center,
            };
            if let Some(corridor) = corridor {
                // Carry the course and junctions of the belt into the terrain feature.
                for edge in p.corridors.edges.iter().filter(|e| e.attribute == corridor) {
                    let node = |id| Node {
                        id,
                        position: p.corridors.nodes[&id],
                    };
                    form.ridges.connect(node(edge.from), node(edge.to), 1.);
                }
                form.center = form.ridges.nodes[&p.corridors.edges[0].from];
            } else {
                for i in 0..2 {
                    form.branch(
                        root.clone(),
                        axis + i as f64 * PI,
                        form.length / 6.,
                        seed + i,
                        5,
                    );
                }
            }
            match kind {
                Shape::Range => {
                    form.dendrites(seed, c.branching);
                    return form;
                }
                Shape::FoldBelt | Shape::FaultBlocks => {
                    form.center = p.center;
                    form.parallels(seed, kind == Shape::FaultBlocks);
                    return form;
                }
                Shape::Cuesta => {
                    form.center = p.center;
                    form.arcs(seed);
                    return form;
                }
                _ => (),
            }
            let nodes: Vec<_> = form
                .ridges
                .nodes
                .iter()
                .map(|(&id, &position)| Node { id, position })
                .collect();
            for i in 0..u64::from(c.branching) {
                let node = nodes[(Chance::for_seed(seed, "landform.branch.node").indexed(i)
                    * nodes.len() as f64) as usize]
                    .clone();
                form.branch(
                    node,
                    axis + (if i % 2 == 0 { 1. } else { -1. })
                        * (0.45
                            + Chance::for_seed(seed, "landform.branch.angle").indexed(i) * 1.05),
                    form.length / 10.,
                    seed + 18 + i,
                    3,
                );
            }
        }
        form
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Landforms {
    pub forms: Vec<Arc<Form>>,
    /// Multiscale volcanic edifice, caldera, seamount, belt, and flank-vent subjects persisted in
    /// `ByteStore` via `SubjectSet`.
    #[serde(default)]
    pub volcanics: crate::resolution::SubjectSet<VolcanicDomain>,
    /// Multiscale mountain range, folded belt, fault-block, dome, and flanking hill-spur subjects.
    #[serde(default)]
    pub orogens: crate::resolution::SubjectSet<OrogenDomain>,
    /// Multiscale caprock tableland, escarpment rim, mesa, and rock outcrop subjects.
    #[serde(default)]
    pub escarpments: crate::resolution::SubjectSet<EscarpmentDomain>,
}
impl Landforms {
    /// Multiscale subject metadata for any `Form` governed by `Volcanics`, `Orogens`, or `Escarpments`.
    pub fn subject_meta_of(&self, id: Id) -> Option<crate::resolution::SubjectMeta> {
        self.volcanic_subject(id)
            .map(|s| s.to_meta())
            .or_else(|| self.orogen_subject(id).map(|s| s.to_meta()))
            .or_else(|| self.escarpment_subject(id).map(|s| s.to_meta()))
    }
    /// The summits of the forms that carry one, each as the summit publication marks,
    /// its height its salience.
    pub fn summits(&self) -> Vec<crate::prominence::Instance> {
        self.forms
            .iter()
            .filter(|f| f.kind.summited())
            .map(|f| crate::prominence::Instance {
                id: Id::v5(f.id, b"summit"),
                layer: "geology".into(),
                kind: "summit".into(),
                class: None,
                at: f.center,
                salience: f.height,
            })
            .collect()
    }
    /// Sample each newly constructed crest along its existing course. Junctions, endpoints
    /// and crest heights remain fixed as the distance between profile stations changes.
    pub fn resolve(&mut self, spacing_m: f64) {
        self.resolve_edges(None, spacing_m);
    }
    /// Subdivide only crest edges intersecting `frame` (with a width collar) so inherited
    /// continental spines gain regional vertex density inside the active window without
    /// expanding the rest of the world graph.
    pub fn resolve_in_frame(&mut self, frame: Bounds, spacing_m: f64) {
        self.resolve_edges(Some(frame), spacing_m);
    }
    fn resolve_edges(&mut self, frame: Option<Bounds>, spacing_m: f64) {
        for form in &mut self.forms {
            if form.pinned
                || !matches!(
                    form.framework,
                    Some(Framework::Crests { .. }) | Some(Framework::Sculpted { .. })
                )
                || form.ridges.edges.is_empty()
            {
                continue;
            }
            let form = Arc::make_mut(form);
            let stations = match &mut form.framework {
                Some(Framework::Crests { stations })
                | Some(Framework::Sculpted { stations, .. }) => stations,
                _ => continue,
            };
            let pad = form.width * 0.5;
            let active_box = frame.map(|f| Bounds(f.0 - pad, f.1 - pad, f.2 + pad, f.3 + pad));
            let step = if frame.is_some() {
                spacing_m.max(form.width * 0.015).max(1.)
            } else {
                spacing_m.max(form.width * 0.04).max(1.)
            };
            let graph = &mut form.ridges;
            for e in std::mem::take(&mut graph.edges) {
                let a = graph.nodes[&e.from];
                let b = graph.nodes[&e.to];
                if let Some(ab) = active_box {
                    let eb = Bounds(
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[0].max(b[0]),
                        a[1].max(b[1]),
                    );
                    if !intersects(eb, ab) {
                        graph.edges.push(e);
                        continue;
                    }
                }
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = dx.hypot(dy);
                let n = ((len / step).ceil() as usize).clamp(1, 128);
                if n < 2 {
                    graph.edges.push(e);
                    continue;
                }
                let heights = stations.remove(&e.id).unwrap_or([1., 1.]);
                let mut prev = Node {
                    id: e.from,
                    position: a,
                };
                let mut h = heights[0];
                for j in 1..=n {
                    let t = j as f64 / n as f64;
                    let bend = 0.11
                        * len.min(form.width)
                        * (PI * t).sin()
                        * sampled_band(e.id.0 as u64, [t, 0.], 0.45, 1. / n as f64);
                    let next = if j == n {
                        Node {
                            id: e.to,
                            position: b,
                        }
                    } else {
                        Node {
                            id: Id::v5(e.id, &(j as u64).to_be_bytes()),
                            position: [
                                a[0] + t * dx - bend * dy / len,
                                a[1] + t * dy + bend * dx / len,
                            ],
                        }
                    };
                    graph.connect(prev, next.clone(), e.attribute);
                    let next_h = crate::spatial::mix(heights[0], heights[1], t);
                    stations.insert(
                        graph.edges.last().expect("new crest segment").id,
                        [h, next_h],
                    );
                    prev = next;
                    h = next_h;
                }
            }
        }
    }
    pub fn world(
        kernel: &dyn atlas_map::spatial::SpatialKernel,
        structure: &Structure,
        seed: u64,
        c: FormControls,
        pins: &[Arc<Form>],
    ) -> Result<Self, String> {
        if !c.prominence.is_finite()
            || c.prominence <= 0.
            || !c.width.is_finite()
            || c.width <= 0.
            || !(0.0..=1.).contains(&c.density)
        {
            return Err("Invalid landform controls".into());
        }
        let mut candidates = construction::systems(kernel, structure, seed, c)?;
        for p in &structure.provinces {
            let key = seed ^ (p.id.0 as u64 >> 2);
            if p.crust.item().marine {
                continue;
            }
            let occupancy = if p.corridors.edges.is_empty() {
                0.52
            } else {
                1.
            };
            if Chance::for_seed(key, "landform.density").indexed(0) >= c.density * occupancy {
                continue;
            }
            let mut primary = Form::new(p, key, c);
            construction::framework(kernel, &mut primary, p, key)?;
            // A companion is built as its province's own landforms are, so a rift's basin
            // or a suture's plateau has a rim to shape like any platform.
            for mut comp in primary.companions(p, key, c) {
                let comp_key = key ^ comp.id.0 as u64;
                construction::companion_framework(kernel, &mut comp, p, comp_key)?;
                candidates.push(comp);
            }
            candidates.push(primary);
        }
        let forms = construction::allocate(candidates, pins);
        Ok(Self {
            forms,
            volcanics: Default::default(),
            orogens: Default::default(),
            escarpments: Default::default(),
        })
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "Refinement needs kernel, frame, outline, land, seed, structure, world, controls and ScaleContext; none derives from another"
    )]
    pub fn region(
        &self,
        kernel: &dyn atlas_map::spatial::SpatialKernel,
        frame: Bounds,
        boundary: Option<&crate::spatial::Boundary>,
        land: Option<&crate::continents::Continents>,
        seed: u64,
        structure: &Structure,
        world: crate::scale::WorldFrame,
        controls: FormControls,
        ctx: crate::scale::ScaleContext,
    ) -> Result<Self, String> {
        let max_radius = ctx.span_m * 0.18;
        let prominence_factor = (controls.prominence / FormControls::default().prominence).sqrt();
        let forms: Vec<Arc<Form>> = self
            .forms
            .iter()
            .filter(|f| intersects(f.support(), frame))
            .map(|f| -> Result<Arc<Form>, String> {
                if f.pinned || !(f.kind.crested() || matches!(f.kind, Shape::Valley | Shape::Ledge))
                {
                    return Ok(f.clone());
                }
                let parallel = matches!(f.kind, Shape::FoldBelt | Shape::FaultBlocks);
                let spur_width = (f.width * 0.35)
                    .min(ctx.span_m * 0.12)
                    .max(ctx.spacing_m * 2.);
                let base_spur_len = (f.length * 0.30)
                    .min(ctx.span_m * 0.24)
                    .max(spur_width * 1.5);
                // Parallel fold/fault belts already have closely spaced ridges; keep their
                // spurs as short flank buttresses so they do not criss-cross adjacent folds.
                let spur_len = if parallel {
                    base_spur_len.min(f.width * 0.85).max(ctx.spacing_m * 2.)
                } else {
                    base_spur_len
                };
                let min_root_sep = if parallel {
                    (spur_width * 1.6).max(ctx.span_m * 0.06)
                } else {
                    (spur_width * 1.25).max(ctx.span_m * 0.04)
                };
                let mut local = (**f).clone();
                let mut branched_roots: Vec<Point> = Vec::new();
                let mut side_toggle = 0usize;
                for (&id, &p) in &f.ridges.nodes {
                    if !crate::spatial::contains(frame, p) {
                        continue;
                    }
                    if branched_roots
                        .iter()
                        .any(|r| (r[0] - p[0]).hypot(r[1] - p[1]) < min_root_sep)
                    {
                        continue;
                    }
                    let room = match boundary {
                        Some(b) => b.inside_distance(p)?,
                        None => edge_distance(frame, p),
                    } - spur_width * 1.5;
                    let draw = Chance::for_seed(seed, "regional spur")
                        .about(&frame.0.to_le_bytes())
                        .about(&frame.1.to_le_bytes())
                        .about(&frame.2.to_le_bytes())
                        .about(&frame.3.to_le_bytes())
                        .about(&id.to_bytes());
                    if room > spur_len * 0.35 && draw.unit([0., 0.]) < controls.density * 0.90 {
                        let along = f.ridges.incident(id).next().map_or(f.bearing, |edge| {
                            let a = f.ridges.nodes[&edge.from];
                            let b = f.ridges.nodes[&edge.to];
                            (b[1] - a[1]).atan2(b[0] - a[0])
                        });
                        // Alternate sides along mountain spines so both flanks grow balanced
                        // dendritic spur ribs (rather than clumping on one side).
                        let side = if side_toggle.is_multiple_of(2) {
                            1.
                        } else {
                            -1.
                        };
                        side_toggle += 1;
                        let angle = along + side * (0.85 + draw.unit([1., 0.]) * 0.55);
                        let steps: u8 = if parallel { 2 } else { 3 };
                        let root_station =
                            local
                                .node_station(id)
                                .map(|s| if parallel { s * 0.62 } else { s * 0.88 });
                        let before_edges = local.ridges.edges.len();
                        local.branch_spur(
                            Node { id, position: p },
                            (angle, room.min(spur_len) / f64::from(steps)),
                            draw.seed() as u32 as u64,
                            steps,
                            root_station,
                        );
                        // Second-generation sub-spur off the primary lateral spur's midpoint
                        // for genuine alpine dendritic branching on mountain spines.
                        if !parallel && local.ridges.edges.len() > before_edges + 1 {
                            let mid_edge = &local.ridges.edges[before_edges];
                            let mid_id = mid_edge.to;
                            let mid_pos = local.ridges.nodes[&mid_id];
                            let sub_room = match boundary {
                                Some(b) => b.inside_distance(mid_pos)?,
                                None => edge_distance(frame, mid_pos),
                            } - spur_width;
                            let sub_len = (spur_len * 0.45).min(sub_room);
                            if sub_len > ctx.spacing_m * 2.5 {
                                let sub_side = if draw.unit([3., 0.]) < 0.5 { 1. } else { -1. };
                                let sub_angle =
                                    angle + sub_side * (0.65 + draw.unit([4., 0.]) * 0.45);
                                let mid_station = local.node_station(mid_id).map(|s| s * 0.8);
                                local.branch_spur(
                                    Node {
                                        id: mid_id,
                                        position: mid_pos,
                                    },
                                    (sub_angle, sub_len / 2.),
                                    (draw.seed() as u32 as u64) ^ 0x5a5a,
                                    2,
                                    mid_station,
                                );
                            }
                        }
                        branched_roots.push(p);
                    }
                }
                Ok(Arc::new(local))
            })
            .collect::<Result<_, _>>()?;

        let mut candidates: Vec<Form> = Vec::new();
        for p in &structure.provinces {
            if p.crust.item().marine {
                continue;
            }
            let is_new_subprovince = structure
                .provinces
                .iter()
                .any(|parent| parent.id == p.parent);
            let p_draw = Chance::for_seed(seed, "landform.regional").about(&p.id.to_bytes());
            let quiet_plain = p.corridors.edges.is_empty() && p.crust == Crust::Sedimentary;
            let occupancy = if quiet_plain {
                controls.density * 0.22
            } else if p.corridors.edges.is_empty() && p.crust == Crust::Shield {
                controls.density * 0.45
            } else {
                controls.density
            };
            if is_new_subprovince && p_draw.unit([0., 0.]) < occupancy {
                let mut local = Form::new(p, p_draw.seed() as u32 as u64, controls);
                local.length = local.length.min(max_radius * 1.4).max(ctx.spacing_m * 3.);
                local.width = local.width.min(max_radius).max(ctx.spacing_m * 1.5);
                let shape_factor = match local.kind {
                    Shape::Volcano | Shape::Caldera => 1.35,
                    Shape::StructuralDome => 0.55,
                    _ => 1.0,
                };
                let setting_scale = if quiet_plain {
                    0.35
                } else if p.corridors.edges.is_empty() && p.crust == Crust::Shield {
                    0.65
                } else {
                    1.0
                };
                local.height = generative::physical_relief(local.width, 0.80, prominence_factor)
                    * shape_factor
                    * setting_scale
                    * p_draw.between([1., 0.], [0.85, 1.45]);
                if !forms.iter().any(|f| f.id == local.id) {
                    let room = match boundary {
                        Some(b) => b.inside_distance(local.center)?,
                        None => edge_distance(frame, local.center),
                    };
                    if room > local.length.max(local.width) * 1.35 {
                        construction::framework(
                            kernel,
                            &mut local,
                            p,
                            p_draw.seed() as u32 as u64,
                        )?;
                        for mut comp in local.companions(p, p_draw.seed() as u32 as u64, controls) {
                            comp.length = comp.length.min(max_radius).max(ctx.spacing_m * 2.);
                            comp.width = comp.width.min(max_radius * 0.8).max(ctx.spacing_m * 1.5);
                            let comp_draw = Chance::for_seed(seed, "landform.regional.companion")
                                .about(&comp.id.to_bytes());
                            let comp_factor = match comp.kind {
                                Shape::Volcano | Shape::Caldera => 1.35,
                                _ => 1.0,
                            };
                            comp.height =
                                generative::physical_relief(comp.width, 0.84, prominence_factor)
                                    * comp_factor
                                    * setting_scale
                                    * comp_draw.between([0., 0.], [0.85, 1.45]);
                            let c_room = match boundary {
                                Some(b) => b.inside_distance(comp.center)?,
                                None => edge_distance(frame, comp.center),
                            };
                            if c_room > comp.length.max(comp.width) * 1.55 {
                                let comp_key = (p_draw.seed() as u32 as u64) ^ (comp.id.0 as u64);
                                construction::companion_framework(kernel, &mut comp, p, comp_key)?;
                                candidates.push(comp);
                            }
                        }
                        candidates.push(local);
                    }
                }
            }
        }

        // Unified scale-invariant generative geological complexes grounded in world-fixed
        // bedrock lithology, rock contacts, and local tectonic deformation.
        let coast_index = land.map(|l| l.index(kernel)).transpose()?;
        let generated = generative::generate_formations(&generative::GenerationContext {
            kernel,
            frame,
            boundary,
            structure,
            world,
            coasts: coast_index.as_ref(),
            existing: &forms,
            seed,
            controls,
            ctx,
            reference_prominence: FormControls::default().prominence,
        })?;
        candidates.extend(generated);

        let allocated = construction::allocate(candidates, &forms);
        Ok(Self {
            forms: allocated,
            volcanics: self.volcanics.clone(),
            orogens: self.orogens.clone(),
            escarpments: self.escarpments.clone(),
        })
    }
}

/// Borrowed view of `Framework::Sculpted` parameters for profile evaluation.
struct SculptedRef<'a> {
    polarity: f64,
    wall: f64,
    flat: f64,
    steps: u8,
    tilt: f64,
    stations: &'a std::collections::BTreeMap<Id, [f64; 2]>,
}

/// Smooth C¹ cliff-and-talus cross-sectional curve parameterized by radial distance `r`,
/// wall steepness `wall` ∈ [0, 1], flat-top/floor share `flat`, and horizontal strata `steps`.
fn sculpted_curve(r: f64, wall: f64, flat: f64, steps: u8) -> f64 {
    if r >= 1. {
        return 0.;
    }
    let flat = flat.clamp(0., 0.82);
    let u = ((1. - r) / (1. - flat).max(0.08)).clamp(0., 1.);
    let wall = wall.clamp(0., 1.);
    let cliff_center = 0.52;
    let half_width = crate::spatial::mix(0.50, 0.09, wall * wall);
    let cliff = crate::spatial::smooth((u - (cliff_center - half_width)) / (2. * half_width));
    let talus = crate::spatial::smooth(u / (cliff_center + 0.12).min(1.)) * (0.26 * wall);
    let base = crate::spatial::mix(
        crate::spatial::smooth(u),
        cliff * (1. - 0.26 * wall) + talus,
        wall,
    );
    if steps >= 2 {
        let q = f64::from(steps);
        let phase = base * q;
        let bench = phase.floor() + crate::spatial::smooth(phase.fract().powf(1.6));
        crate::spatial::mix(base, bench / q, 0.45 * wall.max(0.4))
    } else {
        base
    }
}

/// C¹ continuous polynomial smooth maximum that tapers its blending radius to zero
/// as either operand approaches zero (no discontinuity at footprint boundaries).
fn smooth_max(a: f64, b: f64, k: f64) -> f64 {
    let k_eff = k.min(a).min(b);
    if k_eff <= 1e-9 {
        return a.max(b);
    }
    let h = (k_eff - (a - b).abs()).max(0.) / k_eff;
    a.max(b) + h * h * k_eff * 0.25
}

/// Breached scoria cone with asymmetric crater rim, lava outflow lobe, and radial flank ribs.
fn cinder_cone(key: u64, offset: Point, r: f64, theta: f64, width: f64, fidelity: f64) -> f64 {
    let dir = [theta.cos(), theta.sin()];
    let breach_angle = Chance::for_seed(key, "cinder.breach").angle([0., 0.]);
    let breach = (theta - breach_angle).cos().max(0.).powi(3);
    let radial_fid = (fidelity / width.max(1.)).min(1.);
    let rim_noise = sampled_band(key ^ 0x3c11, dir, 0.45, radial_fid);
    let flank_rib = sampled_band(key ^ 0x6a09, dir, 0.24, radial_fid);
    let crag = sampled_band(key ^ 0xbb67, offset, width * 0.18, fidelity)
        + 0.45 * sampled_band(key ^ 0x3c6e, offset, width * 0.06, fidelity);
    let rim_r = (0.24 * (1. + 0.25 * rim_noise)).clamp(0.14, 0.36);
    let flank = (1. - r).powf(1.2)
        * (1. + 0.16 * flank_rib * crate::spatial::smooth(r * 2.5) + 0.10 * crag);
    // Outflow basalt tongue extends down the breached flank while the breached sector lowers the rim.
    let apron =
        0.22 * breach * crate::spatial::smooth((1. - r) * 1.8) * crate::spatial::smooth(r * 3.);
    let crater = 0.45 * (1. - 0.55 * breach) * crate::spatial::smooth((rim_r - r) / 0.06);
    let breach_cut = 0.22 * breach * crate::spatial::smooth((0.42 - r) / 0.14);
    (flank + apron - crater - breach_cut).max(0.)
}
