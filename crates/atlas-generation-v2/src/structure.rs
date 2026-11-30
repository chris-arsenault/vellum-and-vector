use crate::chance::{sampled_band, Chance, Walker};
use crate::{
    continents::Continents,
    spatial::{at, span, xy, Graph, Node, Point},
};
use atlas_map::{
    regions::polygon,
    spatial::{Overlay, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use serde::{Deserialize, Serialize};
use std::{f64::consts::PI, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Material {
    Shield,
    Sedimentary,
    Volcanic,
    Metamorphic,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Corridor {
    Fault,
    Suture,
    Rift,
    Margin,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Province {
    pub id: Id,
    #[serde(default)]
    pub pinned: bool,
    pub parent: Id,
    pub geometry: Geometry,
    pub center: Point,
    pub material: Material,
    pub bearing: f64,
    pub length: f64,
    pub corridors: Graph<Corridor>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Structure {
    pub provinces: Vec<Arc<Province>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StructureControls {
    pub orientation: f64,
    pub activity: f64,
    pub diversity: f64,
    pub spacing: f64,
}
impl Default for StructureControls {
    fn default() -> Self {
        Self {
            orientation: 0.4,
            activity: 0.5,
            diversity: 0.75,
            spacing: 0.3,
        }
    }
}

struct Belt {
    seed: u64,
    center: Point,
    radius: f64,
    bearing: f64,
}
impl Belt {
    fn point(&self, u: f64, v: f64) -> Point {
        let bend = 0.13 * sampled_band(self.seed, [u, 0.], 0.8, 0.01)
            + 0.06 * sampled_band(self.seed, [u, 0.], 0.37, 0.01);
        let (s, c) = self.bearing.sin_cos();
        [
            self.center[0] + self.radius * (c * u - s * (v + bend)),
            self.center[1] + self.radius * (s * u + c * (v + bend)),
        ]
    }
    fn stripe(&self, lo: f64, hi: f64) -> Geometry {
        let point = |i: usize, v| Position::XY(self.point(i as f64 / 12. - 1., v));
        let mut ring: Vec<_> = (0..=24)
            .map(|i| point(i, lo))
            .chain((0..=24).rev().map(|i| point(i, hi)))
            .collect();
        ring.push(ring[0]);
        Geometry::Polygon {
            coordinates: vec![ring],
        }
    }
}
pub(crate) fn walk(
    graph: &mut Graph<Corridor>,
    root: Node,
    vector: (f64, f64),
    seed: u64,
    kind: Corridor,
) {
    let (heading, step) = vector;
    if step <= 0. {
        return;
    }
    let mut walker = Walker {
        point: root.position,
        heading,
    };
    let drift = Chance::for_seed(seed, "structure.corridor.drift").about(&root.id.to_bytes());
    let mut last = root;
    for i in 0..6 {
        walker.advance(drift.signed([f64::from(i), 0.]) * 0.31, step);
        let next = Node {
            id: Id::v5(
                last.id,
                &[seed.to_be_bytes().as_slice(), &[i as u8, kind as u8]].concat(),
            ),
            position: walker.point,
        };
        graph.connect(last, next.clone(), kind);
        last = next;
    }
}
impl Structure {
    pub fn world(
        kernel: &dyn SpatialKernel,
        land: &Continents,
        seed: u64,
        controls: StructureControls,
    ) -> Result<Self, String> {
        if !controls.orientation.is_finite()
            || !(0.05..=1.).contains(&controls.spacing)
            || !(0.0..=1.).contains(&controls.diversity)
        {
            return Err("Invalid geological structure controls".into());
        }
        let mut provinces = vec![];
        for mass in &land.land {
            let bounds = kernel.bounds(&mass.geometry)?;
            let key = seed ^ (mass.id.0 as u64 >> 2);
            let bearing = controls.orientation
                + (Chance::for_seed(key, "structure.bearing").indexed(0) - 0.5) * PI * 0.85;
            let belt = Belt {
                center: at(bounds, 0.5, 0.5),
                radius: (bounds.2 - bounds.0).hypot(bounds.3 - bounds.1) * 0.65,
                seed: key,
                bearing,
            };
            let count = (2. / controls.spacing).ceil() as usize;
            for j in 0..count {
                let v = |k: usize| -1.25 + 2.5 * k as f64 / count as f64;
                let Some(shape) = kernel
                    .overlay(
                        &mass.geometry,
                        &belt.stripe(v(j), v(j + 1)),
                        Overlay::Intersection,
                    )?
                    .and_then(polygon)
                else {
                    continue;
                };
                if kernel.area(&shape)? <= 0. {
                    continue;
                }
                let center = xy(kernel.interior_position(&shape)?);
                let id = Id::v5(mass.id, &(j as u64).to_be_bytes());
                let length = belt.radius
                    * controls.spacing
                    * (0.7 + Chance::for_seed(key, "structure.length").indexed(j as u64));
                let material = if Chance::for_seed(key, "structure.volcanism").indexed(j as u64)
                    < controls.activity * 0.24
                {
                    Material::Volcanic
                } else if Chance::for_seed(key, "structure.shield").indexed(j as u64)
                    > controls.diversity
                {
                    Material::Shield
                } else {
                    match (Chance::for_seed(key, "structure.material").indexed(j as u64) * 4.)
                        .floor() as u8
                    {
                        0 => Material::Shield,
                        1 => Material::Sedimentary,
                        2 => Material::Metamorphic,
                        _ => Material::Volcanic,
                    }
                };
                let mut province = Province {
                    id,
                    pinned: false,
                    parent: mass.id,
                    geometry: shape,
                    center,
                    material,
                    bearing,
                    length,
                    corridors: Graph::default(),
                };
                let kind = [
                    Corridor::Fault,
                    Corridor::Suture,
                    Corridor::Rift,
                    Corridor::Margin,
                ][j % 4];
                for side in 0..2 {
                    let root = Node {
                        id: Id::v5(id, b"structural axis"),
                        position: center,
                    };
                    walk(
                        &mut province.corridors,
                        root,
                        (
                            bearing + PI * side as f64,
                            length * (0.55 + controls.activity) / 7.,
                        ),
                        key + j as u64 + side,
                        if side == 0 { kind } else { Corridor::Fault },
                    );
                }
                provinces.push(Arc::new(province));
            }
        }
        Ok(Self { provinces })
    }
    pub fn region(
        &self,
        kernel: &dyn SpatialKernel,
        window: (Bounds, Option<&crate::spatial::Boundary>),
        land: &Continents,
        seed: u64,
        controls: StructureControls,
    ) -> Result<Self, String> {
        let (bounds, boundary) = window;
        let mut provinces = vec![];
        if land.land.is_empty() {
            return Ok(Self { provinces });
        }
        let domain = kernel
            .union_all(
                &land
                    .land
                    .iter()
                    .map(|m| m.geometry.clone())
                    .collect::<Vec<_>>(),
            )?
            .ok_or("Missing regional land")?;
        let domain = if let Some(b) = boundary {
            let Some(area) = kernel
                .overlay(&domain, &b.geometry, Overlay::Intersection)?
                .and_then(polygon)
            else {
                return Ok(Self { provinces });
            };
            area
        } else {
            domain
        };
        for province in &self.provinces {
            if province.pinned {
                provinces.push(province.clone());
                continue;
            }
            let Some(shape) = kernel
                .clip_by_rect(&province.geometry, bounds)?
                .and_then(polygon)
            else {
                continue;
            };
            if kernel.area(&shape)? <= 0. {
                continue;
            }
            let Some(shape) = kernel
                .overlay(&shape, &domain, Overlay::Intersection)?
                .and_then(polygon)
            else {
                continue;
            };
            if kernel.area(&shape)? <= 0. {
                continue;
            }
            let mut p = (**province).clone();
            p.geometry = shape;
            p.center = xy(kernel.interior_position(&p.geometry)?);
            let room = match boundary {
                Some(b) => b.inside_distance(p.center)?,
                None => crate::spatial::edge_distance(bounds, p.center),
            };
            let length = span(bounds).min(room).min(p.length) * controls.spacing.sqrt();
            let root = Node {
                id: Id::v5(p.id, &seed.to_be_bytes()),
                position: p.center,
            };
            walk(
                &mut p.corridors,
                root,
                (
                    p.bearing + controls.orientation,
                    length * (0.55 + controls.activity) / 8.,
                ),
                seed,
                Corridor::Suture,
            );
            // A local terrane occupies a lobe inside the parent province. Cut the same
            // contact from the host rock so categorical membership stays unambiguous.
            let belt = Belt {
                seed: seed ^ (p.id.0 as u64 >> 2),
                center: p.center,
                radius: length * 0.55,
                bearing: p.bearing,
            };
            if length > 0. && controls.diversity > 0. {
                let zone = belt.stripe(-0.35, 0.35);
                let inclusion = kernel
                    .overlay(&p.geometry, &zone, Overlay::Intersection)?
                    .and_then(polygon);
                let remainder = kernel
                    .overlay(&p.geometry, &zone, Overlay::Difference)?
                    .and_then(polygon);
                if let (Some(geometry), Some(remainder)) = (inclusion, remainder) {
                    let center = xy(kernel.interior_position(&geometry)?);
                    let material = if Chance::for_seed(seed, "structure.terrane.material")
                        .indexed(p.id.0 as u64)
                        < controls.diversity
                    {
                        Material::Volcanic
                    } else {
                        p.material
                    };
                    let local = Province {
                        pinned: false,
                        id: Id::v5(
                            p.id,
                            &serde_json::to_vec(&(bounds, seed)).map_err(|e| e.to_string())?,
                        ),
                        parent: p.id,
                        geometry,
                        center,
                        material,
                        bearing: p.bearing + 0.18,
                        length,
                        corridors: Graph::default(),
                    };
                    provinces.push(Arc::new(local));
                    p.geometry = remainder;
                }
            }
            provinces.push(Arc::new(p));
        }
        Ok(Self { provinces })
    }
    pub fn adopt(
        &mut self,
        k: &dyn SpatialKernel,
        pins: &[Arc<Province>],
        land: &Continents,
    ) -> Result<(), String> {
        if pins.is_empty() {
            return Ok(());
        }
        let shapes = land
            .land
            .iter()
            .map(|m| m.geometry.clone())
            .collect::<Vec<_>>();
        let domain = k
            .union_all(&shapes)?
            .ok_or("A pinned province needs land")?;
        for pin in pins {
            if !atlas_map::regions::contains_outline(&domain, &pin.geometry, k)? {
                return Err(
                    "A pinned geological province would extend beyond the new coast".into(),
                );
            }
            let mut next = vec![];
            for p in &self.provinces {
                if p.id == pin.id {
                    continue;
                }
                if !k.relation(
                    &p.geometry,
                    &pin.geometry,
                    atlas_map::spatial::Predicate::Intersects,
                )? {
                    next.push(p.clone());
                    continue;
                }
                let Some(geometry) = k
                    .overlay(&p.geometry, &pin.geometry, Overlay::Difference)?
                    .and_then(atlas_map::regions::polygon)
                else {
                    continue;
                };
                let mut other = (**p).clone();
                if !k.covers_points(&geometry, &[Position::XY(p.center)])?[0] {
                    other.center = xy(k.interior_position(&geometry)?);
                }
                other.geometry = geometry;
                next.push(Arc::new(other));
            }
            next.push(pin.clone());
            self.provinces = next;
        }
        Ok(())
    }
}
