//! Display rasters built from map geometry and sampling functions.
use crate::{
    geotiff::{wrapping_grid, Seam},
    heightmap::Encoded,
    raster::RasterGrid,
};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Position};
use std::io;
pub fn pixel(grid: RasterGrid, i: usize) -> [f64; 2] {
    let Bounds(w, s, e, n) = grid.bounds;
    let u = ((i % grid.width as usize) as f64 + 0.5) / f64::from(grid.width);
    let v = 1. - ((i / grid.width as usize) as f64 + 0.5) / f64::from(grid.height);
    [w + (e - w) * u, s + (n - s) * v]
}
pub fn output_grid(
    bounds: Bounds,
    [base_w, base_h]: [u32; 2],
    adaptive: u8,
    seam: Seam,
) -> RasterGrid {
    // Upscale uniform GeoTIFF rasters by the configured adaptive multiplier up to the
    // 3,400 px long-side cap so Draft 8x/16x and Standard 8x display their adaptive detail
    // while keeping float32 rasters bounded.
    let max_long = 3_400_u32;
    let allowed = (max_long / base_w.max(base_h).max(1)).max(1);
    // Street and Ground already set `adaptive == 1`, while City carries its
    // configured adaptive multiplier so cliffs, canyons, and spires publish sharply.
    let upscale = u32::from(adaptive).min(allowed).max(1);
    let (width, height) = (base_w * upscale, base_h * upscale);
    match seam {
        Seam::Wraps => wrapping_grid(bounds, width),
        Seam::Open => RasterGrid {
            bounds,
            width,
            height,
        },
    }
}
pub fn grid(bounds: Bounds, long_side: u32) -> RasterGrid {
    let w = bounds.2 - bounds.0;
    let h = bounds.3 - bounds.1;
    let pixels = |v: f64| (f64::from(long_side) * v / w.max(h)).round().max(1.) as u32;
    RasterGrid {
        bounds,
        width: pixels(w),
        height: pixels(h),
    }
}

