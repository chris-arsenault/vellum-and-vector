use crate::chance::{sampled_band, Chance, Walker};
use crate::{
    spatial::{edge_distance, intersects, Graph, LineIndex, Node, Point},
    structure::{Corridor, Material, Province, Structure},
};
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
            return self.height * relief * (1. + 0.25 * grain + 0.23 * folded);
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
        let mut walker = Walker {
            point: root.position,
            heading: bearing,
        };
        let drift = Chance::for_seed(seed, "landform.ridge.drift").about(&root.id.to_bytes());
        let mut last = root;
        for i in 0..steps {
            walker.advance(drift.signed([f64::from(i), 0.]) * 0.4, step);
            let id = Id::v5(last.id, &[seed.to_le_bytes().as_slice(), &[i]].concat());
            let node = Node {
                id,
                position: walker.point,
            };
            self.ridges.connect(
                last,
                node.clone(),
                1. - 0.55 * f64::from(i) / f64::from(steps),
            );
            last = node;
        }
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
                Corridor::Margin if province.material == Material::Volcanic => {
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
    fn shape(material: Material, corridor: Option<Corridor>, seed: u64, rarity: f64) -> Shape {
        use Shape::*;
        let draw = Chance::for_seed(seed, "landform.kind");
        let roll = draw.indexed(0);
        let options: &[(Shape, f64)] = match (corridor, material) {
            (Some(Corridor::Margin), _) => &[(Range, 1.)],
            (Some(Corridor::Suture), Material::Sedimentary) => &[(FoldBelt, 0.7), (Range, 0.3)],
            (Some(Corridor::Suture), _) => &[(Range, 0.65), (FoldBelt, 0.35)],
            (Some(Corridor::Rift), _) => &[(Valley, 0.45), (FaultBlocks, 0.55)],
            (Some(Corridor::Fault), _) => &[(Escarpment, 0.45), (FaultBlocks, 0.35), (Range, 0.2)],
            (None, _) if draw.indexed(1) < rarity * 0.2 => &[(Crater, 1.)],
            (None, Material::Volcanic) => &[
                (Caldera, 0.12 + 0.5 * rarity),
                (Volcano, 0.35),
                (ShieldVolcano, 0.25),
                (LavaPlateau, 0.3),
            ],
            (None, Material::Sedimentary) => {
                &[(Basin, 0.4), (Cuesta, 0.3), (Valley, 0.15), (Plateau, 0.15)]
            }
            (None, Material::Shield) => &[
                (Plateau, 0.45),
                (StructuralDome, 0.3),
                (Basin, 0.15),
                (Escarpment, 0.1),
            ],
            (None, Material::Metamorphic) => {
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
        let kind = Self::shape(p.material, corridor, seed, c.rarity);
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
    pub fn resolve(
        &mut self,
        scale: crate::scale::Scale,
        local: Option<crate::geology::LocalScale>,
    ) {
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
                let step = scale.spacing(local).max(form.width * 0.15);
                let n = (len / step).ceil() as usize;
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
            if p.material.marine() {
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
    pub fn region(
        &self,
        frame: Bounds,
        boundary: Option<&crate::spatial::Boundary>,
        seed: u64,
        structure: &Structure,
        controls: FormControls,
    ) -> Result<Self, String> {
        let mut forms: Vec<_> = self
            .forms
            .iter()
            .filter(|f| intersects(f.support(), frame))
            .map(|f| -> Result<Arc<Form>, String> {
                if f.pinned
                    || !matches!(
                        f.kind,
                        Shape::Range | Shape::Valley | Shape::Escarpment | Shape::Ledge
                    )
                {
                    return Ok(f.clone());
                }
                let mut local = (**f).clone();
                for (&id, &p) in &f.ridges.nodes {
                    let room = match boundary {
                        Some(b) => b.inside_distance(p)?,
                        None => edge_distance(frame, p),
                    } - f.width * 1.35;
                    let draw = Chance::for_seed(seed, "regional spur")
                        .about(&frame.0.to_le_bytes())
                        .about(&frame.1.to_le_bytes())
                        .about(&frame.2.to_le_bytes())
                        .about(&frame.3.to_le_bytes())
                        .about(&id.to_bytes());
                    if room > 0. && draw.unit([0., 0.]) < controls.density {
                        let along = f.ridges.incident(id).next().map_or(f.bearing, |edge| {
                            let a = f.ridges.nodes[&edge.from];
                            let b = f.ridges.nodes[&edge.to];
                            (b[1] - a[1]).atan2(b[0] - a[0])
                        });
                        local.branch(
                            Node { id, position: p },
                            along + draw.signed([1., 0.]) * 1.5,
                            room.min(f.length) / 8.,
                            draw.seed() as u32 as u64,
                            3,
                        );
                    }
                }
                Ok(Arc::new(local))
            })
            .collect::<Result<_, _>>()?;
        for (i, p) in structure.provinces.iter().enumerate() {
            if structure
                .provinces
                .iter()
                .any(|parent| parent.id == p.parent)
                && Chance::for_seed(seed, "landform.regional.density").indexed(i as u64)
                    < controls.density
            {
                let local = Form::new(p, seed + i as u64, controls);
                if forms.iter().any(|f| f.id == local.id) {
                    continue;
                }
                let room = match boundary {
                    Some(b) => b.inside_distance(local.center)?,
                    None => edge_distance(frame, local.center),
                };
                if room > local.length.max(local.width) * 1.35 {
                    for form in local.companions(p, seed + i as u64, controls) {
                        let room = match boundary {
                            Some(b) => b.inside_distance(form.center)?,
                            None => edge_distance(frame, form.center),
                        };
                        if room > form.length.max(form.width) * 1.65 {
                            forms.push(Arc::new(form));
                        }
                    }
                    forms.push(Arc::new(local));
                }
            }
        }
        Ok(Self { forms })
    }
}
