//! Four manifold organizers for progressive geographic discovery:
//! 1. [`organize_along_course`] — multi-window `PrefixProfile` contrast + substrate/modifier step +
//!    recovery-gap grouping along 1D curves and corridors (waterfalls, cataracts, rapids, canyon
//!    narrows, riparian galleries, littoral cliff/beach cells, mountain passes).
//! 2. [`organize_on_network`] — fracture/tributary junction boost + anisotropic elliptical spacing
//!    and collinear chain clustering (flank vents, fissure rows, ore lodes, springs).
//! 3. [`organize_patches_and_margins`] — world-warped `forming` regimes (`DominantMargins`,
//!    `InterfaceClusters`, `SillDelineatedBasin`) with zero uniform polka-dot scatter.
//! 4. [`organize_interface_sites`] — dual-manifold opposing-bank/constriction relational pairing
//!    (crossings, bridges, fords, ferry landings, mountain passes).
use super::runner::{sample_line_fraction, slice_line_fraction, Occupied};
use crate::{
    chance::Chance,
    detail::DetailMap,
    forming::{
        form, level, shore, without_specks, Contour, Edge, Extent, Ground, Scattered, Seed, Style,
        Swell,
    },
    spatial::{trace_paths, xy, Point},
    store::geometry_bounds,
};
use atlas_hpc::PrefixProfile;
use atlas_map::{
    spatial::{Overlay, SpatialKernel},
    Geometry, Id, Position,
};

// ---------------------------------------------------------------------------
// 1. 1D Course & Corridor Organizer (`organize_along_course`)
// ---------------------------------------------------------------------------

/// Physical scalar and modifier reading at one sampled station along a 1D curve or corridor.
#[derive(Clone, Copy, Debug)]
pub struct CourseStationSample {
    /// Monotonically or locally varying scalar profile along the curve (e.g. elevation, relief,
    /// cliff height, canopy cover, route toll).
    pub value: f64,
    /// Normalized local substrate/habitat/competence modifier in `[0, 1]` whose transition across
    /// `short_window_m` amplifies impulse detection (e.g. hard caprock over weaker bed, ecotone step).
    pub modifier: f64,
    /// Local physical carrier width in metres.
    pub width_m: f64,
}

/// 1D longitudinal regime classified by multi-window profile contrast and modifier transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CourseRegime {
    /// Sharp localized impulse or step at a discrete locus (`Point` geometry; e.g. single waterfall,
    /// pass saddle, fault offset, sea arch).
    LocalizedImpulse,
    /// Multi-peak compound complex grouped across short recovery gaps (`LineString` slice +
    /// constituent [`CourseImpulse`]s; e.g. stepped cataract, switchback series, headland-and-cove chain).
    SteppedCluster,
    /// Sustained elevated-rate span without a sharp isolated step (`LineString` slice; e.g.
    /// continuous rapids, canyon narrows, riparian gallery corridor, sea-cliff stretch).
    SustainedSpan,
}

/// One constituent peak inside an organized [`CourseSegment`] (used directly for `PartOf`
/// sub-feature decomposition or multi-step terrain shaping).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CourseImpulse {
    pub frac: f64,
    pub point: Point,
    pub tangent: Point,
    pub impulse: f64,
    pub modifier: f64,
    pub width_m: f64,
}

/// An organized segment or localized anomaly discovered along a 1D course.
#[derive(Clone, Debug)]
pub struct CourseSegment {
    pub course_id: Id,
    pub regime: CourseRegime,
    pub start_frac: f64,
    pub end_frac: f64,
    pub center: Point,
    pub tangent: Point,
    pub geometry: Geometry,
    pub total_change: f64,
    pub length_m: f64,
    pub mean_rate: f64,
    pub peak_contrast: f64,
    pub modifier_delta: f64,
    pub width_m: f64,
    pub impulses: Vec<CourseImpulse>,
}

/// Parameters controlling [`organize_along_course`], derived continuously from `ScaleContext`.
#[derive(Clone, Copy, Debug)]
pub struct CourseOrganizeSpec {
    pub station_step_m: f64,
    pub short_window_m: f64,
    pub background_window_m: f64,
    /// Minimum positive scalar change within `short_window_m` for a discrete impulse peak.
    pub min_impulse: f64,
    /// Minimum sustained rate (`change / m`) within `short_window_m` for a [`CourseRegime::SustainedSpan`].
    pub min_sustained_rate: f64,
    /// `PrefixProfile::grade_contrast` ratio above which a break qualifies as a discrete impulse.
    pub impulse_contrast: f64,
    /// Contrast boost applied to positive upstream-to-downstream `modifier` transitions.
    pub modifier_step_weight: f64,
    /// Maximum quiet-ground distance in metres across which adjacent active stations group into one complex.
    pub recovery_gap_m: f64,
    /// Minimum separation in metres between distinct emitted segments along the same course.
    pub min_separation_m: f64,
}

