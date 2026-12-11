//! Continuous intensity-driven GEOS face parcelization: full-face Voronoi block
//! subdivision at high urban intensity, spaced detached homesteads with open green margins
//! at village/hamlet/estate intensity, and contour/access-oriented working-land field strips.

use super::{
    catalogue::{
        allocate_holding_use, ParcelProfile, ParcelSiteContext, FRONTAGE_TOUCH_TOL_M,
        MIN_FACE_AREA_M2, SQUARE_FRONTAGE_TOL_M,
    },
    holdings::{rectangle, Holding, HoldingControls},
    *,
};
use crate::{
    chance::{Chance, Noise},
    civilization::LandUse,
};
use atlas_map::spatial::{AreaMask, SpatialIndex};
use std::f64::consts::FRAC_PI_2;

/// Pre-indexed street and square geometry shared across all faces in one `Holdings::generate` pass.
pub(super) struct StreetContext<'a> {
    pub network: &'a AccessNetwork,
    pub link_axes: Vec<Geometry>,
    pub link_index: Box<dyn SpatialIndex + 'a>,
    pub square_geoms: Vec<Geometry>,
    pub square_index: Option<Box<dyn SpatialIndex + 'a>>,
}

impl<'a> StreetContext<'a> {
    pub(super) fn build(
        k: &'a dyn SpatialKernel,
        network: &'a AccessNetwork,
    ) -> Result<Self, String> {
        let link_axes: Vec<Geometry> = network.links.iter().map(Link::axis).collect();
        let link_index = k.index(&link_axes)?;
        let square_geoms: Vec<Geometry> =
            network.squares.iter().map(|s| s.geometry.clone()).collect();
        let square_index = if square_geoms.is_empty() {
            None
        } else {
            Some(k.index(&square_geoms)?)
        };
        Ok(Self {
            network,
            link_axes,
            link_index,
            square_geoms,
            square_index,
        })
    }

    /// Nearest serving link to `p` along with distance to its centerline.
    pub(super) fn nearest_link(&self, p: Point) -> Result<Option<(usize, f64)>, String> {
        self.link_index.nearest_with_distance(Position::XY(p))
    }

