//! Glacier and drainage owners. The sampling mesh lives only during construction.
use crate::{
    elevation::Terrain,
    geology::Settings,
    landforms::Shape,
    spatial::{contains, xy, Point},
    structure::Material,
};
use atlas_map::{
    regions::{as_geometry, rectangle},
    spatial::{Overlay, Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use atlas_publication::identity::Lineage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod contours;
mod ice;
mod mesh;
mod network;
mod reshaping;
mod water;
mod water_forms;
mod work;
pub(crate) use contours::FieldAt;
pub use ice::*;
pub(crate) use mesh::Mesh;
pub use network::*;
pub use reshaping::*;
pub use water::WaterControls;

#[derive(Clone, Copy, Debug, Default)]
pub struct HydroClimate {
    pub temperature_c: f64,
    pub seasonal_range_c: f64,
    pub rainfall_mm_year: f64,
    pub marine_exposure: f64,
    pub aurora_source: Option<Id>,
    pub aurora_potential: f64,
}
pub type Forcing<'a> = dyn Fn(Point, f64) -> Result<HydroClimate, String> + 'a;
pub type CoastDistance<'a> = dyn Fn(Point) -> Result<f64, String> + 'a;

#[derive(Clone, Copy)]
pub struct Site {
    pub height: f64,
    pub coast: f64,
    pub inland_sea: bool,
    pub permeability: f64,
    pub crater: bool,
    pub climate: HydroClimate,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    World,
    Region,
    Metric,
}
pub struct Domain<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub bounds: Bounds,
    pub outline: Geometry,
    pub spacing: f64,
    pub lineage: Lineage,
    pub detail: Detail,
    pub wrap: Option<f64>,
    pub protected: Vec<Geometry>,
    pub coast_distance: Option<Box<CoastDistance<'a>>>,
    pub bed_height: Option<Box<CoastDistance<'a>>>,
    pub sample: Box<dyn Fn(Point) -> Result<Site, String> + 'a>,
}
impl<'a> Domain<'a> {
    pub fn new(
        k: &'a dyn SpatialKernel,
        terrain: &'a Terrain,
        settings: &Settings,
        lineage: Lineage,
        forcing: &'a Forcing<'a>,
    ) -> Result<Self, String> {
        let evaluator = std::rc::Rc::new(terrain.evaluator(k)?);
        let bed = evaluator.clone();
        let world = terrain.coordinates();
        let coasts = std::rc::Rc::new(terrain.continents.index_for(k, world, terrain.frame)?);
        let shore = coasts.clone();
        let rocks = k.index(
            &terrain
                .structure
                .provinces
                .iter()
                .map(|p| p.geometry.clone())
                .collect::<Vec<_>>(),
        )?;
        let mut craters = Vec::new();
        let mut protected = Vec::new();
        for form in &terrain.forms.forms {
            if matches!(form.kind, Shape::Crater | Shape::Caldera) {
                craters.push(form.support());
            }
            if form.pinned {
                protected.push(rectangle(form.support()));
            }
        }
        for anchor in &terrain.anchors {
            if let Some(g) = k.buffer(&point(anchor.point), anchor.radius)? {
                protected.push(g);
            }
        }
        protected.extend(terrain.grades.iter().map(|g| g.outline.clone()));
        let fidelity = settings
            .scale
            .measures(terrain.frame, settings.local)
            .spacing;
        let inland = inland_seas(k, terrain)?;
        let sample = move |p: Point| -> Result<Site, String> {
            let coast = coasts.distance(p)?;
            let material = rocks
                .nearest(Position::XY(p))?
                .map(|i| terrain.structure.provinces[i].material);
            let canonical = [
                world.width().map_or(p[0], |w| {
                    world.bounds.0 + (p[0] - world.bounds.0).rem_euclid(w)
                }),
                p[1],
            ];
            let mut inland_sea = false;
            if coast < 0. {
                for sea in &inland {
                    if sea.covers(&point(canonical))? {
                        inland_sea = true;
                        break;
                    }
                }
            }
            let height = evaluator.height(p, fidelity)?;
            Ok(Site {
                height,
                coast,
                inland_sea,
                permeability: match material {
                    Some(Material::Sedimentary) => 0.82,
                    Some(Material::Volcanic) => 0.64,
                    Some(Material::Shield) => 0.16,
                    _ => 0.35,
                },
                crater: craters.iter().any(|&b| contains(b, p)),
                climate: forcing(p, height)?,
            })
        };
        let detail = if settings.local.is_some() {
            Detail::Metric
        } else if terrain.parent.is_some() {
            Detail::Region
        } else {
            Detail::World
        };
        Ok(Self {
            kernel: k,
            bounds: terrain.frame,
            outline: terrain
                .footprint
                .as_ref()
                .map(as_geometry)
                .unwrap_or_else(|| rectangle(terrain.frame)),
            // Resolve basin-scale drainage on a coarser support than terrain raster pixels.
            spacing: fidelity * 3.,
            lineage,
            detail,
            wrap: world.width(),
            protected,
            coast_distance: Some(Box::new(move |p| shore.distance(p))),
            bed_height: Some(Box::new(move |p| bed.height(p, fidelity))),
            sample: Box::new(sample),
        })
    }
    pub(crate) fn id(&self, kind: &str, i: usize) -> Id {
        self.lineage.own(kind, &i.to_string())
    }
    pub(crate) fn clip(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        let mut parts = Vec::new();
        let displacements = self.wrap.map_or(vec![0.], |w| vec![0., -w, w]);
        for dx in displacements {
            let shape = if dx == 0. {
                g.clone()
            } else {
                atlas_map::regions::translate(g, dx)
            };
            if crate::spatial::intersects(self.bounds, self.kernel.bounds(&shape)?) {
                if let Some(piece) =
                    self.kernel
                        .overlay(&shape, &self.outline, Overlay::Intersection)?
                {
                    if let Some(g) = same_dimension(g, piece) {
                        parts.push(g);
                    }
                }
            }
        }
        match parts.len() {
            0 => Ok(None),
            1 => Ok(parts.pop()),
            _ => self.kernel.union_all(&parts),
        }
    }
}
fn inland_seas(
    k: &dyn SpatialKernel,
    terrain: &Terrain,
) -> Result<Vec<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>, String> {
    let mut root = terrain;
    while let Some(p) = &root.parent {
        root = p;
    }
    root.continents
        .waters_in(k, terrain.coordinates())?
        .into_iter()
        .filter(|w| !w.open)
        .map(|w| k.prepare_area(&w.geometry))
        .collect()
}
fn same_dimension(original: &Geometry, g: Geometry) -> Option<Geometry> {
    match original {
        Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => atlas_map::regions::polygon(g),
        Geometry::LineString { .. } | Geometry::MultiLineString { .. } => {
            let mut paths = crate::spatial::trace_paths(&g);
            match paths.len() {
                0 => None,
                1 => Some(Geometry::LineString {
                    coordinates: paths.pop()?,
                }),
                _ => Some(Geometry::MultiLineString { coordinates: paths }),
            }
        }
        _ => Some(g),
    }
}
fn point(p: Point) -> Geometry {
    Geometry::Point {
        coordinates: Position::XY(p),
    }
}
fn trace(points: &[Point]) -> Geometry {
    Geometry::LineString {
        coordinates: points.iter().copied().map(Position::XY).collect(),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HydroFeature {
    pub id: Id,
    pub kind: String,
    pub layer: String,
    pub geometry: Geometry,
    pub cause: Id,
    pub attributes: BTreeMap<String, serde_json::Value>,
}
impl HydroFeature {
    fn published(&self) -> crate::stage::ProcessFeature {
        let layer = match self.layer.as_str() {
            "rivers" => "rivers",
            "lakes" => "lakes",
            "ice" => "ice",
            "oceans" => "oceans",
            _ => "geology",
        };
        let mut attributes = self.attributes.clone();
        attributes.insert("cause".into(), serde_json::json!(self.cause));
        crate::stage::ProcessFeature {
            id: self.id,
            layer,
            kind: self.kind.clone(),
            geometry: self.geometry.clone(),
            attributes: serde_json::json!(attributes),
        }
    }
    fn new(id: Id, layer: &str, kind: &str, geometry: Geometry, cause: Id) -> Self {
        Self {
            id,
            layer: layer.into(),
            kind: kind.into(),
            geometry,
            cause,
            attributes: BTreeMap::new(),
        }
    }
    fn capture(&self, domain: &Domain<'_>) -> Result<Option<Self>, String> {
        Ok(domain.clip(&self.geometry)?.map(|geometry| Self {
            geometry,
            ..self.clone()
        }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Earthwork {
    ChannelBed,
    Alluvium,
    ShoreAccretion,
    ShoreScour,
    SteamFracture,
    QuarryExcavation,
    DamEmbankment,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Amendment {
    pub cause: Id,
    pub kind: Earthwork,
    pub axis: Geometry,
    pub support: Geometry,
    pub radius_m: f64,
    pub displacement_m: f64,
}
/// Where ice and water may reshape the ground: everywhere unless an author confines it to a
/// footprint or protects ground from it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Shaping {
    pub footprint: Option<Geometry>,
    pub protected: Vec<Geometry>,
}
impl Shaping {
    #[expect(
        clippy::too_many_arguments,
        reason = "An earthwork is its cause, kind, axis, radius and displacement; shaping adds the permitted support on the domain"
    )]
    fn amendment(
        &self,
        domain: &Domain<'_>,
        cause: Id,
        kind: Earthwork,
        axis: &Geometry,
        radius: f64,
        amount: f64,
    ) -> Result<Option<Amendment>, String> {
        if radius <= 0. {
            return Ok(None);
        }
        let k = domain.kernel;
        let Some(buffer) = k.buffer(axis, radius)? else {
            return Ok(None);
        };
        let Some(mut support) = domain.clip(&buffer)? else {
            return Ok(None);
        };
        if let Some(mask) = &self.footprint {
            let Some(g) = k
                .overlay(&support, mask, Overlay::Intersection)?
                .and_then(atlas_map::regions::polygon)
            else {
                return Ok(None);
            };
            support = g;
        }
        for lock in domain.protected.iter().chain(&self.protected) {
            if k.relation(lock, &support, Predicate::Intersects)? {
                let Some(g) = k
                    .overlay(&support, lock, Overlay::Difference)?
                    .and_then(atlas_map::regions::polygon)
                else {
                    return Ok(None);
                };
                support = g;
            }
        }
        Ok(Some(Amendment {
            cause,
            kind,
            axis: axis.clone(),
            support,
            radius_m: radius,
            displacement_m: amount,
        }))
    }
}

/// Reuse the geometry index for every requested terrain or substrate sample.
pub struct Earthworks<'a> {
    amendments: &'a [Amendment],
    kernel: &'a dyn SpatialKernel,
    index: atlas_map::spatial::BoundsIndex,
}
impl<'a> Earthworks<'a> {
    pub fn new(k: &'a dyn SpatialKernel, amendments: &'a [Amendment]) -> Result<Self, String> {
        let mut index = atlas_map::spatial::BoundsIndex::default();
        for a in amendments {
            index.push(k.bounds(&a.support)?);
        }
        Ok(Self {
            amendments,
            kernel: k,
            index,
        })
    }
    pub fn displacement(&self, p: Point) -> Result<f64, String> {
        let mut erosion = 0_f64;
        let mut deposition = 0_f64;
        self.visit(p, |_, v| {
            erosion = erosion.min(v);
            deposition = deposition.max(v);
        })?;
        Ok(erosion + deposition)
    }
    /// The most substantial deposit covering this location and its causal landform.
    pub fn deposit(&self, p: Point) -> Result<Option<(Earthwork, Id, f64)>, String> {
        let mut deposit = None;
        self.visit(p, |a, v| {
            if v > 0. && deposit.is_none_or(|(_, _, previous)| v > previous) {
                deposit = Some((a.kind, a.cause, v));
            }
        })?;
        Ok(deposit)
    }
    /// An accreting mouth can turn shallows into land only where deposition reaches datum.
    pub fn emerged(&self, p: Point, base_bed_m: f64) -> Result<bool, String> {
        let mut delta = 0_f64;
        self.visit(p, |a, v| {
            if a.kind == Earthwork::ShoreAccretion {
                delta = delta.max(v);
            }
        })?;
        Ok(base_bed_m < 0. && base_bed_m + delta >= 0.)
    }
    fn visit(&self, p: Point, mut f: impl FnMut(&Amendment, f64)) -> Result<(), String> {
        let here = point(p);
        for i in self.index.query(Bounds(p[0], p[1], p[0], p[1])) {
            let a = &self.amendments[i];
            if !self.kernel.relation(&a.support, &here, Predicate::Covers)? {
                continue;
            }
            let r = (self.kernel.distance(&a.axis, &here)? / a.radius_m).clamp(0., 1.);
            let v = a.displacement_m * (1. - r.powi(2)).powi(2);
            f(a, v);
        }
        Ok(())
    }
}
