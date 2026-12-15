use crate::chance::{sampled_band, Chance, Walker};
use crate::{
    spatial::{edge_distance, intersects, smooth, Graph, LineIndex, Node, Point},
    structure::{Corridor, Crust, Province, Structure},
};
use atlas_catalogue::Closed;
use atlas_map::{Bounds, Geometry, Id, Position};
use serde::{Deserialize, Serialize};
use std::{f64::consts::PI, sync::Arc};
mod construction;
pub mod crater_form;
pub mod edifice_form;
mod escarpments;
pub(crate) mod fields;
pub(crate) mod generative;
mod impacts;
mod local;
pub mod mountain_form;
mod orogens;
pub(crate) mod physical_grid;
pub mod rim_form;
mod rims;
mod skeletons;
pub(crate) mod synthesizer;
mod volcanics;

pub use construction::{volcanic_state, Framework, Rim};
pub use escarpments::{
    CaprockSetting, EscarpmentContext, EscarpmentDomain, EscarpmentForm, EscarpmentFormFacts,
    ESCARPMENT_FORMS,
};
pub use impacts::{ImpactContext, ImpactDomain};
pub use orogens::{
    OrogenContext, OrogenDomain, OrogenForm, OrogenFormFacts, OrogenSetting, OROGEN_FORMS,
};
pub use rims::Refinement;
pub use volcanics::{
    Edifice, EdificeFacts, VentSetting, VolcanicContext, VolcanicDomain, EDIFICES,
};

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
            a > 1000. && (a - b).abs() < 15.,
            "opposite sides of the join: {a} and {b} m"
        );
    }

    #[test]
    fn regional_landforms_branch_inherited_spines_while_families_own_secondary_ranges() {
        use crate::scale::{Quality, Scale, ScaleContext};
        let k = atlas_spatial::geometry::NativeGeos::new(0.01).unwrap();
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
            kind: Shape::Range,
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
                crust: Crust::Metamorphic,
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
        let mut refined = parent_forms
            .region(&k, frame, None, None, 13, &structure, world, controls, ctx)
            .unwrap();
        let refined_fold = refined.forms.iter().find(|f| f.id == id).unwrap();
        assert!(
            refined_fold.ridges.edges.len() > 2,
            "expected regional spurs on inherited range, got {} edges",
            refined_fold.ridges.edges.len()
        );
        assert_eq!(
            refined.forms.len(),
            1,
            "region() itself must not spawn untracked duplicate landmark ranges"
        );
        refined
            .resolve_orogens(OrogenContext {
                kernel: &k,
                structure: &structure,
                world,
                coasts: None,
                boundary: None,
                parent: None,
                scale: ctx,
                seed: 13,
                controls,
                roughness: 0.65,
                cold_shift_c: 0.0,
                has_parent: true,
            })
            .unwrap();
        assert!(
            refined.forms.len() > 1,
            "Orogens family localizes secondary ranges and hills with tracked Subject identities"
        );
    }
}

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
    pub(crate) fn linear(self) -> bool {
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
        match &self.framework {
            Some(Framework::Platform {
                bounds, shoulder, ..
            }) => {
                let pad = (0.35 * self.width).max(*shoulder * 0.6);
                return Bounds(
                    bounds.0 - pad,
                    bounds.1 - pad,
                    bounds.2 + pad,
                    bounds.3 + pad,
                );
            }
            Some(Framework::Edifice {
                bounds: Some(bounds),
                ..
            }) => {
                let pad = 0.20 * self.width.max(self.length);
                return Bounds(
                    bounds.0 - pad,
                    bounds.1 - pad,
                    bounds.2 + pad,
                    bounds.3 + pad,
                );
            }
            Some(Framework::Impact {
                bounds: Some(bounds),
                ..
            }) => {
                let pad = 0.85 * self.width.max(self.length);
                return Bounds(
                    bounds.0 - pad,
                    bounds.1 - pad,
                    bounds.2 + pad,
                    bounds.3 + pad,
                );
            }
            Some(Framework::Orogen { bounds, .. }) if self.ridges.nodes.is_empty() => {
                let pad = 0.45 * self.width;
                return Bounds(
                    bounds.0 - pad,
                    bounds.1 - pad,
                    bounds.2 + pad,
                    bounds.3 + pad,
                );
            }
            _ => {}
        }
        let mut b = match &self.framework {
            Some(Framework::Orogen { bounds, .. }) => *bounds,
            _ => {
                let radius = self.length.max(self.width) * (1. + 0.64 * self.asymmetry).max(1.35);
                let [x, y] = self.center;
                Bounds(x - radius, y - radius, x + radius, y + radius)
            }
        };
        let pad = self.width * 0.92;
        for &[x, y] in self.ridges.nodes.values() {
            b = Bounds(
                b.0.min(x - pad),
                b.1.min(y - pad),
                b.2.max(x + pad),
                b.3.max(y + pad),
            );
        }
        b
    }
    pub fn geometry(&self) -> Geometry {
        match &self.framework {
            Some(Framework::Platform { outline, .. }) if !self.kind.linear() => {
                return outline.clone();
            }
            Some(Framework::Edifice {
                outline: Some(outline),
                ..
            })
            | Some(Framework::Impact {
                outline: Some(outline),
                ..
            }) => return outline.clone(),
            Some(Framework::Orogen { outline, .. }) if !self.kind.linear() => {
                return outline.clone();
            }
            _ => {}
        }
        if self.kind.linear() && !self.ridges.edges.is_empty() {
            return self.ridges.geometry();
        }
        if let Some(Framework::Platform { outline, .. } | Framework::Orogen { outline, .. }) =
            &self.framework
        {
            return outline.clone();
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
        if matches!(
            self.framework,
            Some(Framework::Platform { .. } | Framework::Orogen { .. })
        ) {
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
            Some(Framework::Crests { stations } | Framework::Orogen { stations, .. }) => {
                (Some(stations), [0.66, 0.48])
            }
            Some(Framework::Sculpted { stations, .. }) => (Some(stations), [1., 1.]),
            _ => (None, [1., 1.]),
        };
        if let Some(stations) = stations {
            LineIndex::with_stations_and_widths(self.ridges.edges.iter().filter_map(|e| {
                let st = stations.get(&e.id).copied().unwrap_or(fallback);
                Some((
                    e.id,
                    *self.ridges.nodes.get(&e.from)?,
                    *self.ridges.nodes.get(&e.to)?,
                    st,
                    e.attribute.clamp(0.15, 1.25),
                ))
            }))
        } else {
            self.ridges.index()
        }
    }
    pub fn contribution(&self, p: Point, index: &LineIndex) -> f64 {
        self.sample_profile(p, index, 1.)
    }
    /// Spatial-noise profile evaluation for un-indexed standalone `Form` sampling (such as unit
    /// tests and author-redrawn crests without a prepared `LandformFields` footprint index).
    pub(crate) fn sample_profile(&self, p: Point, index: &LineIndex, fidelity: f64) -> f64 {
        let (dx, dy) = (p[0] - self.center[0], p[1] - self.center[1]);
        let key = self.id.0 as u64;
        if let Some(Framework::Crests { stations } | Framework::Orogen { stations, .. }) =
            &self.framework
        {
            if !self.ridges.edges.is_empty() {
                let reach = self.width * 1.5;
                if !index.has_within(p, reach + 0.08 * self.width) {
                    return 0.;
                }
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
                const SMAX_K: f64 = 0.14;
                let tilted = self.kind.tilted();
                let inv_flank_w = 1. / (self.width * 0.32).max(1e-6);
                let mut relief = 0.0_f64;
                for (edge, stored_st, d, t, normal, foot) in index.sections_with_foot_meta(q, reach)
                {
                    let [a, b] = stored_st
                        .or_else(|| stations.get(&edge).copied())
                        .unwrap_or([0.66, 0.48]);
                    let station = (crate::spatial::mix(a, b, smooth(t)) * col_mod).max(0.05);
                    let flank = if tilted {
                        crate::spatial::mix(0.28, 1., smooth(0.5 + normal * inv_flank_w))
                    } else {
                        1.
                    };
                    let half_w = (self.width * (0.45 + 0.63 * station) * flank).max(1.);
                    let u = (1. - (d / half_w).abs()).clamp(0., 1.);
                    if u <= 0. {
                        continue;
                    }
                    let q_proj = [
                        foot[0] + 0.25 * (q[0] - foot[0]),
                        foot[1] + 0.25 * (q[1] - foot[1]),
                    ];
                    let v1 =
                        1. - sampled_band(key ^ 0xa11c, q_proj, self.width * 0.20, fidelity).abs();
                    let v2 =
                        1. - sampled_band(key ^ 0xb22d, q_proj, self.width * 0.075, fidelity).abs();
                    let valley_env = smooth((1. - u) / 0.16) * smooth(u / 0.25);
                    let dissected = station
                        * smooth(u)
                        * (1. - valley_env * (0.28 * (1. - v1) + 0.16 * (1. - v2)));
                    relief = smooth_max(relief, dissected, SMAX_K);
                }
                if relief <= 0. {
                    return 0.;
                }
                let grain = sampled_band(key, [dx, dy], self.width * 0.64, fidelity);
                let sub_rib = sampled_band(key ^ 0x51a7, [dx, dy], self.width * 0.075, fidelity);
                let crag = sampled_band(key ^ 0x9b31, [dx, dy], self.width * 0.025, fidelity);
                let sign = if self.kind == Shape::Trench { -1. } else { 1. };
                return sign
                    * self.height
                    * relief
                    * (1. + 0.24 * grain + 0.14 * sub_rib + 0.06 * crag);
            }
        }

        if matches!(
            self.kind,
            Shape::SpreadingRidge | Shape::Trench | Shape::RiftFloor | Shape::Transform
        ) {
            return self.height * self.ocean_section(p, index, fidelity);
        }

        let (s, c) = self.bearing.sin_cos();
        let along = (c * dx + s * dy) / self.length.max(1.);
        let across = (-s * dx + c * dy) / self.width.max(1.);
        let raw = if self.kind.linear() && !self.ridges.edges.is_empty() {
            index
                .nearest(p)
                .map_or(2., |(_, d)| d / self.width.max(1.))
        } else {
            let d = along.hypot(across);
            if d == 0. {
                0.
            } else {
                d / self.edge([along / d, across / d])
            }
        };
        if raw >= 1.15 {
            return 0.;
        }
        let u = (1. - raw).clamp(0., 1.);
        let w_base = self.width.max(4.);
        let grain = sampled_band(key, [dx, dy], w_base * 0.55, fidelity);
        let mid = sampled_band(key ^ 0x51a7, [dx, dy], w_base * 0.18, fidelity);
        let fine = sampled_band(key ^ 0x9b31, [dx, dy], w_base * 0.06, fidelity);

        match &self.framework {
            Some(Framework::Impact {
                fill,
                complex,
                preservation,
                ..
            }) => {
                let rim = smooth((u / 0.36).clamp(0., 1.))
                    * (1. - smooth(((u - 0.36) / 0.22).clamp(0., 1.)))
                    * (0.65 + 0.35 * preservation)
                    * (1. + 0.25 * mid.abs());
                let bowl =
                    smooth(((u - 0.42) / 0.34).clamp(0., 1.)) * (1. - fill) * (0.9 + 0.12 * grain);
                let peak = if *complex {
                    0.34 * smooth(((u - 0.82) / 0.16).clamp(0., 1.)) * (1. + 0.2 * fine.abs())
                } else {
                    0.
                };
                return self.height * (rim + peak - bowl);
            }
            Some(Framework::Edifice {
                summit,
                apron_bearing,
                last_eruption_years,
                ..
            }) => {
                let worn = construction::wear(*last_eruption_years);
                let dir = dy.atan2(dx);
                let outflow = (dir - apron_bearing).cos().max(0.).powi(2);
                let rise = smooth(u) * (0.45 + 0.65 * u) * (1. - 0.36 * worn);
                let texture = 1. + (0.18 + 0.18 * worn) * mid + 0.12 * grain + 0.08 * fine;
                let hollow = if self.kind == Shape::Caldera {
                    let s_band = (1. - summit).clamp(0.32, 0.72);
                    0.72 * (1. - 0.45 * worn)
                        * (1. - 0.25 * outflow)
                        * smooth(((u - s_band) / 0.18).clamp(0., 1.))
                } else {
                    0.
                };
                return self.height * (rise * texture + 0.14 * outflow * smooth(u * 2.) - hollow);
            }
            Some(Framework::Sculpted { polarity, .. }) => {
                return polarity * self.height * smooth(u) * (0.88 + 0.18 * grain + 0.10 * mid);
            }
            _ => {}
        }

        let field = (0.82 + 0.26 * grain + 0.16 * mid + 0.08 * fine).max(0.15);
        self.height
            * match self.kind {
                Shape::Valley | Shape::Basin => -smooth(u) * field,
                Shape::Crater => {
                    let rim = smooth((u / 0.40).clamp(0., 1.))
                        * (1. - smooth(((u - 0.40) / 0.22).clamp(0., 1.)));
                    let bowl = smooth(((u - 0.45) / 0.35).clamp(0., 1.));
                    (0.65 * rim - bowl) * field
                }
                Shape::Caldera => {
                    let rim = smooth((u / 0.45).clamp(0., 1.));
                    let bowl = 0.68 * smooth(((u - 0.50) / 0.20).clamp(0., 1.));
                    (rim - bowl) * field
                }
                Shape::CinderCone => {
                    let breach = Chance::for_seed(key, "cinder.breach").angle([0., 0.]);
                    let outflow = (dy.atan2(dx) - breach).cos().max(0.).powi(2);
                    let pit =
                        0.42 * (1. - 0.55 * outflow) * smooth(((u - 0.72) / 0.18).clamp(0., 1.));
                    (smooth(u) * field + 0.18 * outflow * smooth(u * 2.) - pit).max(0.)
                }
                _ => smooth(u) * field,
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
                | Some(Framework::Orogen { stations, .. })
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
    fn node_station(&self, node_id: Id) -> Option<f64> {
        let stations = match &self.framework {
            Some(Framework::Crests { stations })
            | Some(Framework::Orogen { stations, .. })
            | Some(Framework::Sculpted { stations, .. }) => stations,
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
                height: c.prominence * site.between([5., 0.], [0.65, 1.95]),
                ridges: Graph::default(),
                pinned: false,
            });
        }
        forms
    }
    /// The macro landform a province's setting and rock make on a coarse world map.
    fn shape(crust: Crust, corridor: Option<Corridor>, seed: u64, _rarity: f64) -> Shape {
        use Shape::*;
        let draw = Chance::for_seed(seed, "landform.kind");
        let roll = draw.indexed(0);
        let options: &[(Shape, f64)] = match (corridor, crust) {
            (Some(Corridor::Margin), _) => &[(Range, 1.)],
            (Some(Corridor::Suture), Crust::Sedimentary) => &[(FoldBelt, 0.7), (Range, 0.3)],
            (Some(Corridor::Suture), _) => &[(Range, 0.65), (FoldBelt, 0.35)],
            (Some(Corridor::Rift), _) => &[(Valley, 0.45), (FaultBlocks, 0.55)],
            (Some(Corridor::Fault), _) => &[(Escarpment, 0.45), (FaultBlocks, 0.35), (Range, 0.2)],
            (None, Crust::Volcanic) => &[
                (LavaPlateau, 0.58),
                (Range, 0.24),
                (Plateau, 0.18),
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
        construction::framework(k, &mut form, p, seed, controls.branching)?;
        Ok(form)
    }
    fn compose(p: &Province, seed: u64, c: FormControls, kind: Shape, id: Id) -> Self {
        let corridor = p.corridors.edges.first().map(|e| e.attribute);
        let axis = p.corridors.edges.first().map_or(p.bearing, |edge| {
            let a = p.corridors.nodes[&edge.from];
            let b = p.corridors.nodes[&edge.to];
            (b[1] - a[1]).atan2(b[0] - a[0])
        });
        let h_roll = Chance::for_seed(seed, "landform.height").indexed(0);
        let relief_mult = match (corridor, kind) {
            (Some(Corridor::Margin | Corridor::Suture), Shape::Range) => 1.85 + 2.45 * h_roll,
            (_, Shape::FoldBelt | Shape::FaultBlocks) => 1.35 + 1.70 * h_roll,
            (_, Shape::Plateau | Shape::LavaPlateau | Shape::Escarpment | Shape::Cuesta) => {
                0.75 + 1.15 * h_roll
            }
            (_, Shape::Range) => 1.15 + 1.55 * h_roll,
            _ => 0.80 + 1.20 * h_roll,
        };
        let w_roll = Chance::for_seed(seed, "landform.width")
            .about(&id.to_bytes())
            .unit([0., 0.]);
        let width_mult = match (corridor, kind) {
            (Some(Corridor::Suture), Shape::Range | Shape::FoldBelt) => 0.55 + 1.65 * w_roll * w_roll,
            (Some(Corridor::Margin), Shape::Range) => 0.42 + 0.65 * w_roll,
            (_, Shape::FaultBlocks) => 0.38 + 1.18 * w_roll,
            (_, Shape::FoldBelt) => 0.65 + 1.40 * w_roll,
            (_, Shape::Range) => 0.45 + 1.35 * w_roll * w_roll,
            _ => 0.65 + 0.75 * w_roll,
        };
        let mut form = Self {
            framework: None,
            id,
            kind,
            center: p.center,
            bearing: axis,
            length: p.length * (0.55 + Chance::for_seed(seed, "landform.length").indexed(0)),
            width: p.length * c.width * width_mult,
            asymmetry: c.asymmetry,
            height: c.prominence * relief_mult,
            ridges: Graph::default(),
            pinned: false,
        };
        if kind == Shape::StructuralDome {
            form.width = form.length * 0.8;
            form.height *= 0.55;
        }
        if kind.linear() {
            let root = Node {
                id,
                position: p.center,
            };
            if let Some(corridor) = corridor {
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
                    // Fold thrust belts and fault-block ranges follow a single tectonic strike spine;
                    // `MOUNTAIN_FORMS` shapes their margin and `Gabor`/`Fractal` 3D fields create
                    // interfering plunging anticlines without deterministic parallel bars.
                    form.center = p.center;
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
    /// Multiscale mountain range, folded belt, fault-block, dome, submarine ridge/trench, and
    /// flanking hill-spur subjects.
    #[serde(default)]
    pub orogens: crate::resolution::SubjectSet<OrogenDomain>,
    /// Multiscale caprock tableland, escarpment rim, mesa, and rock outcrop subjects.
    #[serde(default)]
    pub escarpments: crate::resolution::SubjectSet<EscarpmentDomain>,
    /// Multiscale impact crater, terraced complex astrobleme, and ring-remnant subjects.
    #[serde(default)]
    pub impacts: crate::resolution::SubjectSet<ImpactDomain>,
}
impl Landforms {
    /// Multiscale subject metadata for any `Form` governed by `Volcanics`, `Orogens`,
    /// `Escarpments`, or `Impacts`.
    pub fn subject_meta_of(&self, id: Id) -> Option<crate::resolution::SubjectMeta> {
        self.volcanic_subject(id)
            .map(|s| s.to_meta())
            .or_else(|| self.orogen_subject(id).map(|s| s.to_meta()))
            .or_else(|| self.escarpment_subject(id).map(|s| s.to_meta()))
            .or_else(|| self.impact_subject(id).map(|s| s.to_meta()))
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
    /// Sample each newly constructed crest along its existing course.
    pub fn resolve(&mut self, spacing_m: f64) {
        self.resolve_edges(None, spacing_m);
    }
    /// Subdivide only crest edges intersecting `frame` (with a width collar).
    pub fn resolve_in_frame(&mut self, frame: Bounds, spacing_m: f64) {
        self.resolve_edges(Some(frame), spacing_m);
    }
    fn resolve_edges(&mut self, frame: Option<Bounds>, spacing_m: f64) {
        for form in &mut self.forms {
            if form.pinned
                || !matches!(
                    form.framework,
                    Some(Framework::Crests { .. })
                        | Some(Framework::Orogen { .. })
                        | Some(Framework::Sculpted { .. })
                )
                || form.ridges.edges.is_empty()
            {
                continue;
            }
            let form = Arc::make_mut(form);
            let stations = match &mut form.framework {
                Some(Framework::Crests { stations })
                | Some(Framework::Orogen { stations, .. })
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
            construction::framework(kernel, &mut primary, p, key, c.branching)?;
            for mut comp in primary.companions(p, key, c) {
                let comp_key = key ^ comp.id.0 as u64;
                construction::companion_framework(kernel, &mut comp, p, comp_key, c.branching)?;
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
            impacts: Default::default(),
        })
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "Refinement needs kernel, frame, outline, land, seed, structure, world, controls and ScaleContext; none derives from another"
    )]
    pub fn region(
        &self,
        _kernel: &dyn atlas_map::spatial::SpatialKernel,
        frame: Bounds,
        boundary: Option<&crate::spatial::Boundary>,
        _land: Option<&crate::continents::Continents>,
        seed: u64,
        _structure: &Structure,
        _world: crate::scale::WorldFrame,
        controls: FormControls,
        ctx: crate::scale::ScaleContext,
    ) -> Result<Self, String> {
        // Inherit parent landforms intersecting `frame` and grow regional dendritic spurs
        // along crested ranges; all secondary regional ranges, hills, escarpments, mesas,
        // outcrops, volcanoes, and impact craters are localized through `resolve_orogens`,
        // `resolve_escarpments`, `resolve_volcanics`, and `resolve_impacts`.
        let forms: Vec<Arc<Form>> = self
            .forms
            .iter()
            .filter(|f| intersects(f.support(), frame))
            .map(|f| -> Result<Arc<Form>, String> {
                if f.pinned
                    || !(matches!(f.kind, Shape::Range | Shape::Valley | Shape::Ledge))
                {
                    return Ok(f.clone());
                }
                let spur_width = (f.width * 0.35)
                    .min(ctx.span_m * 0.12)
                    .max(ctx.spacing_m * 2.);
                let spur_len = (f.length * 0.30)
                    .min(ctx.span_m * 0.24)
                    .max(spur_width * 1.5);
                let min_root_sep = (spur_width * 1.25).max(ctx.span_m * 0.04);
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
                    if room > spur_len * 0.35 && draw.unit([0., 0.]) < controls.density * 0.85 {
                        let along = f.ridges.incident(id).next().map_or(f.bearing, |edge| {
                            let a = f.ridges.nodes[&edge.from];
                            let b = f.ridges.nodes[&edge.to];
                            (b[1] - a[1]).atan2(b[0] - a[0])
                        });
                        let side = if side_toggle.is_multiple_of(2) {
                            1.
                        } else {
                            -1.
                        };
                        side_toggle += 1;
                        let angle = along + side * (0.85 + draw.unit([1., 0.]) * 0.55);
                        let steps: u8 = 3;
                        let root_station = local.node_station(id).map(|s| s * 0.88);
                        local.branch_spur(
                            Node { id, position: p },
                            (angle, room.min(spur_len) / f64::from(steps)),
                            draw.seed() as u32 as u64,
                            steps,
                            root_station,
                        );
                        branched_roots.push(p);
                    }
                }
                Ok(Arc::new(local))
            })
            .collect::<Result<_, _>>()?;

        Ok(Self {
            forms,
            volcanics: self.volcanics.clone(),
            orogens: self.orogens.clone(),
            escarpments: self.escarpments.clone(),
            impacts: self.impacts.clone(),
        })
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