    /// True if `poly` fronts two or more distinct links meeting at a real street corner.
    pub(super) fn is_corner(
        &self,
        k: &dyn SpatialKernel,
        poly: &Geometry,
        primary_link: usize,
    ) -> Result<bool, String> {
        let Bounds(x0, y0, x1, y1) = k.bounds(poly)?;
        let pad = 12.0;
        let candidates = self
            .link_index
            .query(Bounds(x0 - pad, y0 - pad, x1 + pad, y1 + pad))?;
        let p_link = &self.network.links[primary_link];
        let p_ang = (p_link.to[1] - p_link.from[1]).atan2(p_link.to[0] - p_link.from[0]);
        for idx in candidates {
            if idx == primary_link {
                continue;
            }
            let other = &self.network.links[idx];
            if other.source.is_some() && other.source == p_link.source {
                continue;
            }
            let d = k.distance(poly, &self.link_axes[idx])?;
            if d > other.width_m * 0.5 + FRONTAGE_TOUCH_TOL_M + 1.0 {
                continue;
            }
            let o_ang = (other.to[1] - other.from[1]).atan2(other.to[0] - other.from[0]);
            let sin_diff = (o_ang - p_ang).sin().abs();
            if sin_diff > 0.35 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// True if `poly` fronts an `OpenSquare` (town square, market green, plaza, or quay apron).
    pub(super) fn is_square_facing(
        &self,
        k: &dyn SpatialKernel,
        poly: &Geometry,
    ) -> Result<bool, String> {
        let Some(idx) = &self.square_index else {
            return Ok(false);
        };
        let Bounds(x0, y0, x1, y1) = k.bounds(poly)?;
        let pad = SQUARE_FRONTAGE_TOL_M;
        for sq_i in idx.query(Bounds(x0 - pad, y0 - pad, x1 + pad, y1 + pad))? {
            if k.distance(poly, &self.square_geoms[sq_i])? <= SQUARE_FRONTAGE_TOL_M {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// One sampled point along a developable face's street-touching perimeter.
#[derive(Clone, Copy, Debug)]
struct FrontageSample {
    point: Point,
    tangent: Point,
    inward: Point,
    link_idx: usize,
    arc_m: f64,
}

/// One candidate lot seed before Voronoi or detached homestead geometry construction.
#[derive(Clone, Copy, Debug)]
struct LotSeed {
    seed_pt: Point,
    tangent: Point,
    inward: Point,
    link_idx: usize,
    width_m: f64,
    interior_court: bool,
}

/// Per-neighborhood noise fields and radial falloff context shared across all faces of one area.
pub(super) struct AreaParcelContext<'a> {
    pub area: &'a Neighborhood,
    pub controls: &'a HoldingControls,
    pub area_m2: f64,
    pub profile: ParcelProfile,
    pub focal: Point,
    pub falloff_r: f64,
    pub int_noise: Noise,
    pub width_noise: Noise,
    pub gap_noise: Noise,
    pub standing_noise: Noise,
    pub draw: Chance,
}

impl<'a> AreaParcelContext<'a> {
    pub(super) fn new(
        i: &StreetInputs<'_>,
        area: &'a Neighborhood,
        c: &'a HoldingControls,
        seed: u64,
    ) -> Result<Self, String> {
        let k = i.urban.kernel;
        let area_m2 = k.area(&area.geometry)?;
        let profile = ParcelProfile::resolve(area, c);
        let focal = if area.district.is_none() {
            i.urban
                .settlements
                .centers
                .iter()
                .find(|s| s.id == area.settlement)
                .map(|s| s.center)
                .unwrap_or_else(|| {
                    k.interior_position(&area.geometry)
                        .map(xy)
                        .unwrap_or([0., 0.])
                })
        } else {
            xy(k.interior_position(&area.geometry)?)
        };
        let pop = area.census.unwrap_or(180).max(20) as f64;
        let falloff_r = if area.district.is_some() {
            f64::INFINITY
        } else {
            (38. + 16. * pop.sqrt().clamp(5., 55.)).clamp(72., 340.)
        };
        let id_bytes = area.id.to_bytes();
        Ok(Self {
            area,
            controls: c,
            area_m2,
            profile,
            focal,
            falloff_r,
            int_noise: Noise::new(
                Chance::for_seed(seed, "parcel intensity").about(&id_bytes),
                90.,
                3,
            ),
            width_noise: Noise::new(
                Chance::for_seed(seed, "parcel width").about(&id_bytes),
                44.,
                2,
            ),
            gap_noise: Noise::new(
                Chance::for_seed(seed, "homestead gap cluster").about(&id_bytes),
                42.,
                2,
            ),
            standing_noise: Noise::new(
                Chance::for_seed(seed, "parcel standing").about(&id_bytes),
                110.,
                3,
            ),
            draw: Chance::for_seed(seed, "parcel allocation").about(&id_bytes),
        })
    }

    pub(super) fn intensity_at(&self, p: Point) -> f64 {
        let micro = self.int_noise.signed(p) * 0.14;
        if self.area.district.is_some() {
            return (self.profile.intensity + micro).clamp(0.14, 1.0);
        }
        let r = distance(p, self.focal);
        let radial = (-((r / self.falloff_r.max(45.)).powf(1.6))).exp();
        (self.profile.intensity * (0.20 + 0.88 * radial) + micro * 0.75).clamp(0.06, 0.92)
    }

    pub(super) fn gap_share_at(&self, p: Point) -> f64 {
        let loc_int = self.intensity_at(p);
        let raw = ((0.60 - loc_int) / 0.46).clamp(0.0, 1.0) * self.profile.max_gap_share;
        // Open standalone villages (> 4.5 ha) keep generous green yards between detached cottages
        // even near the core, while compact enclosed boxes remain free to fill densely.
        if self.area.district.is_none() && self.area_m2 > 45_000. {
            raw.max(0.46 * self.profile.max_gap_share)
        } else {
            raw
        }
    }

    pub(super) fn standing_at(
        &self,
        p: Point,
        square_facing: bool,
        street_kind: StreetKind,
    ) -> f64 {
        let seg = self.area.posture.standing_segregation;
        let n = self.standing_noise.signed(p) * (0.14 + 0.24 * seg);
        let site_boost = if square_facing {
            0.14
        } else if street_kind == StreetKind::Principal {
            0.08
        } else if street_kind == StreetKind::Alley {
            -0.12
        } else {
            0.0
        };
        (self.profile.base_standing + n + site_boost).clamp(0.04, 0.98)
    }
}

/// Partition one urban or standalone settlement face continuously according to local intensity:
/// - Dense city blocks (`gap < 0.08`): full-face Voronoi subdivision with corner/sliver merging
///   and interior shared courts on deep blocks (zero hollow block centers).
/// - Villages, hamlets, estates, and fringes (`gap >= 0.08`): spaced detached homesteads leaving
///   real green open land between cottages and clusters.
pub(super) fn partition_inhabited_face(
    i: &StreetInputs<'_>,
    ctx: &AreaParcelContext<'_>,
    streets: &StreetContext<'_>,
    face: &Geometry,
    face_idx: usize,
    out: &mut Vec<Holding>,
) -> Result<(), String> {
    let k = i.urban.kernel;
    let face_area = k.area(face)?;
    if face_area < MIN_FACE_AREA_M2 {
        return Ok(());
    }
    let face_mask = k.prepare_area(face)?;
    let runs = extract_frontage_runs(k, face, face_mask.as_ref(), streets)?;
    if runs.is_empty() {
        return Ok(());
    }
    let face_center = xy(k.interior_position(face)?);
    let mean_gap = ctx.gap_share_at(face_center);
    if mean_gap < 0.08 {
        partition_dense_face(
            i,
            ctx,
            streets,
            face,
            face_mask.as_ref(),
            face_area,
            &runs,
            face_idx,
            out,
        )
    } else {
        partition_spaced_face(i, ctx, streets, face, &runs, face_idx, out)
    }
}

/// Extract contiguous street-frontage sample runs along `face`'s rings (exterior and any interior holes).
fn extract_frontage_runs(
    k: &dyn SpatialKernel,
    face: &Geometry,
    face_mask: &dyn AreaMask,
    streets: &StreetContext<'_>,
) -> Result<Vec<Vec<FrontageSample>>, String> {
    let rings = match face {
        Geometry::Polygon { coordinates } if !coordinates.is_empty() => coordinates,
        _ => return Ok(vec![]),
    };
    let mut runs: Vec<Vec<FrontageSample>> = Vec::new();
    for coords in rings {
        let ring: Vec<Point> = coords.iter().copied().map(xy).collect();
        if ring.len() < 3 {
            continue;
        }
        let mut current: Vec<FrontageSample> = Vec::new();
        let mut arc = 0.0_f64;

        for seg in ring.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let seg_len = distance(a, b);
            if seg_len < 0.4 {
                continue;
            }
            let dir = [(b[0] - a[0]) / seg_len, (b[1] - a[1]) / seg_len];
            let steps = (seg_len / 3.5).ceil().max(1.) as usize;
            let sub_len = seg_len / steps as f64;
            for s in 0..steps {
                let t = (s as f64 + 0.5) / steps as f64;
                let mid = between(a, b, t);
                let matched = streets.nearest_link(mid)?.and_then(|(link_idx, dist)| {
                    let link = &streets.network.links[link_idx];
                    (dist <= link.width_m * 0.5 + FRONTAGE_TOUCH_TOL_M).then_some(link_idx)
                });
                if let Some(link_idx) = matched {
                    let n_left = [-dir[1], dir[0]];
                    let probe_l = [mid[0] + n_left[0] * 0.65, mid[1] + n_left[1] * 0.65];
                    let inward = if face_mask.covers(&pt(probe_l)).unwrap_or(false) {
                        n_left
                    } else {
                        [dir[1], -dir[0]]
                    };
                    current.push(FrontageSample {
                        point: mid,
                        tangent: dir,
                        inward,
                        link_idx,
                        arc_m: arc + sub_len * 0.5,
                    });
                } else if !current.is_empty() {
                    runs.push(std::mem::take(&mut current));
                }
                arc += sub_len;
            }
        }
        if !current.is_empty() {
            runs.push(current);
        }
    }
    let _ = k;
    Ok(runs)
}

/// Build a flat-backed polygonal frontage strip along `runs` so open rim faces never bulge into
/// semicircular round-cap "cauliflower" lobes around dead-end streets or outer neighborhood edges.
fn build_flat_frontage_band(
    k: &dyn SpatialKernel,
    runs: &[Vec<FrontageSample>],
    band_depth: f64,
) -> Result<Option<Geometry>, String> {
    let mut strips: Vec<Geometry> = Vec::new();
    for run in runs {
        if run.is_empty() {
            continue;
        }
        if run.len() == 1 {
            let s = run[0];
            strips.push(rectangle(
                s.point,
                s.tangent,
                s.inward,
                [-2.2, 2.2],
                [-0.5, band_depth],
            ));
            continue;
        }
        for pair in run.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let seg = distance(a.point, b.point);
            let normal_dot = a.inward[0] * b.inward[0] + a.inward[1] * b.inward[1];
            // Skip tiny high-curvature road end-cap micro-chords so dead-end tips stay flat
            // instead of fanning into radial spoke fringes.
            if seg < 1.6 || seg > 14.0 || normal_dot < 0.78 {
                continue;
            }
            let mid = between(a.point, b.point, 0.5);
            let dir = [
                (b.point[0] - a.point[0]) / seg,
                (b.point[1] - a.point[1]) / seg,
            ];
            let inward = if (a.inward[0] * (-dir[1]) + a.inward[1] * dir[0]) >= 0.0 {
                [-dir[1], dir[0]]
            } else {
                [dir[1], -dir[0]]
            };
            strips.push(rectangle(
                mid,
                dir,
                inward,
                [-seg * 0.55, seg * 0.55],
                [-0.5, band_depth],
            ));
        }
    }
    union(k, strips)
}

#[expect(
    clippy::too_many_arguments,
    reason = "Full-face urban block subdivision needs street context, face polygon/mask/area, frontage runs, controls, and output"
)]
fn partition_dense_face(
    i: &StreetInputs<'_>,
    ctx: &AreaParcelContext<'_>,
    streets: &StreetContext<'_>,
    face: &Geometry,
    face_mask: &dyn AreaMask,
    face_area: f64,
    runs: &[Vec<FrontageSample>],
    face_idx: usize,
    out: &mut Vec<Holding>,
) -> Result<(), String> {
    let k = i.urban.kernel;
    let profile = ctx.profile;

    // On huge open outer-rim faces (bordering countryside or an unbuilt tract edge), clip to a
    // flat-backed inward frontage band so lots terminate cleanly without round end-cap bulges or
    // giant unsubdivided blobs; on real closed urban blocks (<= 22,000 m²), partition 100% of the face.
    let is_open_rim = face_area > 22_000.;
    let band_depth = (profile.depth_m * 1.15).clamp(16., 32.);
    let work_parts: Vec<Geometry> = if is_open_rim {
        if let Some(band) = build_flat_frontage_band(k, runs, band_depth)? {
            k.overlay(face, &band, Overlay::Intersection)?
                .and_then(polygon)
                .map(parts)
                .unwrap_or_default()
        } else {
            return Ok(());
        }
    } else {
        vec![face.clone()]
    };

    let all_seeds = collect_dense_seeds(ctx, face_mask, runs);
    if all_seeds.is_empty() {
        return Ok(());
    }

    let max_rim_lot_area = (profile.frontage_m * band_depth * 3.0).max(950.0);
    let mut emitted_idx = 0usize;
    for work_poly in work_parts {
        let sub_area = k.area(&work_poly)?;
        if sub_area < MIN_FACE_AREA_M2 {
            continue;
        }
        let sub_mask = k.prepare_area(&work_poly)?;
        let mut seeds: Vec<LotSeed> = if is_open_rim {
            all_seeds
                .iter()
                .copied()
                .filter(|s| sub_mask.covers(&pt(s.seed_pt)).unwrap_or(false))
                .collect()
        } else {
            all_seeds.clone()
        };
        if seeds.is_empty() {
            continue;
        }

        // If a closed dense block is unusually deep (> 2.15 * depth_m from all perimeter edges),
        // carve an intentional shared interior Court / Garden so perimeter lots stay buildable depth.
        let mut has_interior_court = false;
        let core = xy(k.interior_position(&work_poly)?);
        if !is_open_rim && face_area >= profile.min_area_m2 * 4.5 {
            let edge_d = k
                .boundary(&work_poly)?
                .map(|b| k.distance(&pt(core), &b).unwrap_or(0.))
                .unwrap_or(0.);
            if edge_d > profile.depth_m * 2.15
                && ctx
                    .draw
                    .happens([core[0] * 0.1, core[1] * 0.1], profile.court_propensity)
            {
                let nearest_link = seeds
                    .iter()
                    .min_by(|a, b| distance(a.seed_pt, core).total_cmp(&distance(b.seed_pt, core)))
                    .map_or(seeds[0].link_idx, |s| s.link_idx);
                seeds.push(LotSeed {
                    seed_pt: core,
                    tangent: [1., 0.],
                    inward: [0., 1.],
                    link_idx: nearest_link,
                    width_m: edge_d,
                    interior_court: true,
                });
                has_interior_court = true;
            }
        }

        // Build clipped Voronoi cells over `work_poly` (guaranteed pairwise disjoint & full-face!).
        let mut cells: Vec<(LotSeed, Geometry)> = if seeds.len() == 1 {
            vec![(seeds[0], work_poly.clone())]
        } else {
            let Bounds(x0, y0, x1, y1) = k.bounds(&work_poly)?;
            let pad = (x1 - x0).max(y1 - y0).max(40.) * 0.5;
            let vor_bounds = Bounds(x0 - pad, y0 - pad, x1 + pad, y1 + pad);
            let site_pos: Vec<Position> = seeds.iter().map(|s| Position::XY(s.seed_pt)).collect();
            let raw_cells = k.voronoi_cells(&site_pos, vor_bounds)?;
            let mut clipped = Vec::with_capacity(seeds.len());
            for (seed, maybe_cell) in seeds.into_iter().zip(raw_cells) {
                let Some(cell) = maybe_cell else { continue };
                let Some(inter) = k
                    .overlay(&cell, &work_poly, Overlay::Intersection)?
                    .and_then(polygon)
                else {
                    continue;
                };
                // Keep the polygon component closest to the seed (prevents disconnected islands).
                let best_part = parts(inter).into_iter().min_by(|a, b| {
                    k.distance(a, &pt(seed.seed_pt))
                        .unwrap_or(999.)
                        .total_cmp(&k.distance(b, &pt(seed.seed_pt)).unwrap_or(999.))
                });
                if let Some(poly) = best_part {
                    clipped.push((seed, poly));
                }
            }
            clipped
        };

        // Merge tiny corner slivers into an adjacent valid parcel before emitting Holdings.
        merge_slivers(k, &mut cells, profile.min_area_m2)?;

        for (seed, mut poly) in cells {
            let mut actual_area = k.area(&poly)?;
            if is_open_rim && actual_area > max_rim_lot_area {
                // Prevent a lone dead-end seed from swallowing an entire unsubdivided open-rim lobe.
                let cap = rectangle(
                    seed.seed_pt,
                    seed.tangent,
                    seed.inward,
                    [
                        -seed.width_m.max(profile.frontage_m) * 0.75,
                        seed.width_m.max(profile.frontage_m) * 0.75,
                    ],
                    [-band_depth * 0.35, band_depth],
                );
                if let Some(trimmed) = k
                    .overlay(&poly, &cap, Overlay::Intersection)?
                    .and_then(polygon)
                    .and_then(|g| {
                        parts(g).into_iter().min_by(|a, b| {
                            k.distance(a, &pt(seed.seed_pt))
                                .unwrap_or(999.)
                                .total_cmp(&k.distance(b, &pt(seed.seed_pt)).unwrap_or(999.))
                        })
                    })
                {
                    actual_area = k.area(&trimmed)?;
                    poly = trimmed;
                }
            }
            if actual_area < MIN_SLIVER_AREA_M2 {
                continue;
            }
            let link = &streets.network.links[seed.link_idx];
            let street_dist = k.distance(&poly, &streets.link_axes[seed.link_idx])?;
            if !seed.interior_court && street_dist > link.width_m * 0.5 + FRONTAGE_TOUCH_TOL_M + 0.5
            {
                continue;
            }
            emit_holding(
                i,
                ctx,
                streets,
                poly,
                actual_area,
                seed,
                has_interior_court && !seed.interior_court,
                face_idx,
                emitted_idx,
                out,
            )?;
            emitted_idx += 1;
        }
    }
    Ok(())
}

fn collect_dense_seeds(
    ctx: &AreaParcelContext<'_>,
    face_mask: &dyn AreaMask,
    runs: &[Vec<FrontageSample>],
) -> Vec<LotSeed> {
    let profile = ctx.profile;
    let mut seeds: Vec<LotSeed> = Vec::new();
    let min_seed_sep = (profile.frontage_m * 0.52).clamp(3.8, 12.0);
    for run in runs {
        if run.is_empty() {
            continue;
        }
        let start_arc = run[0].arc_m;
        let end_arc = run.last().unwrap().arc_m;
        let run_len = (end_arc - start_arc).max(3.5);
        let max_steps = ((run_len / 2.5).ceil() as usize).max(256);
        let mut cursor = start_arc;
        let mut safety = 0usize;
        while cursor < end_arc - 0.5 && safety < max_steps {
            safety += 1;
            let sample = sample_at_arc(run, cursor + 1.5);
            let jitter = 1.0 + profile.diversity * 0.58 * ctx.width_noise.signed(sample.point);
            let step_w = (profile.frontage_m * jitter).clamp(4.8, 38.0);
            let remaining = end_arc - cursor;
            let actual_w = if remaining < step_w * 1.45 {
                remaining.max(3.0)
            } else {
                step_w
            };
            let mid = sample_at_arc(run, cursor + actual_w * 0.5);
            let inset = (profile.depth_m * 0.22).clamp(1.6, 5.2);
            let mut seed_pt = [
                mid.point[0] + mid.inward[0] * inset,
                mid.point[1] + mid.inward[1] * inset,
            ];
            if !face_mask.covers(&pt(seed_pt)).unwrap_or(false) {
                seed_pt = [
                    mid.point[0] + mid.inward[0] * 0.65,
                    mid.point[1] + mid.inward[1] * 0.65,
                ];
            }
            if !seeds
                .iter()
                .any(|s| distance(s.seed_pt, seed_pt) < min_seed_sep)
                && face_mask.covers(&pt(seed_pt)).unwrap_or(false)
            {
                seeds.push(LotSeed {
                    seed_pt,
                    tangent: mid.tangent,
                    inward: mid.inward,
                    link_idx: mid.link_idx,
                    width_m: actual_w,
                    interior_court: false,
                });
            }
            cursor += actual_w;
        }
        if run_len < profile.frontage_m * 1.2 && seeds.is_empty() {
            let mid = run[run.len() / 2];
            let seed_pt = [
                mid.point[0] + mid.inward[0] * 0.8,
                mid.point[1] + mid.inward[1] * 0.8,
            ];
            if face_mask.covers(&pt(seed_pt)).unwrap_or(false) {
                seeds.push(LotSeed {
                    seed_pt,
                    tangent: mid.tangent,
                    inward: mid.inward,
                    link_idx: mid.link_idx,
                    width_m: run_len.max(4.0),
                    interior_court: false,
                });
            }
        }
    }
    seeds
}

/// Partition a low-to-medium intensity face (villages, hamlets, estates, outer fringes) into
/// spaced detached homesteads separated by open green yards, meadows, and orchards—never
/// stamping continuous wall-to-wall beige strip-lots along rural lanes.
#[expect(
    clippy::too_many_arguments,
    reason = "Spaced homestead partition reads area context, street index, face geometry, frontage runs, controls, and output"
)]
fn partition_spaced_face(
    i: &StreetInputs<'_>,
    ctx: &AreaParcelContext<'_>,
    streets: &StreetContext<'_>,
    face: &Geometry,
    runs: &[Vec<FrontageSample>],
    face_idx: usize,
    out: &mut Vec<Holding>,
) -> Result<(), String> {
    let k = i.urban.kernel;
    let profile = ctx.profile;
    let mut placed: Vec<Geometry> = Vec::new();
    let mut placed_bounds = BoundsIndex::default();
    let mut lot_idx = 0usize;

    for run in runs {
        if run.is_empty() {
            continue;
        }
        let start_arc = run[0].arc_m;
        let end_arc = run.last().unwrap().arc_m;
        let max_steps = (((end_arc - start_arc).max(3.5) / 2.5).ceil() as usize).max(256);
        let mut cursor = start_arc;
        let mut safety = 0usize;
        while cursor < end_arc - 2.5 && safety < max_steps {
            safety += 1;
            let sample = sample_at_arc(run, cursor + 2.0);
            let loc_int = ctx.intensity_at(sample.point);
            let loc_gap = ctx.gap_share_at(sample.point);
            let width_j = 1.0 + profile.diversity * 0.52 * ctx.width_noise.signed(sample.point);
            let lot_w = (profile.frontage_m * width_j).clamp(8.0, 34.0);
            let depth_cap = if ctx.area.social == Some(SocialCharacter::Estates) {
                36.0
            } else {
                23.0
            };
            let depth_scale = 0.62 + 0.38 * loc_int;
            let lot_d =
                (profile.depth_m * depth_scale * (0.84 + 0.30 * ctx.draw.unit(sample.point)))
                    .clamp(10.0, depth_cap);

            // Coherent spatial cluster gate: creates loose 1-3 cottage clusters separated by real
            // open green yards/paddocks instead of touching wall-to-wall rectangles.
            let cluster_wave =
                0.5 + 0.5 * (ctx.gap_noise.signed(sample.point) * 2.2).clamp(-1., 1.);
            let roll = 0.55
                * ctx
                    .draw
                    .unit([sample.point[0] * 0.17, sample.point[1] * 0.17])
                + 0.45 * cluster_wave;
            if roll < loc_gap {
                let skip = lot_w * (0.75 + 1.05 * loc_gap);
                cursor += skip;
                continue;
            }

            let mid = sample_at_arc(run, (cursor + lot_w * 0.5).min(end_arc));
            let proposal = rectangle(
                mid.point,
                mid.tangent,
                mid.inward,
                [-lot_w * 0.5, lot_w * 0.5],
                [0., lot_d],
            );
            let Some(mut poly) = k
                .overlay(&proposal, face, Overlay::Intersection)?
                .and_then(polygon)
            else {
                cursor += lot_w;
                continue;
            };
            // Keep spaced homesteads strictly non-overlapping with a real green buffer between neighbors.
            let green_pad = (lot_w * 0.24 * loc_gap).clamp(1.8, 7.5);
            let Bounds(bx0, by0, bx1, by1) = k.bounds(&poly)?;
            for prev_i in placed_bounds.query(Bounds(
                bx0 - green_pad,
                by0 - green_pad,
                bx1 + green_pad,
                by1 + green_pad,
            )) {
                let blocker = k
                    .buffer(&placed[prev_i], green_pad)?
                    .unwrap_or_else(|| placed[prev_i].clone());
                let Some(rest) = cut(k, poly, &blocker)? else {
                    poly = Geometry::GeometryCollection { geometries: vec![] };
                    break;
                };
                poly = rest;
            }
            let best_part = parts(poly)
                .into_iter()
                .filter_map(|g| {
                    let a = k.area(&g).ok()?;
                    let link = &streets.network.links[mid.link_idx];
                    let d = k.distance(&g, &streets.link_axes[mid.link_idx]).ok()?;
                    (a >= profile.min_area_m2 * 0.85
                        && d <= link.width_m * 0.5 + FRONTAGE_TOUCH_TOL_M + 0.4)
                        .then_some((a, g))
                })
                .max_by(|a, b| a.0.total_cmp(&b.0));

            if let Some((actual_area, g)) = best_part {
                placed_bounds.push(k.bounds(&g)?);
                placed.push(g.clone());
                let seed = LotSeed {
                    seed_pt: xy(k.interior_position(&g)?),
                    tangent: mid.tangent,
                    inward: mid.inward,
                    link_idx: mid.link_idx,
                    width_m: lot_w,
                    interior_court: false,
                };
                emit_holding(
                    i,
                    ctx,
                    streets,
                    g,
                    actual_area,
                    seed,
                    false,
                    face_idx,
                    lot_idx,
                    out,
                )?;
                lot_idx += 1;
                // Advance past the homestead plus an explicit open green side-yard margin.
                let side_yard = lot_w * (0.36 + 1.05 * loc_gap);
                cursor += lot_w + side_yard;
            } else {
                cursor += lot_w * 0.75;
            }
        }
    }
    Ok(())
}

