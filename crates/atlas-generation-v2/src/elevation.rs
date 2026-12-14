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
    CACHE.get_or_init(|| Mutex::new(Vec::with_capacity(32)))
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
        if guard.len() >= 32 {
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
/// Compact baked snapshot of the immediate parent's effective terrain (including any
/// parent earthworks/reshaping) over a child map's frame, eliminating recursive ancestor
/// evaluator stacks during regional and local refinement.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BakedParent {
    pub bounds: Bounds,
    pub cols: u32,
    pub rows: u32,
    pub heights: Vec<f32>,
    /// Parent's effective resolved fidelity floor inside the child frame, in metres.
    pub parent_resolved_m: f64,
    /// Parent world frame for world-fixed coordinates.
    pub world_frame: Bounds,
    /// Parent height anchors intersecting the child frame.
    #[serde(default)]
    pub parent_anchors: Vec<HeightAnchor>,
    /// Total count of parent anchors inherited into the child's `anchors` prefix.
    #[serde(default)]
    pub parent_anchor_count: usize,
    /// Parent forms that were modified on a local child map (subtracted from baked base).
    #[serde(default)]
    pub replaced_forms: Vec<Arc<crate::landforms::Form>>,
    /// True when the baked snapshot incorporates parent earthworks/reshaping not
    /// present on the raw persisted parent `Terrain`.
    #[serde(default)]
    pub has_parent_earthworks: bool,
}

impl BakedParent {
    fn get(&self, col: isize, row: isize) -> f64 {
        let c = col.clamp(0, self.cols as isize - 1) as usize;
        let r = row.clamp(0, self.rows as isize - 1) as usize;
        f64::from(self.heights[r * self.cols as usize + c])
    }

    fn catmull_rom(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
        let t2 = t * t;
        let t3 = t2 * t;
        0.5 * ((2. * p1)
            + (-p0 + p2) * t
            + (2. * p0 - 5. * p1 + 4. * p2 - p3) * t2
            + (-p0 + 3. * p1 - 3. * p2 + p3) * t3)
    }

    /// C¹ Catmull-Rom bicubic interpolation of the baked parent height, clamped to the
    /// enclosing 2×2 corner bracket whenever the cell straddles sea level so shorelines
    /// never invert sign.
    pub fn sample(&self, p: Point) -> f64 {
        if self.cols < 2 || self.rows < 2 || self.heights.is_empty() {
            return 0.;
        }
        let u = ((p[0] - self.bounds.0) / (self.bounds.2 - self.bounds.0).max(1e-9)).clamp(0., 1.)
            * (self.cols - 1) as f64;
        let v = ((p[1] - self.bounds.1) / (self.bounds.3 - self.bounds.1).max(1e-9)).clamp(0., 1.)
            * (self.rows - 1) as f64;
        let i = (u.floor() as isize).min(self.cols as isize - 2);
        let j = (v.floor() as isize).min(self.rows as isize - 2);
        let fx = u - i as f64;
        let fy = v - j as f64;

        let mut rows = [0.; 4];
        for dy in -1..=2 {
            rows[(dy + 1) as usize] = Self::catmull_rom(
                self.get(i - 1, j + dy),
                self.get(i, j + dy),
                self.get(i + 1, j + dy),
                self.get(i + 2, j + dy),
                fx,
            );
        }
        let value = Self::catmull_rom(rows[0], rows[1], rows[2], rows[3], fy);

        let c00 = self.get(i, j);
        let c10 = self.get(i + 1, j);
        let c01 = self.get(i, j + 1);
        let c11 = self.get(i + 1, j + 1);
        let lo = c00.min(c10).min(c01).min(c11);
        let hi = c00.max(c10).max(c01).max(c11);
        if lo <= 0. && hi >= 0. {
            value.clamp(lo, hi)
        } else {
            value
        }
    }
}

/// Precomputed blurred province relief parameters and tectonic strike over the terrain frame,
/// replacing 5× per-sample GEOS province point-in-polygon lookups with O(1) bilinear lookup.
struct ProvinceField {
    bounds: Bounds,
    wrap_x: Option<f64>,
    cols: usize,
    rows: usize,
    relief: Vec<[f32; 4]>,
    strike: Vec<[f32; 2]>,
    crust: Vec<Crust>,
}