/// Organize longitudinal anomalies and regime spans along `course` using O(1) [`PrefixProfile`]
/// window queries, short-vs-background contrast, modifier transitions, and recovery-gap grouping.
pub fn organize_along_course(
    course_id: Id,
    course: &Geometry,
    profile: &mut PrefixProfile,
    occupied: &Occupied,
    spec: &CourseOrganizeSpec,
    sample_station: &dyn Fn(Point, f64) -> Result<CourseStationSample, String>,
) -> Result<Vec<CourseSegment>, String> {
    let total_m = polyline_length_m(course);
    let step_m = spec.station_step_m.max(2.);
    if total_m < step_m * 1.5 {
        return Ok(Vec::new());
    }
    let count = ((total_m / step_m).ceil() as usize + 1).max(3);
    let mut arc_m = Vec::with_capacity(count);
    let mut values = Vec::with_capacity(count);
    let mut pts = Vec::with_capacity(count);
    let mut tans = Vec::with_capacity(count);
    let mut modifiers = Vec::with_capacity(count);
    let mut widths = Vec::with_capacity(count);

    for i in 0..count {
        let frac = (i as f64 / (count - 1) as f64).clamp(0., 1.);
        let Some((pt, tan)) = sample_line_fraction(course, frac) else {
            continue;
        };
        let s_m = frac * total_m;
        let reading = sample_station(pt, frac)?;
        arc_m.push(s_m);
        values.push(reading.value);
        pts.push(pt);
        tans.push(tan);
        modifiers.push(reading.modifier.clamp(0., 1.));
        widths.push(reading.width_m.max(0.));
    }
    if arc_m.len() < 3 {
        return Ok(Vec::new());
    }

    profile.rebuild(&arc_m, &values);
    let n = profile.len();
    let short_w = spec.short_window_m.max(step_m);
    let bg_w = spec.background_window_m.max(short_w * 3.);

    #[derive(Clone, Copy)]
    struct ActiveStation {
        idx: usize,
        s_m: f64,
        short_change: f64,
        short_rate: f64,
        contrast: f64,
        modifier_delta: f64,
        is_impulse: bool,
    }

    let look_steps = ((0.5 * short_w / step_m).ceil() as usize).max(1);
    let mut active: Vec<ActiveStation> = Vec::new();
    for i in 0..n {
        let s_m = profile.arc_at(i);
        let frac = (s_m / total_m).clamp(0., 1.);
        if occupied.blocks_course(course_id, frac, frac) {
            continue;
        }
        let lo = (s_m - 0.5 * short_w).max(0.);
        let hi = (s_m + 0.5 * short_w).min(total_m);
        let short_change = profile.positive_drop(lo, hi);
        let short_rate = profile.mean_grade(lo, hi);
        let contrast = profile.grade_contrast(s_m, short_w, bg_w);
        let up_m = modifiers[i.saturating_sub(look_steps)];
        let dn_m = modifiers[(i + look_steps).min(n - 1)];
        let modifier_delta = (up_m - dn_m).max(0.);
        let effective_contrast = contrast + spec.modifier_step_weight * modifier_delta * 3.0;
        let is_impulse =
            short_change >= spec.min_impulse && effective_contrast >= spec.impulse_contrast;
        let is_active = is_impulse
            || (short_rate >= spec.min_sustained_rate && short_change >= 0.45 * spec.min_impulse);
        if is_active {
            active.push(ActiveStation {
                idx: i,
                s_m,
                short_change,
                short_rate,
                contrast: effective_contrast,
                modifier_delta,
                is_impulse,
            });
        }
    }
    if active.is_empty() {
        return Ok(Vec::new());
    }

    // Group active stations across recovery gaps <= `spec.recovery_gap_m`, bounded to a physical
    // cluster span so an entire mountain-flank or coast does not merge into one mega-feature.
    let gap_limit = spec.recovery_gap_m.max(step_m * 1.5);
    let max_group_span = (spec.background_window_m * 1.4).max(short_w * 5.0);
    let mut groups: Vec<Vec<ActiveStation>> = Vec::new();
    for st in active {
        if let Some(last_group) = groups.last_mut() {
            let first_s = last_group.first().map_or(st.s_m, |p| p.s_m);
            let prev_s = last_group.last().map_or(st.s_m, |p| p.s_m);
            if st.s_m - prev_s <= gap_limit && st.s_m - first_s <= max_group_span {
                last_group.push(st);
                continue;
            }
        }
        groups.push(vec![st]);
    }

    let mut raw_segments: Vec<CourseSegment> = Vec::with_capacity(groups.len());
    for group in groups {
        let first_s = (group[0].s_m - 0.5 * step_m).max(0.);
        let last_s = (group[group.len() - 1].s_m + 0.5 * step_m).min(total_m);
        let span_m = (last_s - first_s).max(step_m);
        let total_change = profile
            .positive_drop(first_s, last_s)
            .max(group.iter().map(|g| g.short_change).fold(0., f64::max));
        let mean_rate =
            (total_change / span_m).max(group.iter().map(|g| g.short_rate).fold(0., f64::max));
        let peak_station = group
            .iter()
            .copied()
            .max_by(|a, b| {
                (a.short_change * a.contrast.max(0.5))
                    .total_cmp(&(b.short_change * b.contrast.max(0.5)))
            })
            .unwrap_or(group[0]);
        let peak_contrast = group.iter().map(|g| g.contrast).fold(0., f64::max);
        let max_mod_delta = group.iter().map(|g| g.modifier_delta).fold(0., f64::max);
        let mean_width = group.iter().map(|g| widths[g.idx]).sum::<f64>() / (group.len() as f64);

        // Extract distinct local impulse peaks inside the group separated by >= short_w.
        let mut peaks: Vec<ActiveStation> = Vec::new();
        for st in group.iter().copied().filter(|g| g.is_impulse) {
            if let Some(prev) = peaks.last_mut() {
                if st.s_m - prev.s_m < short_w {
                    if st.short_change * st.contrast > prev.short_change * prev.contrast {
                        *prev = st;
                    }
                    continue;
                }
            }
            peaks.push(st);
        }

        let regime = if peaks.len() >= 2
            || (peaks.len() == 1 && span_m >= short_w * 4.5 && mean_width >= short_w * 0.5)
        {
            CourseRegime::SteppedCluster
        } else if !peaks.is_empty() {
            CourseRegime::LocalizedImpulse
        } else {
            CourseRegime::SustainedSpan
        };

        let impulses: Vec<CourseImpulse> =
            if regime == CourseRegime::SteppedCluster && peaks.len() < 2 {
                let step_count = ((total_change / 10.).round() as usize).clamp(2, 6);
                (0..step_count)
                    .filter_map(|k| {
                        let u = (k as f64 + 0.5) / step_count as f64;
                        let s = first_s + span_m * u;
                        let frac = (s / total_m).clamp(0., 1.);
                        let (pt, tan) = sample_line_fraction(course, frac)?;
                        let near_idx = ((frac * (n - 1) as f64).round() as usize).min(n - 1);
                        Some(CourseImpulse {
                            frac,
                            point: pt,
                            tangent: tan,
                            impulse: (total_change / step_count as f64).max(1.5),
                            modifier: modifiers[near_idx],
                            width_m: mean_width,
                        })
                    })
                    .collect()
            } else {
                peaks
                    .iter()
                    .map(|l| CourseImpulse {
                        frac: (l.s_m / total_m).clamp(0., 1.),
                        point: pts[l.idx],
                        tangent: tans[l.idx],
                        impulse: l.short_change.max(1.5),
                        modifier: modifiers[l.idx],
                        width_m: widths[l.idx],
                    })
                    .collect()
            };

        let (start_frac, end_frac, geometry, center, tangent) = match regime {
            CourseRegime::LocalizedImpulse => {
                let frac = (peak_station.s_m / total_m).clamp(0., 1.);
                let pt = pts[peak_station.idx];
                let tan = tans[peak_station.idx];
                (
                    frac,
                    frac,
                    Geometry::Point {
                        coordinates: Position::XY(pt),
                    },
                    pt,
                    tan,
                )
            }
            CourseRegime::SteppedCluster | CourseRegime::SustainedSpan => {
                let sf = (first_s / total_m).clamp(0., 1.);
                let ef = (last_s / total_m).clamp(sf, 1.);
                let geom = slice_line_fraction(course, sf, ef).unwrap_or(Geometry::Point {
                    coordinates: Position::XY(pts[peak_station.idx]),
                });
                let mid_frac = 0.5 * (sf + ef);
                let (mid_pt, mid_tan) = sample_line_fraction(course, mid_frac)
                    .unwrap_or((pts[peak_station.idx], tans[peak_station.idx]));
                (sf, ef, geom, mid_pt, mid_tan)
            }
        };

        raw_segments.push(CourseSegment {
            course_id,
            regime,
            start_frac,
            end_frac,
            center,
            tangent,
            geometry,
            total_change,
            length_m: span_m,
            mean_rate,
            peak_contrast,
            modifier_delta: max_mod_delta,
            width_m: mean_width,
            impulses,
        });
    }

    // Enforce `min_separation_m` along the course by keeping stronger segments first (never capped at 1!).
    let mut order: Vec<usize> = (0..raw_segments.len()).collect();
    order.sort_by(|&a, &b| {
        let sa = raw_segments[a].total_change * raw_segments[a].peak_contrast.max(0.5);
        let sb = raw_segments[b].total_change * raw_segments[b].peak_contrast.max(0.5);
        sb.total_cmp(&sa)
    });
    let sep_frac = (spec.min_separation_m.max(0.) / total_m).clamp(0., 1.);
    let mut kept_indices: Vec<usize> = Vec::new();
    for idx in order {
        let cand = &raw_segments[idx];
        let clashes = kept_indices.iter().any(|&k| {
            let existing = &raw_segments[k];
            cand.start_frac <= existing.end_frac + sep_frac
                && cand.end_frac + sep_frac >= existing.start_frac
        });
        if !clashes {
            kept_indices.push(idx);
        }
    }
    kept_indices.sort_unstable();
    Ok(kept_indices
        .into_iter()
        .map(|i| raw_segments[i].clone())
        .collect())
}