/// Partition one working-land face (`area.farm.is_some()`) into contour- and access-oriented
/// arable field strips or larger organic pasture/orchard/woodland enclosures.
pub(super) fn partition_working_land_face(
    i: &StreetInputs<'_>,
    ctx: &AreaParcelContext<'_>,
    streets: &StreetContext<'_>,
    face: &Geometry,
    face_idx: usize,
    out: &mut Vec<Holding>,
) -> Result<(), String> {
    let k = i.urban.kernel;
    let face_area = k.area(face)?;
    if face_area < 80. || streets.network.links.is_empty() {
        return Ok(());
    }
    let farm_kind = ctx.area.farm.unwrap_or(LandUse::Arable);
    let center = xy(k.interior_position(face)?);
    let gx = ((i.urban.height)([center[0] + 18., center[1]])?
        - (i.urban.height)([center[0] - 18., center[1]])?)
        / 36.;
    let gy = ((i.urban.height)([center[0], center[1] + 18.])?
        - (i.urban.height)([center[0], center[1] - 18.])?)
        / 36.;
    let slope = gx.hypot(gy);
    let nearest_link = streets.nearest_link(center)?.map_or(0, |(idx, _)| idx);
    let link = &streets.network.links[nearest_link];
    let road_ang = (link.to[1] - link.from[1]).atan2(link.to[0] - link.from[0]);
    let theta = if slope > 0.035 {
        gy.atan2(gx) + FRAC_PI_2
    } else {
        road_ang
    };

    let is_strip = matches!(
        farm_kind,
        LandUse::Arable
            | LandUse::Irrigated
            | LandUse::Terraced
            | LandUse::FloodRecession
            | LandUse::WetFields
            | LandUse::FungalBeds
    );
    let (step_u, step_v, jitter) = if is_strip {
        (85.0_f64, 38.0_f64, 0.24)
    } else {
        (95.0_f64, 85.0_f64, 0.48)
    };

    let Bounds(x0, y0, x1, y1) = k.bounds(face)?;
    let origin = [0.5 * (x0 + x1), 0.5 * (y0 + y1)];
    let half_diag = 0.5 * (x1 - x0).hypot(y1 - y0);
    let (u, v) = ([theta.cos(), theta.sin()], [-theta.sin(), theta.cos()]);
    let face_mask = k.prepare_area(face)?;
    let nu = (half_diag / step_u).ceil().clamp(1., 14.) as isize;
    let nv = (half_diag / step_v).ceil().clamp(1., 14.) as isize;
    let mut sites: Vec<Point> = Vec::new();
    for row in -nv..=nv {
        for col in -nu..=nu {
            let key = [col as f64, row as f64];
            let du = (col as f64 + jitter * ctx.draw.signed(key)) * step_u;
            let dv = (row as f64 + jitter * ctx.draw.nth(1).signed(key)) * step_v;
            let p = [
                origin[0] + du * u[0] + dv * v[0],
                origin[1] + du * u[1] + dv * v[1],
            ];
            if face_mask.covers(&pt(p))? {
                sites.push(p);
            }
        }
    }
    if sites.is_empty() {
        sites.push(center);
    }

    let parcels: Vec<Geometry> = if sites.len() == 1 {
        vec![face.clone()]
    } else {
        let pad = (x1 - x0).max(y1 - y0).max(60.) * 0.5;
        let vor_bounds = Bounds(x0 - pad, y0 - pad, x1 + pad, y1 + pad);
        let pos: Vec<Position> = sites.iter().copied().map(Position::XY).collect();
        let cells = k.voronoi_cells(&pos, vor_bounds)?;
        let mut out_polys = Vec::new();
        for (site, maybe_cell) in sites.into_iter().zip(cells) {
            let Some(cell) = maybe_cell else { continue };
            let Some(inter) = k
                .overlay(&cell, face, Overlay::Intersection)?
                .and_then(polygon)
            else {
                continue;
            };
            if let Some(best) = parts(inter).into_iter().min_by(|a, b| {
                k.distance(a, &pt(site))
                    .unwrap_or(999.)
                    .total_cmp(&k.distance(b, &pt(site)).unwrap_or(999.))
            }) {
                if k.area(&best)? >= 80. {
                    out_polys.push(best);
                }
            }
        }
        out_polys
    };

    for (idx, poly) in parcels.into_iter().enumerate() {
        let actual_area = k.area(&poly)?;
        let interior = xy(k.interior_position(&poly)?);
        let link_idx = streets
            .nearest_link(interior)?
            .map_or(nearest_link, |(li, _)| li);
        let l = &streets.network.links[link_idx];
        let [_, entry_pos] = k.nearest_points(&streets.link_axes[link_idx], &poly)?;
        let _ = entry_pos;
        let bearing = [theta.cos(), theta.sin()];
        let inward = [-theta.sin(), theta.cos()];
        let seed = LotSeed {
            seed_pt: interior,
            tangent: bearing,
            inward,
            link_idx,
            width_m: actual_area.sqrt(),
            interior_court: false,
        };
        let _ = l;
        emit_holding(
            i,
            ctx,
            streets,
            poly,
            actual_area,
            seed,
            false,
            face_idx,
            idx,
            out,
        )?;
    }
    Ok(())
}

