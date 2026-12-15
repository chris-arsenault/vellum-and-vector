//! Telescoping dyadic river-corridor refinement and localized `FinePatch` valley reshaping.
//!
//! Pass 1 (`Drainage::over` + `emit_channels`) solves continental catchment areas, lake
//! water balances, and the connected reach tree at `1×` watershed spacing. When
//! `Domain::adaptive > 1`, this module runs `k = 1..=log₂ M` telescoping curvilinear
//! valley-ribbon passes on the post-ice fine terrain (`Evaluator` + glacial shaping) so
//! river channels thread through sub-cell water gaps, saddles, and valley thalwegs while
//! conserving coarse discharge and outlet/confluence topology, then overlays sparse
//! `FinePatch` valley incision and alluvial deposition onto `Reshaping`.
use super::reshaping::{FinePatch, StationGrid};
use super::{
    crosses_any, geom_has_self_intersection, has_self_intersection, paths_cross_internally,
    trim_river_at_lakes, truncate_at_first_crossing, untangle_geometry, untangle_loops,
};
use crate::chance::sampled_band;
use crate::detail::{DetailTrigger, MAX_ADAPTIVE_OCTAVES};
use crate::hydrology::{
    trace, xy, Deposit, Detail, Domain, Earthworks, IceGeography, Reach, Reshaped, Texture,
    WaterControls, WaterNetwork,
};
use crate::spatial::{edge_distance, intersects, mix, smooth, LineIndex, Point};
use atlas_map::{Bounds, Geometry, Id, Position};
use std::collections::BTreeMap;
use std::sync::Arc;

const LATERAL_NODES: usize = 15;
const CENTER_NODE: usize = 7;

struct BedReader<'a> {
    d: &'a Domain<'a>,
    carving: Earthworks<'a>,
    iced: Option<Reshaped<'a>>,
    seed: u64,
}

impl BedReader<'_> {
    fn height(&self, p: Point, fidelity: f64) -> Result<f64, String> {
        let base = self.d.height_at(p, fidelity)?;
        let carved = self.carving.displacement(p)?;
        let ice = self
            .iced
            .as_ref()
            .map_or(Ok(0.), |r| r.displacement(p, fidelity))?;
        Ok(base + carved + ice)
    }

    fn dry(&self, p: Point) -> Result<bool, String> {
        if !self.d.holds(p) {
            return Ok(false);
        }
        Ok(self.d.coast(p)? >= 0.)
    }

    fn meander_bias(&self, p: Point, h_k: f64) -> f64 {
        sampled_band(self.seed ^ 0x57a1, p, h_k * 4.5, h_k)
    }
}

pub(super) fn refine_network(
    d: &Domain<'_>,
    ice: &IceGeography,
    c: &WaterControls,
    (seed, _inherited): (u64, usize),
    water: &mut WaterNetwork,
) -> Result<(), String> {
    if d.adaptive <= 1 {
        return Ok(());
    }
    let reader = BedReader {
        d,
        carving: Earthworks::new(d.kernel, &ice.amendments)?,
        iced: ice
            .reshaping
            .as_deref()
            .map(|r| Reshaped::new(r, d.kernel))
            .transpose()?,
        seed,
    };
    refine_all_courses(&reader, water)?;
    if d.detail != Detail::Metric {
        attach_fine_reshaping(d, c, water);
    }
    populate_triggers(d, water);
    Ok(())
}

