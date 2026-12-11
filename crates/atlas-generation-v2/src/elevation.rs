use crate::chance::{sampled_band, Chance, Fractal, FractalShape};
use crate::{
    continents::{CoastIndex, Continents},
    landforms::{Framework, Landforms, Shape},
    spatial::{edge_distance, mix, smooth, span, LineIndex, Point},
    structure::{Corridor, Crust, Structure},
    surface::Surface,
};
use atlas_catalogue::Closed;
use atlas_map::{
    spatial::{BoundsIndex, SpatialKernel},
    Bounds, Id, Position,
};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    sync::{Arc, Mutex, OnceLock},
};
mod relief;

#[derive(Clone, PartialEq, Eq)]
struct DetailCacheKey {
    continents_ptr: usize,
    structure_ptr: usize,
    forms_ptr: usize,
    anchors_len: usize,
    first_anchor_id: u128,
    frame_bits: [u64; 4],
    base_bits: u64,
    multiplier: u8,
    detail_groups: Vec<(usize, u64)>,
}

fn hash_detail_triggers(triggers: &[crate::detail::DetailTrigger]) -> u64 {
    use crate::detail::DetailTrigger;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0100_0000_01b3);
    };
    mix(triggers.len() as u64);
    for t in triggers {
        match t {
            DetailTrigger::Disc {
                center,
                radius_m,
                max_octaves,
            } => {
                mix(1);
                mix(center[0].to_bits());
                mix(center[1].to_bits());
                mix(radius_m.to_bits());
                mix(u64::from(*max_octaves));
            }
            DetailTrigger::Crater {
                center,
                radius_m,
                max_octaves,
            } => {
                mix(2);
                mix(center[0].to_bits());
                mix(center[1].to_bits());
                mix(radius_m.to_bits());
                mix(u64::from(*max_octaves));
            }
            DetailTrigger::Path {
                points,
                extra_half_width_m,
                max_octaves,
            } => {
                mix(3);
                mix(points.len() as u64);
                mix(extra_half_width_m.to_bits());
                mix(u64::from(*max_octaves));
                if let Some(&first) = points.first() {
                    mix(first[0].to_bits());
                    mix(first[1].to_bits());
                }
                if let Some(&mid) = points.get(points.len() / 2) {
                    mix(mid[0].to_bits());
                    mix(mid[1].to_bits());
                }
                if let Some(&last) = points.last() {
                    mix(last[0].to_bits());
                    mix(last[1].to_bits());
                }
            }
        }
    }
    h
}

fn detail_cache() -> &'static Mutex<Vec<(DetailCacheKey, crate::detail::DetailMap)>> {
    static CACHE: OnceLock<Mutex<Vec<(DetailCacheKey, crate::detail::DetailMap)>>> =
        OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::with_capacity(8)))
}