impl ProvinceField {
    fn build(
        frame: Bounds,
        wrap_x: Option<f64>,
        provinces: &crate::structure::ProvinceLocator<'_>,
        structure: &Structure,
    ) -> Result<Self, String> {
        let blend_m = (span(frame) * 0.045).clamp(250., 35_000.);
        let pad = blend_m * 1.5;
        let bounds = match wrap_x {
            Some(w) => Bounds(frame.0, frame.1 - pad, frame.0 + w, frame.3 + pad),
            None => Bounds(frame.0 - pad, frame.1 - pad, frame.2 + pad, frame.3 + pad),
        };
        let cols: usize = 96;
        let rows: usize = 96;
        let n = cols * rows;
        let mut relief = vec![[0.0_f32; 4]; n];
        let mut strike = vec![[0.0_f32; 2]; n];
        let mut crust = vec![Crust::Sedimentary; n];
        let pack_relief = |r: atlas_materials::SettingRelief| {
            [
                r.base_m as f32,
                r.swells_m as f32,
                r.hills_m as f32,
                r.ridged as f32,
            ]
        };
        let default_relief = pack_relief(Crust::Sedimentary.item().relief);

        for r in 0..rows {
            let v = r as f64 / (rows - 1) as f64;
            let y = mix(bounds.1, bounds.3, v);
            for c in 0..cols {
                let u = if wrap_x.is_some() {
                    c as f64 / cols as f64
                } else {
                    c as f64 / (cols - 1) as f64
                };
                let x = mix(bounds.0, bounds.2, u);
                let idx = r * cols + c;
                if let Some(p_idx) = provinces.at([x, y])? {
                    let p = &structure.provinces[p_idx];
                    crust[idx] = p.crust;
                    relief[idx] = pack_relief(p.crust.item().relief);
                    let (s, cs) = (2. * p.bearing).sin_cos();
                    strike[idx] = [cs as f32, s as f32];
                } else {
                    relief[idx] = default_relief;
                    strike[idx] = [1., 0.];
                }
            }
        }

        let cell_step = ((bounds.2 - bounds.0) / cols as f64)
            .min((bounds.3 - bounds.1) / (rows - 1) as f64)
            .max(1.);
        let radius = ((blend_m / cell_step).round() as usize).clamp(1, 6);
        let periodic = wrap_x.is_some();
        Self::box_blur(&mut relief, cols, rows, radius, periodic);
        Self::box_blur(&mut relief, cols, rows, radius, periodic);
        Self::box_blur(&mut strike, cols, rows, radius, periodic);

        Ok(Self {
            bounds,
            wrap_x,
            cols,
            rows,
            relief,
            strike,
            crust,
        })
    }

    fn box_blur<const N: usize>(
        grid: &mut [[f32; N]],
        cols: usize,
        rows: usize,
        radius: usize,
        periodic_x: bool,
    ) {
        if radius == 0 {
            return;
        }
        let mut tmp = vec![[0.0_f32; N]; cols * rows];
        for r in 0..rows {
            let base = r * cols;
            for c in 0..cols {
                let mut acc = [0.0_f32; N];
                let count;
                if periodic_x {
                    let span_r = radius as isize;
                    count = (2 * radius + 1) as f32;
                    for d in -span_r..=span_r {
                        let k = (c as isize + d).rem_euclid(cols as isize) as usize;
                        let cell = grid[base + k];
                        for m in 0..N {
                            acc[m] += cell[m];
                        }
                    }
                } else {
                    let lo = c.saturating_sub(radius);
                    let hi = (c + radius).min(cols - 1);
                    count = (hi - lo + 1) as f32;
                    for k in lo..=hi {
                        let cell = grid[base + k];
                        for m in 0..N {
                            acc[m] += cell[m];
                        }
                    }
                }
                let inv = 1.0 / count;
                for v in &mut acc {
                    *v *= inv;
                }
                tmp[base + c] = acc;
            }
        }
        for c in 0..cols {
            for r in 0..rows {
                let lo = r.saturating_sub(radius);
                let hi = (r + radius).min(rows - 1);
                let inv = 1.0 / (hi - lo + 1) as f32;
                let mut acc = [0.0_f32; N];
                for k in lo..=hi {
                    let cell = tmp[k * cols + c];
                    for m in 0..N {
                        acc[m] += cell[m];
                    }
                }
                for v in &mut acc {
                    *v *= inv;
                }
                grid[r * cols + c] = acc;
            }
        }
    }

    fn sample(&self, p: Point) -> (atlas_materials::SettingRelief, Crust, f64) {
        let (i, i_next, fx, ni) = if let Some(w) = self.wrap_x {
            let u = ((p[0] - self.bounds.0).rem_euclid(w) / w.max(1e-9)) * self.cols as f64;
            let i0 = (u.floor() as usize) % self.cols;
            let i1 = (i0 + 1) % self.cols;
            let ni = (u.round() as usize) % self.cols;
            (i0, i1, u - u.floor(), ni)
        } else {
            let u = ((p[0] - self.bounds.0) / (self.bounds.2 - self.bounds.0).max(1e-9))
                .clamp(0., 1.)
                * (self.cols - 1) as f64;
            let i0 = (u.floor() as usize).min(self.cols - 2);
            let ni = u.round().clamp(0., (self.cols - 1) as f64) as usize;
            (i0, i0 + 1, u - i0 as f64, ni)
        };
        let v = ((p[1] - self.bounds.1) / (self.bounds.3 - self.bounds.1).max(1e-9)).clamp(0., 1.)
            * (self.rows - 1) as f64;
        let j = (v.floor() as usize).min(self.rows - 2);
        let fy = v - j as f64;
        let i00 = j * self.cols + i;
        let i10 = j * self.cols + i_next;
        let i01 = (j + 1) * self.cols + i;
        let i11 = (j + 1) * self.cols + i_next;

        let mut rel = [0.; 4];
        for k in 0..4 {
            let a = mix(
                f64::from(self.relief[i00][k]),
                f64::from(self.relief[i10][k]),
                fx,
            );
            let b = mix(
                f64::from(self.relief[i01][k]),
                f64::from(self.relief[i11][k]),
                fx,
            );
            rel[k] = mix(a, b, fy);
        }
        let sx = mix(
            mix(
                f64::from(self.strike[i00][0]),
                f64::from(self.strike[i10][0]),
                fx,
            ),
            mix(
                f64::from(self.strike[i01][0]),
                f64::from(self.strike[i11][0]),
                fx,
            ),
            fy,
        );
        let sy = mix(
            mix(
                f64::from(self.strike[i00][1]),
                f64::from(self.strike[i10][1]),
                fx,
            ),
            mix(
                f64::from(self.strike[i01][1]),
                f64::from(self.strike[i11][1]),
                fx,
            ),
            fy,
        );
        let bearing = 0.5 * sy.atan2(sx);
        let nj = v.round().clamp(0., (self.rows - 1) as f64) as usize;
        (
            atlas_materials::SettingRelief {
                base_m: rel[0],
                swells_m: rel[1],
                hills_m: rel[2],
                ridged: rel[3],
            },
            self.crust[nj * self.cols + ni],
            bearing,
        )
    }