fn polyline_length_m(line: &Geometry) -> f64 {
    trace_paths(line)
        .into_iter()
        .map(|path| {
            path.windows(2)
                .map(|w| {
                    let a = xy(w[0]);
                    let b = xy(w[1]);
                    (b[0] - a[0]).hypot(b[1] - a[1])
                })
                .sum::<f64>()
        })
        .fold(0., f64::max)
}

// ---------------------------------------------------------------------------
// 2. Network & Fracture Organizer (`organize_on_network`)
// ---------------------------------------------------------------------------

/// One linear segment of a fracture, fault, ridge, or tributary network.
#[derive(Clone, Debug)]
pub struct NetworkSegment {
    pub id: Id,
    pub points: Vec<Point>,
    pub weight: f64,
}

/// An organized site localized on a network with local strike alignment.
#[derive(Clone, Copy, Debug)]
pub struct NetworkSite {
    pub segment_id: Id,
    pub point: Point,
    pub strike: Point,
    pub frac: f64,
    pub score: f64,
    pub at_junction: bool,
    pub cluster_index: usize,
}

/// Collinear or junction-linked chain of [`NetworkSite`]s (e.g. fissure vent row, lode vein).
#[derive(Clone, Debug)]
pub struct NetworkCluster {
    pub members: Vec<usize>,
    pub axis: Geometry,
    pub total_score: f64,
}

