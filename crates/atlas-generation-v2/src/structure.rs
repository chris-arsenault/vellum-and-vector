use crate::chance::{sampled_band, Chance};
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
    ShelfSediment,
    OceanBasalt,
    MarineSediment,
}
impl Material {
    pub fn marine(self) -> bool {
        matches!(
            self,
            Self::ShelfSediment | Self::OceanBasalt | Self::MarineSediment
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    #[serde(default)]
    pub belts: Vec<Arc<TectonicBelt>>,
}
mod tectonics;
pub use tectonics::{BeltKind, TectonicBelt};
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

impl Province {
    fn terrane_material(
        &self,
        setting: Corridor,
        controls: StructureControls,
        draw: Chance,
    ) -> Material {
        if draw.unit([1., 0.]) >= controls.diversity {
            return self.material;
        }
        match setting {
            Corridor::Suture => Material::Metamorphic,
            Corridor::Rift if draw.unit([2., 0.]) < controls.activity => Material::Volcanic,
            Corridor::Rift => Material::Sedimentary,
            _ => self.material,
        }
    }
}

mod crust;

struct Belt {
    sampling: crate::scale::Scale,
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
        let reach = 2. * self.radius.max(1.);
        let count = (reach / self.sampling.trace_step(reach, 24.)).ceil() as usize;
        let point = |i: usize, v| Position::XY(self.point(2. * i as f64 / count as f64 - 1., v));
        let mut ring: Vec<_> = (0..=count)
            .map(|i| point(i, lo))
            .chain((0..=count).rev().map(|i| point(i, hi)))
            .collect();
        ring.push(ring[0]);
        Geometry::Polygon {
            coordinates: vec![ring],
        }
    }
}

impl Structure {
    /// Refinement ordinarily reuses the parent's rock partition. A newly declared island
    /// introduces dry ground where that parent has only marine substrate.
    pub(crate) fn regional_islands(
        &mut self,
        k: &dyn SpatialKernel,
        land: &Continents,
        seed: u64,
        settings: &crate::geology::Settings,
    ) -> Result<(), String> {
        let mut added = vec![];
        for mass in &land.land {
            if settings
                .instructions
                .declarations
                .iter()
                .any(|d| d.outcome == crate::intent::GeographicOutcome::Island && d.id == mass.id)
            {
                crust::compose(
                    k,
                    mass,
                    seed,
                    settings.structure,
                    settings.scale,
                    &mut added,
                )?;
            }
        }
        self.adopt(k, &added, land)
    }
    pub fn world(
        kernel: &dyn SpatialKernel,
        frame: Bounds,
        land: &Continents,
        seed: u64,
        controls: StructureControls,
    ) -> Result<Self, String> {
        Self::at_scale(
            kernel,
            crate::scale::WorldFrame {
                bounds: frame,
                geography: None,
            },
            land,
            seed,
            controls,
            Default::default(),
        )
    }
    pub fn at_scale(
        kernel: &dyn SpatialKernel,
        world: crate::scale::WorldFrame,
        land: &Continents,
        seed: u64,
        controls: StructureControls,
        scale: crate::scale::Scale,
    ) -> Result<Self, String> {
        if !controls.orientation.is_finite()
            || !(0.05..=1.).contains(&controls.spacing)
            || !(0.0..=1.).contains(&controls.diversity)
        {
            return Err("Invalid geological structure controls".into());
        }
        let mut provinces = vec![];
        for mass in &land.land {
            crust::compose(kernel, mass, seed, controls, scale, &mut provinces)?;
        }
        let belts = tectonics::compose(kernel, world, land, &mut provinces, seed, controls)?;
        Ok(Self { provinces, belts })
    }
    pub fn region(
        &self,
        kernel: &dyn SpatialKernel,
        window: (Bounds, Option<&crate::spatial::Boundary>),
        land: &Continents,
        seed: u64,
        controls: StructureControls,
    ) -> Result<Self, String> {
        self.region_at_scale(kernel, window, land, seed, (controls, Default::default()))
    }
    pub fn region_at_scale(
        &self,
        kernel: &dyn SpatialKernel,
        window: (Bounds, Option<&crate::spatial::Boundary>),
        land: &Continents,
        seed: u64,
        (controls, sampling): (StructureControls, crate::scale::Scale),
    ) -> Result<Self, String> {
        let (bounds, boundary) = window;
        let mut provinces = vec![];
        let belts = self
            .belts
            .iter()
            .filter(|b| crate::spatial::intersects(b.support(), bounds))
            .cloned()
            .collect();
        for p in self.provinces.iter().filter(|p| p.material.marine()) {
            if crate::spatial::intersects(kernel.bounds(&p.geometry)?, bounds) {
                provinces.push(p.clone());
            }
        }
        if land.land.is_empty() {
            return Ok(Self { provinces, belts });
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
                return Ok(Self { provinces, belts });
            };
            area
        } else {
            domain
        };
        for province in self.provinces.iter().filter(|p| !p.material.marine()) {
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
            let local_draw = Chance::for_seed(seed, "regional contact").about(&p.id.to_bytes());
            let setting = p
                .corridors
                .edges
                .first()
                .map_or(Corridor::Fault, |e| e.attribute);
            let local_bearing =
                p.bearing + controls.orientation + local_draw.signed([0., 0.]) * 0.65;
            // A local terrane occupies a lobe inside the parent province. Cut the same
            // contact from the host rock so categorical membership stays unambiguous.
            let belt = Belt {
                sampling,
                seed: seed ^ (p.id.0 as u64 >> 2),
                center: p.center,
                radius: length * 0.55,
                bearing: local_bearing,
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
                    let material = p.terrane_material(setting, controls, local_draw);
                    let local_id = Id::v5(
                        p.id,
                        &serde_json::to_vec(&(bounds, seed, sampling.level))
                            .map_err(|e| e.to_string())?,
                    );
                    let root = Node {
                        id: Id::v5(local_id, b"contact"),
                        position: center,
                    };
                    let corridors = crust::crustal_trace(
                        kernel,
                        &geometry,
                        root,
                        (local_bearing, length * (0.55 + controls.activity) / 12.),
                        local_draw,
                        setting,
                    )?;
                    let local = Province {
                        pinned: false,
                        id: local_id,
                        parent: p.id,
                        geometry,
                        center,
                        material,
                        bearing: local_bearing,
                        length,
                        corridors,
                    };
                    provinces.push(Arc::new(local));
                    p.geometry = remainder;
                }
            }
            provinces.push(Arc::new(p));
        }
        Ok(Self { provinces, belts })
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
        let domain = if shapes.is_empty() {
            None
        } else {
            k.union_all(&shapes)?
        };
        for pin in pins {
            let fits = match (&domain, pin.material.marine()) {
                (None, marine) => marine,
                (Some(land), true) => k
                    .overlay(&pin.geometry, land, Overlay::Intersection)?
                    .and_then(polygon)
                    .is_none(),
                (Some(land), false) => {
                    atlas_map::regions::contains_outline(land, &pin.geometry, k)?
                }
            };
            if !fits {
                return Err("A pinned geological province crosses its required shoreline".into());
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