fn lookup_cached_detail(key: &DetailCacheKey) -> Option<crate::detail::DetailMap> {
    let guard = detail_cache().lock().ok()?;
    guard.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

fn store_cached_detail(key: DetailCacheKey, map: crate::detail::DetailMap) {
    if let Ok(mut guard) = detail_cache().lock() {
        if guard.iter().any(|(k, _)| *k == key) {
            return;
        }
        if guard.len() >= 8 {
            guard.remove(0);
        }
        guard.push((key, map));
    }
}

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
    /// Ground ice or water wore down, laid on or pressed down over a whole map.
    Reshaping(Arc<crate::hydrology::Reshaping>),
    Grading(Arc<[crate::street::Grade]>),
    /// Localized dyadic resolution triggers contributed by downstream physical stages.
    Detail(Arc<[crate::detail::DetailTrigger]>),
}
enum AppliedSurface<'a> {
    Displacement(crate::hydrology::Earthworks<'a>),
    Reshaping(crate::hydrology::Reshaped<'a>),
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
    pub adaptive_multiplier: Option<u8>,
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
/// Prepared masks of post-ice/water effective landmasses, queried only when reshaping
/// pushes dry land near or below sea level.
struct EffectiveLand {
    bounds: BoundsIndex,
    masks: Vec<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>,
    hits: RefCell<Vec<usize>>,
}
impl EffectiveLand {
    fn new(k: &dyn SpatialKernel, continents: &Continents) -> Result<Self, String> {
        let mut bounds = BoundsIndex::default();
        let mut masks = Vec::with_capacity(continents.land.len());
        for land in &continents.land {
            bounds.push(k.bounds(&land.geometry)?);
            masks.push(k.prepare_area(&land.geometry)?);
        }
        Ok(Self {
            bounds,
            masks,
            hits: RefCell::default(),
        })
    }
    fn covers(&self, p: Point) -> Result<bool, String> {
        let mut hits = self.hits.borrow_mut();
        self.bounds
            .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut hits);
        if hits.is_empty() {
            return Ok(false);
        }
        let here = atlas_map::Geometry::Point {
            coordinates: Position::XY(p),
        };
        for &i in hits.iter() {
            if self.masks[i].covers(&here)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Spatial indexes exist only while evaluating a particular immutable product version.
pub struct Evaluator<'a> {
    earthworks: Vec<AppliedSurface<'a>>,
    effective_land: Option<EffectiveLand>,
    detail: crate::detail::DetailMap,
    boundary: Option<crate::spatial::Boundary>,
    source: Terrain,
    coasts: CoastIndex,
    belts: Option<BeltRelief>,
    provinces: crate::structure::ProvinceLocator<'a>,
    envelopes: BoundsIndex,
    nearby: RefCell<Vec<usize>>,
    ridges: Vec<LineIndex>,
    platforms: Vec<Option<Platform>>,
    grades: Vec<Platform>,
    relief: relief::Relief,
    seafloor: Option<Seafloor>,
    parent: Option<Box<Evaluator<'a>>>,
    changed_forms: Vec<bool>,
    replaced_forms: Vec<bool>,
}
struct Seafloor {
    shelf: Option<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>,
    inland: Option<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>,
    shelf_break: LineIndex,
    /// Abyssal hills on the deep floor and the gullies that cut the slope, in metres.
    hills: Fractal,
    gullies: Fractal,
    /// Hills stand on young crust beside the spreading axes; older floor lies buried.
    ridges: LineIndex,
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
            .any(|p| p.crust.item().marine)
        {
            return Ok(None);
        }
        let pad = terrain.wavelength * 0.35;
        let search = Bounds(
            terrain.frame.0 - pad,
            terrain.frame.1 - pad,
            terrain.frame.2 + pad,
            terrain.frame.3 + pad,
        );
        let collect = |crust| -> Result<Option<atlas_map::Geometry>, String> {
            let mut shapes = Vec::new();
            for p in terrain
                .structure
                .provinces
                .iter()
                .filter(|p| p.crust == crust)
            {
                let pb = k.bounds(&p.geometry)?;
                if pb.2 < search.0 || search.2 < pb.0 || pb.3 < search.1 || search.3 < pb.1 {
                    continue;
                }
                if let Some(clipped) = k
                    .clip_by_rect(&p.geometry, search)?
                    .and_then(atlas_map::regions::polygon)
                {
                    shapes.push(clipped);
                }
            }
            if shapes.is_empty() {
                Ok(None)
            } else {
                k.union_all(&shapes)
            }
        };
        let shelf = collect(Crust::ShelfSediment)?;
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
        let draw = Chance::for_seed(terrain.seed, "seafloor relief");
        Ok(Some(Self {
            shelf: shelf.map(|g| k.prepare_area(&g)).transpose()?,
            inland: collect(Crust::MarineSediment)?
                .map(|g| k.prepare_area(&g))
                .transpose()?,
            shelf_break: LineIndex::new(segments),
            hills: Fractal::new(draw.nth(1), 90_000., 8, 2., 0.7, FractalShape::Fbm)?,
            gullies: Fractal::new(draw.nth(2), 140_000., 5, 2., 0.6, FractalShape::Fbm)?,
            ridges: LineIndex::new(
                terrain
                    .structure
                    .belts
                    .iter()
                    .filter(|b| b.kind == crate::structure::BeltKind::SpreadingRidge)
                    .flat_map(|b| b.axis.windows(2).map(|w| (b.id, w[0], w[1])))
                    .collect::<Vec<_>>(),
            ),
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
        // The slope is steep off some coasts and runs out in a long rise off others.
        let world = terrain.coordinates();
        let reach = span(terrain.world_frame())
            * 0.088
            * (1.1
                * terrain.band(
                    terrain.seed ^ 0x5107,
                    p,
                    terrain.wavelength * 0.18,
                    fidelity,
                ))
            .exp();
        let slope = smooth(d / reach);
        // Gullies and canyons score the slope where the gully field crosses nought.
        let z = world.sample(p, |q| self.gullies.sample(q, fidelity)) / 0.09;
        let gully = (1. - z.abs() / 0.35).max(0.).powi(2) * 4. * slope * (1. - slope);
        let young = self
            .ridges
            .nearest(p)
            .map_or(0., |(_, d)| (-d / 350_000.).exp() * smooth(d / 40_000.));
        let hills =
            world.sample(p, |q| self.hills.sample(q, fidelity)) / 0.09 * (20. + 140. * young);
        Ok(-185. - slope * (3410. + 300. * wiggle) - 650. * gully + slope * slope * hills)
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
                            && (kind != Corridor::Margin || p.crust == Crust::Volcanic)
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
    /// Metres between the terrain's base (`1×`) readings in quiet interiors.
    pub fn reading_m(&self) -> f64 {
        self.sampling_metres
            .unwrap_or(crate::spatial::span(self.frame) * 0.002)
            .max(0.1)
    }
    /// Configured dyadic adaptive detail multiplier (`1, 2, 4, 8, 16, 32`).
    pub fn adaptive_multiplier(&self) -> u8 {
        self.adaptive_multiplier.unwrap_or(1).clamp(1, 32)
    }
    /// Spatial `2:1`-balanced resolution field combining geological and downstream
    /// `SurfaceChange::Detail` triggers, cached across stages sharing the same `Terrain`
    /// pointers and `Detail` amendments.
    pub fn detail(&self) -> crate::detail::DetailMap {
        let base_m = self.reading_m();
        let m = self.adaptive_multiplier();
        if m <= 1 {
            return crate::detail::DetailMap::uniform(self.frame, base_m);
        }
        let key = self.detail_cache_key(base_m, m);
        if let Some(hit) = lookup_cached_detail(&key) {
            return hit;
        }
        let mut triggers = self.geological_triggers(base_m);
        for group in &self.earthworks {
            if let SurfaceChange::Detail(extra) = group {
                triggers.extend_from_slice(extra);
            }
        }
        let built =
            crate::detail::DetailMap::build(self.coordinates(), self.frame, base_m, m, triggers);
        store_cached_detail(key, built.clone());
        built
    }
    fn detail_cache_key(&self, base_m: f64, m: u8) -> DetailCacheKey {
        let detail_groups: Vec<(usize, u64)> = self
            .earthworks
            .iter()
            .filter_map(|g| match g {
                SurfaceChange::Detail(extra) => Some((extra.len(), hash_detail_triggers(extra))),
                _ => None,
            })
            .collect();
        DetailCacheKey {
            continents_ptr: Arc::as_ptr(&self.continents) as usize,
            structure_ptr: Arc::as_ptr(&self.structure) as usize,
            forms_ptr: Arc::as_ptr(&self.forms) as usize,
            anchors_len: self.anchors.len(),
            first_anchor_id: self.anchors.first().map(|a| a.id.0).unwrap_or(0),
            frame_bits: [
                self.frame.0.to_bits(),
                self.frame.1.to_bits(),
                self.frame.2.to_bits(),
                self.frame.3.to_bits(),
            ],
            base_bits: base_m.to_bits(),
            multiplier: m,
            detail_groups,
        }
    }
    fn geological_triggers(&self, base_m: f64) -> Vec<crate::detail::DetailTrigger> {
        use crate::detail::{DetailTrigger, MAX_ADAPTIVE_OCTAVES};
        let mut out = Vec::new();
        for mass in &self.continents.land {
            out.extend(DetailTrigger::from_geometry(
                &mass.geometry,
                0.35 * base_m,
                MAX_ADAPTIVE_OCTAVES,
            ));
        }
        for p in &self.structure.provinces {
            if p.crust.item().marine {
                continue;
            }
            out.extend(DetailTrigger::from_geometry(
                &p.geometry,
                0.25 * base_m,
                MAX_ADAPTIVE_OCTAVES,
            ));
            if !p.corridors.edges.is_empty() {
                out.extend(DetailTrigger::from_geometry(
                    &p.corridors.geometry(),
                    0.5 * base_m,
                    MAX_ADAPTIVE_OCTAVES,
                ));
            }
        }
        for belt in &self.structure.belts {
            if belt.axis.len() >= 2 {
                out.push(DetailTrigger::path(
                    belt.axis.clone(),
                    (belt.width * 0.35).min(1.5 * base_m),
                ));
            }
        }
        self.append_landform_triggers(base_m, &mut out);
        for a in &self.anchors {
            out.push(DetailTrigger::disc(a.point, a.radius.min(2.5 * base_m)));
        }
        out
    }
    fn append_landform_triggers(&self, base_m: f64, out: &mut Vec<crate::detail::DetailTrigger>) {
        use crate::detail::{DetailTrigger, MAX_ADAPTIVE_OCTAVES};
        for f in &self.forms.forms {
            let r = f.length.max(f.width).max(base_m * 0.5);
            match f.kind {
                Shape::Crater | Shape::Caldera => {
                    out.push(DetailTrigger::crater(f.center, r));
                }
                Shape::Volcano
                | Shape::CinderCone
                | Shape::ShieldVolcano
                | Shape::Seamount
                | Shape::StructuralDome
                | Shape::Inselberg
                | Shape::Outcrop
                | Shape::Ledge => {
                    out.push(DetailTrigger::disc(
                        f.center,
                        (f.width * 1.1).clamp(base_m * 0.5, 2.5 * base_m),
                    ));
                }
                Shape::Escarpment
                | Shape::FaultBlocks
                | Shape::Cuesta
                | Shape::Range
                | Shape::FoldBelt
                | Shape::Valley
                | Shape::RiftFloor
                | Shape::Trench
                | Shape::SpreadingRidge
                | Shape::Transform => {
                    out.extend(DetailTrigger::from_geometry(
                        &f.geometry(),
                        (f.width * 0.45).min(1.5 * base_m),
                        MAX_ADAPTIVE_OCTAVES,
                    ));
                }
                Shape::Plateau | Shape::LavaPlateau | Shape::Mesa | Shape::Basin => {
                    out.extend(DetailTrigger::from_geometry(
                        &f.geometry(),
                        0.45 * base_m,
                        MAX_ADAPTIVE_OCTAVES.min(3),
                    ));
                }
            }
        }
    }
    pub fn evaluator<'a>(&'a self, kernel: &'a dyn SpatialKernel) -> Result<Evaluator<'a>, String> {
        let parent = self
            .parent
            .as_ref()
            .map(|p| p.evaluator(kernel).map(Box::new))
            .transpose()?;
        let mut source = self.clone();
        let has_reshaping = self
            .earthworks
            .iter()
            .any(|g| matches!(g, SurfaceChange::Reshaping(_)));
        let mut effective = has_reshaping.then(|| self.continents.clone());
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
            if let Some(eff) = &mut effective {
                *eff = Arc::new(eff.in_chart(kernel, bounds, w, true)?);
            }
            source.structure = Arc::new(self.structure.in_chart(kernel, bounds, w, true)?);
            source.forms = Arc::new(self.forms.in_chart(bounds, w, true));
        }
        let effective_land = effective
            .as_deref()
            .map(|c| EffectiveLand::new(kernel, c))
            .transpose()?;
        let detail = self.detail();
        let mut evaluator = source.indexed(kernel, parent, detail)?;
        evaluator.effective_land = effective_land;
        evaluator.earthworks = self
            .earthworks
            .iter()
            .filter_map(|group| match group {
                SurfaceChange::OriginalCoast(_) | SurfaceChange::Detail(_) => None,
                SurfaceChange::Displacement(ops) => Some(
                    crate::hydrology::Earthworks::new(kernel, ops)
                        .map(AppliedSurface::Displacement),
                ),
                SurfaceChange::Reshaping(field) => Some(
                    crate::hydrology::Reshaped::new(field, kernel).map(AppliedSurface::Reshaping),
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
        detail: crate::detail::DetailMap,
    ) -> Result<Evaluator<'a>, String> {
        let coasts = self.continents.index_in(kernel, Some(self.coordinates()))?;
        let seafloor = Seafloor::new(kernel, &self, &coasts)?;
        let provinces = crate::structure::ProvinceLocator::new(kernel, &self.structure.provinces)?;
        let relief = relief::Relief::new(self.seed)?;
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
            effective_land: None,
            detail,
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
            relief,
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
        let substrate = self.provinces.at(p)?;
        let grain = substrate.map_or(0., |i| {
            let province = &terrain.structure.provinces[i];
            let (s, c) = province.bearing.sin_cos();
            let (x, y) = (p[0] - province.center[0], p[1] - province.center[1]);
            let q = [(c * x + s * y) * 0.48, -s * x + c * y];
            let scale = province.crust.item().grain;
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
    /// The ground between landforms, from the rock about the point.
    fn background(&self, p: Point, fidelity: f64) -> Result<f64, String> {
        let terrain = &self.source;
        self.relief
            .height(terrain.coordinates(), p, fidelity, terrain.roughness, |q| {
                Ok(self
                    .provinces
                    .at(q)?
                    .map(|i| terrain.structure.provinces[i].crust))
            })
    }
    /// How far the shore's lowland ramp reaches inland: a cliffed coast rises within a
    /// few kilometres, a coastal plain spreads tens of kilometres.
    fn shore_reach(&self, p: Point, fidelity: f64) -> f64 {
        let terrain = &self.source;
        let wander = terrain.band(
            terrain.seed ^ 0xc0a5,
            p,
            terrain.wavelength * 0.12,
            fidelity,
        );
        terrain.wavelength * 0.02 * (1.6 * wander).exp()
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
                depth + smooth(-distance / self.shore_reach(p, fidelity)) * rise
            }
        } else {
            // The rock's own relief is part of the background.
            let base = self.background(p, fidelity)?;
            if !terrain.constructed {
                let mut nearby = self.nearby.borrow_mut();
                self.envelopes
                    .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut nearby);
                let forms = nearby
                    .iter()
                    .map(|&i| terrain.forms.forms[i].contribution(p, &self.ridges[i]))
                    .sum::<f64>();
                let delta = forms + structural.unwrap_or(0.);
                let ground = if delta < 0. {
                    base * base / (base - delta)
                } else {
                    base + delta
                };
                return Ok(smooth(distance / self.shore_reach(p, fidelity)) * ground);
            }
            let level = self.terrain_forms(p, base + structural.unwrap_or(0.), false, fidelity)?;
            let inland = if level < 24. {
                24. * 24. / (48. - level)
            } else {
                level
            };
            smooth(distance / self.shore_reach(p, fidelity)) * inland
        })
    }
    pub fn detail(&self) -> &crate::detail::DetailMap {
        &self.detail
    }
    pub fn height(&self, p: Point, fidelity: f64) -> Result<f64, String> {
        let base = self.base_height(p, fidelity)?;
        let mut height = base;
        for group in &self.earthworks {
            height = match group {
                AppliedSurface::Displacement(ops) => height + ops.displacement(p)?,
                AppliedSurface::Reshaping(field) => height + field.displacement(p, fidelity)?,
                AppliedSurface::Grading(ops) => ops.height(p, height)?,
            };
        }
        // Inland hollows shut off from the sea remain dry land (never painted as ocean < 0 m),
        // while ground removed from effective_land (drowned-ground fjords) drops cleanly below 0 m.
        if base > 0. && height < base.min(4.) {
            if let Some(land) = &self.effective_land {
                let mut q = p;
                if self.source.parent.is_none() {
                    if let Some(w) = self.source.coordinates().width() {
                        q[0] = self.source.frame.0 + (q[0] - self.source.frame.0).rem_euclid(w);
                    }
                }
                if land.covers(q)? {
                    let s = base.min(4.);
                    let floor = (0.15 * base).min(0.5);
                    let span = (s - floor).max(1e-6);
                    height = floor + span * ((height - s) / span).exp();
                }
            }
        }
        Ok(height)
    }
    fn fidelity_floor(&self, p: Point) -> f64 {
        let terrain = &self.source;
        if terrain.sampling_metres.is_none() {
            return 0.;
        }
        let m = terrain.adaptive_multiplier();
        let local = self.detail.at(p);
        if m > 1 {
            // Keep quiet interiors textured down to base/min(M, 4) so Relief::hills
            // does not flatten to clay on upscaled rasters, while trigger bands still
            // unlock the finest base/M octaves.
            local.min(terrain.reading_m() / f64::from(m.min(4)))
        } else {
            local
        }
    }
    fn base_height(&self, mut p: Point, fidelity: f64) -> Result<f64, String> {
        let terrain = &self.source;
        let fidelity = fidelity.max(self.fidelity_floor(p));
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
        let target = fidelity.max(self.detail.finest_m());
        if self.source.adaptive_multiplier() > 1 && surface.fidelity() > target * 1.15 {
            surface.materialize_adaptive(window, &self.detail, &|p, local_fid| {
                self.height(p, fidelity.max(local_fid)).unwrap_or_else(|e| {
                    *error.borrow_mut() = Some(e);
                    0.
                })
            });
        } else {
            surface.materialize(window, &|p| {
                self.height(p, fidelity).unwrap_or_else(|e| {
                    *error.borrow_mut() = Some(e);
                    0.
                })
            });
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continents::Landmass;
    use crate::detail::DetailTrigger;
    use crate::structure::Province;
    use atlas_gis::geometry::NativeGeos;
    use atlas_map::regions::rectangle;
    use atlas_materials::Crust;

    #[test]
    fn adaptive_evaluator_unlocks_sub_cell_octaves_inside_detail_band_only() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 400_000., 400_000.);
        let land_poly = rectangle(Bounds(40_000., 40_000., 360_000., 360_000.));
        let make = |mult: u8| Terrain {
            earthworks: vec![SurfaceChange::Detail(Arc::from([DetailTrigger::disc(
                [200_000., 200_000.],
                20_000.,
            )]))],
            geography: None,
            sampling_metres: Some(16_000.),
            adaptive_multiplier: Some(mult),
            constructed: true,
            local: false,
            frame,
            footprint: None,
            wavelength: 90_000.,
            belt_width: None,
            seed: 33,
            roughness: 0.75,
            continents: Arc::new(Continents {
                land: vec![Arc::new(Landmass {
                    id: Id::from_name("land"),
                    origin: Default::default(),
                    geometry: land_poly.clone(),
                    pinned: false,
                })],
            }),
            structure: Arc::new(Structure {
                provinces: vec![Arc::new(Province {
                    id: Id::from_name("prov"),
                    parent: Id::from_name("land"),
                    pinned: false,
                    geometry: land_poly.clone(),
                    center: [200_000., 200_000.],
                    crust: Crust::Metamorphic,
                    bearing: 0.2,
                    length: 150_000.,
                    corridors: Default::default(),
                })],
                belts: vec![],
            }),
            forms: Arc::new(Landforms { forms: vec![] }),
            anchors: vec![],
            grades: vec![],
            parent: None,
        };
        let t1 = make(1);
        let t16 = make(16);
        let e1 = t1.evaluator(&k).unwrap();
        let e16 = t16.evaluator(&k).unwrap();
        // Measure sub-16 km curvature inside the [200 km, 200 km] trigger disc vs far outside.
        let fine_roughness = |ev: &Evaluator<'_>, cx: f64, cy: f64| -> f64 {
            (0..20)
                .map(|i| {
                    let x = cx - 10_000. + f64::from(i) * 1_000.;
                    let h0 = ev.height([x - 1_000., cy], 1_000.).unwrap();
                    let h1 = ev.height([x, cy], 1_000.).unwrap();
                    let h2 = ev.height([x + 1_000., cy], 1_000.).unwrap();
                    (h2 - 2. * h1 + h0).abs()
                })
                .sum()
        };
        let inside_1x = fine_roughness(&e1, 200_000., 200_000.);
        let inside_16x = fine_roughness(&e16, 200_000., 200_000.);
        let quiet_16x = fine_roughness(&e16, 110_000., 110_000.);
        assert!(
            inside_16x > inside_1x * 1.35,
            "16x evaluator curvature inside trigger ({inside_16x:.2}) must exceed 1x ({inside_1x:.2})"
        );
        assert!(
            inside_16x > quiet_16x * 1.15,
            "16x trigger band curvature ({inside_16x:.2}) must exceed quiet interior ({quiet_16x:.2})"
        );
        assert!(
            quiet_16x > inside_1x * 1.05,
            "16x quiet interior ({quiet_16x:.2}) should retain intermediate hill texture over 1x ({inside_1x:.2})"
        );
    }

    #[test]
    fn inland_reshaping_stays_above_sea_level_while_drowned_fjord_drops_below() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 200_000., 200_000.);
        let original_land = rectangle(Bounds(20_000., 20_000., 180_000., 180_000.));
        // Effective land removes a western fjord notch [20..70 km, 80..120 km] while keeping
        // the inland eastern basin [120..160 km, 80..120 km] dry land.
        let fjord = rectangle(Bounds(20_000., 80_000., 70_000., 120_000.));
        let effective_poly = k
            .overlay(
                &original_land,
                &fjord,
                atlas_map::spatial::Overlay::Difference,
            )
            .unwrap()
            .unwrap();
        let mut reshaping = crate::hydrology::Reshaping::empty(frame, 10, 10, None, 7);
        for v in &mut reshaping.moved {
            *v = -1_500.;
        }
        let terrain = Terrain {
            earthworks: vec![
                SurfaceChange::OriginalCoast(Arc::new(Continents {
                    land: vec![Arc::new(Landmass {
                        id: Id::from_name("land"),
                        origin: Default::default(),
                        geometry: original_land.clone(),
                        pinned: false,
                    })],
                })),
                SurfaceChange::Reshaping(Arc::new(reshaping)),
            ],
            geography: None,
            sampling_metres: Some(10_000.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: false,
            frame,
            footprint: None,
            wavelength: 60_000.,
            belt_width: None,
            seed: 9,
            roughness: 0.4,
            continents: Arc::new(Continents {
                land: vec![Arc::new(Landmass {
                    id: Id::from_name("land"),
                    origin: Default::default(),
                    geometry: effective_poly,
                    pinned: false,
                })],
            }),
            structure: Arc::new(Structure {
                provinces: vec![Arc::new(Province {
                    id: Id::from_name("prov"),
                    parent: Id::from_name("land"),
                    pinned: false,
                    geometry: original_land,
                    center: [100_000., 100_000.],
                    crust: Crust::Sedimentary,
                    bearing: 0.,
                    length: 100_000.,
                    corridors: Default::default(),
                })],
                belts: vec![],
            }),
            forms: Arc::new(Landforms { forms: vec![] }),
            anchors: vec![],
            grades: vec![],
            parent: None,
        };
        let ev = terrain.evaluator(&k).unwrap();
        let inland_h = ev.height([140_000., 100_000.], 1_000.).unwrap();
        let fjord_h = ev.height([45_000., 100_000.], 1_000.).unwrap();
        assert!(
            inland_h > 0.4 && inland_h < 2.0,
            "inland non-drowned basin should floor smoothly above sea level, got {inland_h}"
        );
        assert!(
            fjord_h < -100.,
            "drowned fjord removed from effective_land must drop cleanly below sea level, got {fjord_h}"
        );
    }
}