/// Output of [`organize_on_network`].
#[derive(Clone, Debug)]
pub struct NetworkOrganization {
    pub sites: Vec<NetworkSite>,
    pub clusters: Vec<NetworkCluster>,
}

/// Parameters controlling [`organize_on_network`].
#[derive(Clone, Copy, Debug)]
pub struct NetworkOrganizeSpec {
    pub seed: u64,
    pub purpose: &'static str,
    pub sample_step_m: f64,
    /// Minimum separation along segment strike (`a` of the anisotropic exclusion ellipse).
    pub along_strike_spacing_m: f64,
    /// Minimum separation perpendicular to strike (`b` of the anisotropic exclusion ellipse).
    pub cross_strike_spacing_m: f64,
    /// Score multiplier added at multi-segment intersections / triple junctions.
    pub junction_boost: f64,
    pub min_score: f64,
}

/// Localize sites along a fracture/tributary network with junction boosting, anisotropic
/// along-strike vs cross-strike competition (allowing aligned flank-vent rows without circular
/// cookie-cutter holes), and collinear cluster extraction.
pub fn organize_on_network(
    network: &[NetworkSegment],
    occupied: &Occupied,
    spec: &NetworkOrganizeSpec,
    suitability: &dyn Fn(Point, Point) -> Result<f64, String>,
) -> Result<NetworkOrganization, String> {
    if network.is_empty() {
        return Ok(NetworkOrganization {
            sites: Vec::new(),
            clusters: Vec::new(),
        });
    }
    let step_m = spec.sample_step_m.max(2.);
    let junction_radius = 2.0 * step_m;

    // Collect endpoints to detect multi-branch network junctions.
    let mut endpoints: Vec<(Id, Point)> = Vec::with_capacity(network.len() * 2);
    for seg in network {
        if let (Some(&first), Some(&last)) = (seg.points.first(), seg.points.last()) {
            endpoints.push((seg.id, first));
            if last != first {
                endpoints.push((seg.id, last));
            }
        }
    }

    let roll = Chance::for_seed(spec.seed, spec.purpose);
    let swell_m = spec
        .along_strike_spacing_m
        .max(spec.cross_strike_spacing_m)
        .max(step_m * 2.);
    let modulation = roll.noise(swell_m, 3);

    #[derive(Clone, Copy)]
    struct RawNode {
        segment_id: Id,
        point: Point,
        strike: Point,
        frac: f64,
        score: f64,
        at_junction: bool,
    }

    let mut proposals: Vec<RawNode> = Vec::new();
    for seg in network {
        if seg.points.len() < 2 || seg.weight <= 0. {
            continue;
        }
        let geom = Geometry::LineString {
            coordinates: seg.points.iter().copied().map(Position::XY).collect(),
        };
        let len_m = polyline_length_m(&geom);
        if len_m <= 1e-3 {
            continue;
        }
        let samples = ((len_m / step_m).ceil() as usize + 1).max(2);
        for i in 0..samples {
            let frac = (i as f64 / (samples - 1) as f64).clamp(0., 1.);
            let Some((pt, strike)) = sample_line_fraction(&geom, frac) else {
                continue;
            };
            if occupied.blocks_point(pt, 0.5 * spec.along_strike_spacing_m) {
                continue;
            }
            let base = suitability(pt, strike)?;
            if base <= 0. {
                continue;
            }
            let neighbor_branches = endpoints
                .iter()
                .filter(|&&(oid, ep)| {
                    oid != seg.id && (ep[0] - pt[0]).hypot(ep[1] - pt[1]) <= junction_radius
                })
                .count();
            let at_junction = neighbor_branches > 0;
            let j_mult = 1. + spec.junction_boost.max(0.) * (neighbor_branches.min(3) as f64);
            let n_mult = (1. + 0.25 * modulation.signed(pt)).max(0.25);
            let score = base * seg.weight * j_mult * n_mult;
            if score >= spec.min_score {
                proposals.push(RawNode {
                    segment_id: seg.id,
                    point: pt,
                    strike,
                    frac,
                    score,
                    at_junction,
                });
            }
        }
    }

    proposals.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.segment_id.cmp(&b.segment_id))
    });

    let along_r = spec.along_strike_spacing_m.max(1.);
    let cross_r = spec.cross_strike_spacing_m.max(1.);
    let mut chosen: Vec<RawNode> = Vec::new();
    for cand in proposals {
        let blocked = chosen.iter().any(|existing| {
            let dx = cand.point[0] - existing.point[0];
            let dy = cand.point[1] - existing.point[1];
            let d_along = dx * existing.strike[0] + dy * existing.strike[1];
            let d_cross = -dx * existing.strike[1] + dy * existing.strike[0];
            let norm2 = (d_along / along_r).powi(2) + (d_cross / cross_r).powi(2);
            norm2 < 1.0
        });
        if !blocked {
            chosen.push(cand);
        }
    }

    // Group strike-aligned neighbors within `2.4 * along_r` into fissure/lode clusters.
    let link_along = 2.4 * along_r;
    let link_cross = 0.65 * cross_r;
    let mut parent: Vec<usize> = (0..chosen.len()).collect();
    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    for i in 0..chosen.len() {
        for j in (i + 1)..chosen.len() {
            let dx = chosen[j].point[0] - chosen[i].point[0];
            let dy = chosen[j].point[1] - chosen[i].point[1];
            let align = (chosen[i].strike[0] * chosen[j].strike[0]
                + chosen[i].strike[1] * chosen[j].strike[1])
                .abs();
            if align < 0.75 {
                continue;
            }
            let d_along = (dx * chosen[i].strike[0] + dy * chosen[i].strike[1]).abs();
            let d_cross = (-dx * chosen[i].strike[1] + dy * chosen[i].strike[0]).abs();
            if d_along <= link_along && d_cross <= link_cross {
                let (ra, rb) = (find(&mut parent, i), find(&mut parent, j));
                if ra != rb {
                    parent[rb] = ra;
                }
            }
        }
    }

    let mut by_root: std::collections::BTreeMap<usize, Vec<usize>> =
        std::collections::BTreeMap::new();
    for i in 0..chosen.len() {
        by_root.entry(find(&mut parent, i)).or_default().push(i);
    }

    let mut sites: Vec<NetworkSite> = chosen
        .iter()
        .map(|c| NetworkSite {
            segment_id: c.segment_id,
            point: c.point,
            strike: c.strike,
            frac: c.frac,
            score: c.score,
            at_junction: c.at_junction,
            cluster_index: 0,
        })
        .collect();
    let mut clusters = Vec::with_capacity(by_root.len());
    for (cidx, (_, mut members)) in by_root.into_iter().enumerate() {
        let ref_strike = sites[members[0]].strike;
        let ref_pt = sites[members[0]].point;
        members.sort_by(|&a, &b| {
            let pa = (sites[a].point[0] - ref_pt[0]) * ref_strike[0]
                + (sites[a].point[1] - ref_pt[1]) * ref_strike[1];
            let pb = (sites[b].point[0] - ref_pt[0]) * ref_strike[0]
                + (sites[b].point[1] - ref_pt[1]) * ref_strike[1];
            pa.total_cmp(&pb)
        });
        for &m in &members {
            sites[m].cluster_index = cidx;
        }
        let axis = if members.len() == 1 {
            Geometry::Point {
                coordinates: Position::XY(sites[members[0]].point),
            }
        } else {
            Geometry::LineString {
                coordinates: members
                    .iter()
                    .map(|&m| Position::XY(sites[m].point))
                    .collect(),
            }
        };
        let total_score = members.iter().map(|&m| sites[m].score).sum();
        clusters.push(NetworkCluster {
            members,
            axis,
            total_score,
        });
    }

    Ok(NetworkOrganization { sites, clusters })
}

