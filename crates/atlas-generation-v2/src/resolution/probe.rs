//! Read-only physical evidence probes along 2D course polylines via [`SpatialKernel`].
//!
//! Probes measure local steep stretches and localized elevation drops directly on a river/course
//! `LineString` with no 1D chainage bookkeeping and no arbitrary intensity ceilings.
use super::{
    commitment::CourseSwath,
    roles::{sample_line_fraction, slice_line_fraction, CourseStretch},
};
use crate::spatial::Point;
use atlas_map::{spatial::SpatialKernel, Geometry, Id};
use serde::{Deserialize, Serialize};

/// Morphological shape measured along a longitudinal elevation profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BreakMorphology {
    SingleDrop,
    Cataract,
    Rapids,
}

/// Parameters for probing localized drops/rapids along a 2D course polyline.
#[derive(Clone, Debug)]
pub struct CourseProfileSpec {
    pub sample_step_m: f64,
    pub windows_m: Vec<f64>,
    pub background_window_m: f64,
    pub min_drop_m: f64,
    pub min_grade: f64,
    pub drop_contrast_ratio: f64,
    pub merge_gap_m: f64,
}

/// A measured localized elevation break along a 2D course (read-only evidence).
#[derive(Clone, Debug, PartialEq)]
pub struct CourseBreak {
    pub stretch: CourseStretch,
    pub peak_point: Point,
    pub tangent: Point,
    pub drop_m: f64,
    pub max_grade: f64,
    pub max_contrast: f64,
    pub morphology: BreakMorphology,
}

/// Aggregate steep-descent evidence carried on an unresolved coarse [`CourseSwath`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlopeSwathEvidence {
    pub total_drop_m: f64,
    pub mean_grade: f64,
    pub max_grade: f64,
    pub length_m: f64,
}

/// Parameters for probing broad steep stretches into unresolved [`CourseSwath`]s.
#[derive(Clone, Copy, Debug)]
pub struct CourseSwathProbeSpec {
    pub sample_step_m: f64,
    pub window_m: f64,
    pub min_grade: f64,
    pub min_total_drop_m: f64,
    pub merge_gap_m: f64,
}

struct StationReading {
    idx: usize,
    dist_m: f64,
    drop_m: f64,
    max_grade: f64,
    contrast: f64,
}

/// Measure a course's longitudinal elevation profile across physical window lengths, emitting 2D
/// [`CourseBreak`] stretches directly on `line`.
pub fn probe_course_profile(
    k: &dyn SpatialKernel,
    course: Id,
    line: &Geometry,
    sample_elevation: &dyn Fn(Point) -> Result<f64, String>,
    spec: &CourseProfileSpec,
) -> Result<Vec<CourseBreak>, String> {
    let total = k.length(line)?;
    if !total.is_finite() || total <= 0. {
        return Ok(vec![]);
    }
    let step = spec.sample_step_m.max(1e-3);
    let count = ((total / step).ceil() as usize).max(2) + 1;
    let mut dists = Vec::with_capacity(count);
    let mut heights = Vec::with_capacity(count);
    for i in 0..count {
        let frac = (i as f64 / (count - 1) as f64).clamp(0., 1.);
        let (pt, _) = sample_line_fraction(k, line, frac)?;
        dists.push(frac * total);
        heights.push(sample_elevation(pt)?);
    }

    let bg_half = ((spec.background_window_m * 0.5 / step).round() as usize).max(1);
    let mut qualifying: Vec<StationReading> = Vec::new();
    for i in 0..count {
        let bg_lo = i.saturating_sub(bg_half);
        let bg_hi = (i + bg_half).min(count - 1);
        let bg_span = (dists[bg_hi] - dists[bg_lo]).max(1e-3);
        let bg_grade = ((heights[bg_lo] - heights[bg_hi]) / bg_span).max(0.);

        let mut best_drop = 0.0f64;
        let mut best_grade = 0.0f64;
        for &w in &spec.windows_m {
            let half = ((w * 0.5 / step).round() as usize).max(1);
            let lo = i.saturating_sub(half);
            let hi = (i + half).min(count - 1);
            let span = (dists[hi] - dists[lo]).max(1e-3);
            let drop = heights[lo] - heights[hi];
            let grade = drop / span;
            if drop >= spec.min_drop_m && grade >= spec.min_grade && grade > best_grade {
                best_grade = grade;
                best_drop = drop;
            }
        }
        if best_grade > 0. {
            let contrast = if bg_grade > 1e-6 {
                best_grade / bg_grade
            } else {
                spec.drop_contrast_ratio + 1.
            };
            qualifying.push(StationReading {
                idx: i,
                dist_m: dists[i],
                drop_m: best_drop,
                max_grade: best_grade,
                contrast,
            });
        }
    }

    if qualifying.is_empty() {
        return Ok(vec![]);
    }
    let min_win = spec
        .windows_m
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min)
        .min(total)
        .max(step);

    let mut out = Vec::new();
    let mut run_start = 0usize;
    for i in 1..=qualifying.len() {
        let split = i == qualifying.len()
            || qualifying[i].dist_m - qualifying[i - 1].dist_m > spec.merge_gap_m;
        if !split {
            continue;
        }
        let run = &qualifying[run_start..i];
        let start_m = (run[0].dist_m - min_win * 0.5).max(0.);
        let end_m = (run[run.len() - 1].dist_m + min_win * 0.5).min(total);
        let peak = run
            .iter()
            .max_by(|a, b| a.max_grade.total_cmp(&b.max_grade))
            .unwrap();
        let max_contrast = run.iter().map(|r| r.contrast).fold(0.0f64, f64::max);
        let h_start = heights[run[0].idx];
        let h_end = heights[run[run.len() - 1].idx];
        let total_drop = (h_start - h_end).max(peak.drop_m);
        let run_len = (end_m - start_m).max(1e-3);
        let morphology = if max_contrast < spec.drop_contrast_ratio {
            BreakMorphology::Rapids
        } else if run_len > min_win * 2.4 {
            BreakMorphology::Cataract
        } else {
            BreakMorphology::SingleDrop
        };
        let stretch_geom = slice_line_fraction(k, line, start_m / total, end_m / total, step)?;
        let (peak_point, tangent) = sample_line_fraction(k, line, peak.dist_m / total)?;
        out.push(CourseBreak {
            stretch: CourseStretch::new(course, stretch_geom),
            peak_point,
            tangent,
            drop_m: total_drop,
            max_grade: peak.max_grade,
            max_contrast,
            morphology,
        });
        run_start = i;
    }
    Ok(out)
}