/// Merge tiny corner slivers into their touching neighbor with the smallest area so dense
/// city blocks stay 100% covered without generating unusable sub-24 m² shards.
fn merge_slivers(
    k: &dyn SpatialKernel,
    cells: &mut Vec<(LotSeed, Geometry)>,
    min_area_m2: f64,
) -> Result<(), String> {
    let mut i = 0;
    while i < cells.len() {
        let area = k.area(&cells[i].1)?;
        if area >= min_area_m2 || cells.len() <= 1 {
            i += 1;
            continue;
        }
        let mut best_peer: Option<(f64, usize)> = None;
        for (j, (_, peer_poly)) in cells.iter().enumerate() {
            if j == i {
                continue;
            }
            if k.distance(&cells[i].1, peer_poly)? <= 0.35 {
                let pa = k.area(peer_poly)?;
                if best_peer.is_none_or(|(ba, _)| pa < ba) {
                    best_peer = Some((pa, j));
                }
            }
        }
        if let Some((_, j)) = best_peer {
            let sliver = cells[i].1.clone();
            if let Some(merged) = k
                .overlay(&cells[j].1, &sliver, Overlay::Union)?
                .and_then(polygon)
            {
                cells[j].1 = merged;
                cells.remove(i);
                continue;
            }
        }
        i += 1;
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "Emitting a measured Holding computes exact clipped frontage/depth, corner/square flags, standing, and weighted use"
)]
fn emit_holding(
    i: &StreetInputs<'_>,
    ctx: &AreaParcelContext<'_>,
    streets: &StreetContext<'_>,
    poly: Geometry,
    actual_area: f64,
    seed: LotSeed,
    court_access: bool,
    face_idx: usize,
    lot_idx: usize,
    out: &mut Vec<Holding>,
) -> Result<(), String> {
    let k = i.urban.kernel;
    let route = &streets.network.links[seed.link_idx];
    let axis = &streets.link_axes[seed.link_idx];
    let [_, entry_pos] = k.nearest_points(axis, &poly)?;
    let entry = xy(entry_pos);
    let p = xy(k.interior_position(&poly)?);
    let grade =
        ((i.urban.height)(entry)? - (i.urban.height)(p)?).abs() / distance(entry, p).max(1.);
    let ground = (i.ground)(p)?;

    // Measure actual clipped frontage along the serving street right-of-way boundary.
    let measured_front = measure_frontage_m(k, &poly, axis, route.width_m, seed.width_m)?;
    let measured_depth = (actual_area / measured_front.max(3.0)).clamp(4.0, 140.0);

    let corner = if ctx.area.farm.is_none() && !seed.interior_court {
        streets.is_corner(k, &poly, seed.link_idx)?
    } else {
        false
    };
    let square_facing = if ctx.area.farm.is_none() {
        streets.is_square_facing(k, &poly)?
    } else {
        false
    };
    let local_intensity = ctx.intensity_at(p);
    let standing = ctx.standing_at(p, square_facing, route.kind);
    let use_kind = allocate_holding_use(
        ctx.area,
        &ctx.profile,
        ParcelSiteContext {
            street_kind: route.kind,
            corner,
            square_facing,
            interior_court: seed.interior_court,
            local_intensity,
            grade,
            ground,
        },
        ctx.controls,
        ctx.draw,
        p,
    );
    let id = child(
        ctx.area.id,
        &format!("holding/{face_idx}/{lot_idx}/{}", route.id),
    );
    out.push(Holding {
        id,
        area: ctx.area.id,
        district: ctx.area.district,
        settlement: ctx.area.settlement,
        geometry: poly,
        use_kind,
        street: route.id,
        published_way: route.source.unwrap_or(route.id),
        entry,
        bearing: seed.tangent,
        inward: seed.inward,
        depth_m: measured_depth,
        frontage_m: measured_front,
        corner,
        square_facing,
        standing,
        court_access,
    });
    Ok(())
}

fn measure_frontage_m(
    k: &dyn SpatialKernel,
    poly: &Geometry,
    street_axis: &Geometry,
    street_width_m: f64,
    fallback_w: f64,
) -> Result<f64, String> {
    let Some(ring) = k.boundary(poly)? else {
        return Ok(fallback_w.max(3.0));
    };
    let Some(road_pad) = k.buffer(street_axis, street_width_m * 0.5 + 0.65)? else {
        return Ok(fallback_w.max(3.0));
    };
    if let Some(shared) = k.overlay(&ring, &road_pad, Overlay::Intersection)? {
        let len = k.length(&shared)?;
        if len >= 2.0 {
            return Ok(len);
        }
    }
    Ok(fallback_w.max(3.0))
}

fn sample_at_arc(run: &[FrontageSample], arc_m: f64) -> FrontageSample {
    let idx = run.partition_point(|s| s.arc_m < arc_m).min(run.len() - 1);
    run[idx]
}