// ---------------------------------------------------------------------------
// 3. 2D Patch & Margin Organizer (`organize_patches_and_margins`)
// ---------------------------------------------------------------------------

/// Spatial distribution regime for areal patches and boundary margins, avoiding uniform
/// grid/Poisson scatter in favor of world-warped `forming` fronts and contours.
#[derive(Clone, Copy, Debug)]
pub enum DistributionRegime {
    /// A few dominant, irregular margin-hugging lobes (`forming::shore` + budgeted `forming::form`)
    /// leaving `open_gap_share` of the margin free rather than ringing the entire perimeter.
    DominantMargins {
        margin_band_m: f64,
        open_gap_share: f64,
        lobe_spacing_m: f64,
    },
    /// Small interface-anchored clusters grown over favoured ground (`Extent::Budget`).
    InterfaceClusters {
        band_m: f64,
        cluster_spacing_m: f64,
        patch_km2: f64,
    },
    /// Continuous contour-delineated basin or thresholded habitat (`forming::level`).
    SillDelineatedBasin { threshold: f64, above: bool },
}

/// Configuration for [`organize_patches_and_margins`].
#[derive(Clone, Copy)]
pub struct PatchOrganizeSpec<'a> {
    pub seed: u64,
    pub purpose: &'a str,
    pub mesh_m: f64,
    pub detail: Option<&'a DetailMap>,
    pub min_suitability: f64,
}

