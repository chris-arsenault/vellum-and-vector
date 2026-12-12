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
        let refined = parent_forms
            .region(&k, frame, None, 13, &structure, controls, ctx)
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
mod local;
mod skeletons;
pub use construction::{volcanic_state, Framework};
use skeletons::dome;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Range,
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
            Self::Range | Self::Volcano | Self::Outcrop | Self::Ledge
        )
    }
    /// Relief carried on a network of crests whose heights vary from station to station.
    pub fn crested(self) -> bool {
        matches!(
            self,
            Self::Range | Self::Escarpment | Self::FoldBelt | Self::FaultBlocks | Self::Cuesta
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
    asymmetry: f64,
    pub height: f64,
    pub ridges: Graph<f64>,
    pub pinned: bool,
}
impl Form {
    pub fn support(&self) -> Bounds {
        if let Some(Framework::Platform { bounds, .. }) = &self.framework {
            return *bounds;
        }
        let radius = self.length.max(self.width) * (1. + 0.64 * self.asymmetry).max(1.35);
        let [x, y] = self.center;
        let mut b = Bounds(x - radius, y - radius, x + radius, y + radius);
        for &[x, y] in self.ridges.nodes.values() {
            b = Bounds(
                b.0.min(x - self.width * 1.35),
                b.1.min(y - self.width * 1.35),
                b.2.max(x + self.width * 1.35),
                b.3.max(y + self.width * 1.35),
            );
        }
        b
    }
    pub fn geometry(&self) -> Geometry {
        if let Some(Framework::Platform { outline, .. }) = &self.framework {
            return outline.clone();
        }
        if self.kind.linear() {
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
    pub fn contribution(&self, p: Point, index: &LineIndex) -> f64 {
        self.sample_profile(p, index, 1.)
    }
    pub(crate) fn sample_profile(&self, p: Point, index: &LineIndex, fidelity: f64) -> f64 {
        let (s, c) = self.bearing.sin_cos();
        let (dx, dy) = (p[0] - self.center[0], p[1] - self.center[1]);
        let along = (c * dx + s * dy) / self.length;
        let across = (-s * dx + c * dy) / self.width;
        let key = self.id.0 as u64;
        let grain = sampled_band(key, [dx, dy], self.width * 0.64, fidelity);
        if let Some(Framework::Crests { stations }) = &self.framework {
            let relief = index
                .sections(p, self.width * 1.5)
                .map(|(edge, d, t, normal)| {
                    let [a, b] = stations.get(&edge).copied().unwrap_or([0.66, 0.48]);
                    let station = crate::spatial::mix(a, b, crate::spatial::smooth(t));
                    let flank = if self.kind.tilted() {
                        crate::spatial::mix(
                            0.22,
                            1.,
                            crate::spatial::smooth(0.5 + normal / (self.width * 0.23)),
                        )
                    } else {
                        1.
                    };
                    let r = (d / (self.width * (0.45 + 0.63 * station) * flank)).abs();
                    station * (1. - r).max(0.).powf(1.52)
                })
                .fold(0., f64::max);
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
                * (1. + 0.25 * grain + 0.23 * folded + 0.12 * sub_rib + 0.045 * crag);
        }
        let r = if self.kind.linear() {
            index
                .nearest(p)
                .map_or(1., |(_, d)| d / (self.width * (1. + 0.30 * grain)))
        } else {
            let r = along.hypot(across);
            if r == 0. {
                0.
            } else {
                r / self.edge([along / r, across / r])
            }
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
                Shape::Range | Shape::FoldBelt | Shape::FaultBlocks | Shape::Cuesta => {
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
                Shape::CinderCone => {
                    (1. - r).powf(1.1) - 0.4 * crate::spatial::smooth((0.2 - r) / 0.05)
                }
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
            if let (Some(Framework::Crests { stations }), Some(base_s), Some(edge)) =
                (&mut self.framework, root_station, self.ridges.edges.last())
            {
                let next_s = base_s * (1. - 0.72 * f64::from(i + 1) / denom).max(0.24);
                stations.insert(edge.id, [prev_station.unwrap_or(base_s), next_s]);
                prev_station = Some(next_s);
            }
            last = node;
        }
    }
    fn node_station(&self, node_id: Id) -> Option<f64> {
        let Some(Framework::Crests { stations }) = &self.framework else {
            return None;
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
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Landforms {
    pub forms: Vec<Arc<Form>>,
}
impl Landforms {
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
        for form in &mut self.forms {
            if form.pinned || !matches!(form.framework, Some(Framework::Crests { .. })) {
                continue;
            }
            let form = Arc::make_mut(form);
            let Some(Framework::Crests { stations }) = &mut form.framework else {
                continue;
            };
            let graph = &mut form.ridges;
            for e in std::mem::take(&mut graph.edges) {
                let a = graph.nodes[&e.from];
                let b = graph.nodes[&e.to];
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = dx.hypot(dy);
                let step = spacing_m.max(form.width * 0.04).max(1.);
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
                    let bend = 0.07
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
            candidates.extend(primary.companions(p, key, c));
            candidates.push(primary);
        }
        let forms = construction::allocate(candidates, pins);
        Ok(Self { forms })
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "Refinement needs kernel, frame, outline, seed, structure, controls and ScaleContext; none derives from another"
    )]
    pub fn region(
        &self,
        kernel: &dyn atlas_map::spatial::SpatialKernel,
        frame: Bounds,
        boundary: Option<&crate::spatial::Boundary>,
        seed: u64,
        structure: &Structure,
        controls: FormControls,
        ctx: crate::scale::ScaleContext,
    ) -> Result<Self, String> {
        use crate::scale::ScaleBand;
        let (prom_lo, prom_hi, max_radius) = match ctx.band {
            ScaleBand::Country => (0.35, 0.65, ctx.span_m * 0.18),
            ScaleBand::Province => (0.14, 0.32, ctx.span_m * 0.16),
            ScaleBand::Local => (0.05, 0.14, ctx.span_m * 0.15),
            _ => (0.12, 0.28, ctx.span_m * 0.16),
        };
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
                let min_root_sep = (spur_width * 1.6).max(ctx.span_m * 0.06);
                let mut local = (**f).clone();
                let mut branched_roots: Vec<Point> = Vec::new();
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
                        let side = if draw.unit([2., 0.]) < 0.5 { 1. } else { -1. };
                        let angle = along + side * (0.65 + draw.unit([1., 0.]) * 0.75);
                        let steps: u8 = if parallel {
                            2
                        } else if ctx.band == ScaleBand::Country {
                            3
                        } else {
                            4
                        };
                        let root_station =
                            local
                                .node_station(id)
                                .map(|s| if parallel { s * 0.62 } else { s });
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

        let mut candidates: Vec<Form> = Vec::new();
        let regional_controls = FormControls {
            prominence: controls.prominence * 0.5 * (prom_lo + prom_hi),
            ..controls
        };
        for p in &structure.provinces {
            if p.crust.item().marine {
                continue;
            }
            let is_new_subprovince = structure
                .provinces
                .iter()
                .any(|parent| parent.id == p.parent);
            let p_draw = Chance::for_seed(seed, "landform.regional").about(&p.id.to_bytes());
            if is_new_subprovince && p_draw.unit([0., 0.]) < controls.density {
                let mut local = Form::new(p, p_draw.seed() as u32 as u64, regional_controls);
                local.length = local.length.min(max_radius * 1.4).max(ctx.spacing_m * 3.);
                local.width = local.width.min(max_radius).max(ctx.spacing_m * 1.5);
                local.height = controls.prominence * p_draw.between([1., 0.], [prom_lo, prom_hi]);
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
                        for mut comp in
                            local.companions(p, p_draw.seed() as u32 as u64, regional_controls)
                        {
                            comp.length = comp.length.min(max_radius).max(ctx.spacing_m * 2.);
                            comp.width = comp.width.min(max_radius * 0.8).max(ctx.spacing_m * 1.5);
                            let c_room = match boundary {
                                Some(b) => b.inside_distance(comp.center)?,
                                None => edge_distance(frame, comp.center),
                            };
                            if c_room > comp.length.max(comp.width) * 1.55 {
                                let comp_key = (p_draw.seed() as u32 as u64) ^ (comp.id.0 as u64);
                                construction::framework(kernel, &mut comp, p, comp_key)?;
                                candidates.push(comp);
                            }
                        }
                        candidates.push(local);
                    }
                }
            }

            // Secondary regional landforms on open un-featured ground inside terrestrial provinces.
            let Some(clipped) = kernel
                .clip_by_rect(&p.geometry, frame)?
                .and_then(atlas_map::regions::polygon)
            else {
                continue;
            };
            let area = kernel.area(&clipped)?;
            let min_area_m2 = ctx.least_region_km2 * 1e6 * 2.5;
            if area < min_area_m2 {
                continue;
            }
            let mask = kernel.prepare_area(&clipped)?;
            let clip_bounds = kernel.bounds(&clipped)?;
            let target_count =
                ((area / (ctx.span_m * ctx.span_m * 0.22)).sqrt().ceil() as usize).clamp(1, 3);
            let clear_radius = (ctx.span_m * 0.14).max(ctx.spacing_m * 6.);
            for k in 0..target_count {
                let site = p_draw.nth(10 + k as i32);
                if site.unit([0., 0.]) >= controls.density * 0.85 {
                    continue;
                }
                let mut picked = None;
                for attempt in 0..14 {
                    let q = crate::spatial::at(
                        clip_bounds,
                        site.unit([attempt as f64, 1.]),
                        site.unit([attempt as f64, 2.]),
                    );
                    if !mask.covers(&Geometry::Point {
                        coordinates: Position::XY(q),
                    })? {
                        continue;
                    }
                    let too_close = forms.iter().any(|f| {
                        (f.center[0] - q[0]).hypot(f.center[1] - q[1])
                            < (f.width.min(max_radius) + clear_radius * 0.5)
                    }) || candidates
                        .iter()
                        .any(|f| (f.center[0] - q[0]).hypot(f.center[1] - q[1]) < clear_radius);
                    if !too_close {
                        picked = Some(q);
                        break;
                    }
                }
                let Some(center) = picked else {
                    continue;
                };
                let radius = (ctx.span_m * site.between([3., 0.], [0.045, 0.12]))
                    .min(max_radius)
                    .max(ctx.spacing_m * 2.5);
                let room = match boundary {
                    Some(b) => b.inside_distance(center)?,
                    None => edge_distance(frame, center),
                };
                if room <= radius * 1.45 {
                    continue;
                }
                let kind = Self::regional_secondary_shape(p.crust, site);
                let id = Id::v5(
                    p.id,
                    &[b"regional secondary".as_slice(), &(k as u64).to_be_bytes()].concat(),
                );
                let height = controls.prominence * site.between([4., 0.], [prom_lo, prom_hi]);
                let length = radius
                    * if kind.linear() {
                        site.between([5., 0.], [1.3, 2.1])
                    } else {
                        1.
                    };
                let width = radius
                    * if kind.linear() {
                        site.between([6., 0.], [0.35, 0.65])
                    } else {
                        site.between([6., 0.], [0.7, 1.1])
                    };
                let bearing = p.bearing + site.signed([7., 0.]) * 0.85;
                let mut form = Form {
                    framework: None,
                    id,
                    kind,
                    center,
                    bearing,
                    length,
                    width,
                    asymmetry: controls.asymmetry,
                    height,
                    ridges: Graph::default(),
                    pinned: false,
                };
                if kind.linear() {
                    let root = Node {
                        id,
                        position: center,
                    };
                    let steps = 3u8;
                    for dir in 0..2 {
                        form.branch(
                            root.clone(),
                            bearing + dir as f64 * PI,
                            (length * 0.5) / f64::from(steps),
                            (site.seed() as u32 as u64) ^ dir as u64,
                            steps,
                        );
                    }
                }
                construction::framework(kernel, &mut form, p, site.seed() as u32 as u64)?;
                candidates.push(form);
            }
        }
        let allocated = construction::allocate(candidates, &forms);
        Ok(Self { forms: allocated })
    }

    fn regional_secondary_shape(crust: Crust, site: Chance) -> Shape {
        let r = site.unit([8., 0.]);
        match crust {
            Crust::Volcanic => {
                if r < 0.45 {
                    Shape::CinderCone
                } else if r < 0.75 {
                    Shape::Volcano
                } else {
                    Shape::Escarpment
                }
            }
            Crust::Sedimentary => {
                if r < 0.35 {
                    Shape::Cuesta
                } else if r < 0.7 {
                    Shape::Mesa
                } else {
                    Shape::Escarpment
                }
            }
            Crust::Shield => {
                if r < 0.45 {
                    Shape::Inselberg
                } else if r < 0.8 {
                    Shape::StructuralDome
                } else {
                    Shape::Escarpment
                }
            }
            Crust::Metamorphic => {
                if r < 0.45 {
                    Shape::Range
                } else if r < 0.75 {
                    Shape::FoldBelt
                } else {
                    Shape::Escarpment
                }
            }
            _ => Shape::Inselberg,
        }
    }
}
