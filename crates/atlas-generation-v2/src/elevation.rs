use crate::chance::{sampled_band, Chance, Fractal, FractalShape};
use crate::{
    continents::{CoastIndex, Continents},
    landforms::{Framework, Landforms, Shape},
    spatial::{edge_distance, mix, smooth, span, LineIndex, Point},
    structure::{Corridor, Crust, Structure},
    surface::Surface,
};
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IslandCrownKind {
    CordilleranSpine,
    MoraineOutwash,
    VolcanicCone,
    SteppedMesa,
    CarbonateKey,
}

struct LagoonShoal {
    center: Point,
    rx_m: f64,
    ry_m: f64,
    bearing_rad: f64,
    depth_m: f64,
    pedestal: bool,
    key_seed: u64,
}

struct IndexedIsland {
    mask: std::rc::Rc<dyn atlas_map::spatial::AreaMask>,
    center: Point,
    rx_m: f64,
    ry_m: f64,
    bearing_rad: f64,
    width_m: f64,
    crown: IslandCrownKind,
    peak_m: f64,
    shoal_reach_m: f64,
    shoal_depth_m: f64,
    breach_az: Option<f64>,
    key_seed: u64,
}
enum AppliedSurface<'a> {
    Displacement(crate::hydrology::Earthworks<'a>),
    Reshaping(crate::hydrology::Reshaped<'a>),
    Grading(crate::street::LocalGrading<'a>),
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
        let pack_relief = |r: crate::materials::SettingRelief| {
            [
                r.base_m as f32,
                r.swells_m as f32,
                r.hills_m as f32,
                r.ridged as f32,
            ]
        };
        let default_relief = pack_relief(Crust::Sedimentary.properties().relief);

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
                    relief[idx] = pack_relief(p.crust.properties().relief);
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

    fn sample(&self, p: Point) -> (crate::materials::SettingRelief, Crust, f64) {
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
            crate::materials::SettingRelief {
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedParent {
    /// Adaptive `f64` surface capturing the immediate parent's effective terrain (excluding
    /// sharp vector `Displacement` cuts inherited by child hydrology/works) over this child's
    /// padded frame. Stored out-of-line at `<elevation_pack_key>.parent-surface`.
    #[serde(skip)]
    pub surface: Option<Arc<Surface>>,
    /// The finest ground detail the parent map already shows here, in metres. This map adds only
    /// finer detail, so nothing is drawn twice.
    pub ground_resolved_m: f64,
    /// The same for the parent's landforms: how finely it already drew their ridges and slopes.
    pub patch_resolved_m: f64,
    /// Number of leading `Terrain.anchors` inherited from the parent.
    pub anchor_count: usize,
    /// Landform IDs already baked into the captured parent terrain.
    #[serde(default)]
    pub inherited_forms: std::collections::BTreeSet<Id>,
    /// Geological province IDs already present on the immediate parent.
    #[serde(default)]
    pub inherited_provinces: std::collections::BTreeSet<Id>,
    /// Closed inland-sea polygons intersecting this child's padded frame.
    #[serde(default)]
    pub inland_seas: Vec<atlas_map::Geometry>,
    /// True when the child refined coastlines (`Source::Regional`); false when coastlines
    /// were inherited verbatim (`Source::Local`).
    #[serde(default)]
    pub refined_coasts: bool,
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
    #[serde(default)]
    pub world_frame: Option<Bounds>,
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
    #[serde(default)]
    pub captured_parent: Option<CapturedParent>,
}

impl Default for Terrain {
    fn default() -> Self {
        Self {
            earthworks: vec![],
            geography: None,
            sampling_metres: None,
            adaptive_multiplier: None,
            constructed: false,
            local: false,
            frame: Bounds(0., 0., 1., 1.),
            world_frame: None,
            footprint: None,
            wavelength: 1.,
            belt_width: None,
            seed: 0,
            roughness: 0.65,
            continents: Arc::new(Continents::default()),
            structure: Arc::new(Structure {
                provinces: vec![],
                belts: vec![],
            }),
            forms: Arc::new(Landforms::default()),
            anchors: vec![],
            grades: vec![],
            captured_parent: None,
        }
    }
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
    small_islands: Vec<IndexedIsland>,
    lagoon_shoals: Vec<LagoonShoal>,
    island_envelopes: BoundsIndex,
    shoal_envelopes: BoundsIndex,
    lagoon_envelopes: BoundsIndex,
    island_hits: RefCell<Vec<usize>>,
    belts: Option<BeltRelief>,
    province_field: ProvinceField,
    envelopes: BoundsIndex,
    nearby: RefCell<Vec<usize>>,
    ridges: Vec<LineIndex>,
    form_fields: crate::landforms::fields::LandformFields,
    grades: Vec<Platform>,
    relief: relief::Relief,
    seafloor: Option<Seafloor>,
    captured_parent: Option<CapturedParent>,
    added_forms: Vec<bool>,
}
struct Seafloor {
    shelf: Option<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>,
    inland: Option<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>,
    shelf_break: LineIndex,
    inland_break: LineIndex,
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
            .any(|p| p.crust.properties().marine)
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
        let collect_where =
            |pred: fn(Crust) -> bool| -> Result<Option<atlas_map::Geometry>, String> {
                let mut shapes = Vec::new();
                for p in terrain.structure.provinces.iter().filter(|p| pred(p.crust)) {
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
        let break_step_m = (terrain.wavelength * 0.008).clamp(500., 12_000.);
        let submarine_break = |area: &Option<atlas_map::Geometry>| -> Result<LineIndex, String> {
            let mut segments = Vec::new();
            if let Some(geom) = area {
                for ring in crate::continents::polygons(geom)?.iter().flatten() {
                    for w in ring.windows(2) {
                        let a = crate::spatial::xy(w[0]);
                        let b = crate::spatial::xy(w[1]);
                        let seg_len = (b[0] - a[0]).hypot(b[1] - a[1]);
                        if seg_len <= 1e-6 {
                            continue;
                        }
                        let n_sub = (seg_len / break_step_m).ceil().max(1.) as usize;
                        for k_s in 0..n_sub {
                            let t0 = k_s as f64 / n_sub as f64;
                            let t1 = (k_s + 1) as f64 / n_sub as f64;
                            let sa = [mix(a[0], b[0], t0), mix(a[1], b[1], t0)];
                            let sb = [mix(a[0], b[0], t1), mix(a[1], b[1], t1)];
                            let mid = [(sa[0] + sb[0]) * 0.5, (sa[1] + sb[1]) * 0.5];
                            // Ignore artificial `clip_by_rect` edges along `search` so regional
                            // frames never acquire a rectangular shelf break around the crop window.
                            if edge_distance(search, mid) > 1.0
                                && terrain.coordinates().margin(mid) > 0.
                                && coast.distance(mid)? < -terrain.wavelength * 0.00005
                            {
                                segments.push((Id::NIL, sa, sb));
                            }
                        }
                    }
                }
            }
            Ok(LineIndex::new(segments))
        };
        // Drowned continental crust (embayments, bottleneck bays, sounds, fjords, refined inlets)
        // and `ShelfSediment` together form the physical continental shelf block; its outer
        // submarine perimeter is the true shelf break from which the continental slope descends.
        let shelf = collect_where(|c| c == Crust::ShelfSediment || !c.properties().marine)?;
        let inland = collect_where(|c| c == Crust::MarineSediment)?;
        let shelf_break = submarine_break(&shelf)?;
        let inland_break = submarine_break(&inland)?;
        let draw = Chance::for_seed(terrain.seed, "seafloor relief");
        Ok(Some(Self {
            shelf: shelf.map(|g| k.prepare_area(&g)).transpose()?,
            inland: inland.map(|g| k.prepare_area(&g)).transpose()?,
            shelf_break,
            inland_break,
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
        let wiggle = terrain.band(terrain.seed, p, terrain.wavelength * 0.32, fidelity);
        let point = atlas_map::Geometry::Point {
            coordinates: Position::XY(p),
        };
        let narrow_shelf = (terrain.wavelength * 0.016).clamp(1_200., 24_000.);
        let near_ramp = smooth((offshore / narrow_shelf).clamp(0., 1.));
        let d = self
            .shelf_break
            .nearest(p)
            .map_or(f64::INFINITY, |(_, d)| d);
        let on_shelf = self
            .shelf
            .as_ref()
            .map(|m| m.covers(&point))
            .transpose()?
            .unwrap_or(false);
        // Both sides of `shelf_break` meet continuously at `-185 * near_ramp` as `d -> 0`,
        // eliminating lateral cliff jumps near shore, 96x96 province-grid blocks, and outer
        // shelf-edge steps while letting the continental slope grade over `reach` / `slope_span`.
        let mut marine_depth = if on_shelf {
            let across = if d.is_finite() {
                smooth((offshore / (offshore + d).max(1.)).clamp(0., 1.))
            } else {
                smooth((offshore / (terrain.wavelength * 0.10)).clamp(0., 1.))
            };
            -(145. + 40. * (0.5 + 0.5 * wiggle)) * across.min(near_ramp)
        } else {
            // The slope is steep off active margins and runs out in a long rise off passive shelves,
            // always grading smoothly from 0 m at the shoreline across a narrow nearshore shelf.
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
            let slope_span = (terrain.wavelength * 0.085).clamp(8_000., 135_000.);
            let off_slope = smooth(((offshore - narrow_shelf * 0.45) / slope_span).clamp(0., 1.));
            let slope = smooth(d / reach).min(off_slope);
            // Gullies and canyons score the slope where the gully field crosses nought.
            let z = world.sample(p, |q| self.gullies.sample(q, fidelity)) / 0.09;
            let gully = (1. - z.abs() / 0.35).max(0.).powi(2) * 4. * slope * (1. - slope);
            let young = self.ridges.nearest(p).map_or(0., |(_, d_r)| {
                (-d_r / 350_000.).exp() * smooth(d_r / 40_000.)
            });
            let hills =
                world.sample(p, |q| self.hills.sample(q, fidelity)) / 0.09 * (20. + 140. * young);
            -(145. + 40. * (0.5 + 0.5 * wiggle)) * near_ramp
                - slope * (3410. + 300. * wiggle)
                - 650. * gully
                + slope * slope * hills
        };
        if self
            .inland
            .as_ref()
            .map(|m| m.covers(&point))
            .transpose()?
            .unwrap_or(false)
        {
            let inland_target = -(390. + 180. * wiggle)
                * smooth((offshore / (terrain.wavelength * 0.055)).clamp(0., 1.));
            let d_in = self
                .inland_break
                .nearest(p)
                .map_or(f64::INFINITY, |(_, d_i)| d_i);
            let w_in = if d_in.is_finite() {
                smooth((d_in / narrow_shelf).clamp(0., 1.))
            } else {
                1.0
            };
            marine_depth = mix(marine_depth, inland_target, w_in);
        }
        Ok(marine_depth)
    }
}
struct Platform {
    interior: std::rc::Rc<dyn atlas_map::spatial::AreaMask>,
    boundary: LineIndex,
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
            (collision + 0.50 * arc) * (380. + 640. * terrain.roughness * folds) + 460. * rift_flank
                - 760. * rift_floor
        }
    }
}
impl Terrain {
    pub fn has_parent(&self) -> bool {
        self.captured_parent.is_some()
    }
    pub fn world_frame(&self) -> Bounds {
        self.world_frame.unwrap_or(self.frame)
    }
    pub fn parent_had_feature(&self, id: Id) -> bool {
        self.captured_parent.as_ref().is_some_and(|cp| {
            cp.inherited_forms.contains(&id) || cp.inherited_provinces.contains(&id)
        })
    }
    pub fn inland_sea_geometries(
        &self,
        k: &dyn SpatialKernel,
    ) -> Result<Vec<atlas_map::Geometry>, String> {
        if let Some(cp) = &self.captured_parent {
            return Ok(cp.inland_seas.clone());
        }
        Ok(self
            .continents
            .waters_in(k, self.coordinates())?
            .into_iter()
            .filter(|w| !w.open)
            .map(|w| w.geometry)
            .collect())
    }
    pub(crate) fn patch_step_for(&self, detail: &crate::detail::DetailMap) -> f64 {
        (self.reading_m() * 0.38).max(detail.finest_in(self.frame))
    }
    /// Capture the immediate parent's effective terrain (excluding sharp vector `Displacement`
    /// cuts inherited by the child) into a child-owned adaptive `f64` [`Surface`] so child
    /// evaluation runs in `O(1)` with zero ancestor pack loading.
    pub fn capture_parent(
        kernel: &dyn SpatialKernel,
        parent: &Self,
        child_frame: Bounds,
        refined_coasts: bool,
        overridden_pins: &std::collections::BTreeSet<Id>,
    ) -> Result<CapturedParent, String> {
        let parent_ev = parent.build_evaluator(kernel, true)?;
        let parent_quiet_m = parent.reading_m() / f64::from(parent.adaptive_multiplier().min(4));
        let pad = (span(child_frame) * 0.14).max(parent_quiet_m * 1.2);
        let domain = Bounds(
            child_frame.0 - pad,
            child_frame.1 - pad,
            child_frame.2 + pad,
            child_frame.3 + pad,
        );
        let parent_finest = parent_ev.detail.finest_in(domain).min(parent_quiet_m);
        let base_fidelity = (parent_quiet_m * 0.25)
            .min(span(domain) * 0.03)
            .max(parent_finest * 0.16)
            .min(parent_quiet_m * 0.25)
            .max(0.25);
        let tolerance = (0.0005 * parent_finest).clamp(0.005, 0.05);
        let overridden_mask: Vec<bool> = parent_ev
            .source
            .forms
            .forms
            .iter()
            .map(|f| overridden_pins.contains(&f.id))
            .collect();
        let has_overridden = overridden_mask.iter().any(|&b| b);
        let mut surface = Surface::new(domain, base_fidelity, tolerance)?;
        let error = RefCell::new(None);
        surface.materialize_adaptive(
            domain,
            &parent_ev.detail,
            (parent_finest * 0.5).max(0.25),
            &|p, _fid| {
                let fid = parent_ev.fidelity_floor(p);
                match parent_ev.height(p, fid) {
                    Ok(mut h) => {
                        if has_overridden {
                            h -= parent_ev.selected_relief(p, &overridden_mask, fid);
                        }
                        h
                    }
                    Err(e) => {
                        *error.borrow_mut() = Some(e);
                        0.
                    }
                }
            },
        );
        if let Some(e) = error.into_inner() {
            return Err(e);
        }
        let ground_resolved_m = if parent.adaptive_multiplier() > 1 {
            parent_ev
                .detail
                .finest_in(child_frame)
                .min(parent.reading_m() / f64::from(parent.adaptive_multiplier().min(4)))
        } else {
            parent.reading_m()
        };
        let patch_resolved_m = parent.patch_step_for(&parent_ev.detail);
        let inherited_forms = parent
            .forms
            .forms
            .iter()
            .map(|f| f.id)
            .filter(|id| !overridden_pins.contains(id))
            .collect();
        let inherited_provinces = parent.structure.provinces.iter().map(|p| p.id).collect();
        let mut inland_seas = Vec::new();
        for geom in parent.inland_sea_geometries(kernel)? {
            if let Some(clipped) = kernel
                .clip_by_rect(&geom, domain)?
                .and_then(atlas_map::regions::polygon)
            {
                inland_seas.push(clipped);
            }
        }
        Ok(CapturedParent {
            surface: Some(Arc::new(surface)),
            ground_resolved_m,
            patch_resolved_m,
            anchor_count: parent.anchors.len(),
            inherited_forms,
            inherited_provinces,
            inland_seas,
            refined_coasts,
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
    /// What this map shows, from its extent and quality. Every process after geology reads the
    /// same lengths here.
    pub fn scale_context(&self) -> crate::scale::ScaleContext {
        crate::scale::ScaleContext::from_lengths(
            self.frame,
            self.reading_m(),
            self.adaptive_multiplier(),
            self.local,
            self.has_parent(),
        )
    }
    /// How finely quiet interiors are read, in metres: the smallest feature the map places.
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
            if p.crust.properties().marine {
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
                | Shape::Hill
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
        self.build_evaluator(kernel, false)
    }

    fn build_evaluator<'a>(
        &'a self,
        kernel: &'a dyn SpatialKernel,
        inherited_displacements: bool,
    ) -> Result<Evaluator<'a>, String> {
        if let Some(cp) = &self.captured_parent {
            if cp.surface.is_none() {
                return Err("Captured parent terrain surface is unloaded".into());
            }
        }
        let captured = self.captured_parent.clone();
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
        let mut evaluator = source.indexed(kernel, captured, detail)?;
        evaluator.effective_land = effective_land;
        evaluator.earthworks = self
            .earthworks
            .iter()
            .filter_map(|group| match group {
                SurfaceChange::OriginalCoast(_) | SurfaceChange::Detail(_) => None,
                SurfaceChange::Displacement(_) if inherited_displacements => None,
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
        captured_parent: Option<CapturedParent>,
        detail: crate::detail::DetailMap,
    ) -> Result<Evaluator<'a>, String> {
        let coasts = self.continents.index_in(kernel, Some(self.coordinates()))?;
        let shore_forms = crate::continents::ShoreForms::of(&self.continents);
        let seafloor = Seafloor::new(kernel, &self, &coasts)?;
        let provinces = crate::structure::ProvinceLocator::new(kernel, &self.structure.provinces)?;
        let wrap_x = if !self.has_parent() {
            self.coordinates().width()
        } else {
            None
        };
        let province_field = ProvinceField::build(self.frame, wrap_x, &provinces, &self.structure)?;
        let world_coords = self.coordinates();
        let relief_mult = crate::landforms::generative::world_relief_scale(world_coords.bounds);
        let island_subjects: Vec<_> = self
            .continents
            .island_subjects()
            .into_iter()
            .filter(|s| !s.is_distribution())
            .collect();
        let small_limit = (self.wavelength * 0.20).max(45_000.);
        let mut small_islands = Vec::new();
        let mut lagoon_shoals = Vec::new();
        let mut island_envelopes = BoundsIndex::default();
        let mut shoal_envelopes = BoundsIndex::default();
        let mut lagoon_envelopes = BoundsIndex::default();
        for s in &island_subjects {
            if !s.articulated {
                continue;
            }
            if matches!(
                s.domain.form,
                crate::continents::IslandForm::CoralAtollIsle
                    | crate::continents::IslandForm::PeninsulaKeyChain
            ) {
                let c = s.locus_point();
                let rx = (s.domain.rx_m * 1.18).clamp(400., 26_000.);
                let ry = (s.domain.ry_m * 1.22).clamp(400., 16_000.);
                let reach = rx.max(ry);
                let lseed = self
                    .seed
                    .wrapping_add((s.place_id.0 as u64).rotate_left(17));
                let lroll = Chance::for_seed(lseed, "lagoon.shoal");
                lagoon_envelopes.push(Bounds(
                    c[0] - reach,
                    c[1] - reach,
                    c[0] + reach,
                    c[1] + reach,
                ));
                lagoon_shoals.push(LagoonShoal {
                    center: c,
                    rx_m: rx,
                    ry_m: ry,
                    bearing_rad: s.domain.bearing_rad,
                    depth_m: -lroll.between([0., 0.], [5.5, 14.5]),
                    pedestal: s.domain.form == crate::continents::IslandForm::CoralAtollIsle,
                    key_seed: lseed,
                });
            }
        }
        for mass in &self.continents.land {
            for rings in crate::continents::polygons(&mass.geometry)? {
                let part = atlas_map::Geometry::Polygon {
                    coordinates: rings.clone(),
                };
                let b = kernel.bounds(&part)?;
                let dx_b = (b.2 - b.0).max(1.);
                let dy_b = (b.3 - b.1).max(1.);
                let extent = dx_b.max(dy_b);
                if extent >= small_limit {
                    continue;
                }
                let area = kernel.area(&part)?;
                let width = area.sqrt().max(1.);
                if width >= (small_limit * 0.55).min(30_000.) {
                    continue;
                }
                let center = [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)];
                let matched_subj = island_subjects
                    .iter()
                    .find(|s| s.place_id == mass.id)
                    .or_else(|| {
                        island_subjects
                            .iter()
                            .filter(|s| {
                                let lp = s.locus_point();
                                (lp[0] - center[0]).hypot(lp[1] - center[1])
                                    <= extent * 1.35 + 2_000.
                            })
                            .min_by(|a, b_s| {
                                let da = {
                                    let lp = a.locus_point();
                                    (lp[0] - center[0]).hypot(lp[1] - center[1])
                                };
                                let db = {
                                    let lp = b_s.locus_point();
                                    (lp[0] - center[0]).hypot(lp[1] - center[1])
                                };
                                da.total_cmp(&db)
                            })
                    });

                let (_rock_rel, crust, strike) = province_field.sample(center);
                let sm =
                    shore_forms.margin_at(center, width.max(1_000.), (width * 4.).max(20_000.));
                let warm_lat = world_coords
                    .geography
                    .is_some_and(|g| g.latitude(world_coords.bounds, center[1]).abs() < 29.0);
                let norm_cx = world_coords.width().map_or(center[0], |w| {
                    world_coords.bounds.0 + (center[0] - world_coords.bounds.0).rem_euclid(w)
                });
                let part_hash = ((norm_cx / 250.).round() as i64 as u64)
                    .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    ^ ((center[1] / 250.).round() as i64 as u64).rotate_left(29);
                let key_seed = self
                    .seed
                    .wrapping_add((mass.id.0 as u64).rotate_left(13))
                    .wrapping_add(part_hash);
                let roll = Chance::for_seed(key_seed, "island.3d.crown");

                let bearing_rad = matched_subj
                    .map(|s| s.domain.bearing_rad)
                    .unwrap_or_else(|| {
                        if dx_b > dy_b * 1.25 {
                            0.0
                        } else if dy_b > dx_b * 1.25 {
                            std::f64::consts::FRAC_PI_2
                        } else {
                            strike
                        }
                    });
                let elong_est = (extent / width).clamp(1.0, 6.5);
                let ry_m = (0.56 * width / elong_est.sqrt()).max(20.);
                let rx_m = (ry_m * elong_est).max(ry_m);

                // Select among 5 distinct physical 3D island crown generators by IslandForm + physical context!
                let crown = match matched_subj.map(|s| s.domain.form) {
                    Some(crate::continents::IslandForm::CoralAtollIsle) => {
                        IslandCrownKind::CarbonateKey
                    }
                    Some(crate::continents::IslandForm::VolcanicIsle) => {
                        IslandCrownKind::VolcanicCone
                    }
                    Some(crate::continents::IslandForm::SoundForelandIsle) => {
                        if sm.fjord + sm.cliff > 0.44 || crust == Crust::Metamorphic {
                            IslandCrownKind::CordilleranSpine
                        } else {
                            IslandCrownKind::MoraineOutwash
                        }
                    }
                    Some(crate::continents::IslandForm::PeninsulaKeyChain) => {
                        if sm.reef > 0.25 || warm_lat {
                            IslandCrownKind::CarbonateKey
                        } else if sm.fjord + sm.cliff < 0.38 {
                            IslandCrownKind::MoraineOutwash
                        } else {
                            IslandCrownKind::CordilleranSpine
                        }
                    }
                    _ => {
                        if (sm.reef > 0.45 && width < 6_500.)
                            || (warm_lat && sm.barrier > 0.35 && width < 6_500.)
                        {
                            IslandCrownKind::CarbonateKey
                        } else if matches!(
                            mass.origin,
                            crate::continents::LandOrigin::OceanicIsland { .. }
                        ) || crust == Crust::Volcanic
                        {
                            if warm_lat && width < 4_500. && roll.happens([0., 0.], 0.40) {
                                IslandCrownKind::CarbonateKey
                            } else {
                                IslandCrownKind::VolcanicCone
                            }
                        } else if sm.barrier > 0.48 && elong_est > 2.2 {
                            IslandCrownKind::MoraineOutwash
                        } else if crust == Crust::Sedimentary && roll.happens([0., 1.], 0.38) {
                            IslandCrownKind::SteppedMesa
                        } else if sm.skerry > 0.45 || (elong_est > 2.8 && sm.fjord < 0.2) {
                            IslandCrownKind::MoraineOutwash
                        } else {
                            IslandCrownKind::CordilleranSpine
                        }
                    }
                };

                let size_km = (width / 1_000.).max(0.05);
                let (peak_m, shoal_depth_m, shoal_mult) = match crown {
                    IslandCrownKind::CarbonateKey => (
                        (4.0 + 9.5 * size_km.powf(0.45))
                            .min(22.0)
                            .min((width * 0.06).max(3.5))
                            * roll.between([1., 0.], [0.78, 1.22]),
                        -roll.between([1., 1.], [4.5, 14.0]),
                        1.75,
                    ),
                    IslandCrownKind::MoraineOutwash => {
                        let sandy_bar = sm.barrier > 0.48 && size_km < 6.0;
                        let h = if sandy_bar {
                            (5.0 + 8.5 * size_km.powf(0.55))
                                .min(26.0)
                                .min((width * 0.08).max(4.0))
                                * roll.between([2., 0.], [0.80, 1.22])
                        } else {
                            (28.0 * size_km.powf(0.68))
                                .min(250.0)
                                .min((width * 0.14).max(6.0))
                                * roll.between([2., 0.], [0.78, 1.25])
                        };
                        (h, -roll.between([2., 1.], [10.0, 28.0]), 1.35)
                    }
                    IslandCrownKind::VolcanicCone => {
                        let h = (112.0 * size_km.powf(0.76) * relief_mult)
                            .min(2_650.0 * relief_mult)
                            .min((width * 0.25).max(10.0))
                            * roll.between([3., 0.], [0.82, 1.24]);
                        (h, -roll.between([3., 1.], [28.0, 75.0]), 0.65)
                    }
                    IslandCrownKind::SteppedMesa => {
                        let h = (68.0 * size_km.powf(0.68) * relief_mult)
                            .min(760.0 * relief_mult)
                            .min((width * 0.20).max(8.0))
                            * roll.between([4., 0.], [0.80, 1.22]);
                        (h, -roll.between([4., 1.], [16.0, 42.0]), 0.95)
                    }
                    IslandCrownKind::CordilleranSpine => {
                        let h = (92.0 * size_km.powf(0.74) * relief_mult)
                            .min(2_200.0 * relief_mult)
                            .min((width * 0.22).max(9.0))
                            * roll.between([5., 0.], [0.80, 1.25]);
                        (h, -roll.between([5., 1.], [18.0, 48.0]), 1.15)
                    }
                };
                let breach_az = (crown == IslandCrownKind::VolcanicCone
                    && roll.happens([6., 0.], 0.36))
                .then(|| roll.angle([6., 1.]));
                let shoal_reach_m = (width * shoal_mult).clamp(250.0, 6_500.0);
                let mask = kernel.prepare_area(&part)?;
                island_envelopes.push(b);
                let env_r = rx_m.max(ry_m) + shoal_reach_m;
                shoal_envelopes.push(Bounds(
                    center[0] - env_r,
                    center[1] - env_r,
                    center[0] + env_r,
                    center[1] + env_r,
                ));
                small_islands.push(IndexedIsland {
                    mask,
                    center,
                    rx_m,
                    ry_m,
                    bearing_rad,
                    width_m: width,
                    crown,
                    peak_m,
                    shoal_reach_m,
                    shoal_depth_m,
                    breach_az,
                    key_seed,
                });
            }
        }
        let relief = if wrap_x.is_none() && self.has_parent() {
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
        let patch_step_m = self.patch_step_for(&detail);
        let parent_patch_m = captured_parent.as_ref().map(|cp| cp.patch_resolved_m);
        let world_coords = self.coordinates();
        let form_fields = crate::landforms::fields::LandformFields::new(
            kernel,
            self.seed,
            world_coords,
            self.frame,
            &self.forms.forms,
            self.roughness,
            patch_step_m,
            parent_patch_m,
        )?;
        let added_forms = match &captured_parent {
            Some(cp) => self
                .forms
                .forms
                .iter()
                .map(|f| !cp.inherited_forms.contains(&f.id))
                .collect(),
            None => vec![],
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
            shore_forms,
            small_islands,
            lagoon_shoals,
            island_envelopes,
            shoal_envelopes,
            lagoon_envelopes,
            island_hits: RefCell::default(),
            province_field,
            envelopes,
            nearby: RefCell::default(),
            ridges,
            form_fields,
            relief,
            seafloor,
            captured_parent,
            added_forms,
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
        let mut parasitic_crest: f64 = 0.;
        let mut excavation: f64 = 0.;
        let mut collapse_override: Option<(f64, f64)> = None;
        let mut impact_smooth: f64 = 0.;
        let mut pin = None;
        let world = self.source.coordinates();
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
            if self.form_fields.has_platform(i, f) {
                let Some(crate::landforms::fields::PlatformEval {
                    weight: w,
                    level: target,
                    fill,
                }) = self
                    .form_fields
                    .evaluate_platform(i, f, world, p, base, fidelity)?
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
            let h = self
                .form_fields
                .evaluate_relief(i, f, &self.ridges[i], world, p, fidelity)?;
            if f.pinned && h != 0. {
                pin = Some(base + h);
            }
            if matches!(f.kind, Shape::CinderCone | Shape::Outcrop | Shape::Crater) {
                parasitic_crest = parasitic_crest.max(h);
                if f.kind == Shape::Crater {
                    let cw = self.form_fields.evaluate_collapse_weight(i, p);
                    impact_smooth = impact_smooth.max(cw * f.height * 0.38);
                }
            } else {
                crest = crest.max(h);
                let cw = self.form_fields.evaluate_collapse_weight(i, p);
                if cw > 0.01 && collapse_override.is_none_or(|(best_w, _)| cw > best_w) {
                    collapse_override = Some((cw, h.max(0.)));
                }
            }
            excavation = excavation.min(h);
        }
        if let Some((cw, cal_h)) = collapse_override {
            crest = mix(crest, cal_h, cw);
        }
        if impact_smooth > 0. {
            crest = (crest - impact_smooth.min(crest * 0.55)).max(0.);
        }
        let bed = basins.iter().fold(platform, |h, &(w, target, _)| {
            h.min(target + (1. - w) * (platform - base))
        });
        let cut = bed + crest + parasitic_crest + excavation;
        let height = basins
            .iter()
            .fold(cut, |h, &(w, _, floor)| h.max(mix(cut, cut.max(floor), w)));
        Ok(pin.unwrap_or(height))
    }
    fn selected_relief(&self, p: Point, selected: &[bool], fidelity: f64) -> f64 {
        let marine = self.coasts.distance(p).is_ok_and(|d| d < 0.);
        let mut nearby = self.nearby.borrow_mut();
        self.envelopes
            .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut nearby);
        let world = self.source.coordinates();
        let mut crest: f64 = 0.;
        let mut parasitic_crest: f64 = 0.;
        let mut excavation: f64 = 0.;
        let mut collapse_override: Option<(f64, f64)> = None;
        let mut impact_smooth: f64 = 0.;
        for &i in nearby.iter() {
            if !selected[i] {
                continue;
            }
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
            let h = if self.form_fields.has_platform(i, f) {
                self.form_fields
                    .evaluate_platform(i, f, world, p, 0., fidelity)
                    .ok()
                    .flatten()
                    .map_or(0., |pe| pe.level)
            } else {
                self.form_fields
                    .evaluate_relief(i, f, &self.ridges[i], world, p, fidelity)
                    .unwrap_or(0.)
            };
            if matches!(f.kind, Shape::CinderCone | Shape::Outcrop | Shape::Crater) {
                parasitic_crest = parasitic_crest.max(h);
                if f.kind == Shape::Crater {
                    let cw = self.form_fields.evaluate_collapse_weight(i, p);
                    impact_smooth = impact_smooth.max(cw * f.height * 0.38);
                }
            } else {
                crest = crest.max(h);
                let cw = self.form_fields.evaluate_collapse_weight(i, p);
                if cw > 0.01 && collapse_override.is_none_or(|(best_w, _)| cw > best_w) {
                    collapse_override = Some((cw, h.max(0.)));
                }
            }
            excavation = excavation.min(h);
        }
        if let Some((cw, cal_h)) = collapse_override {
            crest = mix(crest, cal_h, cw);
        }
        if impact_smooth > 0. {
            crest = (crest - impact_smooth.min(crest * 0.55)).max(0.);
        }
        crest + parasitic_crest + excavation
    }

    fn added_child_forms(
        &self,
        parent_surface: &Surface,
        p: Point,
        base: f64,
        fidelity: f64,
    ) -> (f64, f64, Option<(f64, f64)>) {
        let marine = base < 0.;
        let mut nearby = self.nearby.borrow_mut();
        self.envelopes
            .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut nearby);
        let world = self.source.coordinates();
        let mut crest: f64 = 0.;
        let mut parasitic_crest: f64 = 0.;
        let mut excavation: f64 = 0.;
        let mut collapse_override: Option<(f64, f64)> = None;
        let mut impact_smooth: f64 = 0.;
        let mut cavity_plane: Option<(f64, f64)> = None;
        for &i in nearby.iter() {
            if !self.added_forms.get(i).copied().unwrap_or(false) {
                continue;
            }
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
            let h = if self.form_fields.has_platform(i, f) {
                self.form_fields
                    .evaluate_platform(i, f, world, p, 0., fidelity)
                    .ok()
                    .flatten()
                    .map_or(0., |pe| pe.level)
            } else {
                self.form_fields
                    .evaluate_relief(i, f, &self.ridges[i], world, p, fidelity)
                    .unwrap_or(0.)
            };
            let cw = self.form_fields.evaluate_collapse_weight(i, p);
            if cw > 0.01 && cavity_plane.is_none_or(|(best_w, _)| cw > best_w) {
                let sup = f.support();
                let center = [0.5 * (sup.0 + sup.2), 0.5 * (sup.1 + sup.3)];
                let center_base = parent_surface.sample_clamped(center).unwrap_or(base);
                let ref_base = if !marine && base > center_base {
                    mix(base, center_base.max(4.0), 0.85)
                } else {
                    base
                };
                cavity_plane = Some((cw, ref_base));
            }
            if matches!(f.kind, Shape::CinderCone | Shape::Outcrop | Shape::Crater) {
                parasitic_crest = parasitic_crest.max(h);
                if f.kind == Shape::Crater && cw > 0. {
                    impact_smooth = impact_smooth.max(cw * f.height * 0.38);
                }
            } else {
                crest = crest.max(h);
                if cw > 0.01 && collapse_override.is_none_or(|(best_w, _)| cw > best_w) {
                    collapse_override = Some((cw, h.max(0.)));
                }
            }
            excavation = excavation.min(h);
        }
        if let Some((cw, cal_h)) = collapse_override {
            crest = mix(crest, cal_h, cw);
        }
        if impact_smooth > 0. {
            crest = (crest - impact_smooth.min(crest * 0.55)).max(0.);
        }
        (crest + parasitic_crest, excavation, cavity_plane)
    }
    fn inherited_local_residual(&self, p: Point, fidelity: f64, parent_ground_m: f64) -> f64 {
        let mut nearby = self.nearby.borrow_mut();
        self.envelopes
            .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut nearby);
        let mut pos = 0.0_f64;
        let mut neg = 0.0_f64;
        for &i in nearby.iter() {
            if self.added_forms.get(i).copied().unwrap_or(false) {
                continue;
            }
            let r = if self.form_fields.has_patch(i) {
                self.form_fields.evaluate_local_residual(i, p)
            } else {
                let f = &self.source.forms.forms[i];
                if parent_ground_m > fidelity * 1.05 {
                    f.sample_profile(p, &self.ridges[i], fidelity)
                        - f.sample_profile(p, &self.ridges[i], parent_ground_m)
                } else {
                    0.0
                }
            };
            pos = pos.max(r);
            neg = neg.min(r);
        }
        pos + neg
    }

    fn adapted_parent_baseline(
        &self,
        cp: &CapturedParent,
        p: Point,
        parent_h: f64,
        fidelity: f64,
    ) -> Result<f64, String> {
        if !cp.refined_coasts {
            return Ok(parent_h);
        }
        let d_child = self.coasts.distance(p)?;
        let adapt_m = (cp.ground_resolved_m * 2.2)
            .max(self.source.reading_m() * 2.5)
            .max(24.);
        if d_child < 0. {
            let offshore = -d_child;
            let u_sea = smooth((offshore / adapt_m).clamp(0., 1.));
            if u_sea >= 1.0 && parent_h <= -2.0 {
                return Ok(self.island_shoal_bathymetry(p, offshore, parent_h, fidelity));
            }
            let child_sea = self
                .surface_level(p, d_child, fidelity)?
                .min(-0.1 * smooth((offshore / 12.).clamp(0., 1.)));
            if parent_h < 0. {
                let adapted_parent = self.island_shoal_bathymetry(p, offshore, parent_h, fidelity);
                let w = u_sea * smooth((-parent_h / 2.0).clamp(0., 1.));
                Ok(mix(child_sea, adapted_parent, w))
            } else {
                Ok(child_sea)
            }
        } else {
            if let Some(isle_idx) = self.covering_island(p)? {
                let width_m = self.small_islands[isle_idx].width_m;
                let child_isle = self.surface_level(p, d_child, fidelity)?.max(0.);
                if parent_h <= 2.0 {
                    return Ok(child_isle);
                }
                let isle_adapt = adapt_m.min(width_m * 0.35).max(40.);
                let w = smooth((d_child / isle_adapt).clamp(0., 1.))
                    * smooth((parent_h / 2.0).clamp(0., 1.));
                return Ok(mix(child_isle, parent_h, w));
            }
            let u_land = smooth((d_child / adapt_m).clamp(0., 1.));
            if u_land >= 1.0 && parent_h >= 2.0 {
                return Ok(parent_h);
            }
            let child_coastal = self.surface_level(p, d_child, fidelity)?.max(0.);
            let shore_taper = smooth((d_child / (adapt_m * 0.45).max(12.)).clamp(0., 1.));
            let adapted_parent = if parent_h > 0. {
                parent_h * mix(shore_taper, 1.0, u_land)
            } else {
                0.
            };
            let pos_blend = if parent_h > 0. {
                u_land * smooth((parent_h / 2.0).clamp(0., 1.))
            } else {
                0.
            };
            Ok(mix(child_coastal, adapted_parent, pos_blend))
        }
    }

    fn child_base_height(
        &self,
        cp: &CapturedParent,
        p: Point,
        fidelity: f64,
    ) -> Result<f64, String> {
        let terrain = &self.source;
        let surface = cp
            .surface
            .as_deref()
            .ok_or("Missing captured parent terrain surface")?;
        let parent_h = surface
            .sample_clamped(p)
            .ok_or("Captured parent surface has no tiles")?;
        let room = match &self.boundary {
            Some(b) => b.inside_distance(p)?,
            None => edge_distance(terrain.frame, p),
        };
        let edge = smooth(room / (0.08 * span(terrain.frame)));
        let macro_base = self.adapted_parent_baseline(cp, p, parent_h, fidelity)?;
        let base = if cp.refined_coasts && parent_h * macro_base <= 0. {
            // Where refined coastlines shifted across the 0 m datum inside the frame,
            // keep the refined land/sea sign so dry land never goes negative.
            macro_base
        } else {
            mix(parent_h, macro_base, edge)
        };
        if edge == 0. {
            return Ok(base);
        }

        let (rock_relief, crust, strike) = self.province_field.sample(p);
        let grain_fade = smooth(((80. - fidelity) / 50.).clamp(0., 1.));
        let grain = if grain_fade <= 0. || crust.properties().marine {
            0.
        } else {
            let (s, c) = strike.sin_cos();
            let q = [(c * p[0] + s * p[1]) * 0.48, -s * p[0] + c * p[1]];
            let scale = crust.properties().grain;
            grain_fade
                * terrain.roughness
                * scale
                * (0.22 * sampled_band(terrain.seed, q, scale * 4., fidelity)
                    + 0.06 * sampled_band(terrain.seed ^ 47, q, scale, fidelity))
        };
        let band_pass = if base > 0. && cp.ground_resolved_m > fidelity * 1.05 {
            smooth(base / 12.)
                * self.relief.band_pass_residual(
                    terrain.coordinates(),
                    p,
                    relief::ReliefSampleCtx {
                        rock_relief,
                        crust,
                        fidelity,
                        band_max_m: Some(cp.ground_resolved_m),
                        roughness: terrain.roughness,
                    },
                )
        } else {
            0.
        };
        let (pos_added, excavation, cavity_plane) =
            self.added_child_forms(surface, p, base, fidelity);
        let cavity_cw = cavity_plane.map_or(0.0, |(cw, _)| cw);
        let ambient =
            (self.inherited_local_residual(p, fidelity, cp.ground_resolved_m) + band_pass + grain)
                * (1.0 - 0.75 * cavity_cw)
                + pos_added;

        let radius_fraction = |a: &HeightAnchor| {
            terrain
                .coordinates()
                .dx(p[0] - a.point[0])
                .hypot(p[1] - a.point[1])
                / a.radius
        };
        let inherited_anchor_count = cp.anchor_count.min(terrain.anchors.len());
        let protected = terrain.anchors[..inherited_anchor_count]
            .iter()
            .fold(1.0_f64, |w, a| w.min(smooth(radius_fraction(a))));
        let eff_base = match cavity_plane {
            Some((cw, ref_base)) => mix(base, ref_base, edge * protected * cw),
            None => base,
        };
        let room_to_datum = eff_base.abs();
        let adjusted = if eff_base * ambient < 0. {
            ambient * room_to_datum / (room_to_datum + ambient.abs())
        } else {
            ambient
        };
        let mut height = eff_base + edge * protected * smooth(room_to_datum) * adjusted;
        if excavation < 0. {
            if eff_base <= 0. {
                height += edge * protected * excavation;
            } else {
                let shore_gate = smooth((eff_base / 6.0).clamp(0., 1.));
                let raw = height + edge * protected * shore_gate * excavation;
                let floor_m = 4.0_f64.min(eff_base * 0.5);
                height = if floor_m > 0.25 && raw < floor_m {
                    floor_m * floor_m / (2.0 * floor_m - raw)
                } else {
                    raw.max(0.1 * shore_gate)
                };
            }
        }
        height = self.grade(p, height, edge * protected, fidelity)?;
        for a in terrain.anchors.iter().skip(inherited_anchor_count) {
            if height.signum() == a.height.signum() || !cp.refined_coasts {
                height = mix(height, a.height, edge * smooth(1. - radius_fraction(a)));
            }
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
    fn covering_island(&self, p: Point) -> Result<Option<usize>, String> {
        if self.small_islands.is_empty() {
            return Ok(None);
        }
        let mut hits = self.island_hits.borrow_mut();
        self.island_envelopes
            .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut hits);
        if hits.is_empty() {
            return Ok(None);
        }
        let pt_geom = atlas_map::Geometry::Point {
            coordinates: Position::XY(p),
        };
        for &idx in hits.iter() {
            if self.small_islands[idx].mask.covers(&pt_geom)? {
                return Ok(Some(idx));
            }
        }
        Ok(None)
    }

    fn evaluate_island_crown(
        &self,
        isle: &IndexedIsland,
        p: Point,
        distance: f64,
        fidelity: f64,
    ) -> f64 {
        let terrain = &self.source;
        let (sin_b, cos_b) = isle.bearing_rad.sin_cos();
        let dx = terrain.coordinates().dx(p[0] - isle.center[0]);
        let dy = p[1] - isle.center[1];
        let u = (dx * cos_b + dy * sin_b) / isle.rx_m.max(1.);
        let v = (-dx * sin_b + dy * cos_b) / isle.ry_m.max(1.);
        let w1 = (isle.width_m * 0.42).max(120.);
        let w2 = (isle.width_m * 0.14).max(45.);
        let b1 = terrain.band(isle.key_seed ^ 0x151A, p, w1, fidelity);
        let b2 = terrain.band(isle.key_seed ^ 0x2B9C, p, w2, fidelity);

        match isle.crown {
            IslandCrownKind::CarbonateKey => {
                // Low flat coral-limestone / oolite key or atoll motu (3..18 m above turquoise shoals)
                let shore_ramp = smooth((distance / (isle.ry_m * 0.30).max(35.)).clamp(0., 1.));
                isle.peak_m * shore_ramp * (0.72 + 0.28 * (0.5 + 0.5 * b1) + 0.12 * b2.abs())
            }
            IslandCrownKind::MoraineOutwash => {
                // Asymmetric Long-Island / Vineyard terminal-moraine spine (+v) + gentle outwash plain (-v)
                let shore_ramp = smooth((distance / (isle.ry_m * 0.18).max(45.)).clamp(0., 1.));
                let v_spine = 0.24 + 0.14 * (2.6 * u).sin() + 0.12 * b1;
                let moraine =
                    (-((v - v_spine) / 0.36).powi(2)).exp() * (0.76 + 0.34 * (1. - b2.abs()));
                let outwash = smooth((distance / (isle.ry_m * 0.55).max(80.)).clamp(0., 1.))
                    * (0.34 + 0.22 * (v + 0.6).clamp(0., 1.2));
                isle.peak_m * shore_ramp * (0.70 * moraine + 0.42 * outwash).clamp(0.04, 1.25)
            }
            IslandCrownKind::VolcanicCone => {
                // Concave volcanic cone/shield with radial barrancos & optional breached horseshoe crater bay!
                let shore_ramp = (distance / (isle.ry_m * 0.48).max(80.)).clamp(0., 1.25);
                let rad = (u * 0.88).hypot(v).min(1.35);
                let cone = (1. - (rad * 0.72).min(1.))
                    .powf(1.48)
                    .max(shore_ramp * 0.45);
                let barrancos = 1. - 0.18 * b2.abs() * smooth((1. - rad).clamp(0., 1.));
                let mut h = isle.peak_m
                    * cone
                    * barrancos
                    * smooth((distance / (isle.ry_m * 0.10).max(25.)).clamp(0., 1.));
                if let Some(az) = isle.breach_az {
                    let (sa, ca) = az.sin_cos();
                    let along = u * ca + v * sa;
                    let across = -u * sa + v * ca;
                    let chute = smooth(((along + 0.18) / 0.28).clamp(0., 1.))
                        * (1.
                            - smooth((across.abs() / (0.24 + 0.35 * along.max(0.))).clamp(0., 1.)));
                    h *= 1. - 0.74 * chute;
                } else {
                    let pit = 1. - smooth((rad / 0.18).clamp(0., 1.));
                    h *= 1. - 0.26 * pit;
                }
                h
            }
            IslandCrownKind::SteppedMesa => {
                // Flat-topped / gently tilted caprock cliff island with 2-3 stratigraphic benches
                let cliff = (distance / (isle.ry_m * 0.20).max(40.))
                    .clamp(0., 1.)
                    .powf(0.36);
                let raw = (cliff * (0.86 + 0.08 * u + 0.10 * b1)).clamp(0., 1.15);
                let steps = 2.6;
                let ph = raw * steps;
                let fl = ph.floor();
                let fr = ph - fl;
                let stepped = (fl + 0.82 * smooth((fr / 0.35).clamp(0., 1.)) + 0.18 * fr) / steps;
                isle.peak_m * mix(raw, stepped, 0.72) * (1. - 0.12 * b2.abs())
            }
            IslandCrownKind::CordilleranSpine => {
                // Curving mini-orogen ridge spine with multi-peak modulation & gullied headland spurs
                let shore_ramp = (distance / (isle.ry_m * 0.24).max(45.))
                    .clamp(0., 1.)
                    .powf(0.58);
                let v_axis = 0.16 * (2.8 * u).sin() + 0.14 * b1;
                let spine = (1. - ((v - v_axis).abs() / 0.78).clamp(0., 1.)).powf(0.85);
                let peaks = 0.66 + 0.42 * (3.8 * u + (isle.key_seed & 15) as f64 * 0.4).cos().abs();
                let spurs = 0.78 + 0.32 * (1. - b2.abs());
                isle.peak_m * shore_ramp * (0.35 + 0.72 * spine) * peaks * spurs
            }
        }
    }

    fn island_shoal_bathymetry(&self, p: Point, offshore: f64, depth: f64, fidelity: f64) -> f64 {
        let terrain = &self.source;
        let mut best_w = 0.0_f64;
        let mut target_d = depth;
        let depth_gate = 1.0 - smooth(((-depth - 260.0) / 380.0).clamp(0., 1.));
        if !self.lagoon_shoals.is_empty() {
            let mut hits = self.island_hits.borrow_mut();
            self.lagoon_envelopes
                .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut hits);
            for &idx in hits.iter() {
                let lag = &self.lagoon_shoals[idx];
                // Coral atolls sit atop submerged volcanic pedestals in deep open ocean, whereas
                // cape-tip key shoals gate against continental shelf depths.
                let gate = if lag.pedestal { 1.0 } else { depth_gate };
                if gate <= 1e-4 {
                    continue;
                }
                let dx = terrain.coordinates().dx(p[0] - lag.center[0]);
                let dy = p[1] - lag.center[1];
                let (sb, cb) = lag.bearing_rad.sin_cos();
                let lu = (dx * cb + dy * sb) / lag.rx_m;
                let lv = (-dx * sb + dy * cb) / lag.ry_m;
                let r_ell = lu.hypot(lv);
                if r_ell >= 1.0 {
                    continue;
                }
                let w = (1.0 - smooth(((r_ell - 0.72) / 0.28).clamp(0., 1.))) * gate;
                if w > best_w {
                    let b = terrain.band(
                        lag.key_seed ^ 0x55C3,
                        p,
                        (lag.ry_m * 0.28).max(160.),
                        fidelity,
                    );
                    let mud = 2.8 * (1. - b.abs()) - 1.2;
                    best_w = w;
                    target_d = (lag.depth_m + mud).min(-1.8);
                }
            }
        }
        if depth_gate <= 1e-4 || self.small_islands.is_empty() {
            return if best_w > 0.0 {
                mix(depth, depth.max(target_d), best_w)
            } else {
                depth
            };
        }
        let mut hits = self.island_hits.borrow_mut();
        self.shoal_envelopes
            .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut hits);
        if hits.is_empty() {
            return if best_w > 0.0 {
                mix(depth, depth.max(target_d), best_w)
            } else {
                depth
            };
        }
        for &idx in hits.iter() {
            let isle = &self.small_islands[idx];
            let dx = terrain.coordinates().dx(p[0] - isle.center[0]);
            let dy = p[1] - isle.center[1];
            let (sb, cb) = isle.bearing_rad.sin_cos();
            let lu = (dx * cb + dy * sb) / (isle.rx_m + isle.shoal_reach_m);
            let lv = (-dx * sb + dy * cb) / (isle.ry_m + isle.shoal_reach_m);
            let r_ell = lu.hypot(lv);
            if r_ell >= 1.0 {
                continue;
            }
            // Carbonate keys & atolls hold a nearshore flat lagoon/mudbank platform with a steep outer reef drop-off!
            let w_raw = if isle.crown == IslandCrownKind::CarbonateKey {
                (1.0 - smooth(((r_ell - 0.62) / 0.38).clamp(0., 1.)))
                    * (1.0 - smooth((offshore / (isle.shoal_reach_m * 1.15)).clamp(0., 1.)))
            } else {
                (1.0 - smooth(r_ell))
                    * (1.0 - smooth((offshore / isle.shoal_reach_m).clamp(0., 1.)))
            };
            let w = w_raw * depth_gate;
            if w > best_w {
                let mud_ripple = if isle.crown == IslandCrownKind::CarbonateKey {
                    let b = terrain.band(
                        isle.key_seed ^ 0x77A1,
                        p,
                        (isle.width_m * 0.35).max(180.),
                        fidelity,
                    );
                    2.6 * (1. - b.abs()) - 1.2
                } else {
                    0.0
                };
                best_w = w;
                target_d = (isle.shoal_depth_m + mud_ripple).min(-1.6);
            }
        }
        if best_w > 0.0 {
            mix(depth, depth.max(target_d), best_w)
        } else {
            depth
        }
    }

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
        if distance > 0. {
            if let Some(idx) = self.covering_island(p)? {
                let width = self.small_islands[idx].width_m;
                reach = reach.min((width * 0.35).max(150.));
            }
        }
        Ok(reach)
    }
    fn surface_level(&self, p: Point, distance: f64, fidelity: f64) -> Result<f64, String> {
        let terrain = &self.source;
        let scale = terrain.wavelength;
        let detail = |n, w| terrain.band(terrain.seed + n, p, scale * w, fidelity);
        let plain = scale * 0.02;
        let margin =
            self.shore_forms
                .margin_at(p, distance.abs().max(plain), distance.abs() + 4. * plain);
        let structural = self
            .belts
            .as_ref()
            .map(|belts| belts.height(p, distance, fidelity, terrain));
        Ok(if distance < 0. {
            let offshore = -distance;
            let depth = structural.unwrap_or_else(|| {
                -smooth(offshore / (scale * 0.08)) * 200.
                    - smooth(offshore / (scale * 0.48)) * (2950. + 750. * detail(17, 0.28))
            });
            if !terrain.constructed {
                return Ok(depth);
            }
            let mut depth = match &self.seafloor {
                Some(floor) => floor.grade(p, offshore, terrain, fidelity)?,
                None => depth,
            };

            // Multi-generator 3D coastal & inlet bathymetry (reef shelves, barrier lagoons, wave-cut benches,
            // overdeepened glacial U-fjords + mouth sills, drowned ria channels, Dalmatian sounds, tidal gates)
            if margin.reef > 0.02 {
                let reef_w = (scale * 0.015).clamp(450., 12_000.);
                let on_flat =
                    1. - smooth(((offshore - reef_w * 0.72) / (reef_w * 0.35)).clamp(0., 1.));
                let patch_reef = 2.2
                    * (1.
                        - terrain
                            .band(terrain.seed ^ 0x8EEF, p, (reef_w * 0.32).max(90.), fidelity)
                            .abs());
                let flat_d =
                    (-3.2 - 5.5 * (offshore / reef_w).clamp(0., 1.) + patch_reef).min(-1.2);
                depth = mix(depth, depth.max(flat_d), margin.reef * on_flat);
            }
            if margin.barrier > 0.02 {
                let lag_w = (scale * 0.022).clamp(750., 18_000.);
                let in_lag = 1. - smooth((offshore / lag_w).clamp(0., 1.));
                let bar_wave = (offshore / (lag_w * 0.22).max(80.) * std::f64::consts::TAU).cos();
                let lag_d =
                    (-3.8 - 11.0 * (offshore / lag_w).clamp(0., 1.) + 1.8 * bar_wave).min(-1.4);
                depth = mix(depth, depth.max(lag_d), margin.barrier * in_lag * 0.85);
            }
            if margin.cliff > 0.02 {
                let bench_w = (scale * 0.0024).clamp(90., 1_400.);
                let on_bench = 1. - smooth((offshore / bench_w).clamp(0., 1.));
                depth = mix(
                    depth,
                    depth.max(-2.2 - 3.5 * (offshore / bench_w).min(1.)),
                    margin.cliff * on_bench * 0.78,
                );
            }
            if margin.fjord > 0.02 {
                let fjord_w = (scale * 0.024).clamp(1_100., 22_000.);
                let in_trough = smooth((offshore / (fjord_w * 0.14).max(60.)).clamp(0., 1.))
                    * (1. - smooth(((offshore - fjord_w * 0.55) / (fjord_w * 0.65)).clamp(0., 1.)));
                let sill_mod = 0.72
                    + 0.28
                        * terrain.band(
                            terrain.seed ^ 0xF10D,
                            p,
                            (fjord_w * 0.85).max(400.),
                            fidelity,
                        );
                let trough_d = -265.0 * sill_mod * in_trough;
                depth = mix(depth, depth.min(trough_d), margin.fjord * in_trough);
            }
            if margin.ria > 0.02 {
                let ria_w = (scale * 0.018).clamp(800., 15_000.);
                let in_ria = smooth((offshore / (ria_w * 0.18).max(60.)).clamp(0., 1.))
                    * (1. - smooth((offshore / ria_w).clamp(0., 1.)));
                depth = mix(depth, depth.min(-52.0 * in_ria), margin.ria * in_ria * 0.75);
            }
            if margin.dalmatian > 0.02 {
                let (st, ct) = margin.tangent_rad.sin_cos();
                let fold_wl = (scale * 0.014).clamp(900., 11_000.);
                let fold = terrain.coordinates().sample(p, |q| {
                    let cross_shore = -q[0] * st + q[1] * ct;
                    (cross_shore / fold_wl * std::f64::consts::TAU
                        + 1.2 * sampled_band(terrain.seed ^ 0xDA1A, q, fold_wl * 2.2, fidelity))
                    .cos()
                });
                let env = 1. - smooth((offshore / (fold_wl * 3.2)).clamp(0., 1.));
                depth += margin.dalmatian * env * 34.0 * fold;
                depth = depth.min(-1.2);
            }
            if margin.breach > 0.02 {
                let gate_w = (scale * 0.012).clamp(500., 9_000.);
                let in_scour = smooth((offshore / (gate_w * 0.16).max(40.)).clamp(0., 1.))
                    * (1. - smooth((offshore / gate_w).clamp(0., 1.)));
                depth = mix(
                    depth,
                    depth.min(-115.0 * in_scour),
                    margin.breach * in_scour,
                );
            }

            // Shared archipelago shoal banks & turquoise carbonate key/atoll lagoons
            depth = self.island_shoal_bathymetry(p, offshore, depth, fidelity);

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
            let reach = self.shore_reach(p, distance, fidelity)?;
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
                return Ok(smooth(distance / reach) * ground);
            }
            let base_struct = base + structural.unwrap_or(0.);
            let level = self.terrain_forms(p, base_struct, false, fidelity)?;
            let has_major_form = (level - base_struct).abs() > 35.0;
            let inland = if level < 24. {
                24. * 24. / (48. - level)
            } else {
                level
            };

            // 1. Distinct 3D physical island crowns on offshore, sound-enclosing, and key-chain islands
            if let Some(isle_idx) = self.covering_island(p)? {
                let isle = &self.small_islands[isle_idx];
                let crown_h = self.evaluate_island_crown(isle, p, distance, fidelity);
                if !has_major_form
                    && (isle.crown == IslandCrownKind::CarbonateKey || isle.peak_m < 28.0)
                {
                    return Ok(crown_h.max(0.4));
                }
                let repose_bound = (isle.width_m * 0.26).max(12.0);
                let inherited = if has_major_form && isle.width_m > 4_500.0 {
                    inland * 0.62
                } else {
                    (inland * 0.35).min(repose_bound)
                };
                let base_isle = smooth(distance / reach) * inherited;
                return Ok(crown_h.max(base_isle));
            }

            // 2. Multi-generator 3D mainland coastal margins (sea cliffs, fjord U-walls, strandflat rock shelves,
            // Dalmatian plunging fold ridges, barrier foredunes, and emergent coral reef terraces)
            let u_shore = (distance / reach.max(1.)).clamp(0., 1.);
            let standard_ramp = smooth(u_shore);
            let cliff_ramp = u_shore.powf(0.33);
            let fjord_ramp = u_shore.powf(0.44);
            let skerry_ramp = 0.18 * smooth((u_shore / 0.24).clamp(0., 1.))
                + 0.82 * smooth(((u_shore - 0.28) / 0.72).clamp(0., 1.));
            let barrier_ramp = u_shore.powf(1.28);
            let reef_ramp = 0.14 * smooth((u_shore / 0.20).clamp(0., 1.))
                + 0.86 * smooth(((u_shore - 0.34) / 0.66).clamp(0., 1.));

            let shaped_w =
                (margin.cliff + margin.fjord + margin.skerry + margin.barrier + margin.reef)
                    .clamp(0., 1.);
            let custom_ramp = if shaped_w > 1e-4 {
                (margin.cliff * cliff_ramp
                    + margin.fjord * fjord_ramp
                    + margin.skerry * skerry_ramp
                    + margin.barrier * barrier_ramp
                    + margin.reef * reef_ramp)
                    / shaped_w
            } else {
                standard_ramp
            };
            let ramp = mix(standard_ramp, custom_ramp, shaped_w);
            let mut h_out = ramp * inland;

            if margin.barrier > 0.05 {
                let dune_band = 0.5 + 0.5 * terrain.band(terrain.seed ^ 0xD04E, p, 950., fidelity);
                let foredune = (4.5 + 8.5 * dune_band)
                    * (-((distance - 240.) / 280.).powi(2)).exp()
                    * smooth((distance / 35.).clamp(0., 1.));
                h_out += margin.barrier * foredune;
            }
            if margin.dalmatian > 0.05 {
                let (st, ct) = margin.tangent_rad.sin_cos();
                let fold_wl = (scale * 0.014).clamp(900., 11_000.);
                let fold = terrain.coordinates().sample(p, |q| {
                    let cross_shore = -q[0] * st + q[1] * ct;
                    (cross_shore / fold_wl * std::f64::consts::TAU
                        + 1.2 * sampled_band(terrain.seed ^ 0xDA1A, q, fold_wl * 2.2, fidelity))
                    .cos()
                });
                let near_c = smooth((distance / 80.).clamp(0., 1.))
                    * (1. - smooth((distance / (fold_wl * 2.8)).clamp(0., 1.)));
                h_out = (h_out
                    + margin.dalmatian * near_c * (38.0 + 82.0 * terrain.roughness) * fold)
                    .max(0.5 * ramp);
            }
            h_out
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
                if !self.source.has_parent() {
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
        if !terrain.has_parent() {
            if let Some(w) = terrain.coordinates().width() {
                p[0] = terrain.frame.0 + (p[0] - terrain.frame.0).rem_euclid(w);
            }
        }
        if let Some(cp) = &self.captured_parent {
            return self.child_base_height(cp, p, fidelity);
        }
        if terrain.local {
            return Err("Missing local terrain parent".into());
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
    use atlas_map::regions::rectangle;
    use crate::materials::Crust;
    use atlas_spatial::geometry::NativeGeos;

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
                ..Default::default()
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
            ..Terrain::default()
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
        use crate::continents::coast_form::{CoastForm, CoastGround, Margin, Wonders};
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 400_000., 400_000.);
        let land_poly = rectangle(Bounds(40_000., 40_000., 360_000., 360_000.));
        let reach = |name: &str, form, x: f64| crate::continents::CoastReach {
            id: Id::from_name(name),
            form,
            parent: None,
            cause: CoastGround {
                cold_c: None,
                relief_m: None,
                concordance: None,
                margin: Margin::Continental,
                parent: None,
                wonders: Wonders::default(),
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
                ..Default::default()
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
            ..Terrain::default()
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
                    ..Default::default()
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
                ..Default::default()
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
            ..Terrain::default()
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
    fn native_parent_bridges_world_to_city_and_keeps_small_islands_elevated() {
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
            ..Default::default()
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
            ..Terrain::default()
        };
        let world_ev = world.evaluator(&k).unwrap();
        let island_h = world_ev.height([2_502_000., 1_000_000.], 200.).unwrap();
        assert!(
            island_h > 15.,
            "4 km coastal island should rise realistically instead of pancaking, got {island_h:.2} m"
        );

        // Direct World -> City jump (10 km x 10 km).
        let city_frame = Bounds(1_200_000., 900_000., 1_210_000., 910_000.);
        let child_forms = Arc::new(Landforms::default());
        let captured =
            Terrain::capture_parent(&k, &world, city_frame, false, &Default::default()).unwrap();
        let city = Terrain {
            earthworks: vec![],
            geography: None,
            sampling_metres: Some(30.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: true,
            frame: city_frame,
            world_frame: Some(world_frame),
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
            captured_parent: Some(captured),
        };
        let city_ev = city.evaluator(&k).unwrap();
        // Border matches native parent continuously.
        let border_pt = [city_frame.0, 905_000.];
        let border_diff = (city_ev.height(border_pt, 10.).unwrap()
            - world_ev.height(border_pt, 10.).unwrap())
        .abs();
        assert!(
            border_diff < 0.2,
            "city border must match native parent, diff = {border_diff:.3} m"
        );
        // Interior adds genuine band-pass mid-scale relief over the native parent.
        let residuals: Vec<f64> = (0..40)
            .map(|i| {
                let p = [1_202_000. + f64::from(i) * 150., 905_000.];
                city_ev.height(p, 10.).unwrap() - world_ev.height(p, 10.).unwrap()
            })
            .collect();
        let mean = residuals.iter().sum::<f64>() / residuals.len() as f64;
        let std = (residuals.iter().map(|v| (v - mean).powi(2)).sum::<f64>()
            / residuals.len() as f64)
            .sqrt();
        assert!(
            std > 1.5,
            "direct World->City handoff must bridge spectral gap with mid-scale relief, got std={std:.2} m"
        );
    }

    #[test]
    fn regional_and_local_children_preserve_parent_valleys_and_anchors_with_no_runtime_parent() {
        use crate::hydrology::Reshaping;
        use crate::store::{
            ledger::TerrainContext,
            products::geology_climate::{load_terrain, write_terrain},
            MemoryStore,
        };
        let k = NativeGeos::new(0.01).unwrap();
        let world_frame = Bounds(0., 0., 400_000., 400_000.);
        let land_poly = rectangle(Bounds(30_000., 30_000., 370_000., 370_000.));
        let continents = Arc::new(Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("continent"),
                origin: Default::default(),
                geometry: land_poly.clone(),
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        });
        let structure = Arc::new(Structure {
            provinces: vec![Arc::new(Province {
                id: Id::from_name("craton"),
                parent: Id::from_name("continent"),
                pinned: false,
                geometry: land_poly,
                center: [200_000., 200_000.],
                crust: Crust::Metamorphic,
                bearing: 0.3,
                length: 300_000.,
                corridors: Default::default(),
            })],
            belts: vec![],
        });
        let mut valley = Reshaping::empty(
            Bounds(150_000., 150_000., 260_000., 260_000.),
            44,
            44,
            None,
            7,
        );
        for r in 0..44 {
            let y = 150_000. + (r as f64 + 0.5) * (110_000. / 44.);
            let dy = (y - 188_000.).abs();
            if dy < 7_500. {
                let carve = (-145. * (1. - (dy / 7_500.).powi(2))) as f32;
                for c in 0..44 {
                    valley.moved[r * 44 + c] = carve;
                }
            }
        }
        let anchor = HeightAnchor {
            id: Id::from_name("citadel-knoll"),
            point: [206_000., 212_000.],
            height: 760.,
            radius: 12_000.,
        };
        let world_effective = Terrain {
            earthworks: vec![SurfaceChange::Reshaping(Arc::new(valley))],
            sampling_metres: Some(8_000.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: false,
            frame: world_frame,
            wavelength: 350_000.,
            seed: 55,
            roughness: 0.65,
            continents: continents.clone(),
            structure: structure.clone(),
            forms: Arc::new(Landforms::default()),
            anchors: vec![anchor],
            ..Terrain::default()
        };

        let store: Arc<dyn crate::store::ByteStore> = MemoryStore::new();
        for (label, child_frame, local, sampling_m, wavelength) in [
            (
                "regional",
                Bounds(170_000., 170_000., 240_000., 240_000.),
                false,
                850.,
                55_000.,
            ),
            (
                "local",
                Bounds(194_000., 180_000., 218_000., 224_000.),
                true,
                40.,
                8_000.,
            ),
        ] {
            let captured = Terrain::capture_parent(
                &k,
                &world_effective,
                child_frame,
                !local,
                &Default::default(),
            )
            .unwrap();
            let child = Terrain {
                sampling_metres: Some(sampling_m),
                adaptive_multiplier: Some(4),
                constructed: true,
                local,
                frame: child_frame,
                wavelength,
                seed: 91,
                roughness: 0.65,
                continents: continents.clone(),
                structure: structure.clone(),
                forms: Arc::new(Landforms::default()),
                anchors: vec![anchor],
                captured_parent: Some(captured),
                ..Terrain::default()
            };
            let key = format!("test/{label}/elevation.avpk");
            write_terrain(store.as_ref(), &key, &child).unwrap();
            let loaded = load_terrain(
                store.clone(),
                key,
                TerrainContext {
                    continents: continents.clone(),
                    structure: structure.clone(),
                    forms: Arc::new(Landforms::default()),
                    slice_bounds: None,
                },
            )
            .unwrap();
            assert!(
                loaded.has_parent(),
                "{label} child must evaluate from captured sidecar"
            );
            let ev = loaded.evaluator(&k).unwrap();
            let valley_h = ev.height([202_000., 188_000.], sampling_m * 0.5).unwrap();
            let shoulder_h = ev.height([202_000., 200_000.], sampling_m * 0.5).unwrap();
            assert!(
                shoulder_h - valley_h > 105.,
                "{label} child lost parent interior valley depth: valley={valley_h:.1} m, shoulder={shoulder_h:.1} m"
            );
            let anchor_h = ev.height(anchor.point, sampling_m * 0.5).unwrap();
            assert!(
                (anchor_h - anchor.height).abs() < 15.,
                "{label} child shifted parent height anchor: got {anchor_h:.1} m vs {:.1} m",
                anchor.height
            );
        }
    }

    #[test]
    fn rerolling_child_elevation_varies_fine_hills_and_spurs_without_shifting_macro_swells_or_borders(
    ) {
        let k = NativeGeos::new(0.01).unwrap();
        let world_frame = Bounds(0., 0., 500_000., 500_000.);
        let land_poly = rectangle(Bounds(40_000., 40_000., 460_000., 460_000.));
        let continents = Arc::new(Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("land"),
                origin: Default::default(),
                geometry: land_poly.clone(),
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        });
        let structure = Arc::new(Structure {
            provinces: vec![Arc::new(Province {
                id: Id::from_name("prov"),
                parent: Id::from_name("land"),
                pinned: false,
                geometry: land_poly,
                center: [250_000., 250_000.],
                crust: Crust::Metamorphic,
                bearing: 0.25,
                length: 360_000.,
                corridors: Default::default(),
            })],
            belts: vec![],
        });
        let parent = Terrain {
            sampling_metres: Some(10_000.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: false,
            frame: world_frame,
            wavelength: 400_000.,
            seed: 17,
            roughness: 0.85,
            continents: continents.clone(),
            structure: structure.clone(),
            forms: Arc::new(Landforms::default()),
            ..Terrain::default()
        };
        let parent_ev = parent.evaluator(&k).unwrap();
        let child_frame = Bounds(210_000., 210_000., 290_000., 290_000.);
        let captured =
            Terrain::capture_parent(&k, &parent, child_frame, true, &Default::default()).unwrap();
        let make_child = |seed: u64| Terrain {
            sampling_metres: Some(600.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: false,
            frame: child_frame,
            wavelength: 60_000.,
            seed,
            roughness: 0.85,
            continents: continents.clone(),
            structure: structure.clone(),
            forms: Arc::new(Landforms::default()),
            captured_parent: Some(captured.clone()),
            ..Terrain::default()
        };
        let c1 = make_child(101);
        let c2 = make_child(909);
        let e1 = c1.evaluator(&k).unwrap();
        let e2 = c2.evaluator(&k).unwrap();

        let border = [child_frame.0, 250_000.];
        assert!(
            (e1.height(border, 150.).unwrap() - e2.height(border, 150.).unwrap()).abs() < 0.05,
            "rerolling child seed must leave outer border locked to captured parent"
        );
        let mut diffs = Vec::new();
        let mut drift1 = 0.0_f64;
        let mut count = 0_usize;
        for j in 0..6 {
            for i in 0..6 {
                let p = [225_000. + i as f64 * 10_000., 225_000. + j as f64 * 10_000.];
                let h1 = e1.height(p, 150.).unwrap();
                let h2 = e2.height(p, 150.).unwrap();
                let hp = parent_ev.height(p, 2_500.).unwrap();
                diffs.push(h1 - h2);
                drift1 += h1 - hp;
                count += 1;
            }
        }
        let mean_drift = (drift1 / count as f64).abs();
        let mean_diff = diffs.iter().sum::<f64>() / diffs.len() as f64;
        let std_diff = (diffs.iter().map(|d| (d - mean_diff).powi(2)).sum::<f64>()
            / diffs.len() as f64)
            .sqrt();
        assert!(
            mean_drift < 20.,
            "child reroll drifted macro interior swell by {mean_drift:.2} m"
        );
        assert!(
            std_diff > 2.5,
            "rerolling child seed must vary fine band-pass hills, got std={std_diff:.2} m"
        );
    }

    #[test]
    fn off_screen_mountain_range_and_volcano_flanks_generate_finer_child_slopes_inside_adjacent_crop(
    ) {
        use crate::landforms::{
            edifice_form::EdificeForm, mountain_form::MountainForm, Form, Framework, Shape,
        };
        use crate::spatial::Graph;
        let k = NativeGeos::new(0.01).unwrap();
        let world_frame = Bounds(0., 0., 240_000., 240_000.);
        let land_poly = rectangle(Bounds(10_000., 10_000., 230_000., 230_000.));
        let continents = Arc::new(Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("land"),
                origin: Default::default(),
                geometry: land_poly.clone(),
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        });
        let structure = Arc::new(Structure {
            provinces: vec![Arc::new(Province {
                id: Id::from_name("prov"),
                parent: Id::from_name("land"),
                pinned: false,
                geometry: land_poly,
                center: [120_000., 120_000.],
                crust: Crust::Metamorphic,
                bearing: 0.0,
                length: 200_000.,
                corridors: Default::default(),
            })],
            belts: vec![],
        });

        let range_id = Id::from_name("off-screen-cordillera");
        let ridge_graph =
            Graph::drawn(range_id, &[[93_000., 70_000.], [93_000., 130_000.]], 1.).unwrap();
        let stations: std::collections::BTreeMap<_, _> = ridge_graph
            .edges
            .iter()
            .map(|e| (e.id, [1.0, 1.0]))
            .collect();
        let orogen_bounds = Bounds(68_000., 62_000., 118_000., 138_000.);
        let off_screen_range = Form {
            id: range_id,
            center: [93_000., 100_000.],
            kind: Shape::Range,
            length: 60_000.,
            width: 44_000.,
            height: 2_800.,
            bearing: std::f64::consts::FRAC_PI_2,
            asymmetry: 0.15,
            pinned: false,
            ridges: ridge_graph,
            framework: Some(Framework::Orogen {
                outline: rectangle(orogen_bounds),
                bounds: orogen_bounds,
                form: MountainForm::CordilleranDissected,
                coarsest_m: 6_000.,
                tilt: 0.1,
                branching: 3,
                stations,
            }),
        };

        let cone_bounds = Bounds(77_000., 144_000., 113_000., 180_000.);
        let off_screen_volcano = Form {
            id: Id::from_name("off-screen-stratovolcano"),
            center: [95_000., 162_000.],
            kind: Shape::Volcano,
            length: 32_000.,
            width: 32_000.,
            height: 2_400.,
            bearing: 0.0,
            asymmetry: 0.08,
            pinned: false,
            ridges: Graph::default(),
            framework: Some(Framework::Edifice {
                outline: Some(rectangle(cone_bounds)),
                bounds: Some(cone_bounds),
                form: Some(EdificeForm::GulliedCone),
                coarsest_m: 5_000.,
                summit: 0.12,
                apron_bearing: 0.0,
                last_eruption_years: 2_500.,
            }),
        };

        let shared_forms = Arc::new(Landforms {
            forms: vec![Arc::new(off_screen_range), Arc::new(off_screen_volcano)],
            ..Default::default()
        });
        let parent = Terrain {
            sampling_metres: Some(6_500.),
            adaptive_multiplier: Some(2),
            constructed: true,
            local: false,
            frame: world_frame,
            wavelength: 220_000.,
            seed: 73,
            roughness: 0.75,
            continents: continents.clone(),
            structure: structure.clone(),
            forms: shared_forms.clone(),
            ..Terrain::default()
        };
        let child_frame = Bounds(100_000., 80_000., 145_000., 180_000.);
        let plain_parent = Terrain {
            forms: Arc::new(Landforms::default()),
            ..parent.clone()
        };
        let plain_captured =
            Terrain::capture_parent(&k, &plain_parent, child_frame, true, &Default::default())
                .unwrap();
        let captured =
            Terrain::capture_parent(&k, &parent, child_frame, true, &Default::default()).unwrap();
        let plain_child = Terrain {
            sampling_metres: Some(220.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: false,
            frame: child_frame,
            wavelength: 35_000.,
            seed: 73,
            roughness: 0.75,
            continents: continents.clone(),
            structure: structure.clone(),
            forms: Arc::new(Landforms::default()),
            captured_parent: Some(plain_captured),
            ..Terrain::default()
        };
        let child = Terrain {
            forms: shared_forms,
            captured_parent: Some(captured.clone()),
            ..plain_child.clone()
        };
        let plain_ev = plain_child.evaluator(&k).unwrap();
        let child_ev = child.evaluator(&k).unwrap();
        let parent_surf = captured.surface.as_ref().unwrap();

        let range_lift = child_ev.height([101_500., 102_000.], 60.).unwrap()
            - plain_ev.height([101_500., 102_000.], 60.).unwrap();
        let volcano_lift = child_ev.height([102_000., 162_000.], 60.).unwrap()
            - plain_ev.height([102_000., 162_000.], 60.).unwrap();
        assert!(
            range_lift > 100. && volcano_lift > 400.,
            "off-screen range (+{range_lift:.1} m) and volcano (+{volcano_lift:.1} m) flanks must lift adjacent child ground"
        );

        let flank_curvature = |x: f64, y0: f64, sample_child: bool| -> f64 {
            (0..36)
                .map(|i| {
                    let y = y0 + i as f64 * 300.;
                    let get = |yy: f64| {
                        if sample_child {
                            child_ev.height([x, yy], 60.).unwrap()
                        } else {
                            parent_surf.sample_clamped([x, yy]).unwrap()
                        }
                    };
                    (get(y + 300.) - 2. * get(y) + get(y - 300.)).abs()
                })
                .sum()
        };
        let child_range_curv = flank_curvature(102_500., 94_000., true);
        let parent_range_curv = flank_curvature(102_500., 94_000., false);
        let child_cone_curv = flank_curvature(102_500., 156_000., true);
        let parent_cone_curv = flank_curvature(102_500., 156_000., false);
        assert!(
            child_range_curv > parent_range_curv * 1.35,
            "off-screen range flank must gain finer child spur/valley dissection ({child_range_curv:.2} vs parent {parent_range_curv:.2})"
        );
        assert!(
            child_cone_curv > parent_cone_curv * 1.35,
            "off-screen volcano apron must gain finer child barranco dissection ({child_cone_curv:.2} vs parent {parent_cone_curv:.2})"
        );
    }

    #[test]
    fn refined_regional_bay_and_newly_emerged_headland_cross_zero_metre_shore_datum_cleanly() {
        use atlas_map::spatial::Overlay;
        let k = NativeGeos::new(0.01).unwrap();
        let world_frame = Bounds(0., 0., 200_000., 200_000.);
        let parent_land = rectangle(Bounds(10_000., 10_000., 100_000., 190_000.));
        let parent_continents = Arc::new(Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("mainland"),
                origin: Default::default(),
                geometry: parent_land.clone(),
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        });
        let make_structure = |land: atlas_map::Geometry, isle: Option<atlas_map::Geometry>| {
            let mut provinces = vec![Arc::new(Province {
                id: Id::from_name("main-prov"),
                parent: Id::from_name("mainland"),
                pinned: false,
                geometry: land,
                center: [55_000., 100_000.],
                crust: Crust::Metamorphic,
                bearing: 0.1,
                length: 150_000.,
                corridors: Default::default(),
            })];
            if let Some(ig) = isle {
                provinces.push(Arc::new(Province {
                    id: Id::from_name("isle-prov"),
                    parent: Id::from_name("new-isle"),
                    pinned: false,
                    geometry: ig,
                    center: [123_500., 100_000.],
                    crust: Crust::Volcanic,
                    bearing: 0.0,
                    length: 3_000.,
                    corridors: Default::default(),
                }));
            }
            Arc::new(Structure {
                provinces,
                belts: vec![],
            })
        };
        let parent = Terrain {
            sampling_metres: Some(5_000.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: false,
            frame: world_frame,
            wavelength: 180_000.,
            seed: 29,
            roughness: 0.7,
            continents: parent_continents,
            structure: make_structure(parent_land.clone(), None),
            forms: Arc::new(Landforms::default()),
            ..Terrain::default()
        };
        let parent_ev = parent.evaluator(&k).unwrap();

        // Child refines coastline: carves a bay [88..100 km, 74..94 km], extends a headland
        // [100..112 km, 106..126 km], and adds an offshore 3 km island [122..125 km, 98.5..101.5 km].
        let carved = k
            .overlay(
                &parent_land,
                &rectangle(Bounds(88_000., 74_000., 100_500., 94_000.)),
                Overlay::Difference,
            )
            .unwrap()
            .unwrap();
        let refined_main = k
            .overlay(
                &carved,
                &rectangle(Bounds(99_500., 106_000., 112_000., 126_000.)),
                Overlay::Union,
            )
            .unwrap()
            .unwrap();
        let offshore_isle = rectangle(Bounds(122_000., 98_500., 125_000., 101_500.));
        let child_continents = Arc::new(Continents {
            land: vec![
                Arc::new(Landmass {
                    id: Id::from_name("mainland"),
                    origin: Default::default(),
                    geometry: refined_main.clone(),
                    pinned: false,
                    reaches: Vec::new(),
                }),
                Arc::new(Landmass {
                    id: Id::from_name("new-isle"),
                    origin: Default::default(),
                    geometry: offshore_isle.clone(),
                    pinned: false,
                    reaches: Vec::new(),
                }),
            ],
            ..Default::default()
        });
        let child_frame = Bounds(60_000., 60_000., 140_000., 140_000.);
        let captured =
            Terrain::capture_parent(&k, &parent, child_frame, true, &Default::default()).unwrap();
        let child = Terrain {
            sampling_metres: Some(350.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: false,
            frame: child_frame,
            wavelength: 45_000.,
            seed: 61,
            roughness: 0.7,
            continents: child_continents,
            structure: make_structure(refined_main, Some(offshore_isle)),
            forms: Arc::new(Landforms::default()),
            captured_parent: Some(captured),
            ..Terrain::default()
        };
        let child_ev = child.evaluator(&k).unwrap();

        let bay_pt = [94_000., 84_000.];
        let headland_pt = [106_000., 116_000.];
        let isle_pt = [123_500., 100_000.];
        let inland_pt = [70_000., 100_000.];
        assert!(
            parent_ev.height(bay_pt, 500.).unwrap() > 10.
                && child_ev.height(bay_pt, 100.).unwrap() < -1.0,
            "newly carved regional bay must cross cleanly below 0 m datum, got {:.2} m",
            child_ev.height(bay_pt, 100.).unwrap()
        );
        assert!(
            parent_ev.height(headland_pt, 500.).unwrap() < -5.
                && child_ev.height(headland_pt, 100.).unwrap() > 2.0,
            "newly emerged regional headland must rise cleanly above 0 m datum, got {:.2} m",
            child_ev.height(headland_pt, 100.).unwrap()
        );
        assert!(
            child_ev.height(isle_pt, 100.).unwrap() > 6.0,
            "newly resolved regional offshore island must emerge above sea level, got {:.2} m",
            child_ev.height(isle_pt, 100.).unwrap()
        );
        let inland_diff = (child_ev.height(inland_pt, 100.).unwrap()
            - parent_ev.height(inland_pt, 1_000.).unwrap())
        .abs();
        assert!(
            inland_diff < 35.,
            "deep inland ground should remain anchored to parent macro baseline, diff={inland_diff:.1} m"
        );
    }

    #[test]
    fn seafloor_shelf_break_and_continental_bay_grade_without_steps() {
        let k = NativeGeos::new(0.01).unwrap();
        let mainland = rectangle(Bounds(0., 0., 70_000., 240_000.));
        let continents = Arc::new(Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("mainland"),
                origin: Default::default(),
                geometry: mainland,
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        });
        // Continental crust extends under a drowned bay [70..105 km, 60..140 km], ShelfSediment
        // covers the northern shelf [70..140 km, 140..240 km], and Oceanic covers the rest.
        let structure = Arc::new(Structure {
            provinces: vec![
                Arc::new(Province {
                    id: Id::from_name("cont-bay"),
                    parent: Id::from_name("mainland"),
                    pinned: false,
                    geometry: rectangle(Bounds(0., 0., 105_000., 140_000.)),
                    center: [52_500., 70_000.],
                    crust: Crust::Metamorphic,
                    bearing: 0.0,
                    length: 140_000.,
                    corridors: Default::default(),
                }),
                Arc::new(Province {
                    id: Id::from_name("north-shelf"),
                    parent: Id::from_name("mainland"),
                    pinned: false,
                    geometry: rectangle(Bounds(70_000., 140_000., 140_000., 240_000.)),
                    center: [105_000., 190_000.],
                    crust: Crust::ShelfSediment,
                    bearing: 0.0,
                    length: 100_000.,
                    corridors: Default::default(),
                }),
                Arc::new(Province {
                    id: Id::from_name("ocean-crust"),
                    parent: Id::NIL,
                    pinned: false,
                    geometry: rectangle(Bounds(105_000., 0., 240_000., 240_000.)),
                    center: [172_500., 120_000.],
                    crust: Crust::OceanBasalt,
                    bearing: 0.0,
                    length: 200_000.,
                    corridors: Default::default(),
                }),
            ],
            belts: vec![],
        });
        let terrain = Terrain {
            sampling_metres: Some(800.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: false,
            frame: Bounds(50_000., 40_000., 180_000., 200_000.),
            world_frame: Some(Bounds(0., 0., 2_400_000., 2_400_000.)),
            wavelength: 160_000.,
            seed: 41,
            roughness: 0.65,
            continents,
            structure,
            forms: Arc::new(Landforms::default()),
            ..Terrain::default()
        };
        let ev = terrain.evaluator(&k).unwrap();

        // 1. Cross the lateral ShelfSediment boundary near shore (x = 74 km, y = 136..144 km in 200 m steps):
        //    no 180 m cliff where ShelfSediment meets adjacent water near the coast.
        let mut max_lateral_step = 0.0_f64;
        let mut prev = ev.height([74_000., 136_000.], 120.).unwrap();
        for step in 1..=40 {
            let cur = ev
                .height([74_000., 136_000. + step as f64 * 200.], 120.)
                .unwrap();
            max_lateral_step = max_lateral_step.max((cur - prev).abs());
            prev = cur;
        }
        assert!(
            max_lateral_step < 18.0,
            "lateral shelf boundary near shore must not jump in a rectangular cliff, max step={max_lateral_step:.2} m"
        );

        // 2. Cross the drowned-continental bay interior (x = 80..104 km in 200 m steps) and the
        //    exact x = 105 km Metamorphic -> OceanBasalt contact (x = 104.2..105.8 km in 100 m steps):
        //    zero 96x96 grid blocks inside the bay and zero step across the province contact.
        let mut max_bay_step = 0.0_f64;
        let mut prev_b = ev.height([80_000., 100_000.], 120.).unwrap();
        for step in 1..=120 {
            let cur = ev
                .height([80_000. + step as f64 * 200., 100_000.], 120.)
                .unwrap();
            max_bay_step = max_bay_step.max((cur - prev_b).abs());
            prev_b = cur;
        }
        assert!(
            max_bay_step < 10.0,
            "drowned continental bay interior must not show 96x96 grid steps, max step={max_bay_step:.2} m"
        );
        let mut max_contact_step = 0.0_f64;
        let mut prev_c = ev.height([104_200., 100_000.], 100.).unwrap();
        for step in 1..=16 {
            let cur = ev
                .height([104_200. + step as f64 * 100., 100_000.], 100.)
                .unwrap();
            max_contact_step = max_contact_step.max((cur - prev_c).abs());
            prev_c = cur;
        }
        assert!(
            max_contact_step < 12.0,
            "seaward edge of drowned continental crust must meet continental slope smoothly without a cliff, max step={max_contact_step:.2} m"
        );
    }

    #[test]
    fn child_capture_preserves_open_water_atoll_lagoon_and_shoals() {
        use crate::continents::{IslandDomain, IslandForm};
        use crate::resolution::{Subject, SubjectSet};
        let k = NativeGeos::new(0.01).unwrap();
        let world_frame = Bounds(0., 0., 300_000., 300_000.);
        let mainland = rectangle(Bounds(0., 0., 50_000., 300_000.));
        let structure = Arc::new(Structure {
            provinces: vec![
                Arc::new(Province {
                    id: Id::from_name("main"),
                    parent: Id::from_name("mainland"),
                    pinned: false,
                    geometry: mainland.clone(),
                    center: [25_000., 150_000.],
                    crust: Crust::Metamorphic,
                    bearing: 0.0,
                    length: 250_000.,
                    corridors: Default::default(),
                }),
                Arc::new(Province {
                    id: Id::from_name("abyss"),
                    parent: Id::NIL,
                    pinned: false,
                    geometry: rectangle(Bounds(50_000., 0., 300_000., 300_000.)),
                    center: [175_000., 150_000.],
                    crust: Crust::OceanBasalt,
                    bearing: 0.0,
                    length: 280_000.,
                    corridors: Default::default(),
                }),
            ],
            belts: vec![],
        });
        let parent = Terrain {
            sampling_metres: Some(4_000.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: false,
            frame: world_frame,
            wavelength: 220_000.,
            seed: 53,
            roughness: 0.65,
            continents: Arc::new(Continents {
                land: vec![Arc::new(Landmass {
                    id: Id::from_name("mainland"),
                    origin: Default::default(),
                    geometry: mainland.clone(),
                    pinned: false,
                    reaches: Vec::new(),
                })],
                ..Default::default()
            }),
            structure: structure.clone(),
            forms: Arc::new(Landforms::default()),
            ..Terrain::default()
        };
        let child_frame = Bounds(150_000., 110_000., 230_000., 190_000.);
        let captured =
            Terrain::capture_parent(&k, &parent, child_frame, true, &Default::default()).unwrap();

        // Newly localized child coral atoll at (190 km, 150 km) with 6 km radius:
        // place two narrow motu reef cays on opposite rims so the center (190 km, 150 km) is
        // 5.5 km from dry land (> adapt_m) over -2,000+ m deep ocean!
        let atoll_id = Id::from_name("child-atoll");
        let west_motu = rectangle(Bounds(183_600., 148_500., 184_400., 151_500.));
        let east_motu = rectangle(Bounds(195_600., 148_500., 196_400., 151_500.));
        let motu_geom = k.union_all(&[west_motu, east_motu]).unwrap().unwrap();
        let atoll_subj = Subject::new(
            atoll_id,
            "island",
            atlas_map::Geometry::Point {
                coordinates: Position::XY([190_000., 150_000.]),
            },
            IslandDomain {
                form: IslandForm::CoralAtollIsle,
                mainland: Id::from_name("mainland"),
                rx_m: 6_200.,
                ry_m: 5_800.,
                bearing_rad: 0.0,
                roughness: 0.65,
            },
        )
        .with_articulated(true);
        let child = Terrain {
            sampling_metres: Some(300.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: false,
            frame: child_frame,
            wavelength: 45_000.,
            seed: 53,
            roughness: 0.65,
            continents: Arc::new(Continents {
                land: vec![
                    Arc::new(Landmass {
                        id: Id::from_name("mainland"),
                        origin: Default::default(),
                        geometry: mainland,
                        pinned: false,
                        reaches: Vec::new(),
                    }),
                    Arc::new(Landmass {
                        id: atoll_id,
                        origin: crate::continents::LandOrigin::OceanicIsland {
                            track: vec![[184_000., 150_000.], [196_000., 150_000.]],
                            radius: 6_200.,
                        },
                        geometry: motu_geom,
                        pinned: false,
                        reaches: Vec::new(),
                    }),
                ],
                islands: SubjectSet::from_subjects(vec![atoll_subj]),
            }),
            structure,
            forms: Arc::new(Landforms::default()),
            captured_parent: Some(captured),
            ..Terrain::default()
        };
        let child_ev = child.evaluator(&k).unwrap();
        let lagoon_center_d = child_ev.height([190_000., 150_000.], 80.).unwrap();
        let outer_ocean_d = child_ev.height([172_000., 150_000.], 80.).unwrap();
        let motu_h = child_ev.height([184_000., 150_000.], 40.).unwrap();
        assert!(
            outer_ocean_d < -1_200.,
            "ambient open ocean outside atoll pedestal should remain deep, got {outer_ocean_d:.1} m"
        );
        assert!(
            (-22.0..-1.5).contains(&lagoon_center_d),
            "atoll central lagoon beyond adapt_m must stay shallow (-22..-1.5 m), got {lagoon_center_d:.2} m"
        );
        assert!(
            motu_h > 1.0 && motu_h < 28.0,
            "coral atoll motu cay should stand as a low carbonate island above 0 m, got {motu_h:.2} m"
        );
    }

    #[test]
    fn child_capture_excavates_newly_localized_crater_bowl_and_central_peak() {
        use crate::landforms::{crater_form::CraterForm, Form};
        let k = NativeGeos::new(0.01).unwrap();
        let world_frame = Bounds(0., 0., 200_000., 200_000.);
        let land_poly = rectangle(Bounds(10_000., 10_000., 190_000., 190_000.));
        let continents = Arc::new(Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("craton"),
                origin: Default::default(),
                geometry: land_poly.clone(),
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        });
        let structure = Arc::new(Structure {
            provinces: vec![Arc::new(Province {
                id: Id::from_name("shield"),
                parent: Id::from_name("craton"),
                pinned: false,
                geometry: land_poly,
                center: [100_000., 100_000.],
                crust: Crust::Shield,
                bearing: 0.0,
                length: 180_000.,
                corridors: Default::default(),
            })],
            belts: vec![],
        });
        let parent = Terrain {
            sampling_metres: Some(3_000.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: false,
            frame: world_frame,
            wavelength: 180_000.,
            seed: 89,
            roughness: 0.55,
            continents: continents.clone(),
            structure: structure.clone(),
            forms: Arc::new(Landforms::default()),
            ..Terrain::default()
        };
        let child_frame = Bounds(60_000., 60_000., 140_000., 140_000.);
        let captured =
            Terrain::capture_parent(&k, &parent, child_frame, true, &Default::default()).unwrap();

        // Newly localized 5 km radius simple bowl crater on the low shield plain at (100 km, 100 km)
        let crater_bounds = Bounds(92_000., 92_000., 108_000., 108_000.);
        let child_crater = Form {
            id: Id::from_name("child-simple-crater"),
            center: [100_000., 100_000.],
            kind: Shape::Crater,
            length: 5_000.,
            width: 5_000.,
            height: 240.,
            bearing: 0.2,
            asymmetry: 0.0,
            pinned: false,
            ridges: crate::spatial::Graph::default(),
            framework: Some(Framework::Impact {
                outline: Some(rectangle(crater_bounds)),
                bounds: Some(crater_bounds),
                crater_form: Some(CraterForm::FreshEjecta),
                coarsest_m: 1_200.,
                fill: 0.12,
                complex: false,
                preservation: 0.92,
            }),
        };
        let plain_child = Terrain {
            sampling_metres: Some(260.),
            adaptive_multiplier: Some(4),
            constructed: true,
            local: false,
            frame: child_frame,
            wavelength: 45_000.,
            seed: 89,
            roughness: 0.55,
            continents: continents.clone(),
            structure: structure.clone(),
            forms: Arc::new(Landforms::default()),
            captured_parent: Some(captured.clone()),
            ..Terrain::default()
        };
        let crater_child = Terrain {
            forms: Arc::new(Landforms {
                forms: vec![Arc::new(child_crater)],
                ..Default::default()
            }),
            captured_parent: Some(captured),
            ..plain_child.clone()
        };
        let plain_ev = plain_child.evaluator(&k).unwrap();
        let crater_ev = crater_child.evaluator(&k).unwrap();

        let plain_center = plain_ev.height([100_000., 100_000.], 60.).unwrap();
        let bowl_center = crater_ev.height([100_000., 100_000.], 60.).unwrap();
        let rim_max = (0..16)
            .map(|k_i| {
                let a = std::f64::consts::TAU * (k_i as f64 / 16.0);
                crater_ev
                    .height(
                        [100_000. + 5_000. * a.cos(), 100_000. + 5_000. * a.sin()],
                        60.,
                    )
                    .unwrap()
            })
            .fold(f64::NEG_INFINITY, f64::max);
        let excavated_drop = plain_center - bowl_center;
        assert!(
            bowl_center > 0.0,
            "dry-land child crater floor must stay above 0 m sea datum, got {bowl_center:.2} m"
        );
        assert!(
            excavated_drop > (plain_center - 8.0).min(110.0).max(25.0),
            "newly localized child crater must excavate deep bowl below captured plain ({plain_center:.1} m -> {bowl_center:.1} m, drop={excavated_drop:.1} m)"
        );
        assert!(
            rim_max > plain_center + 35.0,
            "newly localized child crater must raise an overturned rim above captured plain ({rim_max:.1} m vs plain {plain_center:.1} m)"
        );
    }
}
