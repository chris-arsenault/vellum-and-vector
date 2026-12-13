//! Read-only physical evidence probes along courses via the shared [`SpatialKernel`].
//!
//! Probes measure what the current elevation surface looks like (steep descents, ambient slopes,
//! localized drops, contrast ratios) with no arbitrary intensity ceilings. They are **evidence
//! inputs**, never standalone coarse-scale feature classifiers.
use super::{
    commitment::CourseSwath,
    roles::{CourseInterval, CourseProfile},
};
use crate::spatial::Point;
use atlas_map::spatial::SpatialKernel;
use serde::{Deserialize, Serialize};

/// Morphological shape measured along a longitudinal elevation profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BreakMorphology {
    SingleDrop,
    Cataract,
    Rapids,
}

/// Parameters for multi-scale longitudinal profile probing along a [`CourseProfile`].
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

/// A measured longitudinal elevation break along a course (read-only evidence).
#[derive(Clone, Debug, PartialEq)]
pub struct CourseBreak {
    pub interval: CourseInterval,
    pub peak_station_m: f64,
    pub peak_point: Point,
    pub drop_m: f64,
    pub max_grade: f64,
    pub max_contrast: f64,
    pub recurring_windows: usize,
    pub morphology: BreakMorphology,
}

/// Aggregate steep-descent evidence carried on an unresolved coarse [`CourseSwath`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlopeSwathEvidence {
    pub total_drop_m: f64,
    pub mean_grade: f64,
    pub max_grade: f64,
    pub max_contrast: f64,
    pub length_m: f64,
}

/// Parameters for probing broad steep/energetic stretches into unresolved [`CourseSwath`]s.
#[derive(Clone, Copy, Debug)]
pub struct CourseSwathProbeSpec {
    pub sample_step_m: f64,
    pub window_m: f64,
    pub ambient_window_m: f64,
    pub min_grade: f64,
    pub min_total_drop_m: f64,
    pub merge_gap_m: f64,
}

struct StationReading {
    station_m: f64,
    drop_m: f64,
    max_grade: f64,
    contrast: f64,
    windows_hit: usize,
}

/// Measure a course's longitudinal elevation profile across multiple physical window lengths.
pub fn probe_course_profile(
    k: &dyn SpatialKernel,
    profile: &CourseProfile,
    sample_elevation: &dyn Fn(Point) -> Result<f64, String>,
    spec: &CourseProfileSpec,
) -> Result<Vec<CourseBreak>, String> {
    let total = profile.total_m();
    let step = spec.sample_step_m.max(1e-3);
    let count = ((total / step).ceil() as usize).max(2) + 1;
    let mut stations = Vec::with_capacity(count);
    let mut heights = Vec::with_capacity(count);
    for i in 0..count {
        let s = (i as f64 * step).min(total);
        let (pt, _) = profile.sample_at(k, s)?;
        stations.push(s);
        heights.push(sample_elevation(pt)?);
    }

    let bg_half = ((spec.background_window_m * 0.5 / step).round() as usize).max(1);
    let mut qualifying: Vec<StationReading> = Vec::new();
    for i in 0..count {
        let bg_lo = i.saturating_sub(bg_half);
        let bg_hi = (i + bg_half).min(count - 1);
        let bg_span = (stations[bg_hi] - stations[bg_lo]).max(1e-3);
        let bg_grade = ((heights[bg_lo] - heights[bg_hi]) / bg_span).max(0.);

        let mut best_drop = 0.0f64;
        let mut best_grade = 0.0f64;
        let mut hits = 0usize;
        for &w in &spec.windows_m {
            let half = ((w * 0.5 / step).round() as usize).max(1);
            let lo = i.saturating_sub(half);
            let hi = (i + half).min(count - 1);
            let span = (stations[hi] - stations[lo]).max(1e-3);
            let drop = heights[lo] - heights[hi];
            let grade = drop / span;
            if drop >= spec.min_drop_m && grade >= spec.min_grade {
                hits += 1;
                if grade > best_grade {
                    best_grade = grade;
                    best_drop = drop;
                }
            }
        }
        if hits > 0 {
            let contrast = if bg_grade > 1e-6 {
                best_grade / bg_grade
            } else {
                spec.drop_contrast_ratio + 1.
            };
            qualifying.push(StationReading {
                station_m: stations[i],
                drop_m: best_drop,
                max_grade: best_grade,
                contrast,
                windows_hit: hits,
            });
        }
    }

    group_course_breaks(k, profile, &qualifying, &stations, &heights, spec)
}