fn refine_all_courses(reader: &BedReader<'_>, water: &mut WaterNetwork) -> Result<(), String> {
    let d = reader.d;
    if water.reaches.is_empty() {
        return Ok(());
    }
    let order = trunk_first_order(&water.reaches);
    let pinned_by_reach = collect_reach_pinned_landmarks(water)?;
    // Pre-populate `settled` with ALL reaches (inherited + newly drawn) and update each
    // slot in-place so refining one reach can NEVER jump sideways across another reach.
    let mut settled = collect_all_reaches(d, &water.reaches)?;
    let lakes: Vec<(Bounds, Geometry)> = water
        .lakes
        .iter()
        .map(|l| Ok((d.kernel.bounds(&l.geometry)?, l.geometry.clone())))
        .collect::<Result<_, String>>()?;
    let octaves = d.adaptive.ilog2().min(5) as usize;
    let floor_m = match d.detail {
        Detail::World => 350.,
        Detail::Region => (0.12 * d.spacing).clamp(24., 120.),
        Detail::Metric => (0.28 * d.spacing).clamp(10., 22.),
    };

    for idx in order {
        if water.reaches[idx].pinned {
            continue;
        }
        let my_id = water.reaches[idx].id;
        // Exclude this reach's own upstream tributaries when checking crossings: they will
        // re-snap to this trunk's refined valley course when they run later in `order`.
        let others: Vec<(Id, Bounds, Geometry)> = settled
            .iter()
            .enumerate()
            .filter(|&(j, _)| !is_upstream_of(&water.reaches, j, my_id))
            .map(|(_, entry)| entry.clone())
            .collect();
        let parent_geom = water.reaches[idx]
            .downstream
            .and_then(|pid| find_settled_geom(pid, &settled));
        let reach = &water.reaches[idx];
        let reach_octaves =
            if reach.width_m >= 20. || reach.runoff_m3_s >= 25. || reach.slope >= 0.01 {
                octaves
            } else if reach.width_m >= 6. || reach.runoff_m3_s >= 3. || reach.slope >= 0.004 {
                octaves.min(2)
            } else {
                1
            };
        let mut chosen = None;
        let pinned_pts = pinned_by_reach.get(&my_id).map_or(&[][..], Vec::as_slice);
        for try_oct in (1..=reach_octaves).rev() {
            let refined = refine_reach_geometry(
                reader,
                reach,
                parent_geom.as_ref(),
                pinned_pts,
                (try_oct, floor_m),
            )?;
            if let Some(geom) = accept_candidate(d, my_id, refined, &others, &lakes)? {
                chosen = Some(geom);
                break;
            }
        }
        if let Some(geom) = chosen {
            let len = d.kernel.length(&geom)?.max(0.1);
            let stages = water.reaches[idx].stages_m;
            water.reaches[idx].slope = ((stages[0] - stages[1]) / len).max(0.);
            water.reaches[idx].geometry = geom;
            update_settled(d, idx, &water.reaches[idx], &mut settled)?;
        } else if crosses_any(d.kernel, my_id, &water.reaches[idx].geometry, &others)? {
            if let Some(trimmed) =
                truncate_geom_at_crossing(d, my_id, &water.reaches[idx].geometry, &others)?
            {
                let len = d.kernel.length(&trimmed)?.max(0.1);
                let stages = water.reaches[idx].stages_m;
                water.reaches[idx].slope = ((stages[0] - stages[1]) / len).max(0.);
                water.reaches[idx].geometry = trimmed;
                update_settled(d, idx, &water.reaches[idx], &mut settled)?;
            }
        }
    }
    Ok(())
}

fn is_upstream_of(reaches: &[Reach], start: usize, target: Id) -> bool {
    let mut cur = reaches[start].downstream;
    let mut hops = 0;
    while let Some(next_id) = cur {
        if next_id == target {
            return true;
        }
        hops += 1;
        if hops > reaches.len() {
            break;
        }
        cur = reaches
            .iter()
            .find(|r| r.id == next_id)
            .and_then(|r| r.downstream);
    }
    false
}

fn collect_all_reaches(
    d: &Domain<'_>,
    reaches: &[Reach],
) -> Result<Vec<(Id, Bounds, Geometry)>, String> {
    reaches
        .iter()
        .map(|r| Ok((r.id, d.kernel.bounds(&r.geometry)?, r.geometry.clone())))
        .collect()
}

fn update_settled(
    d: &Domain<'_>,
    idx: usize,
    reach: &Reach,
    settled: &mut [(Id, Bounds, Geometry)],
) -> Result<(), String> {
    settled[idx] = (
        reach.id,
        d.kernel.bounds(&reach.geometry)?,
        reach.geometry.clone(),
    );
    Ok(())
}

fn find_settled_geom(id: Id, settled: &[(Id, Bounds, Geometry)]) -> Option<Geometry> {
    settled
        .iter()
        .find(|(sid, _, _)| *sid == id)
        .map(|(_, _, g)| g.clone())
}

fn trunk_first_order(reaches: &[Reach]) -> Vec<usize> {
    let id_to_idx: BTreeMap<Id, usize> =
        reaches.iter().enumerate().map(|(i, r)| (r.id, i)).collect();
    let depth = |start: usize| -> usize {
        let mut cur = reaches[start].downstream;
        let mut hops = 0;
        while let Some(next_id) = cur {
            let Some(&next_idx) = id_to_idx.get(&next_id) else {
                break;
            };
            hops += 1;
            if hops > reaches.len() {
                break;
            }
            cur = reaches[next_idx].downstream;
        }
        hops
    };
    let mut indices: Vec<usize> = (0..reaches.len()).collect();
    indices.sort_by(|&a, &b| {
        depth(a)
            .cmp(&depth(b))
            .then_with(|| reaches[b].runoff_m3_s.total_cmp(&reaches[a].runoff_m3_s))
    });
    indices
}

fn truncate_geom_at_crossing(
    d: &Domain<'_>,
    id: Id,
    geom: &Geometry,
    settled: &[(Id, Bounds, Geometry)],
) -> Result<Option<Geometry>, String> {
    let mut parts: Vec<Vec<Position>> = Vec::new();
    for raw in crate::spatial::trace_paths(geom) {
        let pts: Vec<Point> = raw.into_iter().map(xy).collect();
        let trimmed = truncate_at_first_crossing(&pts, id, settled);
        if trimmed.len() >= 2 {
            parts.push(trimmed.into_iter().map(Position::XY).collect());
        }
    }
    let out = match parts.len() {
        0 => return Ok(None),
        1 => Geometry::LineString {
            coordinates: parts.into_iter().next().unwrap(),
        },
        _ => Geometry::MultiLineString { coordinates: parts },
    };
    if geom_has_self_intersection(&out) || crosses_any(d.kernel, id, &out, settled)? {
        return Ok(None);
    }
    Ok(Some(out))
}