/// Extract contiguous steep stretches along a 2D course polyline as unresolved `WholePopulation`
/// [`CourseSwath`]s with continuous, uncapped physical strength.
pub fn probe_course_swaths(
    k: &dyn SpatialKernel,
    course: Id,
    line: &Geometry,
    sample_elevation: &dyn Fn(Point) -> Result<f64, String>,
    spec: CourseSwathProbeSpec,
) -> Result<Vec<CourseSwath<SlopeSwathEvidence>>, String> {
    let total = k.length(line)?;
    if !total.is_finite() || total <= 0. {
        return Ok(vec![]);
    }
    let step = spec.sample_step_m.max(1e-3);
    let count = ((total / step).ceil() as usize).max(2) + 1;
    let mut dists = Vec::with_capacity(count);
    let mut heights = Vec::with_capacity(count);
    for i in 0..count {
        let frac = (i as f64 / (count - 1) as f64).clamp(0., 1.);
        let (pt, _) = sample_line_fraction(k, line, frac)?;
        dists.push(frac * total);
        heights.push(sample_elevation(pt)?);
    }

    let half = ((spec.window_m * 0.5 / step).round() as usize).max(1);
    let mut hits: Vec<(usize, f64, f64)> = Vec::new();
    for i in 0..count {
        let lo = i.saturating_sub(half);
        let hi = (i + half).min(count - 1);
        let span = (dists[hi] - dists[lo]).max(1e-3);
        let grade = ((heights[lo] - heights[hi]) / span).max(0.);
        if grade >= spec.min_grade {
            hits.push((i, dists[i], grade));
        }
    }
    if hits.is_empty() {
        return Ok(vec![]);
    }

    let mut out = Vec::new();
    let mut run_start = 0usize;
    for i in 1..=hits.len() {
        let split = i == hits.len() || hits[i].1 - hits[i - 1].1 > spec.merge_gap_m.max(step);
        if !split {
            continue;
        }
        let run = &hits[run_start..i];
        let start_m = (run[0].1 - spec.window_m * 0.5).max(0.);
        let end_m = (run[run.len() - 1].1 + spec.window_m * 0.5).min(total);
        let lo_idx = run[0].0.saturating_sub(half);
        let hi_idx = (run[run.len() - 1].0 + half).min(count - 1);
        let total_drop_m = (heights[lo_idx] - heights[hi_idx]).max(0.);
        if total_drop_m >= spec.min_total_drop_m {
            let length_m = (end_m - start_m).max(1e-3);
            let mean_grade = total_drop_m / length_m;
            let max_grade = run.iter().map(|r| r.2).fold(0.0f64, f64::max);
            let strength = (mean_grade / spec.min_grade.max(1e-9))
                * (total_drop_m / spec.min_total_drop_m.max(1e-3)).sqrt();
            let geom = slice_line_fraction(k, line, start_m / total, end_m / total, step)?;
            out.push(CourseSwath::whole(
                CourseStretch::new(course, geom),
                strength,
                SlopeSwathEvidence {
                    total_drop_m,
                    mean_grade,
                    max_grade,
                    length_m,
                },
            ));
        }
        run_start = i;
    }
    Ok(out)
}