/// Extract contiguous steep/energetic stretches along a course as unresolved `WholePopulation`
/// [`CourseSwath`]s with continuous, uncapped physical intensity.
pub fn probe_course_swaths(
    k: &dyn SpatialKernel,
    profile: &CourseProfile,
    sample_elevation: &dyn Fn(Point) -> Result<f64, String>,
    spec: CourseSwathProbeSpec,
) -> Result<Vec<CourseSwath<SlopeSwathEvidence>>, String> {
    let total = profile.total_m();
    let step = spec.sample_step_m.max(1e-3);
    let count = ((total / step).ceil() as usize).max(2) + 1;
    let mut stations = Vec::with_capacity(count);
    let mut heights = Vec::with_capacity(count);
    for i in 0..count {
        let s = (i as f64 * step).min(total);
        let (pt, _) = profile.sample_at(k, s)?;
        stations.push(s);
        heights.push(sample_elevation(pt)?);
    }

    let half = ((spec.window_m * 0.5 / step).round() as usize).max(1);
    let bg_half = ((spec.ambient_window_m * 0.5 / step).round() as usize).max(half);
    let mut hits: Vec<(f64, f64, f64)> = Vec::new();
    for i in 0..count {
        let lo = i.saturating_sub(half);
        let hi = (i + half).min(count - 1);
        let span = (stations[hi] - stations[lo]).max(1e-3);
        let grade = ((heights[lo] - heights[hi]) / span).max(0.);
        if grade < spec.min_grade {
            continue;
        }
        let bg_lo = i.saturating_sub(bg_half);
        let bg_hi = (i + bg_half).min(count - 1);
        let bg_span = (stations[bg_hi] - stations[bg_lo]).max(1e-3);
        let bg_grade = ((heights[bg_lo] - heights[bg_hi]) / bg_span).max(0.);
        let contrast = if bg_grade > 1e-6 {
            grade / bg_grade
        } else {
            2.0
        };
        hits.push((stations[i], grade, contrast));
    }

    if hits.is_empty() {
        return Ok(vec![]);
    }
    let mut out = Vec::new();
    let mut run_start = 0usize;
    for idx in 1..=hits.len() {
        let split = idx == hits.len() || hits[idx].0 - hits[idx - 1].0 > spec.merge_gap_m.max(step);
        if !split {
            continue;
        }
        let run = &hits[run_start..idx];
        let start_m = (run[0].0 - spec.window_m * 0.5).max(0.);
        let end_m = (run[run.len() - 1].0 + spec.window_m * 0.5).min(total);
        let h_start = interpolate_height(&stations, &heights, start_m);
        let h_end = interpolate_height(&stations, &heights, end_m);
        let total_drop_m = (h_start - h_end).max(0.);
        if total_drop_m >= spec.min_total_drop_m {
            let length_m = (end_m - start_m).max(1e-3);
            let mean_grade = total_drop_m / length_m;
            let max_grade = run.iter().map(|r| r.1).fold(0.0f64, f64::max);
            let max_contrast = run.iter().map(|r| r.2).fold(0.0f64, f64::max);
            // Continuous dimensionless escarpment intensity with no artificial ceiling.
            let intensity = (mean_grade / spec.min_grade.max(1e-9))
                * (total_drop_m / spec.min_total_drop_m.max(1e-3)).sqrt();
            out.push(CourseSwath::whole(
                CourseInterval::new(profile.course, start_m, end_m, total),
                intensity,
                SlopeSwathEvidence {
                    total_drop_m,
                    mean_grade,
                    max_grade,
                    max_contrast,
                    length_m,
                },
            ));
        }
        run_start = idx;
    }
    Ok(out)
}

fn group_course_breaks(
    k: &dyn SpatialKernel,
    profile: &CourseProfile,
    qualifying: &[StationReading],
    stations: &[f64],
    heights: &[f64],
    spec: &CourseProfileSpec,
) -> Result<Vec<CourseBreak>, String> {
    if qualifying.is_empty() {
        return Ok(vec![]);
    }
    let min_win = spec
        .windows_m
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min)
        .min(profile.total_m())
        .max(spec.sample_step_m);
    let mut out = Vec::new();
    let mut run_start = 0usize;
    for idx in 1..=qualifying.len() {
        let split = idx == qualifying.len()
            || qualifying[idx].station_m - qualifying[idx - 1].station_m > spec.merge_gap_m;
        if !split {
            continue;
        }
        let run = &qualifying[run_start..idx];
        let start_m = (run[0].station_m - min_win * 0.5).max(0.);
        let end_m = (run[run.len() - 1].station_m + min_win * 0.5).min(profile.total_m());
        let peak = run
            .iter()
            .max_by(|a, b| a.max_grade.total_cmp(&b.max_grade))
            .unwrap();
        let max_contrast = run.iter().map(|r| r.contrast).fold(0.0f64, f64::max);
        let recurring_windows = run.iter().map(|r| r.windows_hit).max().unwrap_or(1);
        let h_start = interpolate_height(stations, heights, start_m);
        let h_end = interpolate_height(stations, heights, end_m);
        let total_drop = (h_start - h_end).max(peak.drop_m);
        let run_len = (end_m - start_m).max(1e-3);
        let morphology = if max_contrast < spec.drop_contrast_ratio {
            BreakMorphology::Rapids
        } else if run_len > min_win * 2.4 {
            BreakMorphology::Cataract
        } else {
            BreakMorphology::SingleDrop
        };
        let (peak_point, _) = profile.sample_at(k, peak.station_m)?;
        out.push(CourseBreak {
            interval: CourseInterval::new(profile.course, start_m, end_m, profile.total_m()),
            peak_station_m: peak.station_m,
            peak_point,
            drop_m: total_drop,
            max_grade: peak.max_grade,
            max_contrast,
            recurring_windows,
            morphology,
        });
        run_start = idx;
    }
    Ok(out)
}

fn interpolate_height(stations: &[f64], heights: &[f64], s: f64) -> f64 {
    let idx = stations.partition_point(|&m| m < s);
    if idx == 0 {
        return heights[0];
    }
    if idx >= stations.len() {
        return *heights.last().unwrap_or(&0.);
    }
    let span = (stations[idx] - stations[idx - 1]).max(1e-9);
    let t = ((s - stations[idx - 1]) / span).clamp(0., 1.);
    heights[idx - 1] + (heights[idx] - heights[idx - 1]) * t
}
