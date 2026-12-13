//! Composable primitives for the six progressive geographic refinement operations:
//!
//! 1. **Delineate** ([`delineate_field`]): find coherent extents from distributed evidence
//!    with optional hysteresis persistence and speck filtering while retaining internal islands.
//! 2. **Localize** ([`localize_along_course`], [`localize_along_network`], [`localize_in_region`]):
//!    discover occurrences in the native geometry of a phenomenon—multi-scale longitudinal
//!    profiles along courses, junction-favored clusters along networks, and remainder-accounted
//!    spatial competition across regions.
//! 3. **Articulate** ([`articulate_course_crest`], [`articulate_body_contour`]): turn coarse
//!    identities into richer scale-appropriate geometry (island-split crests, asymmetric
//!    terrain-fitted bodies).
//! 4. **Decompose** ([`decompose_complex`]): resolve an aggregate complex into durable
//!    [`Relation::PartOf`] constituents, preserving membership across partial frame crops.
//! 5. **Manifest** ([`manifest_from`]): produce distinct downstream geography from upstream
//!    [`Influence`]s (including off-map causes) and local opportunity, linked by
//!    [`Relation::ManifestationOf`].
//! 6. **Generalize** ([`generalize_envelope`], [`generalize_locus`]): summarize fine members
//!    back to coarse envelopes or weighted loci for overview cartography and consistency tests.
use super::{
    commitment::{AccountedFootprint, Distribution},
    roles::{Body, CourseInterval, CourseProfile, Influence, Locus, Region, Relation, Spacing},
};
use crate::{
    chance::{Chance, Scatter},
    forming::{form, level, Contour, Edge, Extent, Ground as FormGround, Seed, Style, Swell},
    spatial::{trace_paths, Point},
};
use atlas_map::{
    regions::{parts, polygon, rectangle},
    spatial::{Overlay, Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};

// ---------------------------------------------------------------------------
// 1. Delineate
// ---------------------------------------------------------------------------

/// Physical parameters for delineating coherent areas from a multi-evidence scalar field.
#[derive(Clone, Copy, Debug)]
pub struct DelineationSpec {
    /// Core threshold above which ground clearly belongs to the phenomenon.
    pub threshold: f64,
    /// Optional lower persistence threshold (`< threshold`). When set, connected regions above
    /// `hysteresis_low` are retained only if they contain ground above `threshold`, rejecting
    /// isolated sub-threshold puddles while keeping coherent margins and dry interior islands.
    pub hysteresis_low: Option<f64>,
    /// Minimum physical area (`km²`) for a retained connected component.
    pub min_area_km2: f64,
    /// Contour sampling mesh spacing in metres.
    pub mesh_m: f64,
}

/// Delineate coherent connected [`Region`]s from an evidence scalar field over `area`.
pub fn delineate_field(
    k: &dyn SpatialKernel,
    area: &Geometry,
    evidence: &dyn Fn(Point) -> Result<f64, String>,
    spec: DelineationSpec,
    edge: &Edge<'_>,
) -> Result<Vec<Region>, String> {
    let core = level(
        k,
        area,
        evidence,
        Contour {
            level: spec.threshold,
            above: true,
            mesh_m: spec.mesh_m,
        },
        edge,
    )?;
    let Some(core) = core else {
        return Ok(vec![]);
    };
    let candidate_geom = match spec.hysteresis_low {
        Some(low) if low < spec.threshold => level(
            k,
            area,
            evidence,
            Contour {
                level: low,
                above: true,
                mesh_m: spec.mesh_m,
            },
            edge,
        )?
        .unwrap_or(core.clone()),
        _ => core.clone(),
    };
    let min_area_m2 = spec.min_area_km2.max(0.) * 1e6;
    let mut out = Vec::new();
    for part in parts(&candidate_geom) {
        if k.area(&part)? < min_area_m2 {
            continue;
        }
        if spec.hysteresis_low.is_some_and(|low| low < spec.threshold)
            && !k.relation(&part, &core, Predicate::Intersects)?
        {
            continue;
        }
        out.push(Region::new(part));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 2. Localize
// ---------------------------------------------------------------------------

/// Morphological interpretation of a concentrated longitudinal break along a course.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakMorphology {
    /// Abrupt, localized drop (single waterfall lip or cliff step).
    SingleDrop,
    /// Multi-step or extended cascade system (cataract complex).
    Cataract,
    /// Sustained steep descent without a sharp step spike relative to the surrounding trend.
    Rapids,
}

/// Parameters for multi-scale longitudinal profile analysis along a [`CourseProfile`].
#[derive(Clone, Debug)]
pub struct CourseProfileSpec {
    /// Physical resampling step along the course (metres), independent of raw polyline vertices.
    pub sample_step_m: f64,
    /// Short physical window lengths (metres) over which concentrated drops are tested.
    pub windows_m: Vec<f64>,
    /// Wider background window (metres) used to distinguish abrupt breaks from uniform steepness.
    pub background_window_m: f64,
    /// Minimum elevation loss (metres) across a qualifying window.
    pub min_drop_m: f64,
    /// Minimum grade (`drop / distance`) across a qualifying window.
    pub min_grade: f64,
    /// Local-to-background grade ratio above which a break reads as a sharp drop rather than
    /// uniform rapids.
    pub drop_contrast_ratio: f64,
    /// Maximum separation (metres) across which disturbed stretches merge into one system.
    pub merge_gap_m: f64,
}

/// A localized longitudinal break along a course (waterfall, cataract system, or rapids reach).
#[derive(Clone, Debug, PartialEq)]
pub struct CourseBreak {
    pub interval: CourseInterval,
    pub peak_station_m: f64,
    pub peak_point: Point,
    pub drop_m: f64,
    pub max_grade: f64,
    /// How many distinct window scales corroborated this break.
    pub recurring_windows: usize,
    pub morphology: BreakMorphology,
}

struct StationReading {
    station_m: f64,
    drop_m: f64,
    max_grade: f64,
    contrast: f64,
    windows_hit: usize,
}

/// Analyze a course's longitudinal elevation profile across multiple physical window lengths,
/// grouping contiguous disturbed stretches into distinct [`CourseBreak`] intervals.
///
/// Resampling at physical `sample_step_m` decouples break detection from raw vertex spacing,
/// and comparing local drops against `background_window_m` distinguishes abrupt drops from
/// sustained uniform rapids.
pub fn localize_along_course(
    profile: &CourseProfile,
    sample_elevation: &dyn Fn(Point) -> Result<f64, String>,
    spec: &CourseProfileSpec,
) -> Result<Vec<CourseBreak>, String> {
    let total = profile.total_m();
    let step = spec.sample_step_m.max(1.);
    let count = ((total / step).ceil() as usize).max(2) + 1;
    let mut stations = Vec::with_capacity(count);
    let mut heights = Vec::with_capacity(count);
    for i in 0..count {
        let s = (i as f64 * step).min(total);
        let (pt, _) = profile.sample_at(s);
        stations.push(s);
        heights.push(sample_elevation(pt)?);
    }

    let bg_half = ((spec.background_window_m * 0.5 / step).round() as usize).max(1);
    let mut qualifying: Vec<StationReading> = Vec::new();
    for i in 0..count {
        let bg_lo = i.saturating_sub(bg_half);
        let bg_hi = (i + bg_half).min(count - 1);
        let bg_span = (stations[bg_hi] - stations[bg_lo]).max(1.);
        let bg_grade = ((heights[bg_lo] - heights[bg_hi]) / bg_span).max(0.);

        let mut best_drop = 0.0f64;
        let mut best_grade = 0.0f64;
        let mut hits = 0usize;
        for &w in &spec.windows_m {
            let half = ((w * 0.5 / step).round() as usize).max(1);
            let lo = i.saturating_sub(half);
            let hi = (i + half).min(count - 1);
            let span = (stations[hi] - stations[lo]).max(1.);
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
            let contrast = if bg_grade > 1e-5 {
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

    Ok(group_course_breaks(profile, &qualifying, &stations, &heights, spec))
}

fn group_course_breaks(
    profile: &CourseProfile,
    qualifying: &[StationReading],
    stations: &[f64],
    heights: &[f64],
    spec: &CourseProfileSpec,
) -> Vec<CourseBreak> {
    if qualifying.is_empty() {
        return vec![];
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
        let max_contrast = run
            .iter()
            .map(|r| r.contrast)
            .fold(0.0f64, f64::max);
        let recurring_windows = run.iter().map(|r| r.windows_hit).max().unwrap_or(1);
        let h_start = interpolate_height(stations, heights, start_m);
        let h_end = interpolate_height(stations, heights, end_m);
        let total_drop = (h_start - h_end).max(peak.drop_m);
        let run_len = (end_m - start_m).max(1.);
        let morphology = if max_contrast < spec.drop_contrast_ratio {
            BreakMorphology::Rapids
        } else if run_len > min_win * 2.4 {
            BreakMorphology::Cataract
        } else {
            BreakMorphology::SingleDrop
        };
        let (peak_point, _) = profile.sample_at(peak.station_m);
        out.push(CourseBreak {
            interval: CourseInterval::new(profile.course, start_m, end_m, profile.total_m()),
            peak_station_m: peak.station_m,
            peak_point,
            drop_m: total_drop,
            max_grade: peak.max_grade,
            recurring_windows,
            morphology,
        });
        run_start = idx;
    }
    out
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

/// Parameters for localizing clustered occurrences along a fracture, ridge, or route network.
#[derive(Clone, Copy, Debug)]
pub struct NetworkLocalizeSpec {
    pub step_m: f64,
    pub spacing: Spacing,
    /// Distance within which two network segments count as forming a junction/intersection.
    pub junction_radius_m: f64,
    /// Multiplicative boost applied to intensity near a network junction.
    pub junction_boost: f64,
    /// Minimum scored intensity required to spawn an occurrence.
    pub threshold: f64,
    /// Typical linear size (metres) of each localized occurrence for competition testing.
    pub candidate_size_m: f64,
}

/// A candidate point discovered by [`localize_along_network`] or [`localize_in_region`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalizedPoint {
    pub position: Point,
    pub intensity: f64,
    /// True when situated on or beside a structural junction/intersection.
    pub at_junction: bool,
}

/// Localize uneven clusters along a network of polylines, favoring junctions/intersections
/// while respecting characteristic spacing and clustering.
pub fn localize_along_network(
    lines: &[Vec<Point>],
    intensity: &dyn Fn(Point) -> Result<f64, String>,
    spec: NetworkLocalizeSpec,
    chance: Chance,
) -> Result<Vec<LocalizedPoint>, String> {
    let junctions = detect_junctions(lines, spec.junction_radius_m);
    let step = spec.step_m.max(1.);
    let mut scored: Vec<(f64, LocalizedPoint)> = Vec::new();
    for (li, line) in lines.iter().enumerate() {
        let Some(prof) = CourseProfile::from_points(Id::v5(Id::NIL, &li.to_le_bytes()), line.clone())
        else {
            continue;
        };
        let n = ((prof.total_m() / step).ceil() as usize).max(1);
        for i in 0..=n {
            let s = (i as f64 * step).min(prof.total_m());
            let (p, _) = prof.sample_at(s);
            let raw = intensity(p)?;
            if !raw.is_finite() || raw <= 0. {
                continue;
            }
            let at_junction = junctions.iter().any(|&j| {
                (j[0] - p[0]).hypot(j[1] - p[1]) <= spec.junction_radius_m
            });
            let eff = if at_junction {
                raw * spec.junction_boost.max(1.)
            } else {
                raw
            };
            if eff < spec.threshold {
                continue;
            }
            let rank = eff * (0.75 + 0.5 * chance.unit(p));
            scored.push((
                rank,
                LocalizedPoint {
                    position: p,
                    intensity: eff,
                    at_junction,
                },
            ));
        }
    }
    // hpc-exempt: sparse network candidate ranking.
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let min_sep = spec
        .spacing
        .min_separation(spec.candidate_size_m, spec.candidate_size_m);
    let mut kept: Vec<LocalizedPoint> = Vec::new();
    for (_, cand) in scored {
        if kept
            .iter()
            .any(|k| (k.position[0] - cand.position[0]).hypot(k.position[1] - cand.position[1]) < min_sep)
        {
            continue;
        }
        kept.push(cand);
    }
    Ok(kept)
}

fn detect_junctions(lines: &[Vec<Point>], radius_m: f64) -> Vec<Point> {
    let mut junctions = Vec::new();
    let r2 = radius_m * radius_m;
    for i in 0..lines.len() {
        for j in (i + 1)..lines.len() {
            for a in lines[i].windows(2) {
                for b in lines[j].windows(2) {
                    if let Some(hit) = segment_intersection_or_near(a[0], a[1], b[0], b[1], r2) {
                        if !junctions
                            .iter()
                            .any(|q: &Point| (q[0] - hit[0]).powi(2) + (q[1] - hit[1]).powi(2) < r2)
                        {
                            junctions.push(hit);
                        }
                    }
                }
            }
        }
    }
    junctions
}

fn segment_intersection_or_near(
    a0: Point,
    a1: Point,
    b0: Point,
    b1: Point,
    r2: f64,
) -> Option<Point> {
    let r = [a1[0] - a0[0], a1[1] - a0[1]];
    let s = [b1[0] - b0[0], b1[1] - b0[1]];
    let denom = r[0] * s[1] - r[1] * s[0];
    if denom.abs() > 1e-9 {
        let qp = [b0[0] - a0[0], b0[1] - a0[1]];
        let t = (qp[0] * s[1] - qp[1] * s[0]) / denom;
        let u = (qp[0] * r[1] - qp[1] * r[0]) / denom;
        if (0. ..=1.).contains(&t) && (0. ..=1.).contains(&u) {
            return Some([a0[0] + t * r[0], a0[1] + t * r[1]]);
        }
    }
    for &p in &[a0, a1] {
        for &q in &[b0, b1] {
            if (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) <= r2 {
                return Some([(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5]);
            }
        }
    }
    None
}

/// Parameters for localizing occurrences across a region from a [`Distribution`].
#[derive(Clone, Copy, Debug)]
pub struct RegionLocalizeSpec {
    pub sample_count: usize,
    pub spacing: Spacing,
    pub threshold: f64,
    pub candidate_size_m: f64,
}

/// Localize occurrences across `area` from a parent [`Distribution`], automatically discounting
/// `accounted` established giants when `distribution.accounting == WholePopulation`.
pub fn localize_in_region<F, C>(
    k: &dyn SpatialKernel,
    area: &Geometry,
    distribution: &Distribution<F, C>,
    accounted: &[AccountedFootprint],
    spec: RegionLocalizeSpec,
    chance: Chance,
) -> Result<Vec<LocalizedPoint>, String>
where
    F: Fn(Point) -> Result<f64, String>,
{
    let bounds = k.bounds(area)?;
    let mask = k.prepare_area(area)?;
    let scatter = Scatter::new(chance.seed(), [1, 2, 3]);
    let mut scored: Vec<(f64, LocalizedPoint)> = Vec::new();
    for i in 0..spec.sample_count {
        let p = scatter.position(i, bounds);
        if !mask.covers(&Geometry::Point {
            coordinates: Position::XY(p),
        })? {
            continue;
        }
        let raw = (distribution.intensity)(p)?;
        let residual = distribution.residual_at(raw, p, accounted);
        if residual < spec.threshold {
            continue;
        }
        let rank = residual * (0.75 + 0.5 * chance.unit(p));
        scored.push((
            rank,
            LocalizedPoint {
                position: p,
                intensity: residual,
                at_junction: false,
            },
        ));
    }
    // hpc-exempt: sparse scatter candidate ranking.
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut kept: Vec<LocalizedPoint> = Vec::new();
    for (_, cand) in scored {
        let blocked_by_established = accounted.iter().any(|a| {
            let min_d = spec
                .spacing
                .min_separation(a.radius_m * 2., spec.candidate_size_m);
            (a.center[0] - cand.position[0]).hypot(a.center[1] - cand.position[1]) < min_d
        });
        if blocked_by_established {
            continue;
        }
        let min_peer = spec
            .spacing
            .min_separation(spec.candidate_size_m, spec.candidate_size_m);
        if kept
            .iter()
            .any(|k| (k.position[0] - cand.position[0]).hypot(k.position[1] - cand.position[1]) < min_peer)
        {
            continue;
        }
        kept.push(cand);
    }
    Ok(kept)
}

// ---------------------------------------------------------------------------
// 3. Articulate
// ---------------------------------------------------------------------------

/// Intersect an active `channel_surface` polygon with a perpendicular transect at `station_m`
/// along `profile`, returning one or more crest lines (automatically splitting into separate
/// arms around islands).
pub fn articulate_course_crest(
    k: &dyn SpatialKernel,
    channel_surface: &Geometry,
    profile: &CourseProfile,
    station_m: f64,
    cut_half_width_m: f64,
) -> Result<Vec<Geometry>, String> {
    let (center, tangent) = profile.sample_at(station_m);
    let normal = [-tangent[1], tangent[0]];
    let a = Position::XY([
        center[0] - normal[0] * cut_half_width_m,
        center[1] - normal[1] * cut_half_width_m,
    ]);
    let b = Position::XY([
        center[0] + normal[0] * cut_half_width_m,
        center[1] + normal[1] * cut_half_width_m,
    ]);
    let transect = Geometry::LineString {
        coordinates: vec![a, b],
    };
    let Some(clipped) = k.overlay(&transect, channel_surface, Overlay::Intersection)? else {
        return Ok(vec![]);
    };
    Ok(trace_paths(&clipped)
        .into_iter()
        .filter(|path| path.len() >= 2)
        .map(|coordinates| Geometry::LineString { coordinates })
        .collect())
}

/// Parameters for articulating an asymmetric terrain-fitted [`Body`] from a coarse [`Locus`].
#[derive(Clone, Copy, Debug)]
pub struct BodyArticulationSpec<'a> {
    pub characteristic_m: f64,
    pub relief_scale_m: f64,
    pub mesh_m: f64,
    pub seed: u64,
    pub purpose: &'a str,
}

/// Articulate a coarse [`Locus`] into an asymmetric, elevation-guided [`Body`] via `forming::form`
/// (never a compass circle).
pub fn articulate_body_contour(
    k: &dyn SpatialKernel,
    area: &Geometry,
    locus: Locus,
    sample_elevation: &dyn Fn(Point) -> Result<f64, String>,
    spec: BodyArticulationSpec<'_>,
) -> Result<Option<Body>, String> {
    let radius = spec.characteristic_m.max(spec.mesh_m * 2.);
    let p = locus.position;
    let window = rectangle(Bounds(
        p[0] - radius * 2.2,
        p[1] - radius * 2.2,
        p[0] + radius * 2.2,
        p[1] + radius * 2.2,
    ));
    let Some(clipped_area) = k
        .overlay(area, &window, Overlay::Intersection)?
        .and_then(polygon)
    else {
        return Ok(None);
    };
    let base_h = sample_elevation(p)?;
    let relief_scale = spec.relief_scale_m.max(1.);
    let step = (radius * 0.16).max(spec.mesh_m * 0.5);
    let km2 = (std::f64::consts::PI * radius * radius) / 1e6;
    let places = form(
        k,
        &FormGround {
            area: &clipped_area,
            parts: &[],
        },
        &Style {
            purpose: spec.purpose,
            seed: spec.seed,
            mesh_m: step,
            detail: None,
            sample: sample_elevation,
            favour: &|h: &f64| {
                let dh = (*h - base_h).abs() / relief_scale;
                (0.12 + 0.88 * (-0.5 * dh * dh).exp()).clamp(0.05, 1.0)
            },
            toll: &|a: &f64, b: &f64| ((*a - *b).abs() / relief_scale) * radius * 0.75,
            drag: None,
            seeds: vec![Seed {
                at: p,
                cause: None,
                km2: km2.max((step * step * 3.) / 1e6),
                reach_m: radius * 2.2,
            }],
            scattered: None,
            extent: Extent::Budget,
            pace: Swell {
                strength: 0.45,
                scale_m: (radius * 0.8).max(step * 2.),
            },
            warp: Swell {
                strength: (step * 0.85).min(radius * 0.2),
                scale_m: (radius * 0.7).max(step * 2.),
            },
        },
    )?;
    let Some(place) = places.into_iter().next() else {
        return Ok(None);
    };
    let char_m = k.area(&place.geometry)?.sqrt();
    Ok(Some(Body::new(place.geometry, char_m)))
}

// ---------------------------------------------------------------------------
// 4. Decompose
// ---------------------------------------------------------------------------

/// A durable constituent belonging to a named parent complex via [`Relation::PartOf`].
#[derive(Clone, Debug, PartialEq)]
pub struct Constituent<T> {
    pub id: Id,
    pub whole_id: Id,
    pub anchor: Point,
    pub relation: Relation,
    pub data: T,
}

/// Resolve constituent candidates inside `frame` under an established parent complex `whole_id`.
///
/// Works identically when `frame` clips only a side arm of the parent complex: surviving members
/// retain [`Relation::PartOf`] pointing to `whole_id` without inventing a duplicate parent complex,
/// and IDs derive deterministically from `(whole_id, quantized_anchor)`.
pub fn decompose_complex<T>(
    whole_id: Id,
    frame: Bounds,
    candidates: Vec<T>,
    anchor_of: impl Fn(&T) -> Point,
    min_separation_m: f64,
) -> Vec<Constituent<T>> {
    let quant = (min_separation_m * 0.25).max(1.);
    let mut kept: Vec<Constituent<T>> = Vec::new();
    for item in candidates {
        let p = anchor_of(&item);
        if p[0] < frame.0 || p[0] > frame.2 || p[1] < frame.1 || p[1] > frame.3 {
            continue;
        }
        if kept
            .iter()
            .any(|k| (k.anchor[0] - p[0]).hypot(k.anchor[1] - p[1]) < min_separation_m)
        {
            continue;
        }
        let qx = (p[0] / quant).round() as i64;
        let qy = (p[1] / quant).round() as i64;
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&qx.to_le_bytes());
        bytes[8..].copy_from_slice(&qy.to_le_bytes());
        let id = Id::v5(whole_id, &bytes);
        kept.push(Constituent {
            id,
            whole_id,
            anchor: p,
            relation: Relation::PartOf { whole: whole_id },
            data: item,
        });
    }
    kept
}

// ---------------------------------------------------------------------------
// 5. Manifest
// ---------------------------------------------------------------------------

/// A downstream feature produced from one or more upstream [`Influence`]s and local opportunity.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifested<O> {
    pub id: Id,
    pub causes: Vec<Id>,
    pub relation: Relation,
    pub outcome: O,
}

/// Evaluate local downstream manifestations from upstream [`Influence`]s (including off-map
/// causes whose capture bounds intersect the child frame).
///
/// For each candidate `(anchor_id, point)`, gathers all `influences` within reach and invokes
/// `evaluate`, wrapping accepted outcomes with an explicit [`Relation::ManifestationOf`].
pub fn manifest_from<O>(
    k: &dyn SpatialKernel,
    influences: &[Influence],
    candidates: &[(Id, Point)],
    evaluate: impl Fn(Id, Point, &[(&Influence, f64)]) -> Result<Option<(O, String)>, String>,
) -> Result<Vec<Manifested<O>>, String> {
    let mut out = Vec::new();
    for &(anchor_id, p) in candidates {
        let mut active: Vec<(&Influence, f64)> = Vec::new();
        for inf in influences {
            if let Some(d) = inf.distance_within(k, p)? {
                active.push((inf, d));
            }
        }
        if active.is_empty() {
            continue;
        }
        if let Some((outcome, reason)) = evaluate(anchor_id, p, &active)? {
            let mut causes: Vec<Id> = active.iter().map(|(inf, _)| inf.cause).collect();
            causes.sort();
            causes.dedup();
            let mut key = anchor_id.to_bytes().to_vec();
            for c in &causes {
                key.extend_from_slice(&c.to_bytes());
            }
            let id = Id::v5(Id::from_name("resolution.manifestation"), &key);
            let relation = Relation::ManifestationOf {
                causes: causes.clone(),
                reason,
            };
            out.push(Manifested {
                id,
                causes,
                relation,
                outcome,
            });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 6. Generalize
// ---------------------------------------------------------------------------

/// Summarize a collection of fine [`Body`] extents into a single coarse [`Region`] envelope.
pub fn generalize_envelope(
    k: &dyn SpatialKernel,
    bodies: &[Body],
) -> Result<Option<Region>, String> {
    let polys: Vec<Geometry> = bodies
        .iter()
        .filter_map(|b| polygon(b.geometry.clone()))
        .collect();
    if polys.is_empty() {
        return Ok(None);
    }
    Ok(k.union_all(&polys)?.and_then(polygon).map(Region::new))
}

/// Summarize weighted fine occurrences into a coarse [`Locus`] with RMS spread as `uncertainty_m`.
pub fn generalize_locus(weighted_points: &[(Point, f64)]) -> Option<Locus> {
    let mut sum_w = 0.0f64;
    let mut cx = 0.0f64;
    let mut cy = 0.0f64;
    for &(p, w) in weighted_points {
        if w.is_finite() && w > 0. {
            sum_w += w;
            cx += p[0] * w;
            cy += p[1] * w;
        }
    }
    if sum_w <= 0. {
        return None;
    }
    let center = [cx / sum_w, cy / sum_w];
    let mut var = 0.0f64;
    for &(p, w) in weighted_points {
        if w.is_finite() && w > 0. {
            var += w * ((p[0] - center[0]).powi(2) + (p[1] - center[1]).powi(2));
        }
    }
    let rms = (var / sum_w).sqrt();
    Some(if rms > 1e-6 {
        Locus::within(center, rms)
    } else {
        Locus::exact(center)
    })
}