/// One world-warped areal patch produced by [`organize_patches_and_margins`].
#[derive(Clone, Debug)]
pub struct OrganizedPatch {
    pub geometry: Geometry,
    pub seed_point: Point,
    pub area_km2: f64,
    pub mean_suitability: f64,
}

/// Organize 2D patches or margin lobes over `host_area` via `crate::forming` fronts and contours.
pub fn organize_patches_and_margins(
    kernel: &dyn SpatialKernel,
    host_area: &Geometry,
    regime: DistributionRegime,
    spec: &PatchOrganizeSpec<'_>,
    suitability: &dyn Fn(Point) -> Result<f64, String>,
) -> Result<Vec<OrganizedPatch>, String> {
    let mesh_m = spec.mesh_m.max(4.);
    let edge = match spec.detail {
        Some(dm) => Edge::of_detail(spec.seed, spec.purpose, dm),
        None => Edge::of_map(spec.seed, spec.purpose, mesh_m),
    };

    match regime {
        DistributionRegime::SillDelineatedBasin { threshold, above } => {
            let contour = Contour {
                level: threshold,
                above,
                mesh_m,
            };
            let Some(raw) = level(kernel, host_area, &|p| suitability(p), contour, &edge)? else {
                return Ok(Vec::new());
            };
            let Some(cleaned) = without_specks(raw, mesh_m) else {
                return Ok(Vec::new());
            };
            collect_polygon_parts(kernel, &cleaned, suitability)
        }
        DistributionRegime::DominantMargins {
            margin_band_m,
            open_gap_share,
            lobe_spacing_m,
        } => {
            let band_m = margin_band_m.max(mesh_m);
            let Some(band_area) = shore(kernel, host_area, &|_, _| band_m, true, &edge)? else {
                return Ok(Vec::new());
            };
            let band_km2 = (kernel.area(&band_area)? / 1e6).max(1e-6);
            let spacing_km = (lobe_spacing_m.max(band_m * 1.5)) / 1_000.;
            let seed_cell_km2 = (spacing_km * spacing_km).max(band_km2 * 0.15);
            let fill_share = (1. - open_gap_share.clamp(0.1, 0.85)).clamp(0.15, 0.9);
            let expected_lobes = (band_km2 / seed_cell_km2).ceil().max(1.);
            let per_lobe_km2 = (band_km2 * fill_share / expected_lobes).max(1e-4);

            grow_budgeted_patches(
                kernel,
                &band_area,
                PatchGrowthBudget {
                    scatter_km2: seed_cell_km2,
                    target_km2: per_lobe_km2,
                    reach_m: lobe_spacing_m.max(band_m) * 1.6,
                },
                spec,
                suitability,
            )
        }
        DistributionRegime::InterfaceClusters {
            band_m,
            cluster_spacing_m,
            patch_km2,
        } => {
            let work_area = if band_m > 0. {
                let Some(s) = shore(kernel, host_area, &|_, _| band_m.max(mesh_m), true, &edge)?
                else {
                    return Ok(Vec::new());
                };
                s
            } else {
                host_area.clone()
            };
            let spacing_km = (cluster_spacing_m.max(mesh_m * 2.)) / 1_000.;
            let scatter_km2 = (spacing_km * spacing_km).max(1e-4);
            grow_budgeted_patches(
                kernel,
                &work_area,
                PatchGrowthBudget {
                    scatter_km2,
                    target_km2: patch_km2.max(1e-5),
                    reach_m: cluster_spacing_m.max(mesh_m * 2.),
                },
                spec,
                suitability,
            )
        }
    }
}