fn accept_candidate(
    d: &Domain<'_>,
    id: Id,
    candidate: Geometry,
    settled: &[(Id, Bounds, Geometry)],
    lakes: &[(Bounds, Geometry)],
) -> Result<Option<Geometry>, String> {
    let Some(clipped) = d.clip(&candidate)? else {
        return Ok(None);
    };
    let Some(trimmed) = trim_river_at_lakes(d.kernel, clipped, lakes)? else {
        return Ok(None);
    };
    let Some(trimmed) = untangle_geometry(&trimmed) else {
        return Ok(None);
    };
    if geom_has_self_intersection(&trimmed) {
        return Ok(None);
    }
    if crosses_any(d.kernel, id, &trimmed, settled)? {
        return truncate_geom_at_crossing(d, id, &trimmed, settled);
    }
    Ok(Some(trimmed))
}

fn collect_reach_pinned_landmarks(
    water: &WaterNetwork,
) -> Result<BTreeMap<Id, Vec<Point>>, String> {
    let mut out: BTreeMap<Id, Vec<Point>> = BTreeMap::new();
    for subj in water.cascades.all()? {
        if subj.is_distribution() || (!subj.articulated && !subj.authority.locks_position()) {
            continue;
        }
        if let crate::resolution::CarrierAnchor::OnCourse { course_id, .. } = subj.anchor {
            out.entry(course_id).or_default().push(subj.locus_point());
        }
    }
    for subj in water.mouths.all()? {
        if subj.is_distribution() || (!subj.articulated && !subj.authority.locks_position()) {
            continue;
        }
        if let crate::resolution::CarrierAnchor::OnCourse { course_id, .. } = subj.anchor {
            out.entry(course_id).or_default().push(subj.locus_point());
        }
    }
    Ok(out)
}

