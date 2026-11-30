use crate::chance::{sampled_band, Chance, Walker};
use crate::{
    spatial::{edge_distance, intersects, Graph, LineIndex, Node, Point},
    structure::{Material, Province, Structure},
};
use atlas_map::{Bounds, Geometry, Id, Position};
use serde::{Deserialize, Serialize};
use std::{f64::consts::PI, sync::Arc};
mod local;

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
}
impl Shape {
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
        }
    }
    fn linear(self) -> bool {
        matches!(
            self,
            Self::Range | Self::Valley | Self::Escarpment | Self::Ledge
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
        let (s, c) = self.bearing.sin_cos();
        let (dx, dy) = (p[0] - self.center[0], p[1] - self.center[1]);
        let along = (c * dx + s * dy) / self.length;
        let across = (-s * dx + c * dy) / self.width;
        let key = self.id.0 as u64;
        let grain = sampled_band(key, p, self.width * 0.64, 1.);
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
        let peak = (1. - r).powi(2);
        let rim = (-(r - 0.55).powi(2) / 0.018).exp() * (1. - r);
        self.height
            * match self.kind {
                Shape::Range => {
                    peak * (0.72
                        + 0.35 * grain
                        + 0.20 * sampled_band(key ^ 995, p, self.width * 0.21, 1.))
                }
                Shape::Valley => -peak,
                Shape::Escarpment => peak * crate::spatial::smooth(1. + across * 5.),
                Shape::Plateau => crate::spatial::smooth((1. - r) * 3.2) * (0.86 + 0.12 * grain),
                Shape::Basin => -(1. - r * r).powi(2),
                Shape::Volcano => peak,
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
    fn new(p: &Province, seed: u64, c: FormControls) -> Self {
        let roll = Chance::for_seed(seed, "landform.kind").indexed(0);
        let kind = match (p.material, roll) {
            (_, v) if v < c.rarity * 0.20 => Shape::Crater,
            (Material::Volcanic, v) if v < 0.12 + c.rarity * 0.65 => Shape::Caldera,
            (Material::Volcanic, _) => Shape::Volcano,
            (Material::Sedimentary, v) if v < 0.55 => Shape::Basin,
            (Material::Sedimentary, _) => Shape::Valley,
            (Material::Shield, v) if v < 0.45 => Shape::Plateau,
            (_, v) if v > 0.83 => Shape::Escarpment,
            _ => Shape::Range,
        };
        let id = Id::v5(p.id, b"primary landform");
        let axis = p.corridors.edges.first().map_or(p.bearing, |edge| {
            let a = p.corridors.nodes[&edge.from];
            let b = p.corridors.nodes[&edge.to];
            (b[1] - a[1]).atan2(b[0] - a[0])
        });
        let mut form = Self {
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
        if kind.linear() {
            let root = Node {
                id,
                position: p.center,
            };
            for i in 0..2 {
                form.branch(
                    root.clone(),
                    axis + i as f64 * PI,
                    form.length / 6.,
                    seed + i,
                    5,
                );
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
                    p.bearing
                        + (Chance::for_seed(seed, "landform.branch.angle").indexed(i) - 0.5) * PI,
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
    pub fn world(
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
        let mut forms = pins.to_vec();
        for p in &structure.provinces {
            let key = seed ^ (p.id.0 as u64 >> 2);
            if Chance::for_seed(key, "landform.density").indexed(0) > c.density
                || pins
                    .iter()
                    .any(|f| f.id == Id::v5(p.id, b"primary landform"))
            {
                continue;
            }
            forms.push(Arc::new(Form::new(p, key, c)));
        }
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
                if f.pinned || !f.kind.linear() {
                    return Ok(f.clone());
                }
                let mut local = (**f).clone();
                for (&id, &p) in &f.ridges.nodes {
                    let room = match boundary {
                        Some(b) => b.inside_distance(p)?,
                        None => edge_distance(frame, p),
                    } - f.width * 1.35;
                    if room > 0. {
                        local.branch(
                            Node { id, position: p },
                            f.bearing + 1.,
                            room.min(f.length) / 8.,
                            seed ^ (id.0 as u64 >> 2),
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
                let room = match boundary {
                    Some(b) => b.inside_distance(local.center)?,
                    None => edge_distance(frame, local.center),
                };
                if room > local.length.max(local.width) * 1.35 {
                    forms.push(Arc::new(local));
                }
            }
        }
        Ok(Self { forms })
    }
}