#[derive(Clone, Copy)]
struct PatchGrowthBudget {
    scatter_km2: f64,
    target_km2: f64,
    reach_m: f64,
}

fn grow_budgeted_patches(
    kernel: &dyn SpatialKernel,
    work_area: &Geometry,
    budget: PatchGrowthBudget,
    spec: &PatchOrganizeSpec<'_>,
    suitability: &dyn Fn(Point) -> Result<f64, String>,
) -> Result<Vec<OrganizedPatch>, String> {
    let mesh_m = spec.mesh_m.max(4.);
    let b = geometry_bounds(work_area);
    // Probe candidate seed sites on a world-jittered coarse grid so each seed gets an explicit `km2` budget.
    let step = (budget.scatter_km2.sqrt() * 1_000.).max(mesh_m * 2.);
    let roll = Chance::for_seed(spec.seed, spec.purpose);
    let mask = kernel.prepare_area(work_area)?;
    let nx = (((b.2 - b.0) / step).ceil() as usize).clamp(1, 96);
    let ny = (((b.3 - b.1) / step).ceil() as usize).clamp(1, 96);
    let mut candidates: Vec<(Point, f64)> = Vec::new();
    for iy in 0..ny {
        for ix in 0..nx {
            let cell_roll = roll.about(&[(ix as u32) as u8, (iy as u32) as u8]);
            let jx = cell_roll.between([1., 1.], [0.18, 0.82]);
            let jy = cell_roll.between([2., 1.], [0.18, 0.82]);
            let p = [b.0 + (ix as f64 + jx) * step, b.1 + (iy as f64 + jy) * step];
            if !mask.covers(&Geometry::Point {
                coordinates: Position::XY(p),
            })? {
                continue;
            }
            let s = suitability(p)?;
            if s >= spec.min_suitability {
                candidates.push((p, s));
            }
        }
    }
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
    let min_sep = 0.65 * step;
    let mut seeds: Vec<Seed> = Vec::new();
    for (pt, s) in candidates {
        if seeds
            .iter()
            .any(|existing| (existing.at[0] - pt[0]).hypot(existing.at[1] - pt[1]) < min_sep)
        {
            continue;
        }
        seeds.push(Seed {
            at: pt,
            cause: None,
            km2: budget.target_km2 * (0.65 + 0.7 * s.clamp(0., 1.5)),
            reach_m: budget.reach_m,
        });
    }

    let style = Style {
        purpose: spec.purpose,
        seed: spec.seed,
        mesh_m,
        detail: spec.detail,
        sample: &|p: Point| suitability(p),
        favour: &|&v: &f64| {
            if v < spec.min_suitability * 0.6 {
                0.
            } else {
                v.clamp(0.05, 1.)
            }
        },
        toll: &|_: &f64, _: &f64| 0.,
        drag: None,
        seeds,
        scattered: None::<Scattered>,
        extent: Extent::Budget,
        pace: Swell {
            strength: 0.45,
            scale_m: (mesh_m * 6.).max(40.),
        },
        warp: Swell {
            strength: (mesh_m * 1.35).max(3.),
            scale_m: (mesh_m * 6.).max(24.),
        },
    };
    let ground = Ground {
        area: work_area,
        parts: &[],
    };
    let places = form(kernel, &ground, &style)?;
    let mut out = Vec::with_capacity(places.len());
    for place in places {
        if place.km2 <= 0. {
            continue;
        }
        let s = suitability(place.seed)?.max(spec.min_suitability);
        out.push(OrganizedPatch {
            geometry: place.geometry,
            seed_point: place.seed,
            area_km2: place.km2,
            mean_suitability: s,
        });
    }
    Ok(out)
}