fn split_path_at_waypoints(
    pts: &[Point],
    stages_m: [f64; 2],
    waypoints: &[Point],
    max_snap_m: f64,
    min_gap_m: f64,
) -> Vec<(Vec<Point>, [f64; 2])> {
    if waypoints.is_empty() || pts.len() < 2 {
        return vec![(pts.to_vec(), stages_m)];
    }
    let mut cum = Vec::with_capacity(pts.len());
    cum.push(0.0_f64);
    for w in pts.windows(2) {
        cum.push(cum.last().copied().unwrap_or(0.) + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    let total = cum.last().copied().unwrap_or(0.);
    if total <= min_gap_m * 2.0 {
        return vec![(pts.to_vec(), stages_m)];
    }
    let mut pins: Vec<(f64, Point)> = Vec::new();
    for &wp in waypoints {
        let mut best: Option<(f64, f64)> = None;
        for (i, w) in pts.windows(2).enumerate() {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0. {
                (((wp[0] - w[0][0]) * dx + (wp[1] - w[0][1]) * dy) / len2).clamp(0., 1.)
            } else {
                0.
            };
            let q = [w[0][0] + t * dx, w[0][1] + t * dy];
            let dist = (wp[0] - q[0]).hypot(wp[1] - q[1]);
            let s = cum[i] + t * len2.sqrt();
            if best.is_none_or(|(bd, _)| dist < bd) {
                best = Some((dist, s));
            }
        }
        if let Some((dist, s)) = best {
            if dist <= max_snap_m && s > min_gap_m && s < total - min_gap_m {
                pins.push((s, wp));
            }
        }
    }
    if pins.is_empty() {
        return vec![(pts.to_vec(), stages_m)];
    }
    // hpc-exempt: tiny list of articulated waterfalls/mouths (0..8) along a single river reach.
    pins.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut ordered: Vec<(f64, Point)> = Vec::with_capacity(pins.len());
    for (s, wp) in pins {
        if ordered.last().is_none_or(|&(ps, _)| s - ps >= min_gap_m) {
            ordered.push((s, wp));
        }
    }
    if ordered.is_empty() {
        return vec![(pts.to_vec(), stages_m)];
    }

    let mut spans = Vec::with_capacity(ordered.len() + 1);
    let mut cur_s = 0.0;
    let mut cur_start = pts[0];
    for (pin_s, pin_pt) in ordered {
        let mut sub = vec![cur_start];
        for (i, &p) in pts.iter().enumerate() {
            if cum[i] > cur_s + 1e-3 && cum[i] < pin_s - 1e-3 {
                sub.push(p);
            }
        }
        sub.push(pin_pt);
        let st = [
            mix(stages_m[0], stages_m[1], (cur_s / total).clamp(0., 1.)),
            mix(stages_m[0], stages_m[1], (pin_s / total).clamp(0., 1.)),
        ];
        spans.push((sub, st));
        cur_s = pin_s;
        cur_start = pin_pt;
    }
    let mut tail = vec![cur_start];
    for (i, &p) in pts.iter().enumerate() {
        if cum[i] > cur_s + 1e-3 && i + 1 < pts.len() {
            tail.push(p);
        }
    }
    tail.push(*pts.last().expect("non-empty"));
    let tail_st = [
        mix(stages_m[0], stages_m[1], (cur_s / total).clamp(0., 1.)),
        stages_m[1],
    ];
    spans.push((tail, tail_st));
    spans
}

fn refine_reach_geometry(
    reader: &BedReader<'_>,
    reach: &Reach,
    parent_geom: Option<&Geometry>,
    pinned_waypoints: &[Point],
    (octaves, floor_m): (usize, f64),
) -> Result<Geometry, String> {
    let paths = crate::spatial::trace_paths(&reach.geometry);
    if paths.is_empty() {
        return Ok(reach.geometry.clone());
    }
    let last_idx = paths.len() - 1;
    let max_snap_m = (reader.d.spacing * 1.35).max(floor_m * 4.0);
    let mut refined_pts: Vec<Vec<Point>> = Vec::with_capacity(paths.len());
    for (p_idx, raw) in paths.into_iter().enumerate() {
        let mut pts: Vec<Point> = raw.into_iter().map(xy).collect();
        if pts.len() < 2 {
            continue;
        }
        if p_idx == last_idx {
            if let Some(pg) = parent_geom {
                snap_end_to_parent(reader.d, &mut pts, pg);
            }
        }
        let spans =
            split_path_at_waypoints(&pts, reach.stages_m, pinned_waypoints, max_snap_m, floor_m);
        let mut kept = pts.clone();
        for try_oct in (1..=octaves).rev() {
            let mut candidate: Vec<Point> = Vec::new();
            for (sub_pts, sub_stages) in &spans {
                let seg =
                    refine_single_path(reader, *sub_stages, sub_pts.clone(), try_oct, floor_m)?;
                if candidate.is_empty() {
                    candidate.extend(seg);
                } else {
                    candidate.extend(seg.into_iter().skip(1));
                }
            }
            if !has_self_intersection(&candidate)
                && !refined_pts
                    .iter()
                    .any(|prev| paths_cross_internally(prev, &candidate))
            {
                kept = candidate;
                break;
            }
        }
        refined_pts.push(kept);
    }
    let mut refined_paths: Vec<Vec<Position>> = refined_pts
        .into_iter()
        .map(|pts| pts.into_iter().map(Position::XY).collect())
        .collect();
    Ok(match refined_paths.len() {
        0 => reach.geometry.clone(),
        1 => Geometry::LineString {
            coordinates: refined_paths.remove(0),
        },
        _ => Geometry::MultiLineString {
            coordinates: refined_paths,
        },
    })
}

fn snap_end_to_parent(d: &Domain<'_>, pts: &mut [Point], parent: &Geometry) {
    let Some(end) = pts.last().copied() else {
        return;
    };
    let mut best: Option<(f64, Point)> = None;
    for path in crate::spatial::trace_paths(parent) {
        for w in path.windows(2) {
            let (mut a, mut b) = (xy(w[0]), xy(w[1]));
            if let Some(width) = d.wrap {
                a[0] -= ((a[0] - end[0]) / width).round() * width;
                b[0] -= ((b[0] - end[0]) / width).round() * width;
            }
            let q = closest_on_segment(a, b, end);
            let dist = (q[0] - end[0]).hypot(q[1] - end[1]);
            if best.is_none_or(|(bd, _)| dist < bd) {
                best = Some((dist, q));
            }
        }
    }
    if let Some((dist, q)) = best.filter(|(dist, _)| *dist <= d.spacing * 1.2) {
        if dist > 1e-3 {
            *pts.last_mut().expect("non-empty") = q;
        }
    }
}

fn closest_on_segment(a: Point, b: Point, p: Point) -> Point {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0. {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
    } else {
        0.
    };
    [a[0] + t * dx, a[1] + t * dy]
}

fn refine_single_path(
    reader: &BedReader<'_>,
    stages_m: [f64; 2],
    mut pts: Vec<Point>,
    octaves: usize,
    floor_m: f64,
) -> Result<Vec<Point>, String> {
    let initial_len = path_length(&pts);
    let initial_chord_m = initial_len / (pts.len().saturating_sub(1).max(1) as f64);
    let mut prev_h = f64::INFINITY;
    for pass in 1..=octaves {
        let len = path_length(&pts);
        if len <= floor_m * 2. {
            break;
        }
        let coarse_step = reader.d.spacing.max(initial_chord_m * 0.45);
        let target_h = ((coarse_step * 0.35) / f64::from(1_u32 << pass))
            .max(floor_m)
            .max(len / 1_600.);
        if target_h >= prev_h * 0.8 {
            break;
        }
        prev_h = target_h;
        let spine = resample_uniform(&pts, target_h);
        if spine.len() < 3 {
            break;
        }
        let next =
            route_ribbon_thalweg(reader, &spine, stages_m, (pass, target_h, initial_chord_m))?;
        let next = untangle_loops(&smooth_interior(&next));
        if next.len() < 2 || has_self_intersection(&next) {
            break;
        }
        pts = next;
    }
    let _ = trace;
    Ok(pts)
}

fn path_length(pts: &[Point]) -> f64 {
    pts.windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

fn resample_uniform(pts: &[Point], step: f64) -> Vec<Point> {
    let total = path_length(pts);
    let count = (total / step).ceil().max(2.) as usize;
    let ds = total / count as f64;
    let mut out = Vec::with_capacity(count + 1);
    out.push(pts[0]);
    let mut seg = 0;
    let mut seg_start = 0.;
    let mut seg_len = (pts[1][0] - pts[0][0]).hypot(pts[1][1] - pts[0][1]);
    for k in 1..count {
        let target = k as f64 * ds;
        while seg + 1 < pts.len() - 1 && seg_start + seg_len < target {
            seg_start += seg_len;
            seg += 1;
            seg_len = (pts[seg + 1][0] - pts[seg][0]).hypot(pts[seg + 1][1] - pts[seg][1]);
        }
        let t = if seg_len > 1e-9 {
            ((target - seg_start) / seg_len).clamp(0., 1.)
        } else {
            0.
        };
        out.push([
            mix(pts[seg][0], pts[seg + 1][0], t),
            mix(pts[seg][1], pts[seg + 1][1], t),
        ]);
    }
    out.push(*pts.last().expect("non-empty"));
    out
}

fn route_ribbon_thalweg(
    reader: &BedReader<'_>,
    spine: &[Point],
    stages_m: [f64; 2],
    (pass, h_k, initial_chord_m): (usize, f64, f64),
) -> Result<Vec<Point>, String> {
    let n = spine.len();
    let lat_step = if pass == 1 {
        let base_half_w = 0.16 * reader.d.spacing * CENTER_NODE as f64;
        let chord_half_w =
            (0.30 * initial_chord_m).min(0.20 * crate::spatial::span(reader.d.bounds));
        base_half_w.max(chord_half_w) / CENTER_NODE as f64
    } else {
        0.45 * h_k
    };
    let mut grid_pts = vec![[[0., 0.]; LATERAL_NODES]; n];
    let mut node_pot = vec![[f64::INFINITY; LATERAL_NODES]; n];
    grid_pts[0][CENTER_NODE] = spine[0];
    node_pot[0][CENTER_NODE] = 0.;
    grid_pts[n - 1][CENTER_NODE] = spine[n - 1];
    node_pot[n - 1][CENTER_NODE] = 0.;

    for s in 1..n - 1 {
        let normal = spine_normal(spine, s);
        let ref_z = mix(stages_m[0], stages_m[1], s as f64 / (n - 1) as f64);
        let fade = (s.min(n - 1 - s) as f64 / 3.).min(1.);
        // Pass 1 searches the full 15-node valley ribbon; passes 2+ polish an already-seated
        // thalweg across the inner 7 nodes (~2.1x fewer terrain evaluations per station).
        let lateral_half = if pass == 1 { CENTER_NODE } else { 3 };
        sample_cross_section(
            reader,
            (spine[s], normal, lat_step * fade, ref_z, h_k, lateral_half),
            (&mut grid_pts[s], &mut node_pot[s]),
        )?;
    }
    Ok(solve_ribbon_dp(&grid_pts, &node_pot))
}

fn spine_normal(spine: &[Point], s: usize) -> Point {
    let a = spine[s - 1];
    let b = spine[s + 1];
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy).max(1e-9);
    [-dy / len, dx / len]
}

fn sample_cross_section(
    reader: &BedReader<'_>,
    (center, normal, lat_step, ref_z, h_k, lateral_half): (Point, Point, f64, f64, f64, usize),
    (pts_row, pot_row): (&mut [Point; LATERAL_NODES], &mut [f64; LATERAL_NODES]),
) -> Result<(), String> {
    let lo = CENTER_NODE.saturating_sub(lateral_half);
    let hi = (CENTER_NODE + lateral_half).min(LATERAL_NODES - 1);
    let mut raw_z = [f64::INFINITY; LATERAL_NODES];
    let mut row_min = f64::INFINITY;
    for l in lo..=hi {
        let off = (l as f64 - CENTER_NODE as f64) * lat_step;
        let q = [center[0] + normal[0] * off, center[1] + normal[1] * off];
        pts_row[l] = q;
        if l != CENTER_NODE && !reader.dry(q)? {
            continue;
        }
        let z = reader.height(q, h_k)?;
        raw_z[l] = z;
        row_min = row_min.min(z);
    }
    for l in lo..=hi {
        let z = raw_z[l];
        if !z.is_finite() {
            pot_row[l] = f64::INFINITY;
            continue;
        }
        let dz = (z - row_min).max(0.);
        let barrier = (z - ref_z).max(0.);
        pot_row[l] =
            120.0 * dz + 240.0 * barrier + 0.06 * h_k * reader.meander_bias(pts_row[l], h_k);
    }
    Ok(())
}

fn solve_ribbon_dp(
    grid_pts: &[[Point; LATERAL_NODES]],
    node_pot: &[[f64; LATERAL_NODES]],
) -> Vec<Point> {
    let n = grid_pts.len();
    let mut dp = vec![[f64::INFINITY; LATERAL_NODES]; n];
    let mut prev = vec![[CENTER_NODE; LATERAL_NODES]; n];
    dp[0][CENTER_NODE] = 0.;

    for s in 1..n {
        for l in 0..LATERAL_NODES {
            let pot = node_pot[s][l];
            if !pot.is_finite() {
                continue;
            }
            if let Some(best_c) = relax_ribbon_step(grid_pts, &dp, &mut prev, s, l, pot) {
                dp[s][l] = best_c;
            }
        }
    }
    let mut out = vec![[0., 0.]; n];
    let mut cur = if dp[n - 1][CENTER_NODE].is_finite() {
        CENTER_NODE
    } else {
        return grid_pts.iter().map(|row| row[CENTER_NODE]).collect();
    };
    for s in (0..n).rev() {
        out[s] = grid_pts[s][cur];
        cur = prev[s][cur];
    }
    out
}

fn relax_ribbon_step(
    grid_pts: &[[Point; LATERAL_NODES]],
    dp: &[[f64; LATERAL_NODES]],
    prev: &mut [[usize; LATERAL_NODES]],
    s: usize,
    l: usize,
    pot: f64,
) -> Option<f64> {
    let lo = l.saturating_sub(3);
    let hi = (l + 3).min(LATERAL_NODES - 1);
    let q = grid_pts[s][l];
    let spring = 1.0 + 0.008 * (l as f64 - CENTER_NODE as f64).powi(2);
    let mut best: Option<(f64, usize)> = None;
    for (lp, &prior) in dp[s - 1].iter().enumerate().take(hi + 1).skip(lo) {
        if !prior.is_finite() {
            continue;
        }
        let p = grid_pts[s - 1][lp];
        let step_len = (q[0] - p[0]).hypot(q[1] - p[1]);
        let cost = prior + step_len * spring + pot;
        if best.is_none_or(|(bc, _)| cost < bc) {
            best = Some((cost, lp));
        }
    }
    best.map(|(bc, lp)| {
        prev[s][l] = lp;
        bc
    })
}

fn smooth_interior(pts: &[Point]) -> Vec<Point> {
    if pts.len() < 4 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len());
    out.push(pts[0]);
    for i in 1..pts.len() - 1 {
        let [a, b, c] = [pts[i - 1], pts[i], pts[i + 1]];
        out.push([
            0.2 * a[0] + 0.6 * b[0] + 0.2 * c[0],
            0.2 * a[1] + 0.6 * b[1] + 0.2 * c[1],
        ]);
    }
    out.push(*pts.last().expect("non-empty"));
    out
}

#[derive(Clone, Copy)]
struct SegMeta {
    width_m: f64,
    runoff: f64,
    slope: f64,
}

struct RiverChunk {
    bounds: Bounds,
    segs: Vec<(Point, Point, SegMeta)>,
}

fn attach_fine_reshaping(d: &Domain<'_>, c: &WaterControls, water: &mut WaterNetwork) {
    let Some(existing) = water.reshaping.as_mut() else {
        return;
    };
    let base_m = (d.spacing / 3.).max(1.);
    let patch_step = (base_m / f64::from(d.adaptive.min(8))).max(if d.detail == Detail::World {
        1_400.
    } else {
        140.
    });
    let chunks = build_corridor_chunks(d, &water.reaches, base_m, patch_step);
    if chunks.is_empty() {
        return;
    }
    let patches: Vec<FinePatch> = chunks
        .into_iter()
        .filter_map(|chunk| rasterize_fine_patch(&chunk, c, base_m, patch_step))
        .collect();
    if !patches.is_empty() {
        Arc::make_mut(existing).patches = patches;
    }
}

fn build_corridor_chunks(
    d: &Domain<'_>,
    reaches: &[Reach],
    base_m: f64,
    patch_step: f64,
) -> Vec<RiverChunk> {
    let mut ranked: Vec<&Reach> = reaches
        .iter()
        .filter(|r| r.width_m >= 3.5 || r.slope >= 0.0025 || r.runoff_m3_s >= 15.)
        .collect();
    ranked.sort_by(|a, b| b.runoff_m3_s.total_cmp(&a.runoff_m3_s));
    ranked.truncate(48);

    let pad = (1.9 * base_m).max(3. * patch_step);
    let max_chunk_len = 6. * base_m;
    let mut raw_chunks = Vec::new();
    for r in ranked {
        let meta = SegMeta {
            width_m: r.width_m,
            runoff: r.runoff_m3_s,
            slope: r.slope,
        };
        append_reach_chunks(d.bounds, r, meta, pad, max_chunk_len, &mut raw_chunks);
    }
    merge_overlapping_chunks(raw_chunks, patch_step)
}

fn append_reach_chunks(
    map_bounds: Bounds,
    reach: &Reach,
    meta: SegMeta,
    pad: f64,
    max_len: f64,
    out: &mut Vec<RiverChunk>,
) {
    for path in crate::spatial::trace_paths(&reach.geometry) {
        let mut acc_len = 0.;
        let mut segs = Vec::new();
        let mut b = Bounds(
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        for w in path.windows(2) {
            let (p0, p1) = (xy(w[0]), xy(w[1]));
            b.0 = b.0.min(p0[0].min(p1[0]));
            b.1 = b.1.min(p0[1].min(p1[1]));
            b.2 = b.2.max(p0[0].max(p1[0]));
            b.3 = b.3.max(p0[1].max(p1[1]));
            acc_len += (p1[0] - p0[0]).hypot(p1[1] - p0[1]);
            segs.push((p0, p1, meta));
            if acc_len >= max_len {
                flush_chunk(map_bounds, pad, &mut b, &mut segs, out);
                acc_len = 0.;
            }
        }
        flush_chunk(map_bounds, pad, &mut b, &mut segs, out);
    }
}

fn flush_chunk(
    map_bounds: Bounds,
    pad: f64,
    b: &mut Bounds,
    segs: &mut Vec<(Point, Point, SegMeta)>,
    out: &mut Vec<RiverChunk>,
) {
    if segs.is_empty() {
        return;
    }
    let bounds = Bounds(
        (b.0 - pad).max(map_bounds.0),
        (b.1 - pad).max(map_bounds.1),
        (b.2 + pad).min(map_bounds.2),
        (b.3 + pad).min(map_bounds.3),
    );
    if bounds.2 > bounds.0 && bounds.3 > bounds.1 {
        out.push(RiverChunk {
            bounds,
            segs: std::mem::take(segs),
        });
    } else {
        segs.clear();
    }
    *b = Bounds(
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
}

fn merge_overlapping_chunks(mut chunks: Vec<RiverChunk>, patch_step: f64) -> Vec<RiverChunk> {
    let mut merged: Vec<RiverChunk> = Vec::new();
    for ch in chunks.drain(..) {
        let target = merged.iter_mut().find(|m| {
            if !intersects(m.bounds, ch.bounds) {
                return false;
            }
            let u = Bounds(
                m.bounds.0.min(ch.bounds.0),
                m.bounds.1.min(ch.bounds.1),
                m.bounds.2.max(ch.bounds.2),
                m.bounds.3.max(ch.bounds.3),
            );
            let cells = ((u.2 - u.0) / patch_step) * ((u.3 - u.1) / patch_step);
            cells <= 12_000.
        });
        if let Some(m) = target {
            m.bounds = Bounds(
                m.bounds.0.min(ch.bounds.0),
                m.bounds.1.min(ch.bounds.1),
                m.bounds.2.max(ch.bounds.2),
                m.bounds.3.max(ch.bounds.3),
            );
            m.segs.extend(ch.segs);
        } else {
            merged.push(ch);
        }
    }
    merged
}

fn rasterize_fine_patch(
    chunk: &RiverChunk,
    c: &WaterControls,
    base_m: f64,
    patch_step: f64,
) -> Option<FinePatch> {
    let b = chunk.bounds;
    let cols = ((b.2 - b.0) / patch_step).ceil().max(3.) as usize;
    let rows = ((b.3 - b.1) / patch_step).ceil().max(3.) as usize;
    let n = cols.checked_mul(rows).filter(|&n| n <= 32_768)?;
    let grid = StationGrid {
        bounds: b,
        cols,
        rows,
        wrap: None,
    };
    let [sx, sy] = grid.step();
    let metas: Vec<SegMeta> = chunk.segs.iter().map(|s| s.2).collect();
    let index = LineIndex::new(
        chunk
            .segs
            .iter()
            .enumerate()
            .map(|(i, &(p0, p1, _))| (Id(i as u128 + 1), p0, p1)),
    );
    let mut patch = FinePatch {
        grid,
        weight: vec![0.; n],
        moved: vec![0.; n],
        laid: vec![0.; n],
        deposit: vec![None; n],
        relief: vec![0.; n],
        texture: vec![Texture::None; n],
    };
    let mut active_any = false;
    for idx in 0..n {
        let p = [
            b.0 + ((idx % cols) as f64 + 0.5) * sx,
            b.1 + ((idx / cols) as f64 + 0.5) * sy,
        ];
        if apply_cell_shaping(&index, &metas, (c, base_m, patch_step), p, idx, &mut patch) {
            active_any = true;
        }
    }
    active_any.then_some(patch)
}

fn apply_cell_shaping(
    index: &LineIndex,
    metas: &[SegMeta],
    (c, base_m, patch_step): (&WaterControls, f64, f64),
    p: Point,
    idx: usize,
    patch: &mut FinePatch,
) -> bool {
    let Some((id, dist)) = index.nearest(p) else {
        return false;
    };
    let seg_i = (id.0 as usize).saturating_sub(1);
    let Some(&meta) = metas.get(seg_i) else {
        return false;
    };
    let valley_w = (meta.width_m * 14. + 1.6 * patch_step).min(1.75 * base_m);
    if dist >= valley_w {
        return false;
    }
    let rim = edge_distance(patch.grid.bounds, p);
    let w = smooth(1. - dist / valley_w) * smooth((rim / (1.8 * patch_step)).clamp(0., 1.));
    if w <= 1e-3 {
        return false;
    }
    let profile = 1. - 0.7 * (dist / valley_w);
    let wear = (3_000. * 0.42 * (0.5 + c.incision) * meta.runoff.max(0.).sqrt() * meta.slope)
        .min(1_200.)
        * profile;
    let fill = if meta.slope < 0.004 && c.floodplains > 0. {
        (3. + 16. * c.floodplains * (meta.runoff / 180.).sqrt().min(1.6))
            * (1. - (dist / valley_w).powi(2))
    } else {
        0.
    };
    patch.weight[idx] = w as f32;
    patch.moved[idx] = (fill - wear) as f32;
    patch.laid[idx] = fill as f32;
    patch.deposit[idx] = (fill > 0.5).then_some(Deposit::Alluvium);
    if wear > 5. {
        patch.relief[idx] = (0.5 * wear).min(300.) as f32;
        patch.texture[idx] = Texture::Dissection;
    }
    true
}

fn populate_triggers(d: &Domain<'_>, water: &mut WaterNetwork) {
    if d.adaptive <= 1 {
        return;
    }
    let base_m = (d.spacing / 3.).max(1.);
    for r in &water.reaches {
        let (octaves, width_scale, max_hw) =
            if r.width_m >= 25. || (r.width_m >= 8. && r.slope >= 0.01) {
                (MAX_ADAPTIVE_OCTAVES, 6., 0.9 * base_m)
            } else if r.width_m >= 6. || r.slope >= 0.004 {
                (2, 4., 0.55 * base_m)
            } else {
                (1, 3., 0.35 * base_m)
            };
        let half_w = (r.width_m * width_scale).clamp(0.15 * base_m, max_hw);
        water
            .detail_triggers
            .extend(DetailTrigger::from_geometry(&r.geometry, half_w, octaves));
    }
    for lake in &water.lakes {
        water.detail_triggers.extend(DetailTrigger::from_geometry(
            &lake.geometry,
            0.3 * base_m,
            2,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hydrology::Reshaping;

    #[test]
    fn split_path_at_waypoints_pins_articulated_waterfall_and_residual_reshaping_avoids_double_carving(
    ) {
        let coarse = vec![[0., 5_000.], [10_000., 5_000.], [20_000., 5_000.]];
        let waterfall_pt = [9_600., 4_720.];
        let spans = split_path_at_waypoints(&coarse, [420., 180.], &[waterfall_pt], 1_200., 50.);
        assert_eq!(spans.len(), 2);
        assert_eq!(*spans[0].0.last().unwrap(), waterfall_pt);
        assert_eq!(spans[1].0[0], waterfall_pt);
        assert!((spans[0].1[1] - spans[1].1[0]).abs() < 1e-9);

        // Residual Reshaping::compose_over prevents double-carving parent trunk valleys while
        // preserving newly incised child tributaries.
        let bounds = Bounds(0., 0., 20_000., 20_000.);
        let mut parent_r = Reshaping::empty(bounds, 20, 20, None, 11);
        let mut child_r = Reshaping::empty(bounds, 20, 20, None, 22);
        for c in 0..20 {
            // Trunk river along row 10 carved -180 m on both parent and child.
            parent_r.moved[10 * 20 + c] = -180.0;
            child_r.moved[10 * 20 + c] = -180.0;
            // Newly resolved child tributary along row 4 carves -75 m on child only.
            child_r.moved[4 * 20 + c] = -75.0;
        }
        let composed = Reshaping::compose_over(&parent_r, child_r);
        let trunk_delta = composed.moved_at([10_000., 10_500.]);
        let trib_delta = composed.moved_at([10_000., 4_500.]);
        assert!(
            trunk_delta.abs() < 1.0,
            "already-carved parent trunk valley must have ~0 residual delta (no double carving), got {trunk_delta:.2} m"
        );
        assert!(
            (trib_delta + 75.0).abs() < 5.0,
            "newly resolved child tributary must retain full -75 m incision, got {trib_delta:.2} m"
        );
    }
}
