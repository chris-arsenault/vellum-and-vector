//! Ecology owns substrate, habitat, living cover and natural opportunities separately.
use crate::{
    chance::Chance,
    continents::lobe,
    elevation::Terrain,
    spatial::{at, span, xy, Point},
    stage::ProcessFeature,
    structure::Material,
};
use atlas_map::{
    regions::{as_geometry, polygon, rectangle},
    spatial::{AreaMask, Overlay, Predicate, SpatialIndex, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use atlas_publication::identity::Lineage;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::rc::Rc;

mod cover;
mod habitats;
mod resources;
mod soils;
pub use cover::*;
pub use habitats::*;
pub use resources::*;
pub use soils::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    World,
    Region,
    City,
    Street,
    Ground,
}
impl Detail {
    fn metric(self) -> bool {
        matches!(self, Self::Street | Self::Ground)
    }
}
#[derive(Clone, Copy, Default)]
pub struct Atmosphere {
    pub mean_c: f64,
    pub annual_mm: f64,
    pub aridity: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupportKind {
    River,
    Lake,
    Floodplain,
    GlacialTill,
    Alluvium,
    ShoreDeposit,
    Ice,
    Spring,
    Fire,
    Aurora,
    Pressure,
    Greenwood,
    Salt,
    Veil,
    Hallowed,
    Confluence,
    Exclusion,
}
#[derive(Clone)]
pub struct Support {
    pub id: Id,
    pub kind: SupportKind,
    pub geometry: Geometry,
    pub width_m: f64,
    pub strength: f64,
}
pub struct Domain<'a> {
    k: &'a dyn SpatialKernel,
    terrain: &'a Terrain,
    detail: Detail,
    lineage: Lineage,
    frame: Bounds,
    outline: Geometry,
    dry: Option<Rc<dyn AreaMask>>,
    supports: &'a [Support],
    heights: crate::elevation::Evaluator<'a>,
    rocks: crate::structure::ProvinceLocator<'a>,
    materials: Vec<Material>,
    climate: &'a dyn Fn(Point) -> Result<Atmosphere, String>,
}
impl<'a> Domain<'a> {
    pub fn new(
        k: &'a dyn SpatialKernel,
        t: &'a Terrain,
        detail: Detail,
        lineage: Lineage,
        supports: &'a [Support],
        climate: &'a dyn Fn(Point) -> Result<Atmosphere, String>,
    ) -> Result<Self, String> {
        let frame = t.frame;
        let outline = t
            .footprint
            .as_ref()
            .map(as_geometry)
            .unwrap_or_else(|| rectangle(frame));
        let wrap = t.coordinates().width();
        let land = wrap
            .map(|w| t.continents.in_chart(k, frame, w, true))
            .transpose()?;
        let land = land.as_ref().unwrap_or(&t.continents);
        // Landmasses are mostly separate pieces of land: they are dissolved only where they
        // meet (copies across a wrapping seam), each cut to the frame, and to a footprint
        // only where the map has one.
        let mut pieces = Vec::new();
        for m in &land.land {
            if let Some(g) = k.clip_by_rect(&m.geometry, frame)?.and_then(polygon) {
                pieces.extend(atlas_map::regions::parts(&g));
            }
        }
        let mut area = crate::spatial::gather(k, pieces)?;
        if let (Some(g), Some(_)) = (area.as_ref(), t.footprint.as_ref()) {
            area = k
                .overlay(g, &outline, Overlay::Intersection)?
                .and_then(polygon);
        }
        let lakes: Vec<_> = supports
            .iter()
            .filter(|s| s.kind == SupportKind::Lake)
            .map(|s| s.geometry.clone())
            .collect();
        if !lakes.is_empty() {
            if let (Some(water), Some(g)) = (k.union_all(&lakes)?, area.as_ref()) {
                area = k.overlay(g, &water, Overlay::Difference)?.and_then(polygon);
            }
        }
        let dry = area.as_ref().map(|g| k.prepare_area(g)).transpose()?;
        Ok(Self {
            k,
            terrain: t,
            frame,
            outline,
            dry,
            supports,
            detail,
            lineage,
            rocks: crate::structure::ProvinceLocator::new(k, &t.structure.provinces)?
                .wrapping(t.coordinates()),
            heights: t.evaluator(k)?,
            materials: t.structure.provinces.iter().map(|p| p.material).collect(),
            climate,
        })
    }
    /// The dry part of `g`: `g` itself where dry ground holds all of it, else cut to it.
    fn dry(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        let Some(dry) = self.dry.as_ref() else {
            return Ok(None);
        };
        if dry.covers(g)? {
            return Ok(Some(g.clone()));
        }
        Ok(dry.intersection(g)?.and_then(polygon))
    }
    fn capture(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        let shape = atlas_publication::features::chart::working(
            g,
            self.frame,
            self.terrain.coordinates().width(),
            self.k,
        )?;
        self.k.overlay(&shape, &self.outline, Overlay::Intersection)
    }
    fn environment(&self, p: Point) -> Result<Site, String> {
        let resolution = self
            .terrain
            .sampling_metres
            .unwrap_or(span(self.frame) * 0.005)
            .max(0.1);
        let z = self.heights.height(p, resolution)?;
        let h = resolution.min(span(self.frame) * 0.08);
        let x = self.heights.height([p[0] + h, p[1]], resolution)?;
        let y = self.heights.height([p[0], p[1] + h], resolution)?;
        let rock = self
            .rocks
            .at(p)?
            .map(|i| self.materials[i])
            .unwrap_or(Material::Shield);
        let air = (self.climate)(p)?;
        if ![air.mean_c, air.annual_mm, air.aridity]
            .iter()
            .all(|v| v.is_finite())
        {
            return Err("Ecology requires finite climate samples".into());
        }
        Ok(Site {
            rock,
            z,
            slope: (z - x).hypot(z - y) / h,
            air,
        })
    }
    fn support_shape(&self, s: &Support, extra: f64) -> Result<Option<Geometry>, String> {
        if matches!(
            s.geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        ) && extra <= 0.
        {
            return self.capture(&s.geometry);
        }
        let radius = (s.width_m * 0.5 + extra).max(0.25);
        Ok(self
            .k
            .buffer(&s.geometry, radius)?
            .map(|g| self.capture(&g))
            .transpose()?
            .flatten())
    }
    fn id(&self, role: &str, i: usize) -> Id {
        self.lineage.own(role, &i.to_string())
    }
    fn spacing(&self, count: f64) -> f64 {
        (span(self.frame) / count).max(1.)
    }
}
#[derive(Clone, Copy)]
struct Site {
    rock: Material,
    z: f64,
    slope: f64,
    air: Atmosphere,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Patch<T> {
    pub id: Id,
    pub source: Option<Id>,
    pub geometry: Geometry,
    pub value: T,
    pub scale_m: f64,
    pub seed: u64,
    pub pinned: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Zone<T> {
    pub id: Id,
    pub geometry: Geometry,
    pub kind: T,
}
pub struct PatchQuery<'a, T> {
    patches: &'a [Patch<T>],
    index: Box<dyn SpatialIndex + 'a>,
}
impl<'a, T> PatchQuery<'a, T> {
    fn new(k: &'a dyn SpatialKernel, patches: &'a [Patch<T>]) -> Result<Self, String> {
        let shapes: Vec<_> = patches.iter().map(|s| s.geometry.clone()).collect();
        Ok(Self {
            patches,
            index: k.index(&shapes)?,
        })
    }
    /// Later detail patches overlay their pinned parent background. Author locks win independently.
    fn patch(&self, p: Point) -> Result<Option<&'a Patch<T>>, String> {
        let [x, y] = p;
        let matches = self.index.distances(Bounds(x, y, x, y), Position::XY(p))?;
        Ok(matches
            .into_iter()
            .filter(|(_, dist)| *dist == 0.)
            .max_by_key(|(i, _)| (self.patches[*i].pinned, *i))
            .map(|(i, _)| &self.patches[i]))
    }
}
fn inherited<T: Clone>(d: &Domain<'_>, parent: &[Patch<T>]) -> Result<Vec<Patch<T>>, String> {
    let mut result = vec![];
    for patch in parent {
        if let Some(geometry) = d
            .capture(&patch.geometry)?
            .map(|g| d.dry(&g))
            .transpose()?
            .flatten()
        {
            result.push(Patch {
                geometry,
                ..patch.clone()
            });
        }
    }
    Ok(result)
}
fn finite_controls(values: &[f64]) -> Result<(), String> {
    if values.iter().all(|v| (0.0..=1.).contains(v)) {
        Ok(())
    } else {
        Err("Ecology controls must be between zero and one".into())
    }
}
fn perturb(seed: u64, p: Point, scale: f64) -> f64 {
    crate::chance::sampled_band(seed, p, scale.max(1.), 0.)
}
fn feature<T: Serialize>(p: &Patch<T>, layer: &'static str, kind: &str) -> ProcessFeature {
    ProcessFeature {
        id: p.id,
        layer,
        kind: kind.into(),
        geometry: p.geometry.clone(),
        attributes: json!({"source":p.source,"character":p.value,"scaleMetres":p.scale_m,"pinned":p.pinned}),
    }
}
fn cells(d: &Domain<'_>, seed: u64, count: f64) -> Result<Vec<Geometry>, String> {
    if d.dry.is_none() {
        return Ok(vec![]);
    }
    let spacing = d.spacing(count);
    let nx = ((d.frame.2 - d.frame.0) / spacing).ceil() as usize;
    let ny = ((d.frame.3 - d.frame.1) / spacing).ceil() as usize;
    let dx = Chance::for_seed(seed, "soil nuclei east");
    let dy = Chance::for_seed(seed, "soil nuclei north");
    let sites: Vec<_> = (0..nx * ny)
        .map(|i| {
            let col = i % nx;
            let row = i / nx;
            let key = [col as f64, row as f64];
            Position::XY(at(
                d.frame,
                (col as f64 + dx.between(key, [0.08, 0.92])) / nx as f64,
                (row as f64 + dy.between(key, [0.08, 0.92])) / ny as f64,
            ))
        })
        .collect();
    let mut shapes = vec![];
    for cell in d.k.voronoi_cells(&sites, d.frame)?.into_iter().flatten() {
        if let Some(g) = d.dry(&cell)? {
            shapes.push(g)
        }
    }
    Ok(shapes)
}
fn class_name<T: Serialize>(kind: T) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}
fn inside(d: &Domain<'_>, geom: &Geometry, p: Point) -> Result<bool, String> {
    d.k.relation(
        geom,
        &Geometry::Point {
            coordinates: Position::XY(p),
        },
        Predicate::Covers,
    )
}
fn id_seed(id: Id) -> u64 {
    u64::from_le_bytes(id.to_bytes()[..8].try_into().unwrap())
}
