//! Manifold organizers for progressive geographic localization (Essay §05):
//! 1. [`organize_along_course`] — multi-window `PrefixProfile` contrast, modifier transitions,
//!    and recovery-gap grouping along 1D courses and corridors.
//! 2. [`organize_on_network`] — junction boosting, anisotropic along-strike vs cross-strike
//!    spacing, and collinear fissure/fracture clustering.
use super::runner::{course_total_length_m, sample_line_fraction, slice_line_fraction, Occupied};
use crate::{chance::Chance, spatial::Point};
use atlas_hpc::PrefixProfile;
use atlas_map::{Geometry, Id, Position};

// ---------------------------------------------------------------------------
// 1. 1D Course & Corridor Organizer (`organize_along_course`)
// ---------------------------------------------------------------------------

/// Physical scalar and substrate-modifier reading at one station along a 1D course.
#[derive(Clone, Copy, Debug)]
pub struct CourseStationSample {
    pub value: f64,
    pub modifier: f64,
    pub width_m: f64,
}

/// 1D longitudinal regime classified by multi-window profile contrast and modifier transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CourseRegime {
    LocalizedImpulse,
    SteppedCluster,
    SustainedSpan,
}

/// One constituent break peak inside an organized [`CourseSegment`].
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

/// Parameters controlling [`organize_along_course`], derived continuously from physical scale.
#[derive(Clone, Copy, Debug)]
pub struct CourseOrganizeSpec {
    pub station_step_m: f64,
    pub short_window_m: f64,
    pub background_window_m: f64,
    pub min_impulse: f64,
    pub min_sustained_rate: f64,
    pub impulse_contrast: f64,
    pub modifier_step_weight: f64,
    pub recovery_gap_m: f64,
    pub min_separation_m: f64,
}

/// Organize longitudinal anomalies and steep descent intervals along `course` using O(1)
/// [`PrefixProfile`] window queries, short-vs-background contrast, modifier transitions, and
/// recovery-gap grouping.
pub fn organize_along_course(
    course_id: Id,
    course: &Geometry,
    profile: &mut PrefixProfile,
    occupied: &Occupied,
    spec: &CourseOrganizeSpec,
    sample_station: &dyn Fn(Point, f64) -> Result<CourseStationSample, String>,
) -> Result<Vec<CourseSegment>, String> {
    let total_m = course_total_length_m(course);
    let step_m = spec.station_step_m.max(1.);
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
                let step_spacing = (4.0 * mean_width).max(short_w);
                let step_count = ((span_m / step_spacing).round() as usize).max(2);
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
                            impulse: total_change / step_count as f64,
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
                        impulse: l.short_change,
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

/// Collinear or junction-linked chain of [`NetworkSite`]s.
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
    pub along_strike_spacing_m: f64,
    pub cross_strike_spacing_m: f64,
    pub junction_boost: f64,
    pub min_score: f64,
}

/// Localize sites along a fracture/tributary network with junction boosting, anisotropic
/// along-strike vs cross-strike competition, and collinear cluster extraction.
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
        let len_m = course_total_length_m(&geom);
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