fn collect_polygon_parts(
    kernel: &dyn SpatialKernel,
    geom: &Geometry,
    suitability: &dyn Fn(Point) -> Result<f64, String>,
) -> Result<Vec<OrganizedPatch>, String> {
    let mut out = Vec::new();
    for part in atlas_map::regions::parts(geom) {
        let area_m2 = kernel.area(&part)?;
        if area_m2 <= 0. {
            continue;
        }
        let b = geometry_bounds(&part);
        let center = [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)];
        let s = suitability(center)?;
        out.push(OrganizedPatch {
            geometry: part,
            seed_point: center,
            area_km2: area_m2 / 1e6,
            mean_suitability: s,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 4. Dual-Manifold Interface Organizer (`organize_interface_sites`)
// ---------------------------------------------------------------------------

/// Geometric reading passed to the caller's relational evaluator at one station along an interface.
#[derive(Clone, Copy, Debug)]
pub struct InterfaceProbe {
    pub center: Point,
    pub tangent: Point,
    pub course_frac: f64,
    pub left_anchor: Point,
    pub right_anchor: Point,
    pub span_m: f64,
}

/// An organized relational site (bridge, ford, ferry landing, pass, canal lock) pairing
/// opposing banks or terrace approaches across a primary course.
#[derive(Clone, Debug)]
pub struct InterfaceSite {
    pub center: Point,
    pub tangent: Point,
    pub course_frac: f64,
    pub left_anchor: Point,
    pub right_anchor: Point,
    pub span_m: f64,
    pub axis: Geometry,
    pub score: f64,
}

/// Configuration for [`organize_interface_sites`].
pub struct InterfaceOrganizeSpec<'a> {
    pub sample_step_m: f64,
    pub min_spacing_m: f64,
    pub min_score: f64,
    pub default_width_m: f64,
    /// Optional channel/gap polygon (e.g. `channel-surface`) used to measure exact local bank-to-bank width.
    pub channel_surface: Option<&'a Geometry>,
    /// Optional width callback `(point, course_frac) -> width_m` when `channel_surface` is absent.
    pub width_at: Option<&'a dyn Fn(Point, f64) -> f64>,
}

/// Organize dual-manifold interface sites (fords, bridges, landings, passes) where opposing
/// approaches meet across narrow, firm constrictions of `primary_course`.
pub fn organize_interface_sites(
    kernel: &dyn SpatialKernel,
    primary_course: &Geometry,
    occupied: &Occupied,
    spec: &InterfaceOrganizeSpec<'_>,
    evaluate_pair: &dyn Fn(InterfaceProbe) -> Result<f64, String>,
) -> Result<Vec<InterfaceSite>, String> {
    let total_m = polyline_length_m(primary_course);
    let step_m = spec.sample_step_m.max(2.);
    if total_m < step_m {
        return Ok(Vec::new());
    }
    let samples = ((total_m / step_m).ceil() as usize + 1).max(2);
    let mut candidates: Vec<InterfaceSite> = Vec::new();

    for i in 0..samples {
        let frac = (i as f64 / (samples - 1) as f64).clamp(0., 1.);
        let Some((center, tangent)) = sample_line_fraction(primary_course, frac) else {
            continue;
        };
        if occupied.blocks_point(center, 0.5 * spec.min_spacing_m) {
            continue;
        }
        let normal = [-tangent[1], tangent[0]];
        let est_width = spec
            .width_at
            .map_or(spec.default_width_m, |f| f(center, frac))
            .max(2.);
        let (left_anchor, right_anchor, span_m) =
            measure_transverse_span(kernel, center, normal, est_width, spec.channel_surface)?;
        let probe = InterfaceProbe {
            center,
            tangent,
            course_frac: frac,
            left_anchor,
            right_anchor,
            span_m,
        };
        let score = evaluate_pair(probe)?;
        if score >= spec.min_score {
            candidates.push(InterfaceSite {
                center,
                tangent,
                course_frac: frac,
                left_anchor,
                right_anchor,
                span_m,
                axis: Geometry::LineString {
                    coordinates: vec![Position::XY(left_anchor), Position::XY(right_anchor)],
                },
                score,
            });
        }
    }

    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    let min_sep = spec.min_spacing_m.max(step_m);
    let mut chosen: Vec<InterfaceSite> = Vec::new();
    for cand in candidates {
        let clashes = chosen
            .iter()
            .any(|c| (c.center[0] - cand.center[0]).hypot(c.center[1] - cand.center[1]) < min_sep);
        if !clashes {
            chosen.push(cand);
        }
    }
    chosen.sort_by(|a, b| a.course_frac.total_cmp(&b.course_frac));
    Ok(chosen)
}

fn measure_transverse_span(
    kernel: &dyn SpatialKernel,
    center: Point,
    normal: Point,
    est_width: f64,
    channel_surface: Option<&Geometry>,
) -> Result<(Point, Point, f64), String> {
    let reach = (est_width * 2.2).max(8.);
    let p_left = [center[0] + normal[0] * reach, center[1] + normal[1] * reach];
    let p_right = [center[0] - normal[0] * reach, center[1] - normal[1] * reach];
    if let Some(surface) = channel_surface {
        let probe_line = Geometry::LineString {
            coordinates: vec![Position::XY(p_right), Position::XY(p_left)],
        };
        if let Some(clipped) = kernel.overlay(&probe_line, surface, Overlay::Intersection)? {
            for seg in trace_paths(&clipped) {
                if seg.len() >= 2 {
                    let a = xy(seg[0]);
                    let b = xy(*seg.last().unwrap());
                    let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
                    if (mid[0] - center[0]).hypot(mid[1] - center[1]) <= est_width * 1.5 {
                        let span = (b[0] - a[0]).hypot(b[1] - a[1]).max(1.);
                        return Ok((b, a, span));
                    }
                }
            }
        }
    }
    let half = 0.5 * est_width;
    let left = [center[0] + normal[0] * half, center[1] + normal[1] * half];
    let right = [center[0] - normal[0] * half, center[1] - normal[1] * half];
    Ok((left, right, est_width))
}