    fn strike_at(&self, p: Point) -> f64 {
        self.sample(p).2
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baked_parent: Option<Arc<BakedParent>>,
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
    shore_forms: crate::continents::ShoreForms,
    small_islands: Vec<(Bounds, std::rc::Rc<dyn atlas_map::spatial::AreaMask>, f64)>,
    belts: Option<BeltRelief>,
    province_field: ProvinceField,
    envelopes: BoundsIndex,
    nearby: RefCell<Vec<usize>>,
    ridges: Vec<LineIndex>,
    platforms: Vec<Option<Platform>>,
    grades: Vec<Platform>,
    relief: relief::Relief,
    seafloor: Option<Seafloor>,
    parent: Option<Box<Evaluator<'a>>>,
    replaced_envelopes: BoundsIndex,
    replaced_ridges: Vec<LineIndex>,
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
        fidelity: f64,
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
        let inward = self.inward(p)?;
        if inward <= 0. {
            return Ok(None);
        }
        // Scallop the rim start inside the polygon so coarse world-scale basin and
        // plateau outlines do not draw ruler-straight contour edges when zoomed in.
        let key = f.id.0 as u64;
        let rim_wave = 0.65 * sampled_band(key ^ 0x3b71, p, (shoulder * 0.85).max(1.), fidelity)
            + 0.35 * sampled_band(key ^ 0x9c43, p, (shoulder * 0.28).max(1.), fidelity);
        let rim_offset = shoulder * 0.36 * (0.5 + 0.5 * rim_wave).clamp(0., 1.);
        let w = smooth((inward - rim_offset) / (shoulder * 0.64).max(1.));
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
        self.baked_parent
            .as_ref()
            .map(|b| b.world_frame)
            .or_else(|| self.parent.as_ref().map(|p| p.world_frame()))
            .unwrap_or(self.frame)
    }
    /// Bake a compact snapshot of this terrain (including any earthworks / reshaping)
    /// over a child map's frame so the child evaluates in O(1) without recursively
    /// constructing ancestor evaluators.
    pub fn bake_for_child(
        &self,
        kernel: &dyn SpatialKernel,
        child_frame: Bounds,
        child_footprint: Option<&atlas_map::RegionGeometry>,
        child_forms: &Landforms,
        local_mode: bool,
    ) -> Result<BakedParent, String> {
        // On local maps, bake the parent surface without sharp HeightAnchors and
        // re-apply parent_anchors analytically in local_height so narrow anchors keep
        // exact peak height without Catmull-Rom smoothing.
        let unanchored;
        let source = if local_mode && !self.anchors.is_empty() {
            unanchored = Terrain {
                anchors: vec![],
                ..self.clone()
            };
            &unanchored
        } else {
            self
        };
        let ev = source.evaluator(kernel)?;
        let parent_detail = ev.detail();
        let parent_resolved_m = parent_detail
            .finest_in(child_frame)
            .min(self.reading_m() / f64::from(self.adaptive_multiplier().min(4)))
            .max(0.5);
        let w = (child_frame.2 - child_frame.0).abs().max(1.);
        let h = (child_frame.3 - child_frame.1).abs().max(1.);
        let child_span = w.min(h);
        let (min_n, max_n) = if local_mode {
            (48u32, 128u32)
        } else {
            (48u32, 96u32)
        };
        let target_step = (parent_resolved_m * 0.5)
            .clamp(child_span / f64::from(max_n), child_span / f64::from(min_n));
        let cols = ((w / target_step).ceil() as u32 + 5).clamp(min_n, max_n);
        let rows = ((h / target_step).ceil() as u32 + 5).clamp(min_n, max_n);
        let pad_x = 2. * w / f64::from(cols.saturating_sub(5).max(1));
        let pad_y = 2. * h / f64::from(rows.saturating_sub(5).max(1));
        let bounds = Bounds(
            child_frame.0 - pad_x,
            child_frame.1 - pad_y,
            child_frame.2 + pad_x,
            child_frame.3 + pad_y,
        );
        let boundary = child_footprint
            .map(|f| crate::spatial::Boundary::new(kernel, f))
            .transpose()?;
        let collar_limit = child_span * 0.13 + 2.5 * pad_x.max(pad_y);
        let mut heights = vec![0.0_f32; (cols * rows) as usize];
        for r in 0..rows {
            let v = f64::from(r) / f64::from(rows - 1);
            let y = mix(bounds.1, bounds.3, v);
            for c in 0..cols {
                let u = f64::from(c) / f64::from(cols - 1);
                let x = mix(bounds.0, bounds.2, u);
                let p = [x, y];
                if !local_mode {
                    let room = match &boundary {
                        Some(b) => b.inside_distance(p)?,
                        None => edge_distance(child_frame, p),
                    };
                    if room > collar_limit {
                        continue;
                    }
                }
                heights[(r * cols + c) as usize] = ev.height(p, 0.)? as f32;
            }
        }
        let parent_anchors: Vec<HeightAnchor> = self
            .anchors
            .iter()
            .copied()
            .filter(|a| crate::spatial::intersects(a.support(), bounds))
            .collect();
        let replaced_forms: Vec<Arc<crate::landforms::Form>> = if local_mode {
            let child_by_id: std::collections::BTreeMap<_, _> =
                child_forms.forms.iter().map(|f| (f.id, f)).collect();
            self.forms
                .forms
                .iter()
                .filter(|old| {
                    child_by_id
                        .get(&old.id)
                        .is_some_and(|new_f| new_f.as_ref() != old.as_ref())
                })
                .cloned()
                .collect()
        } else {
            vec![]
        };
        let has_parent_earthworks = self.earthworks.iter().any(|g| {
            matches!(
                g,
                SurfaceChange::Displacement(_)
                    | SurfaceChange::Reshaping(_)
                    | SurfaceChange::Grading(_)
            )
        });
        Ok(BakedParent {
            bounds,
            cols,
            rows,
            heights,
            parent_resolved_m,
            world_frame: self.world_frame(),
            parent_anchors,
            parent_anchor_count: self.anchors.len(),
            replaced_forms,
            has_parent_earthworks,
        })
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
            // Rock contacts are broad lithologic transitions: 2x (1 octave) keeps contacts
            // crisp without pushing quiet sedimentary interiors to 8x.
            out.extend(DetailTrigger::from_geometry(&p.geometry, 0.2 * base_m, 1));
            if !p.corridors.edges.is_empty() {
                out.extend(DetailTrigger::from_geometry(
                    &p.corridors.geometry(),
                    0.35 * base_m,
                    2,
                ));
            }
        }
        for belt in &self.structure.belts {
            if belt.axis.len() >= 2 {
                out.push(DetailTrigger::Path {
                    points: belt.axis.clone(),
                    extra_half_width_m: (belt.width * 0.3).min(base_m),
                    max_octaves: 2,
                });
            }
        }
        self.append_landform_triggers(base_m, &mut out);
        for a in &self.anchors {
            out.push(DetailTrigger::disc(a.point, a.radius.min(2.0 * base_m)));
        }
        out
    }
    fn append_landform_triggers(&self, base_m: f64, out: &mut Vec<crate::detail::DetailTrigger>) {
        use crate::detail::{DetailTrigger, MAX_ADAPTIVE_OCTAVES};
        for f in &self.forms.forms {
            if matches!(f.framework, Some(Framework::Sculpted { .. })) {
                let half_w = (f.width * 0.5).clamp(base_m * 0.25, base_m * 1.2);
                out.extend(DetailTrigger::from_geometry(
                    &f.geometry(),
                    half_w,
                    MAX_ADAPTIVE_OCTAVES,
                ));
                continue;
            }
            let r = f.length.max(f.width).max(base_m * 0.5);
            match f.kind {
                Shape::Crater | Shape::Caldera => {
                    out.push(DetailTrigger::crater(f.center, r));
                }
                Shape::Volcano | Shape::CinderCone | Shape::Outcrop | Shape::Ledge => {
                    out.push(DetailTrigger::disc(
                        f.center,
                        (f.width * 0.9).clamp(base_m * 0.4, 2.0 * base_m),
                    ));
                }
                Shape::ShieldVolcano
                | Shape::Seamount
                | Shape::StructuralDome
                | Shape::Inselberg => {
                    out.push(DetailTrigger::Disc {
                        center: f.center,
                        radius_m: (f.width * 0.85).clamp(base_m * 0.4, 1.8 * base_m),
                        max_octaves: 2,
                    });
                }
                Shape::Escarpment | Shape::FaultBlocks | Shape::Cuesta | Shape::Trench => {
                    out.extend(DetailTrigger::from_geometry(
                        &f.geometry(),
                        (f.width * 0.35).min(base_m),
                        MAX_ADAPTIVE_OCTAVES,
                    ));
                }
                Shape::Range
                | Shape::FoldBelt
                | Shape::Valley
                | Shape::RiftFloor
                | Shape::SpreadingRidge
                | Shape::Transform => {
                    out.extend(DetailTrigger::from_geometry(
                        &f.geometry(),
                        (f.width * 0.35).min(base_m),
                        2,
                    ));
                }
                Shape::Plateau | Shape::LavaPlateau | Shape::Mesa => {
                    out.extend(DetailTrigger::from_geometry(
                        &f.geometry(),
                        0.35 * base_m,
                        2,
                    ));
                }
                Shape::Basin => {
                    out.extend(DetailTrigger::from_geometry(&f.geometry(), 0.3 * base_m, 1));
                }
            }
        }
    }
    pub fn evaluator<'a>(&'a self, kernel: &'a dyn SpatialKernel) -> Result<Evaluator<'a>, String> {
        self.evaluator_at_depth(kernel, 0)
    }

    fn evaluator_at_depth<'a>(
        &'a self,
        kernel: &'a dyn SpatialKernel,
        depth: usize,
    ) -> Result<Evaluator<'a>, String> {
        // Depth-0 handoff: regional maps and local maps (with active roughness, parent
        // earthworks, or a local parent) read O(1) directly from their BakedParent so
        // border collars never recursively re-evaluate ancestor landform/coast trees.
        // Zero-roughness bare local maps and tests without a BakedParent fall back to
        // evaluating their immediate parent at depth 1.
        let use_baked_only = self.baked_parent.as_ref().is_some_and(|b| {
            depth >= 1
                || !self.local
                || self.roughness > 0.
                || b.has_parent_earthworks
                || self.parent.as_ref().is_some_and(|p| p.local)
        });
        let parent = if use_baked_only {
            None
        } else {
            self.parent
                .as_ref()
                .map(|p| p.evaluator_at_depth(kernel, depth + 1).map(Box::new))
                .transpose()?
        };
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
        let shore_forms = crate::continents::ShoreForms::of(&self.continents);
        let small_limit = self.wavelength * 0.08;
        let mut small_islands = Vec::new();
        for mass in &self.continents.land {
            for rings in crate::continents::polygons(&mass.geometry)? {
                let part = atlas_map::Geometry::Polygon {
                    coordinates: rings.clone(),
                };
                let b = kernel.bounds(&part)?;
                let extent = (b.2 - b.0).max(b.3 - b.1);
                if extent < small_limit {
                    let width = kernel.area(&part)?.sqrt().max(1.);
                    if width < small_limit {
                        let mask = kernel.prepare_area(&part)?;
                        small_islands.push((b, mask, width));
                    }
                }
            }
        }
        let seafloor = Seafloor::new(kernel, &self, &coasts)?;
        let provinces = crate::structure::ProvinceLocator::new(kernel, &self.structure.provinces)?;
        let wrap_x = if self.parent.is_none() {
            self.coordinates().width()
        } else {
            None
        };
        let province_field = ProvinceField::build(self.frame, wrap_x, &provinces, &self.structure)?;
        let relief = if wrap_x.is_none() && (self.parent.is_some() || self.baked_parent.is_some()) {
            relief::Relief::for_frame(self.seed, self.frame, |p| province_field.strike_at(p))?
        } else {
            relief::Relief::world_only(self.seed)?
        };
        let mut envelopes = BoundsIndex::default();
        let ridges = self
            .forms
            .forms
            .iter()
            .map(|f| {
                envelopes.push(f.support());
                f.ridge_index()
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
        let parent_source = parent
            .as_ref()
            .map(|p| &p.source)
            .or(self.parent.as_deref());
        let (changed_forms, replaced_forms) = match parent_source.filter(|_| self.local) {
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
        let mut replaced_envelopes = BoundsIndex::default();
        let mut replaced_ridges = Vec::new();
        if self.local && parent.is_none() {
            if let Some(baked) = &self.baked_parent {
                for f in &baked.replaced_forms {
                    replaced_envelopes.push(f.support());
                    replaced_ridges.push(f.ridge_index());
                }
            }
        }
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
            shore_forms,
            small_islands,
            province_field,
            envelopes,
            nearby: RefCell::default(),
            ridges,
            platforms,
            relief,
            seafloor,
            parent,
            replaced_envelopes,
            replaced_ridges,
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
                }) = zone.level(f, p, base, fidelity)?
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
    fn selected_relief(&self, p: Point, selected: &[bool], fidelity: f64) -> f64 {
        let mut nearby = self.nearby.borrow_mut();
        self.envelopes
            .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut nearby);
        let mut crest: f64 = 0.;
        let mut excavation: f64 = 0.;
        for &i in nearby.iter() {
            if !selected[i] {
                continue;
            }
            let h = self.source.forms.forms[i].sample_profile(p, &self.ridges[i], fidelity);
            crest = crest.max(h);
            excavation = excavation.min(h);
        }
        crest + excavation
    }
    fn replaced_baked_relief(&self, p: Point, fidelity: f64) -> f64 {
        let Some(baked) = &self.source.baked_parent else {
            return 0.;
        };
        if baked.replaced_forms.is_empty() {
            return 0.;
        }
        let mut nearby = self.nearby.borrow_mut();
        self.replaced_envelopes
            .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut nearby);
        let mut crest: f64 = 0.;
        let mut excavation: f64 = 0.;
        for &i in nearby.iter() {
            let h = baked.replaced_forms[i].sample_profile(p, &self.replaced_ridges[i], fidelity);
            crest = crest.max(h);
            excavation = excavation.min(h);
        }
        crest + excavation
    }
    fn local_height(&self, p: Point, fidelity: f64) -> Result<f64, String> {
        let terrain = &self.source;
        let (base, parent_resolved_m, replaced_relief, parent_anchors, parent_anchor_count) =
            if let Some(parent) = self.parent.as_deref() {
                (
                    parent.height(p, fidelity)?,
                    parent.fidelity_floor(p),
                    parent.selected_relief(p, &self.replaced_forms, fidelity),
                    parent.source.anchors.as_slice(),
                    parent.source.anchors.len(),
                )
            } else if let Some(baked) = &terrain.baked_parent {
                let mut h = baked.sample(p);
                if !baked.parent_anchors.is_empty() {
                    let distance = self.coasts.distance(p)?;
                    for anchor in &baked.parent_anchors {
                        let r = terrain
                            .coordinates()
                            .dx(p[0] - anchor.point[0])
                            .hypot(p[1] - anchor.point[1])
                            / anchor.radius;
                        if r < 1. && h.signum() == anchor.height.signum() {
                            let coast_weight = if r == 0. {
                                1.
                            } else {
                                smooth(distance.abs() / (r * anchor.radius * 0.25))
                            };
                            h = mix(h, anchor.height, coast_weight * smooth(1. - r));
                        }
                    }
                }
                (
                    h,
                    baked.parent_resolved_m,
                    self.replaced_baked_relief(p, fidelity),
                    baked.parent_anchors.as_slice(),
                    baked.parent_anchor_count,
                )
            } else {
                return Err("Missing local terrain parent".into());
            };
        let room = match &self.boundary {
            Some(b) => b.inside_distance(p)?,
            None => edge_distance(terrain.frame, p),
        };
        let edge = smooth(room / (0.1 * span(terrain.frame)));
        if edge == 0. {
            return Ok(base);
        }
        let (rock_relief, crust, strike) = self.province_field.sample(p);
        let grain = if crust.item().marine {
            0.
        } else {
            let (s, c) = strike.sin_cos();
            let q = [(c * p[0] + s * p[1]) * 0.48, -s * p[0] + c * p[1]];
            let scale = crust.item().grain;
            terrain.roughness
                * scale
                * (0.22 * sampled_band(terrain.seed, q, scale * 4., fidelity)
                    + 0.06 * sampled_band(terrain.seed ^ 47, q, scale, fidelity))
        };
        let band_pass = if base > 0. && parent_resolved_m > fidelity * 1.05 {
            smooth(base / 12.)
                * self.relief.band_pass_residual(
                    terrain.coordinates(),
                    p,
                    relief::ReliefSampleCtx {
                        rock_relief,
                        crust,
                        fidelity,
                        band_max_m: Some(parent_resolved_m),
                        roughness: terrain.roughness,
                    },
                )
        } else {
            0.
        };
        let delta = self.selected_relief(p, &self.changed_forms, fidelity) - replaced_relief
            + band_pass
            + grain;
        let radius_fraction = |a: &HeightAnchor| {
            terrain
                .coordinates()
                .dx(p[0] - a.point[0])
                .hypot(p[1] - a.point[1])
                / a.radius
        };
        let protected = parent_anchors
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
        for a in terrain.anchors.iter().skip(parent_anchor_count) {
            height = mix(height, a.height, edge * smooth(1. - radius_fraction(a)));
        }
        Ok(height)
    }
    /// The ground between landforms, from the rock about the point.
    fn background(&self, p: Point, fidelity: f64) -> Result<f64, String> {
        let terrain = &self.source;
        let (rock_relief, crust, _strike) = self.province_field.sample(p);
        Ok(self.relief.height_with_ctx(
            terrain.coordinates(),
            p,
            relief::ReliefSampleCtx {
                rock_relief,
                crust,
                fidelity,
                band_max_m: None,
                roughness: terrain.roughness,
            },
        ))
    }
    /// How far the shore's lowland ramp reaches inland: the form of the nearest coast
    /// reach sets it, so a fjord or cliffed coast rises within a few kilometres and a
    /// barrier coast lies before a plain tens of kilometres wide; it wanders about that
    /// along the shore. Small coastal islands cap their ramp to their own width
    /// (strictly inside their exact polygon mask so no rectangular bounding-box seam
    /// appears).
    fn shore_reach(&self, p: Point, distance: f64, fidelity: f64) -> Result<f64, String> {
        let terrain = &self.source;
        let wander = terrain.band(
            terrain.seed ^ 0xc0a5,
            p,
            terrain.wavelength * 0.12,
            fidelity,
        );
        let plain = terrain.wavelength * 0.02;
        let lowland =
            self.shore_forms
                .lowland(p, distance.abs().max(plain), distance.abs() + 4. * plain);
        let mut reach = plain * lowland * (0.8 * wander).exp();
        if distance > 0. && !self.small_islands.is_empty() {
            let mut pt_geom = None;
            for (b, mask, width) in &self.small_islands {
                if crate::spatial::contains(*b, p) {
                    let g = pt_geom.get_or_insert(atlas_map::Geometry::Point {
                        coordinates: Position::XY(p),
                    });
                    if mask.covers(g)? {
                        reach = reach.min((width * 0.35).max(150.));
                        break;
                    }
                }
            }
        }
        Ok(reach)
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
                depth + smooth(-distance / self.shore_reach(p, distance, fidelity)?) * rise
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
                return Ok(smooth(distance / self.shore_reach(p, distance, fidelity)?) * ground);
            }
            let level = self.terrain_forms(p, base + structural.unwrap_or(0.), false, fidelity)?;
            let inland = if level < 24. {
                24. * 24. / (48. - level)
            } else {
                level
            };
            smooth(distance / self.shore_reach(p, distance, fidelity)?) * inland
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
            return self.local_height(p, fidelity);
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
        if self.parent.is_some() || terrain.baked_parent.is_some() {
            let room = match &self.boundary {
                Some(b) => b.inside_distance(p)?,
                None => edge_distance(terrain.frame, p),
            };
            let weight = smooth(room / (span(terrain.frame) * 0.1));
            if weight < 1. {
                let parent_h = if let Some(parent) = &self.parent {
                    parent.height(p, fidelity)?
                } else if let Some(baked) = &terrain.baked_parent {
                    baked.sample(p)
                } else {
                    height
                };
                height = mix(parent_h, height, weight);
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
            surface.materialize_adaptive(window, &self.detail, fidelity, &|p, _local_fid| {
                // Sample at the local DetailMap cell fidelity (telescoping smoothly around
                // each feature) rather than the rectangular Surface tile's minimum, so fine
                // hillside grain never pops on as square tile stamps around small outcrops.
                self.height(p, fidelity.max(self.detail.at(p)))
                    .unwrap_or_else(|e| {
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
                    reaches: Vec::new(),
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
            forms: Arc::new(Landforms::default()),
            anchors: vec![],
            grades: vec![],
            parent: None,
            baked_parent: None,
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
    fn a_fjord_shore_rises_close_behind_the_water_and_a_barrier_shore_lies_before_a_plain() {
        use crate::continents::coast_form::{CoastForm, CoastGround, Margin};
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 400_000., 400_000.);
        let land_poly = rectangle(Bounds(40_000., 40_000., 360_000., 360_000.));
        let reach = |name: &str, form, x: f64| crate::continents::CoastReach {
            id: Id::from_name(name),
            form,
            parent: None,
            cause: CoastGround {
                latitude: None,
                relief_m: None,
                margin: Margin::Continental,
                parent: None,
            },
            course: vec![[x, 40_000.], [x, 360_000.]],
        };
        let terrain = |west, east| Terrain {
            earthworks: vec![],
            geography: None,
            sampling_metres: Some(4_000.),
            adaptive_multiplier: Some(1),
            constructed: true,
            local: false,
            frame,
            footprint: None,
            wavelength: 200_000.,
            belt_width: None,
            seed: 33,
            roughness: 0.75,
            continents: Arc::new(Continents {
                land: vec![Arc::new(Landmass {
                    id: Id::from_name("land"),
                    origin: Default::default(),
                    geometry: land_poly.clone(),
                    pinned: false,
                    reaches: vec![reach("west", west, 40_000.), reach("east", east, 360_000.)],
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
            forms: Arc::new(Landforms::default()),
            anchors: vec![],
            grades: vec![],
            parent: None,
            baked_parent: None,
        };
        // The share of the inland ground reached 3 km behind each shore, over its length.
        let risen = |ev: &Evaluator<'_>, x: f64, inland: f64| {
            (0..30)
                .map(|i| {
                    let y = 60_000. + f64::from(i) * 9_000.;
                    let near = ev.height([x, y], 1_000.).unwrap();
                    let far = ev.height([inland, y], 1_000.).unwrap();
                    (near / far.max(1.)).clamp(0., 2.)
                })
                .sum::<f64>()
                / 30.
        };
        let shores = |west, east| {
            let t = terrain(west, east);
            let ev = t.evaluator(&k).unwrap();
            (risen(&ev, 43_000., 70_000.), risen(&ev, 357_000., 330_000.))
        };
        let (fjord, barrier) = shores(CoastForm::Fjord, CoastForm::BarrierAndLagoon);
        assert!(
            fjord > barrier + 0.25,
            "fjord {fjord:.2} barrier {barrier:.2}"
        );
        let (barrier, fjord) = shores(CoastForm::BarrierAndLagoon, CoastForm::Fjord);
        assert!(
            fjord > barrier + 0.25,
            "swapped: fjord {fjord:.2} barrier {barrier:.2}"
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
                        reaches: Vec::new(),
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
                    reaches: Vec::new(),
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
            forms: Arc::new(Landforms::default()),
            anchors: vec![],
            grades: vec![],
            parent: None,
            baked_parent: None,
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

    #[test]
    fn baked_parent_evaluates_without_recursion_bridges_world_to_city_and_keeps_small_islands_elevated(
    ) {
        let k = NativeGeos::new(0.01).unwrap();
        let world_frame = Bounds(0., 0., 4_000_000., 2_000_000.);
        let mainland = rectangle(Bounds(400_000., 300_000., 2_400_000., 1_700_000.));
        // A 4 km coastal island offshore from the mainland.
        let small_island = rectangle(Bounds(2_500_000., 998_000., 2_504_000., 1_002_000.));
        let continents = Arc::new(Continents {
            land: vec![
                Arc::new(Landmass {
                    id: Id::from_name("main"),
                    origin: Default::default(),
                    geometry: mainland.clone(),
                    pinned: false,
                    reaches: Vec::new(),
                }),
                Arc::new(Landmass {
                    id: Id::from_name("island"),
                    origin: Default::default(),
                    geometry: small_island.clone(),
                    pinned: false,
                    reaches: Vec::new(),
                }),
            ],
        });
        let structure = Arc::new(Structure {
            provinces: vec![
                Arc::new(Province {
                    id: Id::from_name("main-prov"),
                    parent: Id::from_name("main"),
                    pinned: false,
                    geometry: mainland,
                    center: [1_400_000., 1_000_000.],
                    crust: Crust::Metamorphic,
                    bearing: 0.4,
                    length: 1_200_000.,
                    corridors: Default::default(),
                }),
                Arc::new(Province {
                    id: Id::from_name("island-prov"),
                    parent: Id::from_name("island"),
                    pinned: false,
                    geometry: small_island,
                    center: [2_502_000., 1_000_000.],
                    crust: Crust::Volcanic,
                    bearing: 0.1,
                    length: 4_000.,
                    corridors: Default::default(),
                }),
            ],
            belts: vec![],
        });
        let world = Terrain {
            earthworks: vec![],
            geography: None,
            sampling_metres: Some(14_000.),
            adaptive_multiplier: Some(8),
            constructed: true,
            local: false,
            frame: world_frame,
            footprint: None,
            wavelength: 1_500_000.,
            belt_width: None,
            seed: 42,
            roughness: 0.85,
            continents: continents.clone(),
            structure: structure.clone(),
            forms: Arc::new(Landforms::default()),
            anchors: vec![],
            grades: vec![],
            parent: None,
            baked_parent: None,
        };
        let world_ev = world.evaluator(&k).unwrap();
        let island_h = world_ev.height([2_502_000., 1_000_000.], 200.).unwrap();
        assert!(
            island_h > 15.,
            "4 km coastal island should rise realistically instead of pancaking, got {island_h:.2} m"
        );

        // Direct World -> City jump (10 km x 10 km) using BakedParent with parent: None.
        let city_frame = Bounds(1_200_000., 900_000., 1_210_000., 910_000.);
        let child_forms = Arc::new(Landforms::default());
        let baked = Arc::new(
            world
                .bake_for_child(&k, city_frame, None, &child_forms, true)
                .unwrap(),
        );
        let city = Terrain {
            earthworks: vec![],
            geography: None,
            sampling_metres: Some(30.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: true,
            frame: city_frame,
            footprint: None,
            wavelength: 5_500.,
            belt_width: None,
            seed: 42,
            roughness: 0.85,
            continents,
            structure,
            forms: child_forms,
            anchors: vec![],
            grades: vec![],
            parent: None,
            baked_parent: Some(baked.clone()),
        };
        let city_ev = city.evaluator(&k).unwrap();
        // Border matches baked parent continuously.
        let border_pt = [city_frame.0, 905_000.];
        let border_diff = (city_ev.height(border_pt, 10.).unwrap() - baked.sample(border_pt)).abs();
        assert!(
            border_diff < 0.2,
            "city border must match baked parent, diff = {border_diff:.3} m"
        );
        // Interior adds genuine band-pass mid-scale relief over the baked parent.
        let residuals: Vec<f64> = (0..40)
            .map(|i| {
                let p = [1_202_000. + f64::from(i) * 150., 905_000.];
                city_ev.height(p, 10.).unwrap() - baked.sample(p)
            })
            .collect();
        let mean = residuals.iter().sum::<f64>() / residuals.len() as f64;
        let std = (residuals.iter().map(|v| (v - mean).powi(2)).sum::<f64>()
            / residuals.len() as f64)
            .sqrt();
        assert!(
            std > 1.5,
            "direct World->City baked handoff must bridge spectral gap with mid-scale relief, got std={std:.2} m"
        );
    }

    #[test]
    fn platform_rim_scallops_straight_polygon_edges_at_regional_fidelity() {
        let k = atlas_gis::geometry::NativeGeos::new(0.01).unwrap();
        let bounds = Bounds(0., 0., 100_000., 100_000.);
        let outline = atlas_map::regions::rectangle(bounds);
        let province = crate::structure::Province {
            pinned: false,
            id: Id::from_name("flat-basin-prov"),
            parent: Id::NIL,
            geometry: outline.clone(),
            center: [50_000., 50_000.],
            crust: Crust::Sedimentary,
            bearing: 0.,
            length: 100_000.,
            corridors: crate::spatial::Graph::default(),
        };
        let mut form = crate::landforms::Form::declared(
            &k,
            &province,
            7,
            crate::landforms::FormControls::default(),
            Shape::Basin,
            Id::from_name("flat-basin"),
        )
        .unwrap();
        form.framework = Some(Framework::Platform {
            outline: outline.clone(),
            bounds,
            shoulder: 10_000.,
            tilt: 0.,
            steps: 0.,
            fill_metres: 0.,
        });
        let platform = Platform::new(&k, &outline).unwrap();
        // Sample parallel to the straight south boundary (y = 3_500 m inside a 10 km shoulder):
        // scalloped rim weights must vary organically rather than stay constant along a line.
        let weights: Vec<f64> = (1..20)
            .map(|i| {
                platform
                    .level(&form, [f64::from(i) * 4_500., 3_500.], 240., 80.)
                    .unwrap()
                    .map_or(0., |g| g.weight)
            })
            .collect();
        let spread = weights.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - weights.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(
            spread > 0.15,
            "platform rim must scallop straight edges instead of drawing a flat straight line, got weight spread {spread:.3}"
        );
    }
}