pub fn coverage(
    footprint: Option<&atlas_map::RegionGeometry>,
    grid: RasterGrid,
    k: &dyn SpatialKernel,
) -> io::Result<Option<Vec<bool>>> {
    let Some(area) = footprint else {
        return Ok(None);
    };
    let points: Vec<_> = (0..grid.count()?)
        .map(|i| Position::XY(pixel(grid, i)))
        .collect();
    k.covers_points(&atlas_map::regions::as_geometry(area), &points)
        .map(Some)
        .map_err(io::Error::other)
}
pub enum Mark<'a> {
    Site(&'a Geometry, f64, f64),
    Landscape(&'a Geometry, f64, f64),
    Meeting(&'a Geometry, f64),
}
pub fn magic(
    grid: RasterGrid,
    seam: Seam,
    k: &dyn SpatialKernel,
    footprint: Option<&atlas_map::RegionGeometry>,
    groups: [Vec<Mark<'_>>; 7],
    mut emit: impl FnMut(&str, &str, &str, Encoded) -> io::Result<()>,
) -> io::Result<()> {
    if groups.iter().all(Vec::is_empty) {
        return Ok(());
    }
    use atlas_map::{Category, DisplayUnit, RasterBand};

    const CRAFTS: [(&str, &str, &str, i32); 7] = [
        ("fire", "Fire magic", "#d96b27", 1),
        ("aurora", "Aurora magic", "#3fd9b5", 2),
        ("pressure", "Pressure magic", "#3c629c", 3),
        ("salt", "Salt magic", "#d9c88c", 4),
        ("greenwood", "Greenwood magic", "#3e8c4b", 5),
        ("veil", "Veil magic", "#945bc4", 6),
        ("hallowed", "Hallowed magic", "#e8d084", 7),
    ];

    let mgrid = RasterGrid {
        width: grid.width.min(256),
        height: grid.height.min(256),
        bounds: grid.bounds,
    };
    let n = mgrid.width as usize * mgrid.height as usize;
    let mask = coverage(footprint, mgrid, k)?;
    let span_m = (mgrid.bounds.2 - mgrid.bounds.0)
        .abs()
        .min((mgrid.bounds.3 - mgrid.bounds.1).abs())
        .max(1.);
    let cell_m = span_m / f64::from(mgrid.width.min(mgrid.height).max(1));

    let mut per_craft: [Vec<f64>; 7] = std::array::from_fn(|_| vec![0.0; n]);
    let mut total = vec![0.0f64; n];
    let mut dominant = vec![0i32; n];

    for (ci, prods) in groups.iter().enumerate() {
        let mut canvas = MagicCanvas {
            field: &mut per_craft[ci],
            grid: mgrid,
            mask: mask.as_deref(),
        };

        for mark in prods {
            let (shape, halo, strength) = match *mark {
                Mark::Site(shape, reach, strength) => (
                    shape,
                    reach.clamp(cell_m * 1.2, span_m * 0.04),
                    strength.clamp(0.18, 1.0),
                ),
                Mark::Landscape(shape, reach, strength) => (
                    shape,
                    reach.clamp(cell_m * 1.2, span_m * 0.05),
                    strength.clamp(0.15, 1.0),
                ),
                Mark::Meeting(shape, strength) => (shape, cell_m * 1.5, strength.clamp(0.2, 1.0)),
            };
            canvas.splat_geometry(k, shape, halo, strength)?;
        }
        smooth_field(&mut per_craft[ci], mgrid, mask.as_deref());
        let code = CRAFTS[ci].3;
        for i in 0..n {
            if per_craft[ci][i] > total[i] {
                total[i] = per_craft[ci][i];
                dominant[i] = code;
            }
        }
    }

    let max_total = total.iter().copied().fold(0.0f64, f64::max);
    if max_total <= 0.01 {
        return Ok(());
    }

    // 1. Categorical dominant craft overlay (each craft in its lore colour; non-magical ground transparent).
    let categories: Vec<Category> = CRAFTS
        .iter()
        .enumerate()
        .map(|(ci, (_, name, color, code))| Category {
            value: *code,
            label: (*name).into(),
            color: Some((*color).into()),
            surface: None,
            present: dominant.contains(code) || per_craft[ci].iter().any(|&v| v > 0.04),
            soluble: None,
        })
        .collect();
    let dom_def = RasterBand {
        id: "dominance".into(),
        name: "Dominant magic craft".into(),
        unit: "craft".into(),
        display: DisplayUnit {
            unit: "craft".into(),
            factor: 1.,
        },
        nodata: Some(0.),
        categories,
        range: Some((1., 7.)),
    };
    let dom_encoded = crate::heightmap::encode_field(mgrid, seam, dom_def, |i| {
        (total[i] >= 0.04 && dominant[i] > 0).then(|| f64::from(dominant[i]))
    })?;
    emit(
        "magic:dominance",
        "Dominant magic craft",
        "Magic",
        dom_encoded,
    )?;

    // 2. Combined continuous intensity overlay.
    let int_def = RasterBand {
        id: "intensity".into(),
        name: "Magical field intensity".into(),
        unit: "strength".into(),
        display: DisplayUnit {
            unit: "strength".into(),
            factor: 1.,
        },
        nodata: Some(-1.),
        categories: vec![],
        range: Some((0., max_total.max(0.25))),
    };
    let int_encoded = crate::heightmap::encode_field(mgrid, seam, int_def, |i| {
        (total[i] >= 0.02).then_some(total[i])
    })?;
    emit(
        "magic:intensity",
        "Magical field intensity",
        "Magic",
        int_encoded,
    )?;

    // 3. Per-craft intensity overlays for every craft present on this map.
    for (ci, (slug, name, _, _)) in CRAFTS.iter().enumerate() {
        let field = &per_craft[ci];
        let max_c = field.iter().copied().fold(0.0f64, f64::max);
        if max_c <= 0.02 {
            continue;
        }
        let def = RasterBand {
            id: (*slug).into(),
            name: (*name).into(),
            unit: "strength".into(),
            display: DisplayUnit {
                unit: "strength".into(),
                factor: 1.,
            },
            nodata: Some(-1.),
            categories: vec![],
            range: Some((0., max_c.max(0.25))),
        };
        let encoded = crate::heightmap::encode_field(mgrid, seam, def, |i| {
            (field[i] >= 0.02).then_some(field[i])
        })?;
        emit(&format!("magic:{slug}"), name, "Magic", encoded)?;
    }
    Ok(())
}

struct MagicCanvas<'a> {
    field: &'a mut [f64],
    grid: RasterGrid,
    mask: Option<&'a [bool]>,
}

impl MagicCanvas<'_> {
    fn splat_disk(&mut self, center: [f64; 2], reach_m: f64, strength: f64) {
        let b = self.grid.bounds;
        let w = (b.2 - b.0).max(1.);
        let h = (b.3 - b.1).max(1.);
        let cutoff = reach_m * 2.2;
        let col0 = (((center[0] - cutoff - b.0) / w) * f64::from(self.grid.width)).floor() as isize;
        let col1 = (((center[0] + cutoff - b.0) / w) * f64::from(self.grid.width)).ceil() as isize;
        let row0 =
            ((1. - (center[1] + cutoff - b.1) / h) * f64::from(self.grid.height)).floor() as isize;
        let row1 =
            ((1. - (center[1] - cutoff - b.1) / h) * f64::from(self.grid.height)).ceil() as isize;
        let c0 = col0.clamp(0, self.grid.width as isize - 1) as usize;
        let c1 = col1.clamp(0, self.grid.width as isize - 1) as usize;
        let r0 = row0.clamp(0, self.grid.height as isize - 1) as usize;
        let r1 = row1.clamp(0, self.grid.height as isize - 1) as usize;
        let inv2 = 0.5 / (reach_m * reach_m).max(1.);
        for r in r0..=r1 {
            let y = b.1 + (1. - (r as f64 + 0.5) / f64::from(self.grid.height)) * h;
            let dy = y - center[1];
            for c in c0..=c1 {
                let idx = r * self.grid.width as usize + c;
                if self.mask.is_some_and(|m| !m[idx]) {
                    continue;
                }
                let x = b.0 + ((c as f64 + 0.5) / f64::from(self.grid.width)) * w;
                let d2 = (x - center[0]).powi(2) + dy * dy;
                if d2 <= cutoff * cutoff {
                    let v = strength * (-d2 * inv2).exp();
                    if v > self.field[idx] {
                        self.field[idx] = v;
                    }
                }
            }
        }
    }

    fn splat_geometry(
        &mut self,
        k: &dyn SpatialKernel,
        geom: &Geometry,
        halo_m: f64,
        strength: f64,
    ) -> io::Result<()> {
        match geom {
            Geometry::Point { coordinates } => {
                let [x, y, _] = coordinates.coordinates();
                self.splat_disk([x, y], halo_m, strength);
            }
            Geometry::LineString { coordinates } => {
                self.splat_polyline(coordinates, halo_m, strength);
            }
            Geometry::MultiLineString { coordinates } => {
                for line in coordinates {
                    self.splat_polyline(line, halo_m, strength);
                }
            }
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => {
                let gb = k.bounds(geom).map_err(io::Error::other)?;
                let b = self.grid.bounds;
                let w = (b.2 - b.0).max(1.);
                let h = (b.3 - b.1).max(1.);
                if gb.2 < b.0 || gb.0 > b.2 || gb.3 < b.1 || gb.1 > b.3 {
                    return Ok(());
                }
                let prepared = k.prepare_area(geom).map_err(io::Error::other)?;
                let c0 = (((gb.0 - b.0) / w) * f64::from(self.grid.width))
                    .floor()
                    .clamp(0., f64::from(self.grid.width - 1)) as usize;
                let c1 = (((gb.2 - b.0) / w) * f64::from(self.grid.width))
                    .ceil()
                    .clamp(0., f64::from(self.grid.width - 1)) as usize;
                let r0 = ((1. - (gb.3 - b.1) / h) * f64::from(self.grid.height))
                    .floor()
                    .clamp(0., f64::from(self.grid.height - 1)) as usize;
                let r1 = ((1. - (gb.1 - b.1) / h) * f64::from(self.grid.height))
                    .ceil()
                    .clamp(0., f64::from(self.grid.height - 1)) as usize;
                for r in r0..=r1 {
                    let y = b.1 + (1. - (r as f64 + 0.5) / f64::from(self.grid.height)) * h;
                    for c in c0..=c1 {
                        let idx = r * self.grid.width as usize + c;
                        if self.mask.is_some_and(|m| !m[idx]) || self.field[idx] >= strength {
                            continue;
                        }
                        let x = b.0 + ((c as f64 + 0.5) / f64::from(self.grid.width)) * w;
                        let pt = Geometry::Point {
                            coordinates: Position::XY([x, y]),
                        };
                        if prepared.covers(&pt).map_err(io::Error::other)? {
                            self.field[idx] = strength;
                        }
                    }
                }
            }
            Geometry::MultiPoint { coordinates } => {
                for pos in coordinates {
                    let [x, y, _] = pos.coordinates();
                    self.splat_disk([x, y], halo_m, strength);
                }
            }
            Geometry::GeometryCollection { geometries } => {
                for child in geometries {
                    self.splat_geometry(k, child, halo_m, strength)?;
                }
            }
        }
        Ok(())
    }

    fn splat_polyline(&mut self, line: &[Position], halo_m: f64, strength: f64) {
        let step = (halo_m * 0.7).max(1.);
        for pair in line.windows(2) {
            let [x0, y0, _] = pair[0].coordinates();
            let [x1, y1, _] = pair[1].coordinates();
            let dist = (x1 - x0).hypot(y1 - y0);
            let n = (dist / step).ceil().max(1.) as usize;
            for i in 0..=n {
                let t = i as f64 / n as f64;
                self.splat_disk([x0 + (x1 - x0) * t, y0 + (y1 - y0) * t], halo_m, strength);
            }
        }
    }
}

/// Fast separable Gaussian smoothing (`[1, 4, 6, 4, 1] / 16`) so magic field overlays taper
/// organically like climate and geology fields instead of showing hard pixel stair-steps.
fn smooth_field(field: &mut [f64], grid: RasterGrid, mask: Option<&[bool]>) {
    const K: [f64; 5] = [1. / 16., 4. / 16., 6. / 16., 4. / 16., 1. / 16.];
    let w = grid.width as usize;
    let h = grid.height as usize;
    if w < 3 || h < 3 || !field.iter().any(|&v| v > 0.) {
        return;
    }
    let mut tmp = vec![0.0f64; field.len()];
    for r in 0..h {
        for c in 0..w {
            let idx = r * w + c;
            if mask.is_some_and(|m| !m[idx]) {
                continue;
            }
            let mut acc = 0.;
            for (ki, &wt) in K.iter().enumerate() {
                let cc = (c as isize + ki as isize - 2).clamp(0, w as isize - 1) as usize;
                acc += field[r * w + cc] * wt;
            }
            tmp[idx] = acc;
        }
    }
    for r in 0..h {
        for c in 0..w {
            let idx = r * w + c;
            if mask.is_some_and(|m| !m[idx]) {
                field[idx] = 0.;
                continue;
            }
            let mut acc = 0.;
            for (ki, &wt) in K.iter().enumerate() {
                let rr = (r as isize + ki as isize - 2).clamp(0, h as isize - 1) as usize;
                acc += tmp[rr * w + c] * wt;
            }
            field[idx] = acc;
        }
    }
}

#[test]
fn wrapping_and_adaptive_grids_respect_sampling_and_size() {
    let bounds = Bounds(0., 0., 6e6, 3e6);
    let sampled = [768, 384];
    assert_eq!(
        output_grid(bounds, sampled, 1, Seam::Wraps),
        wrapping_grid(bounds, 768)
    );
    let region = output_grid(bounds, sampled, 1, Seam::Open);
    assert_eq!([region.width, region.height], sampled);
    assert_eq!(
        output_grid(bounds, sampled, 8, Seam::Wraps),
        wrapping_grid(bounds, 768 * 4)
    );
    let region = output_grid(bounds, sampled, 32, Seam::Open);
    assert_eq!([region.width, region.height], [768 * 4, 384 * 4]);
}
