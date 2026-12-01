use crate::chance::{sampled_band, Chance, Fractal, FractalShape};
use crate::{
    continents::{CoastIndex, Continents},
    landforms::{Framework, Landforms, Shape},
    spatial::{edge_distance, mix, smooth, span, LineIndex, Point},
    structure::{Corridor, Material, Structure},
    surface::Surface,
};
use atlas_map::{
    spatial::{BoundsIndex, SpatialIndex, SpatialKernel},
    Bounds, Id, Position,
};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeightAnchor {
    pub id: Id,
    pub point: Point,
    pub radius: f64,
    pub height: f64,
}
impl HeightAnchor {
    pub fn support(self) -> Bounds {
        let [x, y] = self.point;
        let r = self.radius;
        Bounds(x - r, y - r, x + r, y + r)
    }
    pub fn validate(self) -> Result<(), String> {
        if self.radius > 0.
            && [self.point[0], self.point[1], self.radius, self.height]
                .iter()
                .all(|v| v.is_finite())
        {
            Ok(())
        } else {
            Err("A height anchor needs finite coordinates, height and positive radius".into())
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegionalGrade {
    pub id: Id,
    pub outline: atlas_map::Geometry,
    pub height: f64,
    pub feather: f64,
}
#[derive(Clone, Debug)]
pub enum SurfaceChange {
    OriginalCoast(Arc<Continents>),
    Displacement(Arc<[crate::hydrology::Amendment]>),
    Grading(Arc<[crate::street::Grade]>),
}
enum AppliedSurface<'a> {
    Displacement(crate::hydrology::Earthworks<'a>),
    Grading(crate::street::LocalGrading<'a>),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Terrain {
    /// Effective surface views resolve these from the checkpoint's immutable amendment groups.
    #[serde(skip)]
    pub earthworks: Vec<SurfaceChange>,
    #[serde(default)]
    pub geography: Option<crate::scale::Geography>,
    #[serde(default)]
    pub sampling_metres: Option<f64>,
    #[serde(default)]
    pub constructed: bool,
    #[serde(default)]
    pub local: bool,
    pub frame: Bounds,
    pub footprint: Option<atlas_map::RegionGeometry>,
    pub wavelength: f64,
    /// Lateral influence of tectonic belts, in metres. A surface without this
    /// component evaluates the coast, substrate and accepted landforms alone.
    #[serde(default)]
    pub belt_width: Option<f64>,
    pub seed: u64,
    pub roughness: f64,
    pub continents: Arc<Continents>,
    pub structure: Arc<Structure>,
    pub forms: Arc<Landforms>,
    pub anchors: Vec<HeightAnchor>,
    #[serde(default)]
    pub grades: Vec<RegionalGrade>,
    pub parent: Option<Arc<Terrain>>,
}
/// Spatial indexes exist only while evaluating a particular immutable product version.
pub struct Evaluator<'a> {
    earthworks: Vec<AppliedSurface<'a>>,
    boundary: Option<crate::spatial::Boundary>,
    source: Terrain,
    coasts: CoastIndex,
    belts: Option<BeltRelief>,
    provinces: Box<dyn SpatialIndex + 'a>,
    envelopes: BoundsIndex,
    nearby: RefCell<Vec<usize>>,
    ridges: Vec<LineIndex>,
    platforms: Vec<Option<Platform>>,
    grades: Vec<Platform>,
    contacts: LineIndex,
    seafloor: Option<Seafloor>,
    parent: Option<Box<Evaluator<'a>>>,
    changed_forms: Vec<bool>,
    replaced_forms: Vec<bool>,
}
struct Seafloor {
    shelf: Option<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>,
    inland: Option<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>,
    shelf_break: LineIndex,
}
impl Seafloor {
    fn new(
        k: &dyn SpatialKernel,
        terrain: &Terrain,
        coast: &CoastIndex,
    ) -> Result<Option<Self>, String> {
        if !terrain
            .structure
            .provinces
            .iter()
            .any(|p| p.material.marine())
        {
            return Ok(None);
        }
        let collect = |material| -> Result<Option<atlas_map::Geometry>, String> {
            let shapes: Vec<_> = terrain
                .structure
                .provinces
                .iter()
                .filter(|p| p.material == material)
                .map(|p| p.geometry.clone())
                .collect();
            if shapes.is_empty() {
                Ok(None)
            } else {
                k.union_all(&shapes)
            }
        };
        let shelf = collect(Material::ShelfSediment)?;
        let mut segments = vec![];
        if let Some(area) = &shelf {
            for ring in crate::continents::polygons(area)?.iter().flatten() {
                for w in ring.windows(2) {
                    let a = crate::spatial::xy(w[0]);
                    let b = crate::spatial::xy(w[1]);
                    let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                    if terrain.coordinates().margin(mid) > 0.
                        && coast.distance(mid)? < -terrain.wavelength * 0.00005
                    {
                        segments.push((Id::NIL, a, b));
                    }
                }
            }
        }
        Ok(Some(Self {
            shelf: shelf.map(|g| k.prepare_area(&g)).transpose()?,
            inland: collect(Material::MarineSediment)?
                .map(|g| k.prepare_area(&g))
                .transpose()?,
            shelf_break: LineIndex::new(segments),
        }))
    }
    fn grade(
        &self,
        p: Point,
        offshore: f64,
        terrain: &Terrain,
        fidelity: f64,
    ) -> Result<f64, String> {
        let point = atlas_map::Geometry::Point {
            coordinates: Position::XY(p),
        };
        let wiggle = terrain.band(terrain.seed, p, terrain.wavelength * 0.32, fidelity);
        if self
            .inland
            .as_ref()
            .map(|m| m.covers(&point))
            .transpose()?
            .unwrap_or(false)
        {
            return Ok(-(390. + 180. * wiggle) * smooth(offshore / (terrain.wavelength * 0.055)));
        }
        let d = self
            .shelf_break
            .nearest(p)
            .map_or(f64::INFINITY, |(_, d)| d);
        if self
            .shelf
            .as_ref()
            .map(|m| m.covers(&point))
            .transpose()?
            .unwrap_or(false)
        {
            let fraction = if d.is_finite() {
                offshore / (offshore + d).max(1.)
            } else {
                smooth(offshore / (terrain.wavelength * 0.10))
            };
            return Ok(-185. * smooth(fraction));
        }
        let slope = smooth(d / (span(terrain.world_frame()) * 0.088));
        Ok(-185. - slope * (3410. + 300. * wiggle))
    }
}
struct Platform {
    interior: std::rc::Rc<dyn atlas_map::spatial::AreaMask>,
    boundary: LineIndex,
}
struct PlatformGrade {
    weight: f64,
    level: f64,
    fill: Option<f64>,
}
impl Platform {
    fn new(k: &dyn SpatialKernel, outline: &atlas_map::Geometry) -> Result<Self, String> {
        let mut lines = vec![];
        for ring in crate::continents::polygons(outline)?.iter().flatten() {
            lines.extend(
                ring.windows(2)
                    .map(|w| (Id::NIL, crate::spatial::xy(w[0]), crate::spatial::xy(w[1]))),
            );
        }
        Ok(Self {
            interior: k.prepare_area(outline)?,
            boundary: LineIndex::new(lines),
        })
    }
    fn level(
        &self,
        f: &crate::landforms::Form,
        p: Point,
        base: f64,
    ) -> Result<Option<PlatformGrade>, String> {
        let Some(Framework::Platform {
            shoulder,
            tilt,
            steps,
            fill_metres,
            ..
        }) = &f.framework
        else {
            return Ok(None);
        };
        let w = smooth(self.inward(p)? / shoulder);
        if w == 0. {
            return Ok(None);
        }
        let (s, c) = f.bearing.sin_cos();
        let along = ((p[0] - f.center[0]) * c + (p[1] - f.center[1]) * s) / f.length;
        let grade = tilt * along.clamp(-2., 2.) * f.height;
        let floor = if matches!(f.kind, Shape::Plateau | Shape::LavaPlateau) {
            220. + f.height + grade
        } else {
            36. + grade.abs() * 0.25
        };
        let w = if *steps > 1. {
            (w * steps).floor() / steps * 0.25 + w * 0.75
        } else {
            w
        };
        let target = mix(base, floor, w);
        Ok(Some(PlatformGrade {
            weight: w,
            level: target,
            fill: (f.kind == Shape::Basin).then_some(*fill_metres),
        }))
    }
    fn inward(&self, p: Point) -> Result<f64, String> {
        if !self.interior.covers(&atlas_map::Geometry::Point {
            coordinates: Position::XY(p),
        })? {
            return Ok(0.);
        }
        Ok(self.boundary.nearest(p).map_or(0., |(_, d)| d))
    }
}
struct BeltRelief {
    sutures: LineIndex,
    rifts: LineIndex,
    active_margins: LineIndex,
    folded_rock: Fractal,
    belt_width: f64,
}
impl BeltRelief {
    fn new(terrain: &Terrain, belt_width: f64) -> Result<Self, String> {
        let corridors = |kind: Corridor| {
            LineIndex::new(terrain.structure.provinces.iter().flat_map(|p| {
                p.corridors
                    .edges
                    .iter()
                    .filter(move |e| {
                        e.attribute == kind
                            && (kind != Corridor::Margin || p.material == Material::Volcanic)
                    })
                    .map(|e| (e.id, p.corridors.nodes[&e.from], p.corridors.nodes[&e.to]))
            }))
        };

        Ok(Self {
            sutures: corridors(Corridor::Suture),
            rifts: corridors(Corridor::Rift),
            active_margins: corridors(Corridor::Margin),
            folded_rock: Fractal::new(
                Chance::for_seed(terrain.seed, "folded terrain"),
                belt_width,
                5,
                2.,
                0.68,
                FractalShape::Ridges,
            )?,
            belt_width,
        })
    }
    fn proximity(index: &LineIndex, p: Point, width: f64) -> f64 {
        index.nearest(p).map_or(0., |(_, d)| smooth(1. - d / width))
    }
    fn height(&self, p: Point, distance: f64, fidelity: f64, terrain: &Terrain) -> f64 {
        let detail = |n, w| terrain.band(terrain.seed + n, p, terrain.wavelength * w, fidelity);
        let belt_width = self.belt_width * (1. + 0.30 * detail(31, 0.15));
        let proximity = |index: &LineIndex, width| Self::proximity(index, p, width);
        let arc = proximity(&self.active_margins, belt_width * 3.);
        if distance < 0. {
            let offshore = -distance;
            let shelf = belt_width * (1.55 - 1.18 * arc) * (1. + 0.42 * detail(36, 0.23));
            let slope = smooth((offshore - shelf * 0.55) / (shelf * 1.9));
            let trench = arc * (-((offshore - shelf * 1.8) / shelf).powi(2)).exp();
            -smooth(offshore / shelf) * 190.
                - slope * (3100. + 850. * detail(17, 0.28))
                - 2450. * trench * smooth(offshore / shelf)
        } else {
            let collision = proximity(&self.sutures, belt_width * 1.8);
            let rift_floor = proximity(&self.rifts, belt_width * 0.45);
            let rift_flank = proximity(&self.rifts, belt_width * 1.25) * (1. - rift_floor);
            let folds = terrain
                .coordinates()
                .sample(p, |q| self.folded_rock.sample(q, fidelity));
            (collision + 0.55 * arc) * (360. + 780. * terrain.roughness * folds) + 370. * rift_flank
                - 520. * rift_floor
        }
    }
}
impl Terrain {
    pub fn world_frame(&self) -> Bounds {
        self.parent.as_ref().map_or(self.frame, |p| p.world_frame())
    }
    pub fn coordinates(&self) -> crate::scale::WorldFrame {
        crate::scale::WorldFrame {
            bounds: self.world_frame(),
            geography: self.geography,
        }
    }
    fn band(&self, seed: u64, p: Point, wavelength: f64, fidelity: f64) -> f64 {
        self.coordinates()
            .sample(p, |q| sampled_band(seed, q, wavelength, fidelity))
    }
    pub fn evaluator<'a>(&'a self, kernel: &'a dyn SpatialKernel) -> Result<Evaluator<'a>, String> {
        let parent = self
            .parent
            .as_ref()
            .map(|p| p.evaluator(kernel).map(Box::new))
            .transpose()?;
        let mut source = self.clone();
        if let Some(SurfaceChange::OriginalCoast(base)) = self.earthworks.first() {
            source.continents = base.clone();
        }
        if let Some(w) = self.coordinates().width() {
            let pad = span(self.frame) * 0.35;
            let bounds = Bounds(
                self.frame.0 - pad,
                self.frame.1,
                self.frame.2 + pad,
                self.frame.3,
            );
            source.continents = Arc::new(source.continents.in_chart(kernel, bounds, w, true)?);
            source.structure = Arc::new(self.structure.in_chart(kernel, bounds, w, true)?);
            source.forms = Arc::new(self.forms.in_chart(bounds, w, true));
        }
        let mut evaluator = source.indexed(kernel, parent)?;
        evaluator.earthworks = self
            .earthworks
            .iter()
            .filter_map(|group| match group {
                SurfaceChange::OriginalCoast(_) => None,
                SurfaceChange::Displacement(ops) => Some(
                    crate::hydrology::Earthworks::new(kernel, ops)
                        .map(AppliedSurface::Displacement),
                ),
                SurfaceChange::Grading(ops) => {
                    Some(crate::street::LocalGrading::new(kernel, ops).map(AppliedSurface::Grading))
                }
            })
            .collect::<Result<_, _>>()?;
        Ok(evaluator)
    }
    fn indexed<'a>(
        self,
        kernel: &'a dyn SpatialKernel,
        parent: Option<Box<Evaluator<'a>>>,
    ) -> Result<Evaluator<'a>, String> {
        let coasts = self.continents.index_in(kernel, Some(self.coordinates()))?;
        let seafloor = Seafloor::new(kernel, &self, &coasts)?;
        let shapes: Vec<_> = self
            .structure
            .provinces
            .iter()
            .map(|p| p.geometry.clone())
            .collect();
        let provinces = kernel.index(&shapes)?;
        let mut contacts = vec![];
        for p in self
            .structure
            .provinces
            .iter()
            .filter(|p| !p.material.marine())
        {
            for ring in crate::continents::polygons(&p.geometry)?.iter().flatten() {
                contacts.extend(
                    ring.windows(2)
                        .map(|w| (p.id, crate::spatial::xy(w[0]), crate::spatial::xy(w[1]))),
                );
            }
        }
        let contacts = LineIndex::new(contacts);
        let mut envelopes = BoundsIndex::default();
        let ridges = self
            .forms
            .forms
            .iter()
            .map(|f| {
                envelopes.push(f.support());
                f.ridges.index()
            })
            .collect();
        let platforms = self
            .forms
            .forms
            .iter()
            .map(|f| match &f.framework {
                Some(Framework::Platform { outline, .. }) => {
                    Platform::new(kernel, outline).map(Some)
                }
                _ => Ok(None),
            })
            .collect::<Result<_, _>>()?;
        let (changed_forms, replaced_forms) =
            match parent.as_ref().map(|p| &p.source).filter(|_| self.local) {
                Some(p) => {
                    let by_id: std::collections::BTreeMap<_, _> =
                        p.forms.forms.iter().map(|f| (f.id, f)).collect();
                    let mut replaced = std::collections::BTreeSet::new();
                    let changed = self
                        .forms
                        .forms
                        .iter()
                        .map(|f| match by_id.get(&f.id) {
                            None => true,
                            Some(old) if old.as_ref() == f.as_ref() => false,
                            Some(_) => {
                                replaced.insert(f.id);
                                true
                            }
                        })
                        .collect();
                    (
                        changed,
                        p.forms
                            .forms
                            .iter()
                            .map(|f| replaced.contains(&f.id))
                            .collect(),
                    )
                }
                None => (vec![], vec![]),
            };
        Ok(Evaluator {
            earthworks: vec![],
            grades: self
                .grades
                .iter()
                .map(|g| Platform::new(kernel, &g.outline))
                .collect::<Result<_, _>>()?,
            belts: self
                .belt_width
                .map(|w| BeltRelief::new(&self, w))
                .transpose()?,
            boundary: self
                .footprint
                .as_ref()
                .map(|b| crate::spatial::Boundary::new(kernel, b))
                .transpose()?,
            source: self,
            coasts,
            provinces,
            envelopes,
            nearby: RefCell::default(),
            ridges,
            platforms,
            contacts,
            seafloor,
            parent,
            changed_forms,
            replaced_forms,
        })
    }
}
impl Evaluator<'_> {
    // Freeze the host grade, lay in broad platforms, then expose crests and
    // aprons, excavate, and finally raise the connected part of a filled floor.
    fn terrain_forms(
        &self,
        p: Point,
        base: f64,
        marine: bool,
        fidelity: f64,
    ) -> Result<f64, String> {
        let mut nearby = self.nearby.borrow_mut();
        self.envelopes
            .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut nearby);
        let mut platform = base;
        let mut basins = vec![];
        let mut crest: f64 = 0.;
        let mut excavation: f64 = 0.;
        let mut pin = None;
        for &i in nearby.iter() {
            let f = &self.source.forms.forms[i];
            let ocean = matches!(
                f.kind,
                Shape::SpreadingRidge
                    | Shape::Trench
                    | Shape::Seamount
                    | Shape::Transform
                    | Shape::RiftFloor
            );
            if marine != ocean && !matches!(f.kind, Shape::Seamount | Shape::Crater) {
                continue;
            }
            if let Some(zone) = &self.platforms[i] {
                let Some(PlatformGrade {
                    weight: w,
                    level: target,
                    fill,
                }) = zone.level(f, p, base)?
                else {
                    continue;
                };
                if let Some(floor) = fill {
                    basins.push((w, target, floor));
                } else {
                    platform = platform.max(target);
                }
                if f.pinned {
                    pin = Some(target);
                }
                continue;
            }
            let h = f.sample_profile(p, &self.ridges[i], fidelity);
            if f.pinned && h != 0. {
                pin = Some(base + h);
            }
            crest = crest.max(h);
            excavation = excavation.min(h);
        }
        let bed = basins.iter().fold(platform, |h, &(w, target, _)| {
            h.min(target + (1. - w) * (platform - base))
        });
        let cut = bed + crest + excavation;
        let height = basins
            .iter()
            .fold(cut, |h, &(w, _, floor)| h.max(mix(cut, cut.max(floor), w)));
        Ok(pin.unwrap_or(height))
    }
    fn selected_relief(&self, p: Point, selected: &[bool]) -> f64 {
        let mut nearby = self.nearby.borrow_mut();
        self.envelopes
            .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut nearby);
        nearby
            .iter()
            .copied()
            .filter(|&i| selected[i])
            .map(|i| self.source.forms.forms[i].contribution(p, &self.ridges[i]))
            .sum()
    }
    fn local_height(&self, parent: &Self, p: Point, fidelity: f64) -> Result<f64, String> {
        let base = parent.height(p, fidelity)?;
        let terrain = &self.source;
        let room = match &self.boundary {
            Some(b) => b.inside_distance(p)?,
            None => edge_distance(terrain.frame, p),
        };
        let edge = smooth(room / (0.1 * span(terrain.frame)));
        if edge == 0. {
            return Ok(base);
        }
        let substrate = self.provinces.nearest_with_distance(Position::XY(p))?;
        let grain = substrate.map_or(0., |(i, _)| {
            let province = &terrain.structure.provinces[i];
            let (s, c) = province.bearing.sin_cos();
            let (x, y) = (p[0] - province.center[0], p[1] - province.center[1]);
            let q = [(c * x + s * y) * 0.48, -s * x + c * y];
            let scale = match province.material {
                Material::Sedimentary => 3.,
                Material::Shield => 8.,
                Material::Metamorphic => 6.,
                Material::ShelfSediment | Material::MarineSediment => 2.,
                Material::OceanBasalt => 6.,
                Material::Volcanic => 11.,
            };
            terrain.roughness
                * scale
                * (0.22 * sampled_band(terrain.seed, q, scale * 4., fidelity)
                    + 0.06 * sampled_band(terrain.seed ^ 47, q, scale, fidelity))
        });
        let delta = self.selected_relief(p, &self.changed_forms)
            - parent.selected_relief(p, &self.replaced_forms)
            + grain;
        let radius_fraction = |a: &HeightAnchor| {
            terrain
                .coordinates()
                .dx(p[0] - a.point[0])
                .hypot(p[1] - a.point[1])
                / a.radius
        };
        let protected = parent
            .source
            .anchors
            .iter()
            .fold(1.0_f64, |w, a| w.min(smooth(radius_fraction(a))));
        // Preserve the shore datum even when the detail exceeds the local water depth.
        let room_to_datum = base.abs();
        let adjusted = if base * delta < 0. {
            delta * room_to_datum / (room_to_datum + delta.abs())
        } else {
            delta
        };
        let mut height = base + edge * protected * smooth(room_to_datum) * adjusted;
        height = self.grade(p, height, edge * protected, fidelity)?;
        for a in terrain.anchors.iter().skip(parent.source.anchors.len()) {
            height = mix(height, a.height, edge * smooth(1. - radius_fraction(a)));
        }
        Ok(height)
    }
    fn background(&self, p: Point, fidelity: f64) -> Result<f64, String> {
        let terrain = &self.source;
        let Some((i, _)) = self.provinces.nearest_with_distance(Position::XY(p))? else {
            return Ok(90.);
        };
        let province = &terrain.structure.provinces[i];
        let (s, c) = province.bearing.sin_cos();
        let (x, y) = (p[0] - province.center[0], p[1] - province.center[1]);
        let q = [(c * x + s * y) * 0.5, -s * x + c * y];
        let trend = match province.material {
            Material::Shield => 290.,
            Material::Volcanic => 380.,
            Material::Metamorphic => 340.,
            Material::Sedimentary => 130.,
            Material::ShelfSediment | Material::MarineSediment | Material::OceanBasalt => 90.,
        };
        let interior = trend
            * (1. + 0.55 * sampled_band(terrain.seed, q, province.length.max(fidelity), fidelity));
        if !terrain.constructed {
            return Ok(interior);
        }
        let seam = self.contacts.nearest(p).map_or(1., |(_, d)| {
            smooth(d / (province.length * 0.095).max(fidelity))
        });
        let contact =
            245. + 115. * terrain.band(terrain.seed, p, terrain.wavelength * 0.23, fidelity);
        Ok(mix(contact, interior, seam))
    }
    fn surface_level(&self, p: Point, distance: f64, fidelity: f64) -> Result<f64, String> {
        let terrain = &self.source;
        let scale = terrain.wavelength;
        let detail = |n, w| terrain.band(terrain.seed + n, p, scale * w, fidelity);
        let structural = self
            .belts
            .as_ref()
            .map(|belts| belts.height(p, distance, fidelity, terrain));
        Ok(if distance < 0. {
            let depth = structural.unwrap_or_else(|| {
                -smooth(-distance / (scale * 0.08)) * 200.
                    - smooth(-distance / (scale * 0.48)) * (2950. + 750. * detail(17, 0.28))
            });
            if !terrain.constructed {
                return Ok(depth);
            }
            let depth = match &self.seafloor {
                Some(floor) => floor.grade(p, -distance, terrain, fidelity)?,
                None => depth,
            };
            let level = self.terrain_forms(p, depth, true, fidelity)?;
            // Swell approaching an emerged summit fades into its accepted shoreline.
            let rise = level - depth;
            if rise > 0. {
                depth + rise * -depth / (rise - depth)
            } else {
                depth + smooth(-distance / (scale * 0.028)) * rise
            }
        } else {
            let grain = terrain.roughness
                * (180. * detail(21, 0.17)
                    + 90. * detail(64, 0.07)
                    + 38. * detail(98, 0.025)
                    + 18. * detail(102, 0.01));
            let base = self.background(p, fidelity)?;
            if !terrain.constructed {
                let mut nearby = self.nearby.borrow_mut();
                self.envelopes
                    .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut nearby);
                let forms = nearby
                    .iter()
                    .map(|&i| terrain.forms.forms[i].contribution(p, &self.ridges[i]))
                    .sum::<f64>();
                let delta = forms + grain + structural.unwrap_or(0.);
                let ground = if delta < 0. {
                    base * base / (base - delta)
                } else {
                    base + delta
                };
                return Ok(smooth(distance / (scale * 0.028)) * ground);
            }
            let level =
                self.terrain_forms(p, base + grain + structural.unwrap_or(0.), false, fidelity)?;
            let inland = if level < 24. {
                24. * 24. / (48. - level)
            } else {
                level
            };
            smooth(distance / (scale * 0.028)) * inland
        })
    }
    pub fn height(&self, p: Point, fidelity: f64) -> Result<f64, String> {
        let mut height = self.base_height(p, fidelity)?;
        for group in &self.earthworks {
            height = match group {
                AppliedSurface::Displacement(ops) => height + ops.displacement(p)?,
                AppliedSurface::Grading(ops) => ops.height(p, height)?,
            };
        }
        Ok(height)
    }
    fn base_height(&self, mut p: Point, fidelity: f64) -> Result<f64, String> {
        let terrain = &self.source;
        let fidelity = fidelity.max(terrain.sampling_metres.unwrap_or(0.));
        if terrain.parent.is_none() {
            if let Some(w) = terrain.coordinates().width() {
                p[0] = terrain.frame.0 + (p[0] - terrain.frame.0).rem_euclid(w);
            }
        }
        if terrain.local {
            return self.local_height(
                self.parent
                    .as_deref()
                    .ok_or("Missing local terrain parent")?,
                p,
                fidelity,
            );
        }
        let distance = self.coasts.distance(p)?;
        let mut height = self.grade(p, self.surface_level(p, distance, fidelity)?, 1., fidelity)?;
        for anchor in &terrain.anchors {
            let r = terrain
                .coordinates()
                .dx(p[0] - anchor.point[0])
                .hypot(p[1] - anchor.point[1])
                / anchor.radius;
            if r < 1. && height.signum() == anchor.height.signum() {
                let coast_weight = if r == 0. {
                    1.
                } else {
                    smooth(distance.abs() / (r * anchor.radius * 0.25))
                };
                height = mix(height, anchor.height, coast_weight * smooth(1. - r));
            }
        }
        if let Some(parent) = &self.parent {
            let room = match &self.boundary {
                Some(b) => b.inside_distance(p)?,
                None => edge_distance(terrain.frame, p),
            };
            let weight = smooth(room / (span(terrain.frame) * 0.1));
            if weight < 1. {
                height = mix(parent.height(p, fidelity)?, height, weight);
            }
        }
        Ok(height)
    }
    fn grade(&self, p: Point, mut height: f64, weight: f64, fidelity: f64) -> Result<f64, String> {
        if height <= 0. {
            return Ok(height);
        }
        for (area, grade) in self.grades.iter().zip(&self.source.grades) {
            let inward = area.inward(p)?;
            if inward > 0. {
                let strength = weight * smooth(inward / grade.feather);
                let relief =
                    self.source
                        .band(self.source.seed, p, grade.feather.max(fidelity), fidelity);
                height = mix(height, grade.height * (1. + 0.035 * relief), strength);
            }
        }
        Ok(height)
    }
    pub fn fill(&self, surface: &mut Surface, window: Bounds, fidelity: f64) -> Result<(), String> {
        let error = RefCell::new(None);
        surface.materialize(window, &|p| {
            self.height(p, fidelity).unwrap_or_else(|e| {
                *error.borrow_mut() = Some(e);
                0.
            })
        });
        if let Some(e) = error.into_inner() {
            surface.invalidate(window);
            return Err(e);
        }
        Ok(())
    }
}
impl crate::spatial::Sample for Evaluator<'_> {
    type Value = f64;
    fn sample(&self, p: Point, fidelity: f64) -> Result<Option<f64>, String> {
        if !crate::spatial::contains(self.source.frame, p) {
            return Ok(None);
        }
        if !fidelity.is_finite() || fidelity <= 0. {
            return Err("Specify a positive finite sampling distance".into());
        }
        self.height(p, fidelity).map(Some)
    }
}
