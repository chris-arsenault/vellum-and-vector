//! Progressive cross-scale resolution for waterfalls, cataracts, rapids, and steep-reach swaths.
//!
//! Uses [`crate::resolution`] primitives and ADR 0029 GIS metadata (`place_id`, `GeographicProfile`,
//! `NamedRole`, `Relation::PartOf`):
//! - **World scale:** defers ordinary steep reaches as `steep-reach` swaths (`Distribution /
//!   WholePopulation`) and promotes only extreme-tail iconic `waterfall` giants (`Established`,
//!   `location = Approximate`).
//! - **Regional scales (Country / Province):** reconciles inherited parents with geometric
//!   stay-put preference (zero name teleporting), skips already-occupied stretches via
//!   [`Remainder`], and generatively realizes 0, 1, or many competing `waterfall`, `cataract`, and
//!   `rapids` features along steep reaches conditioned on longitudinal profile contrast and
//!   bedrock hardness/caprock contrast.
//! - **City / Metric scale:** reconciles inherited features in place, articulates bank-to-bank
//!   crest lines (`articulate_course_crest`, splitting around channel islands) over
//!   `channel-surface` polygons, decomposes broad cataracts into `PartOf` `cataract-step`
//!   constituents, and cuts local plunge-pool bed earthworks.
use super::*;
use crate::{
    chance::Chance,
    resolution::{
        articulate_course_crest, coarse_course_landmark_state, decompose_complex,
        lineage_discovery_id, probe_course_profile, probe_course_swaths, promote_rare_landmarks,
        realize_along_course, refine_course_commitments, sample_line_fraction, slice_line_fraction,
        BreakMorphology, CourseBreak, CourseGround, CourseOutcome, CourseProfileSpec,
        CourseRealizeSpec, CourseRefineCallbacks, CourseRule, CourseStretch, CourseSwath,
        CourseSwathProbeSpec, DecomposeSpec, Established, Influence, Locus, Occupied,
        RareLandmarkCandidate, RarePromotionSpec, RefineScope, RefinedSubject, RefinementOrigin,
        Remainder, SlopeSwathEvidence, Spacing, StretchTolerance, SubjectMeta,
    },
};
use atlas_map::{
    Commitment, DimensionResolution, FeatureAuthority, GeographicProfile, PopulationAccounting,
    ResolutionState, SpatialRoleKind,
};

/// Water feature kinds owned and reconciled by this module.
fn is_cascade_kind(kind: &str) -> bool {
    matches!(
        kind,
        "waterfall" | "cataract" | "rapids" | "steep-reach" | "cataract-step"
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CascadeKind {
    Waterfall,
    Cataract,
    Rapids,
}

impl CascadeKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Waterfall => "waterfall",
            Self::Cataract => "cataract",
            Self::Rapids => "rapids",
        }
    }

    fn from_str(s: &str) -> Option<Self> {
        match s {
            "waterfall" => Some(Self::Waterfall),
            "cataract" => Some(Self::Cataract),
            "rapids" => Some(Self::Rapids),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
struct CascadeCommitment {
    kind: CascadeKind,
    stretch: CourseStretch,
    peak_point: Point,
    tangent: Point,
    drop_m: f64,
    major_tier: bool,
}

struct SettledCascade {
    place_id: Id,
    authority: FeatureAuthority,
    resolution: ResolutionState,
    commitment: CascadeCommitment,
}

struct InheritedCascades<'a> {
    cascades: &'a [HydroFeature],
    swaths: &'a [HydroFeature],
    steps: &'a [HydroFeature],
}

struct CascadeEmit<'a> {
    d: &'a Domain<'a>,
    c: &'a WaterControls,
    r: &'a Reach,
    sample_step: f64,
    sample_elev: &'a dyn Fn(Point) -> Result<f64, String>,
    channel_surface: Option<&'a Geometry>,
    steps_by_whole: &'a mut BTreeMap<Id, Vec<Established<Locus>>>,
    out: &'a mut Vec<HydroFeature>,
    amendments: &'a mut Vec<Amendment>,
}

struct SwathRealizeCtx<'a> {
    d: &'a Domain<'a>,
    r: &'a Reach,
    seed: u64,
    sample_step: f64,
    clearance_m: f64,
    peer_spacing: Spacing,
    child_res: ResolutionState,
    sample_elev: &'a dyn Fn(Point) -> Result<f64, String>,
}

impl WaterNetwork {
    /// Resolve steep-reach swaths, waterfalls, cataracts, and rapids across all reaches on this
    /// map, reconciling inherited parent commitments first and generatively realizing peers.
    pub(super) fn resolve_waterfalls_and_rapids(
        &mut self,
        d: &Domain<'_>,
        c: &WaterControls,
        seed: u64,
    ) -> Result<(), String> {
        let mut inherited_cascades: Vec<HydroFeature> = Vec::new();
        let mut inherited_swaths: Vec<HydroFeature> = Vec::new();
        let mut inherited_steps: Vec<HydroFeature> = Vec::new();
        let mut kept_landforms = Vec::with_capacity(self.landforms.len());
        for f in std::mem::take(&mut self.landforms) {
            match f.kind.as_str() {
                "waterfall" | "cataract" | "rapids" => inherited_cascades.push(f),
                "steep-reach" => inherited_swaths.push(f),
                "cataract-step" => inherited_steps.push(f),
                _ => kept_landforms.push(f),
            }
        }
        self.landforms = kept_landforms;

        let (new_features, new_amendments) = if d.detail == Detail::World {
            (self.resolve_world_cascades(d)?, Vec::new())
        } else {
            self.resolve_child_cascades(
                d,
                c,
                seed,
                InheritedCascades {
                    cascades: &inherited_cascades,
                    swaths: &inherited_swaths,
                    steps: &inherited_steps,
                },
            )?
        };

        let new_ids: std::collections::BTreeSet<Id> = new_features.iter().map(|f| f.id).collect();
        self.landforms.retain(|f| !is_cascade_kind(&f.kind));
        self.amendments
            .retain(|a| !(a.kind == Earthwork::ChannelBed && new_ids.contains(&a.cause)));
        self.landforms.extend(new_features);
        self.amendments.extend(new_amendments);
        Ok(())
    }

    /// World scale: defer ordinary steep descents as unresolved `steep-reach` swaths and promote
    /// only rare extreme-tail iconic `waterfall` giants.
    fn resolve_world_cascades(&self, d: &Domain<'_>) -> Result<Vec<HydroFeature>, String> {
        let mut out = Vec::new();
        let k = d.kernel;
        let min_width_m = min_cascade_width_m(d.spacing);
        let swath_spec = CourseSwathProbeSpec {
            sample_step_m: (d.spacing * 0.35).max(50.),
            window_m: (d.spacing * 1.2).max(150.),
            min_grade: 0.0045,
            min_total_drop_m: (d.spacing * 0.0045).max(35.),
            merge_gap_m: d.spacing,
        };
        let elev_step = (d.spacing * 0.35).max(10.);
        let sample_elev = |p: Point| d.height_at(p, elev_step);

        struct WorldGiantCandidate<'a> {
            reach: &'a Reach,
            swath: CourseSwath<SlopeSwathEvidence>,
            approx_stretch: CourseStretch,
            mid: Point,
            tangent: Point,
        }
        let mut rare_candidates: Vec<RareLandmarkCandidate<WorldGiantCandidate<'_>>> = Vec::new();

        for r in &self.reaches {
            if r.width_m < min_width_m || !r.perennial {
                continue;
            }
            let swaths = probe_course_swaths(k, r.id, &r.geometry, &sample_elev, swath_spec)?;
            for (idx, sw) in swaths.into_iter().enumerate() {
                let sw_id = lineage_discovery_id(d.lineage, r.id, "steep-reach", idx);
                out.push(build_swath_feature(sw_id, r.id, &sw));

                // Localize the promoted World giant's approximate drop zone (~1.5 * spacing around
                // the steepest sub-reach of the swath) rather than claiming the whole escarpment.
                let sw_len = sw.stretch.length_m(k)?.max(1.);
                let (peak_frac, mid, tangent) =
                    steepest_fraction(k, &sw.stretch.geometry, &sample_elev, d.spacing * 0.4)?;
                let half_frac = ((d.spacing * 0.75) / sw_len).clamp(0.05, 0.5);
                let approx_geom = slice_line_fraction(
                    k,
                    &sw.stretch.geometry,
                    (peak_frac - half_frac).max(0.),
                    (peak_frac + half_frac).min(1.),
                    (d.spacing * 0.25).max(50.),
                )?;
                let rock = sample_rock(d, mid, tangent, d.spacing * 0.4)?;
                let competence = rock.hardness * (1. - 0.5 * rock.permeability);
                let flow_term = (1. + r.runoff_m3_s.max(0.)).ln();
                let prominence = flow_term * sw.strength * (0.35 + 0.65 * competence);
                rare_candidates.push(RareLandmarkCandidate {
                    scope: r.id,
                    footprint: approx_geom.clone(),
                    prominence,
                    subject: WorldGiantCandidate {
                        reach: r,
                        swath: sw,
                        approx_stretch: CourseStretch::new(r.id, approx_geom),
                        mid,
                        tangent,
                    },
                });
            }
        }

        if rare_candidates.is_empty() {
            return Ok(out);
        }

        // Promote only the extreme upper tail (92nd percentile, floored by a real physical
        // prominence bar so flat worlds promote zero coarse waterfalls).
        let mut prominences: Vec<f64> = rare_candidates.iter().map(|c| c.prominence).collect();
        // hpc-exempt: sparse world-level steep swath ranking.
        prominences.sort_by(f64::total_cmp);
        let tail_idx = ((prominences.len() - 1) as f64 * 0.92).round() as usize;
        let min_prominence = prominences[tail_idx].max(14.0);

        let promoted = promote_rare_landmarks(
            k,
            d.lineage,
            "major-waterfall",
            rare_candidates,
            coarse_course_landmark_state(),
            RarePromotionSpec {
                min_prominence,
                min_separation_m: d.spacing * 3.5,
                clearance_m: d.spacing * 0.9,
            },
        )?;

        for lm in promoted.landmarks {
            let profile = lm.profile();
            let WorldGiantCandidate {
                reach: r,
                swath: sw,
                approx_stretch,
                mid,
                tangent,
            } = lm.subject;
            let mist_reach = r.width_m * 4. + d.spacing * 0.15;
            let subject = SubjectMeta::default()
                .with_place_id(lm.id)
                .with_profile(profile)
                .with_role(Locus::within(mid, d.spacing * 0.5).to_named_role("approximate-drop"))
                .with_role(approx_stretch.to_named_role("reach-stretch"))
                .with_role(
                    Influence::new(lm.id, point(mid), mist_reach, 0.9).to_named_role("mist"),
                );
            let mut feat = HydroFeature::new(lm.id, "rivers", "waterfall", point(mid), r.id);
            feat.subject = subject;
            feat.attributes
                .insert("cascadeTier".into(), serde_json::json!("major"));
            feat.attributes
                .insert("dropM".into(), serde_json::json!(sw.character.total_drop_m));
            feat.attributes
                .insert("grade".into(), serde_json::json!(sw.character.max_grade));
            feat.attributes.insert(
                "tangent".into(),
                serde_json::json!([tangent[0], tangent[1]]),
            );
            out.push(feat);
        }
        Ok(out)
    }

    fn resolve_child_cascades(
        &self,
        d: &Domain<'_>,
        c: &WaterControls,
        seed: u64,
        inherited: InheritedCascades<'_>,
    ) -> Result<(Vec<HydroFeature>, Vec<Amendment>), String> {
        let mut out = Vec::new();
        let mut amendments = Vec::new();
        let k = d.kernel;
        let min_width_m = min_cascade_width_m(d.spacing);
        let sample_step = (d.spacing * 0.18).max(4.);
        let profile_spec = CourseProfileSpec {
            sample_step_m: sample_step,
            windows_m: vec![sample_step * 3., sample_step * 8.],
            background_window_m: sample_step * 24.,
            min_drop_m: 3.5 + 0.009 * d.spacing,
            min_grade: 0.022 + 0.045 / (1. + d.spacing / 400.),
            drop_contrast_ratio: 2.0,
            merge_gap_m: sample_step * 6.,
        };
        let swath_spec = CourseSwathProbeSpec {
            sample_step_m: (d.spacing * 0.35).max(8.),
            window_m: (d.spacing * 1.2).max(24.),
            min_grade: 0.016 + 0.030 / (1. + d.spacing / 800.),
            min_total_drop_m: 8.0 + 0.018 * d.spacing,
            merge_gap_m: d.spacing * 0.9,
        };
        let sample_elev = |p: Point| d.height_at(p, sample_step.max(2.));
        let banks_by_reach = index_channel_banks(d.detail, &self.landforms);
        let mut parents_by_reach = index_parent_commitments(d, inherited.cascades)?;
        let mut swaths_by_reach = index_parent_swaths(inherited.swaths);
        let mut steps_by_whole = index_inherited_steps(k, inherited.steps)?;
        let child_res = child_cascade_resolution(d.detail);

        for r in &self.reaches {
            let reach_parents = parents_by_reach.remove(&r.id).unwrap_or_default();
            let mut reach_swaths = swaths_by_reach.remove(&r.id).unwrap_or_default();
            let qualifies = r.width_m >= min_width_m && (r.perennial || r.runoff_m3_s >= 0.4);
            if !qualifies && reach_parents.is_empty() && reach_swaths.is_empty() {
                continue;
            }

            let break_cands =
                probe_reach_break_candidates(d, r, &sample_elev, &profile_spec, sample_step)?;
            let clearance_m = (r.width_m * 6.).max(d.spacing * 0.9);
            let peer_spacing = Spacing::new((r.width_m * 18.).max(d.spacing * 2.5), 0.3);

            let (mut settled, occupied) = reconcile_reach_breaks(
                d,
                r,
                &reach_parents,
                break_cands,
                (qualifies, clearance_m, sample_step, child_res),
            )?;

            if qualifies {
                if reach_swaths.is_empty() && d.detail != Detail::Metric {
                    reach_swaths =
                        probe_course_swaths(k, r.id, &r.geometry, &sample_elev, swath_spec)?;
                }
                if !reach_swaths.is_empty() {
                    let realized = realize_reach_swaths(
                        &SwathRealizeCtx {
                            d,
                            r,
                            seed,
                            sample_step,
                            clearance_m,
                            peer_spacing,
                            child_res,
                            sample_elev: &sample_elev,
                        },
                        &reach_swaths,
                        &occupied,
                    )?;
                    settled.extend(realized);
                    if d.detail != Detail::Metric {
                        for (idx, mut sw) in reach_swaths.into_iter().enumerate() {
                            sw.accounting = PopulationAccounting::UnresolvedRemainder;
                            let sw_id = lineage_discovery_id(d.lineage, r.id, "steep-reach", idx);
                            out.push(build_swath_feature(sw_id, r.id, &sw));
                        }
                    }
                }
            }

            let mut emitter = CascadeEmit {
                d,
                c,
                r,
                sample_step,
                sample_elev: &sample_elev,
                channel_surface: banks_by_reach.get(&r.id).copied(),
                steps_by_whole: &mut steps_by_whole,
                out: &mut out,
                amendments: &mut amendments,
            };
            emit_reach_cascades(&mut emitter, settled)?;
        }
        Ok((out, amendments))
    }
}

#[derive(Clone, Copy, Debug)]
struct RockReading {
    hardness: f64,
    caprock_contrast: f64,
    permeability: f64,
}

fn index_channel_banks(detail: Detail, landforms: &[HydroFeature]) -> BTreeMap<Id, &Geometry> {
    let mut out = BTreeMap::new();
    if detail == Detail::Metric {
        for f in landforms {
            if f.kind == "channel-surface" {
                out.insert(f.cause, &f.geometry);
            }
        }
    }
    out
}

fn index_parent_commitments(
    d: &Domain<'_>,
    inherited: &[HydroFeature],
) -> Result<BTreeMap<Id, Vec<Established<CascadeCommitment>>>, String> {
    let mut out: BTreeMap<Id, Vec<Established<CascadeCommitment>>> = BTreeMap::new();
    for f in inherited {
        if let Some(est) = extract_parent_commitment(d, f)? {
            out.entry(f.cause).or_default().push(est);
        }
    }
    Ok(out)
}

fn index_parent_swaths(
    inherited: &[HydroFeature],
) -> BTreeMap<Id, Vec<CourseSwath<SlopeSwathEvidence>>> {
    let mut out: BTreeMap<Id, Vec<CourseSwath<SlopeSwathEvidence>>> = BTreeMap::new();
    for f in inherited {
        if let Some(sw) = extract_parent_swath(f) {
            out.entry(f.cause).or_default().push(sw);
        }
    }
    out
}

fn index_inherited_steps(
    k: &dyn SpatialKernel,
    inherited: &[HydroFeature],
) -> Result<BTreeMap<Id, Vec<Established<Locus>>>, String> {
    let mut out: BTreeMap<Id, Vec<Established<Locus>>> = BTreeMap::new();
    for f in inherited {
        let whole = f.subject.relations.iter().find_map(|rel| match rel {
            crate::resolution::Relation::PartOf { whole } => Some(*whole),
            _ => None,
        });
        if let Some(whole_id) = whole {
            let pt = xy(k.interior_position(&f.geometry)?);
            let place_id = f.subject.place_id.unwrap_or(f.id);
            let mut est = Established::generated(place_id, Locus::exact(pt));
            if let Some(prof) = &f.subject.profile {
                est.resolution = prof.resolution;
                est.authority = prof.authority.clone();
            }
            out.entry(whole_id).or_default().push(est);
        }
    }
    Ok(out)
}

fn probe_reach_break_candidates(
    d: &Domain<'_>,
    r: &Reach,
    sample_elev: &dyn Fn(Point) -> Result<f64, String>,
    profile_spec: &CourseProfileSpec,
    sample_step: f64,
) -> Result<Vec<CascadeCommitment>, String> {
    let breaks = probe_course_profile(d.kernel, r.id, &r.geometry, sample_elev, profile_spec)?;
    let mut out = Vec::new();
    for br in &breaks {
        let rock = sample_rock(
            d,
            br.peak_point,
            br.tangent,
            (r.width_m * 2.).max(sample_step),
        )?;
        let Some(kind) = classify_break(br, rock, r.width_m, d.spacing, profile_spec.min_drop_m)
        else {
            continue;
        };
        out.push(CascadeCommitment {
            kind,
            stretch: br.stretch.clone(),
            peak_point: br.peak_point,
            tangent: br.tangent,
            drop_m: br.drop_m,
            major_tier: false,
        });
    }
    Ok(out)
}

fn reconcile_reach_breaks(
    d: &Domain<'_>,
    r: &Reach,
    parents: &[Established<CascadeCommitment>],
    mut break_cands: Vec<CascadeCommitment>,
    (qualifies, clearance_m, sample_step, child_res): (bool, f64, f64, ResolutionState),
) -> Result<(Vec<SettledCascade>, Vec<Occupied>), String> {
    let k = d.kernel;
    let mut settled = Vec::new();
    let mut occupied = Vec::new();

    if !parents.is_empty() {
        let tolerance = StretchTolerance {
            snap_m: (d.spacing * 0.45).max(r.width_m * 2.5),
            corridor_m: (d.spacing * 1.2).max(r.width_m * 5.0),
        };
        let cb = CourseRefineCallbacks {
            parent_stretch: &|cc: &CascadeCommitment| cc.stretch.clone(),
            cand_stretch: &|cc: &CascadeCommitment| cc.stretch.clone(),
            on_match: &|parent, cand| {
                // An already-established parent waterfall or cataract keeps its kind across
                // refinement rather than flipping into rapids or renaming itself.
                let kind = match parent.subject.kind {
                    CascadeKind::Waterfall | CascadeKind::Cataract => parent.subject.kind,
                    CascadeKind::Rapids => cand.kind,
                };
                let mut updated = cand.clone();
                updated.kind = kind;
                updated.major_tier = parent.subject.major_tier;
                RefinedSubject::new(updated, child_res)
            },
            on_retain: &|parent| {
                let mut kept = parent.subject.clone();
                if let Ok((proj_stretch, peak_pt, peak_tan)) =
                    project_stretch_onto_reach(k, r, &kept.stretch, kept.peak_point, sample_step)
                {
                    kept.stretch = proj_stretch;
                    kept.peak_point = peak_pt;
                    kept.tangent = peak_tan;
                }
                Some(RefinedSubject::new(kept, parent.resolution))
            },
            on_discover: &|_, cand| RefinedSubject::new(cand.clone(), child_res),
        };
        let refined = refine_course_commitments(
            k,
            RefineScope {
                lineage: d.lineage,
                scope_id: r.id,
                tag: "cascade",
            },
            parents,
            &break_cands,
            tolerance,
            &cb,
        )?;
        let mut discovered_breaks: Vec<(Id, ResolutionState, CascadeCommitment)> = Vec::new();
        for item in refined {
            let est = item.established;
            if item.origin == RefinementOrigin::Discovered {
                if qualifies {
                    discovered_breaks.push((est.id, est.resolution, est.subject));
                }
            } else {
                occupied.push(Occupied::new(
                    est.subject.stretch.geometry.clone(),
                    clearance_m,
                ));
                settled.push(SettledCascade {
                    place_id: est.id,
                    authority: est.authority,
                    resolution: est.resolution,
                    commitment: est.subject,
                });
            }
        }
        // hpc-exempt: sparse local breaks along one river reach.
        discovered_breaks.sort_by(|a, b| b.2.drop_m.total_cmp(&a.2.drop_m));
        let mut rem = Remainder::new(occupied.clone());
        for (id, res, cand) in discovered_breaks {
            if rem.claims_point(k, cand.peak_point)? {
                continue;
            }
            let occ = Occupied::new(cand.stretch.geometry.clone(), clearance_m);
            occupied.push(occ.clone());
            rem = rem.with_additional(std::iter::once(occ));
            settled.push(SettledCascade {
                place_id: id,
                authority: FeatureAuthority::generated(),
                resolution: res,
                commitment: cand,
            });
        }
        return Ok((settled, occupied));
    }

    if qualifies {
        // hpc-exempt: sparse local breaks along one river reach.
        break_cands.sort_by(|a, b| b.drop_m.total_cmp(&a.drop_m));
        let mut rem = Remainder::new(vec![]);
        for (ordinal, cand) in break_cands.into_iter().enumerate() {
            if rem.claims_point(k, cand.peak_point)? {
                continue;
            }
            let id = lineage_discovery_id(d.lineage, r.id, cand.kind.as_str(), ordinal);
            let occ = Occupied::new(cand.stretch.geometry.clone(), clearance_m);
            occupied.push(occ.clone());
            rem = rem.with_additional(std::iter::once(occ));
            settled.push(SettledCascade {
                place_id: id,
                authority: FeatureAuthority::generated(),
                resolution: child_res,
                commitment: cand,
            });
        }
    }
    Ok((settled, occupied))
}

fn realize_reach_swaths(
    ctx: &SwathRealizeCtx<'_>,
    swaths: &[CourseSwath<SlopeSwathEvidence>],
    occupied: &[Occupied],
) -> Result<Vec<SettledCascade>, String> {
    let k = ctx.d.kernel;
    let remainder = Remainder::new(occupied.to_vec());
    let rock_step = (ctx.r.width_m * 3.).max(ctx.sample_step * 2.);
    let rule = CourseRule {
        probe: &|p| {
            let frac = k
                .line_fraction(&ctx.r.geometry, Position::XY(p))
                .unwrap_or(0.5);
            let (_, tan) = sample_line_fraction(k, &ctx.r.geometry, frac)?;
            let rock = sample_rock(ctx.d, p, tan, rock_step)?;
            let up = [p[0] - tan[0] * rock_step, p[1] - tan[1] * rock_step];
            let dn = [p[0] + tan[0] * rock_step, p[1] + tan[1] * rock_step];
            let local_drop = ((ctx.sample_elev)(up)? - (ctx.sample_elev)(dn)?).max(0.);
            let local_grade = local_drop / (2. * rock_step).max(1.);
            Ok((rock, local_drop, local_grade))
        },
        decide: &|opp, ch| decide_swath_outcome(ctx, opp, ch),
    };
    let realization = realize_along_course(
        CourseGround {
            kernel: k,
            course: ctx.r.id,
            line: &ctx.r.geometry,
        },
        swaths,
        &remainder,
        &rule,
        CourseRealizeSpec {
            sample_step_m: (ctx.d.spacing * 0.4).max(ctx.sample_step),
            swath_corridor_m: (ctx.d.spacing * 1.1).max(ctx.r.width_m * 4.),
            spacing: ctx.peer_spacing,
            min_swath_strength: 0.75,
        },
        Chance::for_seed(ctx.seed, "regional river cascades"),
    )?;

    let mut out = Vec::with_capacity(realization.realized.len());
    for (ord, item) in realization.realized.into_iter().enumerate() {
        let (kind, drop_m) = item.outcome;
        let id = lineage_discovery_id(
            ctx.d.lineage,
            ctx.r.id,
            &format!("swath-{}", kind.as_str()),
            ord,
        );
        out.push(SettledCascade {
            place_id: id,
            authority: FeatureAuthority::generated(),
            resolution: ctx.child_res,
            commitment: CascadeCommitment {
                kind,
                stretch: CourseStretch::new(ctx.r.id, item.footprint),
                peak_point: item.position,
                tangent: item.tangent.unwrap_or([1., 0.]),
                drop_m,
                major_tier: false,
            },
        });
    }
    Ok(out)
}

fn decide_swath_outcome(
    ctx: &SwathRealizeCtx<'_>,
    opp: &crate::resolution::CourseOpportunity<'_, SlopeSwathEvidence, (RockReading, f64, f64)>,
    ch: &Chance,
) -> Option<CourseOutcome<(CascadeKind, f64)>> {
    let (rock, local_drop, local_grade) = *opp.local_evidence;
    let competence = rock.hardness * (1. - 0.5 * rock.permeability);
    if competence < 0.22 && local_grade < 0.03 {
        return None;
    }
    let roll = ch.unit(opp.position);
    if rock.caprock_contrast >= 0.16
        && rock.hardness >= 0.52
        && (local_grade >= 0.032 || roll > 0.72)
    {
        let is_cataract = ctx.r.width_m >= min_cascade_width_m(ctx.d.spacing) * 2.5
            && opp.swath_strength >= 2.2
            && roll > 0.65;
        let kind = if is_cataract {
            CascadeKind::Cataract
        } else {
            CascadeKind::Waterfall
        };
        let drop_m = local_drop.max(6. + 10. * rock.caprock_contrast);
        return Some(CourseOutcome {
            outcome: (kind, drop_m),
            half_span_m: if is_cataract {
                (ctx.r.width_m * 4.).max(ctx.sample_step * 2.5)
            } else {
                (ctx.r.width_m * 1.5).max(ctx.sample_step)
            },
            clearance_m: ctx.clearance_m,
            priority: opp.swath_strength * (1. + 2.5 * rock.caprock_contrast),
            shaping: vec![],
        });
    }
    if local_grade >= 0.018 && roll > 0.45 {
        return Some(CourseOutcome {
            outcome: (CascadeKind::Rapids, local_drop.max(4.)),
            half_span_m: (ctx.r.width_m * 6.).max(ctx.sample_step * 3.),
            clearance_m: ctx.clearance_m * 0.8,
            priority: opp.swath_strength * (0.6 + local_grade * 8.),
            shaping: vec![],
        });
    }
    None
}

fn emit_reach_cascades(
    em: &mut CascadeEmit<'_>,
    settled: Vec<SettledCascade>,
) -> Result<(), String> {
    for item in settled {
        let SettledCascade {
            place_id,
            authority,
            mut resolution,
            commitment: cc,
        } = item;
        let mut roles = vec![cc.stretch.to_named_role("reach-stretch")];
        let mist_reach = (em.r.width_m * 3.5 + cc.drop_m * 1.5).max(15.);
        if cc.kind != CascadeKind::Rapids {
            roles.push(
                Influence::new(place_id, point(cc.peak_point), mist_reach, 0.75)
                    .to_named_role("mist"),
            );
        }

        let mut primary_geom = match cc.kind {
            CascadeKind::Waterfall => point(cc.peak_point),
            CascadeKind::Cataract | CascadeKind::Rapids => cc.stretch.geometry.clone(),
        };
        let mut crest_arms = 0usize;

        if em.d.detail == Detail::Metric && cc.kind != CascadeKind::Rapids {
            let (crest_geom, arms) =
                articulate_city_crest(em.d.kernel, em.r, em.channel_surface, &cc)?;
            crest_arms = arms;
            roles.push(CourseStretch::new(em.r.id, crest_geom.clone()).to_named_role("crest"));
            roles.push(Locus::exact(cc.peak_point).to_named_role("drop-site"));
            resolution = resolution.advance(ResolutionState {
                existence: DimensionResolution::Determined,
                location: DimensionResolution::Determined,
                extent: DimensionResolution::Determined,
                structure: DimensionResolution::Determined,
                composition: if cc.kind == CascadeKind::Cataract {
                    DimensionResolution::Approximate
                } else {
                    DimensionResolution::Determined
                },
                relationships: DimensionResolution::Determined,
            });
            if cc.kind == CascadeKind::Waterfall {
                primary_geom = crest_geom;
            }
            if cc.kind == CascadeKind::Cataract {
                emit_cataract_steps(em, place_id, &cc)?;
            }
        }

        if cc.kind == CascadeKind::Waterfall {
            let pool_radius = em.r.width_m * 1.4;
            // Carve a plunge pool only when the river's physical pool width is resolvable at this
            // map's grid spacing (avoids sub-grid crater artifacts at coarse country/province scales).
            if pool_radius >= em.d.spacing * 0.25 {
                let pool_offset = em.r.width_m * 1.1;
                let pool_pt = [
                    cc.peak_point[0] + cc.tangent[0] * pool_offset,
                    cc.peak_point[1] + cc.tangent[1] * pool_offset,
                ];
                // Hydraulic scour scales sublinearly with drop height and flow depth.
                let flow_depth = em.r.depth_m.max(0.5);
                let pool_depth = flow_depth + 0.55 * (cc.drop_m.max(0.) * flow_depth).sqrt();
                if let Some(work) = em.c.shaping.amendment(
                    em.d,
                    place_id,
                    Earthwork::ChannelBed,
                    &point(pool_pt),
                    pool_radius,
                    -pool_depth,
                )? {
                    em.amendments.push(work);
                }
            }
        }

        let commitment = if cc.kind == CascadeKind::Cataract && em.d.detail == Detail::Metric {
            Commitment::Resolved { complete: false }
        } else {
            Commitment::Established
        };
        let mut subject = SubjectMeta::default()
            .with_place_id(place_id)
            .with_profile(GeographicProfile::new(commitment, resolution, authority));
        subject.roles = roles;

        let mut feat =
            HydroFeature::new(place_id, "rivers", cc.kind.as_str(), primary_geom, em.r.id);
        feat.subject = subject;
        feat.attributes
            .insert("dropM".into(), serde_json::json!(cc.drop_m));
        feat.attributes.insert(
            "cascadeTier".into(),
            serde_json::json!(if cc.major_tier { "major" } else { "regional" }),
        );
        feat.attributes.insert(
            "tangent".into(),
            serde_json::json!([cc.tangent[0], cc.tangent[1]]),
        );
        if crest_arms > 0 {
            feat.attributes
                .insert("crestArms".into(), serde_json::json!(crest_arms));
        }
        em.out.push(feat);
    }
    Ok(())
}

fn articulate_city_crest(
    k: &dyn SpatialKernel,
    r: &Reach,
    channel_surface: Option<&Geometry>,
    cc: &CascadeCommitment,
) -> Result<(Geometry, usize), String> {
    let crests = match channel_surface {
        Some(banks) => articulate_course_crest(
            k,
            banks,
            cc.peak_point,
            cc.tangent,
            (r.width_m * 1.8).max(8.),
        )?,
        None => vec![],
    };
    if crests.is_empty() {
        return Ok((
            perpendicular_lip(cc.peak_point, cc.tangent, (r.width_m * 0.6).max(3.)),
            0,
        ));
    }
    if crests.len() == 1 {
        return Ok((crests[0].clone(), 1));
    }
    let lines = crests
        .iter()
        .filter_map(|g| match g {
            Geometry::LineString { coordinates } => Some(coordinates.clone()),
            _ => None,
        })
        .collect();
    Ok((
        Geometry::MultiLineString { coordinates: lines },
        crests.len(),
    ))
}

fn emit_cataract_steps(
    em: &mut CascadeEmit<'_>,
    cataract_id: Id,
    cc: &CascadeCommitment,
) -> Result<(), String> {
    let k = em.d.kernel;
    let stretch_len = cc.stretch.length_m(k)?;
    // Space cataract steps from both channel scale and total vertical drop (~8-15 m per major
    // stepped ledge) so long gorges decompose into a handful of distinct drops rather than
    // dozens of uniform ticks.
    let drop_ledges = (cc.drop_m / 25.).round().max(2.) as usize;
    let target_spacing = (em.r.width_m * 4.)
        .max(stretch_len / (drop_ledges as f64 + 1.))
        .max(40.);
    let step_count = ((stretch_len / target_spacing).floor() as usize).max(2);
    let actual_gap = (stretch_len / step_count as f64).max(1.);
    let step_cands = locate_cataract_step_ledges(
        k,
        &cc.stretch.geometry,
        em.sample_elev,
        step_count,
        em.sample_step,
    )?;
    let existing_steps = em.steps_by_whole.remove(&cataract_id).unwrap_or_default();
    let members = decompose_complex(
        k,
        DecomposeSpec {
            lineage: em.d.lineage,
            whole_id: cataract_id,
            tag: "cataract-step",
            frame: em.d.bounds,
            min_separation_m: actual_gap * 0.5,
            snap_tolerance_m: actual_gap * 0.35,
        },
        &existing_steps,
        step_cands,
        |s| s.0,
    )?;
    for member in members {
        let (step_pt, step_tan) = member.data;
        let step_cc = CascadeCommitment {
            kind: CascadeKind::Waterfall,
            stretch: cc.stretch.clone(),
            peak_point: step_pt,
            tangent: step_tan,
            drop_m: cc.drop_m / step_count as f64,
            major_tier: false,
        };
        let (step_geom, _) = articulate_city_crest(k, em.r, em.channel_surface, &step_cc)?;
        let mut sf = HydroFeature::new(member.id, "rivers", "cataract-step", step_geom, em.r.id);
        sf.subject = SubjectMeta::default()
            .with_place_id(member.id)
            .with_profile(GeographicProfile::new(
                Commitment::Established,
                ResolutionState::determined(),
                FeatureAuthority::generated(),
            ))
            .with_relation(member.relation);
        sf.attributes.insert(
            "dropM".into(),
            serde_json::json!(cc.drop_m / step_count as f64),
        );
        em.out.push(sf);
    }
    Ok(())
}

/// Minimum flowing river width eligible for falls/cataracts/rapids, scaled continuously from the
/// domain's physical spacing (filters out tiny seasonal rills without hard caps).
fn min_cascade_width_m(spacing_m: f64) -> f64 {
    1.2 + 0.0012 * spacing_m.max(0.)
}

fn child_cascade_resolution(detail: Detail) -> ResolutionState {
    match detail {
        Detail::Metric => ResolutionState {
            existence: DimensionResolution::Determined,
            location: DimensionResolution::Determined,
            extent: DimensionResolution::Determined,
            structure: DimensionResolution::Approximate,
            composition: DimensionResolution::Open,
            relationships: DimensionResolution::Determined,
        },
        _ => ResolutionState {
            existence: DimensionResolution::Determined,
            location: DimensionResolution::Determined,
            extent: DimensionResolution::Approximate,
            structure: DimensionResolution::Open,
            composition: DimensionResolution::Open,
            relationships: DimensionResolution::Determined,
        },
    }
}

fn sample_rock(
    d: &Domain<'_>,
    at: Point,
    tangent: Point,
    step_m: f64,
) -> Result<RockReading, String> {
    let here = (d.sample)(at)?;
    let up_pt = [at[0] - tangent[0] * step_m, at[1] - tangent[1] * step_m];
    let dn_pt = [at[0] + tangent[0] * step_m, at[1] + tangent[1] * step_m];
    let hard_up = if d.holds(up_pt) {
        (d.sample)(up_pt)?.hardness
    } else {
        here.hardness
    };
    let hard_dn = if d.holds(dn_pt) {
        (d.sample)(dn_pt)?.hardness
    } else {
        here.hardness
    };
    Ok(RockReading {
        hardness: hard_up.max(here.hardness),
        caprock_contrast: (hard_up - hard_dn).max(0.),
        permeability: here.permeability,
    })
}

/// Classify a probed longitudinal profile break using both morphology contrast and bedrock
/// competence/caprock contrast so uniform steep slopes become `Rapids` and soft permeable slopes
/// stay smooth.
fn classify_break(
    br: &CourseBreak,
    rock: RockReading,
    river_width_m: f64,
    spacing_m: f64,
    min_drop_m: f64,
) -> Option<CascadeKind> {
    let competence = rock.hardness * (1. - 0.5 * rock.permeability);
    let major_width = min_cascade_width_m(spacing_m) * 2.5;
    match br.morphology {
        BreakMorphology::SingleDrop => {
            if competence >= 0.32 || rock.caprock_contrast >= 0.14 || br.max_contrast >= 3.2 {
                Some(CascadeKind::Waterfall)
            } else {
                Some(CascadeKind::Rapids)
            }
        }
        BreakMorphology::Cataract => {
            if river_width_m >= major_width
                && br.max_contrast >= 2.5
                && br.drop_m >= min_drop_m * 2.0
                && (competence >= 0.38 || rock.caprock_contrast >= 0.14)
            {
                Some(CascadeKind::Cataract)
            } else if (competence >= 0.32 || rock.caprock_contrast >= 0.14)
                && br.max_contrast >= 2.4
            {
                Some(CascadeKind::Waterfall)
            } else {
                Some(CascadeKind::Rapids)
            }
        }
        BreakMorphology::Rapids => {
            (competence >= 0.24 || br.max_grade >= 0.09).then_some(CascadeKind::Rapids)
        }
    }
}

fn build_swath_feature(id: Id, course: Id, sw: &CourseSwath<SlopeSwathEvidence>) -> HydroFeature {
    let mut feat = HydroFeature::new(
        id,
        "rivers",
        "steep-reach",
        sw.stretch.geometry.clone(),
        course,
    );
    feat.subject = SubjectMeta::default()
        .with_place_id(id)
        .with_profile(sw.profile())
        .with_role(sw.stretch.to_named_role("swath-stretch"));
    feat.attributes
        .insert("strength".into(), serde_json::json!(sw.strength));
    feat.attributes.insert(
        "totalDropM".into(),
        serde_json::json!(sw.character.total_drop_m),
    );
    feat.attributes.insert(
        "meanGrade".into(),
        serde_json::json!(sw.character.mean_grade),
    );
    feat.attributes
        .insert("maxGrade".into(), serde_json::json!(sw.character.max_grade));
    feat.attributes
        .insert("lengthM".into(), serde_json::json!(sw.character.length_m));
    feat
}

fn extract_parent_commitment(
    d: &Domain<'_>,
    f: &HydroFeature,
) -> Result<Option<Established<CascadeCommitment>>, String> {
    let k = d.kernel;
    let Some(kind) = CascadeKind::from_str(&f.kind) else {
        return Ok(None);
    };
    let place_id = f.subject.place_id.unwrap_or(f.id);
    let raw_stretch = f.subject.roles.iter().find_map(|nr| match &nr.role {
        SpatialRoleKind::Course { geometry, .. } if nr.name == "reach-stretch" => {
            Some(geometry.clone())
        }
        _ => None,
    });
    let clipped_stretch = match raw_stretch {
        Some(g) => d.clip(&g)?,
        None => None,
    };
    let stretch_geom = clipped_stretch.unwrap_or_else(|| match &f.geometry {
        Geometry::LineString { .. } => f.geometry.clone(),
        _ => {
            let p = k.interior_position(&f.geometry).map(xy).unwrap_or([0., 0.]);
            Geometry::LineString {
                coordinates: vec![Position::XY(p), Position::XY([p[0] + 1., p[1]])],
            }
        }
    });
    let stretch = CourseStretch::new(f.cause, stretch_geom);
    let peak_point = xy(k.interior_position(&f.geometry)?);
    let tangent = f
        .attributes
        .get("tangent")
        .and_then(|v| v.as_array())
        .and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?]))
        .unwrap_or([1., 0.]);
    let drop_m = f
        .attributes
        .get("dropM")
        .and_then(|v| v.as_f64())
        .unwrap_or(10.);
    let major_tier = f
        .attributes
        .get("cascadeTier")
        .or_else(|| f.attributes.get("tier"))
        .and_then(|v| v.as_str())
        .is_some_and(|t| t == "major");
    let mut est = Established::generated(
        place_id,
        CascadeCommitment {
            kind,
            stretch,
            peak_point,
            tangent,
            drop_m,
            major_tier,
        },
    );
    if let Some(prof) = &f.subject.profile {
        est.resolution = prof.resolution;
        est.authority = prof.authority.clone();
    }
    Ok(Some(est))
}

fn extract_parent_swath(f: &HydroFeature) -> Option<CourseSwath<SlopeSwathEvidence>> {
    if f.kind != "steep-reach" {
        return None;
    }
    let strength = f
        .attributes
        .get("strength")
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0);
    let total_drop_m = f
        .attributes
        .get("totalDropM")
        .and_then(|v| v.as_f64())
        .unwrap_or(50.);
    let mean_grade = f
        .attributes
        .get("meanGrade")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.01);
    let max_grade = f
        .attributes
        .get("maxGrade")
        .and_then(|v| v.as_f64())
        .unwrap_or(mean_grade);
    let length_m = f
        .attributes
        .get("lengthM")
        .and_then(|v| v.as_f64())
        .unwrap_or(1000.);
    let mut sw = CourseSwath::whole(
        CourseStretch::new(f.cause, f.geometry.clone()),
        strength,
        SlopeSwathEvidence {
            total_drop_m,
            mean_grade,
            max_grade,
            length_m,
        },
    );
    if let Some(prof) = &f.subject.profile {
        if let Commitment::Distribution { accounting } = prof.commitment {
            sw.accounting = accounting;
        }
    }
    Some(sw)
}

fn perpendicular_lip(center: Point, tangent: Point, half_width_m: f64) -> Geometry {
    let len = tangent[0].hypot(tangent[1]);
    let t = if len > 0. {
        [tangent[0] / len, tangent[1] / len]
    } else {
        [1., 0.]
    };
    let n = [-t[1], t[0]];
    Geometry::LineString {
        coordinates: vec![
            Position::XY([
                center[0] - n[0] * half_width_m,
                center[1] - n[1] * half_width_m,
            ]),
            Position::XY([
                center[0] + n[0] * half_width_m,
                center[1] + n[1] * half_width_m,
            ]),
        ],
    }
}

/// Re-project an inherited coarse stretch onto a child map's refined river centerline so
/// retained cataracts, rapids, and waterfalls follow the refined meanders rather than cutting
/// across dry land along the coarse parent chord.
fn project_stretch_onto_reach(
    k: &dyn SpatialKernel,
    r: &Reach,
    old_stretch: &CourseStretch,
    old_peak: Point,
    sample_step: f64,
) -> Result<(CourseStretch, Point, Point), String> {
    let r_len = k.length(&r.geometry)?.max(1.);
    let [peak_on_river, _] = k.nearest_points(&r.geometry, &point(old_peak))?;
    let peak_pt = xy(peak_on_river);
    let peak_frac = k.line_fraction(&r.geometry, peak_on_river)?.clamp(0., 1.);
    let (_, peak_tan) = sample_line_fraction(k, &r.geometry, peak_frac)?;

    let (p0, _) = sample_line_fraction(k, &old_stretch.geometry, 0.)?;
    let (p1, _) = sample_line_fraction(k, &old_stretch.geometry, 1.)?;
    let [s0, _] = k.nearest_points(&r.geometry, &point(p0))?;
    let [s1, _] = k.nearest_points(&r.geometry, &point(p1))?;
    let f0 = k.line_fraction(&r.geometry, s0)?.clamp(0., 1.);
    let f1 = k.line_fraction(&r.geometry, s1)?.clamp(0., 1.);
    let (mut lo, mut hi) = if f0 <= f1 { (f0, f1) } else { (f1, f0) };

    let step = sample_step.max(2.);
    if (hi - lo) * r_len < step {
        let old_len = old_stretch.length_m(k)?.max(step * 2.);
        let half_frac = (0.5 * old_len / r_len).clamp(1e-4, 0.5);
        lo = (peak_frac - half_frac).max(0.);
        hi = (peak_frac + half_frac).min(1.);
    } else {
        lo = lo.min(peak_frac);
        hi = hi.max(peak_frac);
    }
    let projected_geom = slice_line_fraction(k, &r.geometry, lo, hi, step)?;
    Ok((CourseStretch::new(r.id, projected_geom), peak_pt, peak_tan))
}

/// Place each constituent cataract step on the steepest local ledge within its bucket along the
/// cataract stretch (falling back to the bucket midpoint where terrain grade is uniform).
fn locate_cataract_step_ledges(
    k: &dyn SpatialKernel,
    line: &Geometry,
    sample_elev: &dyn Fn(Point) -> Result<f64, String>,
    step_count: usize,
    sample_step: f64,
) -> Result<Vec<(Point, Point)>, String> {
    let total = k.length(line)?.max(1.);
    let bucket_len = total / step_count.max(1) as f64;
    let sub_samples = ((bucket_len / sample_step.max(4.)).ceil() as usize).max(4);
    let n = step_count * sub_samples;
    let mut hs = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let f = i as f64 / n as f64;
        let (p, _) = sample_line_fraction(k, line, f)?;
        hs.push(sample_elev(p)?);
    }
    let mut out = Vec::with_capacity(step_count);
    for b in 0..step_count {
        let start = b * sub_samples;
        let end = (b + 1) * sub_samples;
        let margin = (sub_samples / 6).max(1);
        let lo = (start + margin).min(end.saturating_sub(1));
        let hi = end.saturating_sub(margin).max(lo);
        let mut best_i = (start + end) / 2;
        let mut best_drop = f64::NEG_INFINITY;
        for i in lo..=hi {
            if i == 0 || i >= n {
                continue;
            }
            let drop = hs[i - 1] - hs[i + 1];
            if drop > best_drop + 1e-6 {
                best_drop = drop;
                best_i = i;
            }
        }
        let mean_drop = 2. * (hs[start] - hs[end]) / sub_samples as f64;
        let chosen_frac = if best_drop > mean_drop * 1.15 {
            best_i as f64 / n as f64
        } else {
            (b as f64 + 0.5) / step_count as f64
        };
        out.push(sample_line_fraction(k, line, chosen_frac)?);
    }
    Ok(out)
}

/// Find the fraction, point, and downstream tangent of the steepest local step along `line`.
fn steepest_fraction(
    k: &dyn SpatialKernel,
    line: &Geometry,
    sample_elev: &dyn Fn(Point) -> Result<f64, String>,
    step_m: f64,
) -> Result<(f64, Point, Point), String> {
    let total = k.length(line)?;
    let step = step_m.max(1.);
    let n = ((total / step).ceil() as usize).max(2);
    let mut best_frac = 0.5;
    let mut best_grade = f64::NEG_INFINITY;
    let mut hs = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let f = i as f64 / n as f64;
        let (p, _) = sample_line_fraction(k, line, f)?;
        hs.push(sample_elev(p)?);
    }
    for i in 1..n {
        let drop = hs[i - 1] - hs[i + 1];
        let grade = drop / (2. * total / n as f64).max(1.);
        if grade > best_grade + 1e-9 {
            best_grade = grade;
            best_frac = i as f64 / n as f64;
        }
    }
    let mean_grade = (hs[0] - hs[n]) / total.max(1.);
    if best_grade <= mean_grade * 1.05 {
        best_frac = 0.5;
    }
    let (pt, tan) = sample_line_fraction(k, line, best_frac)?;
    Ok((best_frac, pt, tan))
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_gis::geometry::NativeGeos;

    struct TestFrame {
        bounds: Bounds,
        spacing: f64,
        detail: Detail,
        lineage: Lineage,
    }

    fn test_domain<'a>(
        k: &'a NativeGeos,
        frame: TestFrame,
        elev: impl Fn(Point) -> f64 + 'a,
        rock: impl Fn(Point) -> (f64, f64) + 'a,
    ) -> Domain<'a> {
        let elev_rc = std::rc::Rc::new(elev);
        let elev_fine = elev_rc.clone();
        let elev_bed = elev_rc.clone();
        Domain {
            kernel: k,
            bounds: frame.bounds,
            outline: rectangle(frame.bounds),
            spacing: frame.spacing,
            adaptive: 1,
            lineage: frame.lineage,
            detail: frame.detail,
            wrap: None,
            protected: vec![],
            coast_distance: Some(Box::new(|_| Ok(50_000.))),
            bed_height: Some(Box::new(move |p| Ok(elev_bed(p)))),
            fine_height: Some(Box::new(move |p, _| Ok(elev_fine(p)))),
            sample: Box::new(move |p| {
                let (hardness, permeability) = rock(p);
                Ok(Site {
                    height: elev_rc(p),
                    coast: 50_000.,
                    inland_sea: false,
                    permeability,
                    hardness,
                    crater: false,
                    climate: HydroClimate {
                        temperature_c: 12.,
                        seasonal_range_c: 10.,
                        rainfall_mm_year: 1_200.,
                        marine_exposure: 0.,
                        aurora_source: None,
                        aurora_potential: 0.,
                    },
                })
            }),
        }
    }

    fn make_reach(id: Id, pts: &[Point], width_m: f64, runoff_m3_s: f64, metric: bool) -> Reach {
        Reach {
            id,
            pinned: false,
            geometry: trace(pts),
            downstream: None,
            outlet: Outlet {
                id: Id::v5(id, b"out"),
                position: *pts.last().unwrap(),
                kind: OutletKind::External,
            },
            contributing_area_m2: runoff_m3_s * 1e7,
            runoff_m3_s,
            perennial: true,
            width_m,
            depth_m: (width_m * 0.1).max(0.5),
            stages_m: [1000., 100.],
            slope: 0.02,
            metric,
        }
    }

    #[test]
    fn world_defers_steep_swath_and_regional_realizes_multiple_falls_and_rapids_without_duplicating_giant(
    ) {
        let k = NativeGeos::new(0.01).unwrap();
        let world_lineage = Lineage::of_world(42);
        let river_id = Id::from_name("escarpment-trunk");
        let pts: Vec<Point> = (0..=20).map(|i| [i as f64 * 10_000., 50_000.]).collect();

        // World map (20 km spacing): smooth coarse ramp descending 1,800 m over 200 km (0.9% grade).
        let world_dom = test_domain(
            &k,
            TestFrame {
                bounds: Bounds(0., 0., 200_000., 100_000.),
                spacing: 20_000.,
                detail: Detail::World,
                lineage: world_lineage,
            },
            |p| (2_000. - 0.009 * p[0]).max(50.),
            |_| (0.75, 0.2),
        );
        let mut world_net = WaterNetwork::default();
        world_net
            .reaches
            .push(make_reach(river_id, &pts, 90., 1_200., false));
        world_net
            .resolve_waterfalls_and_rapids(&world_dom, &WaterControls::default(), 7)
            .unwrap();

        let world_swaths: Vec<_> = world_net
            .landforms
            .iter()
            .filter(|f| f.kind == "steep-reach")
            .collect();
        let world_falls: Vec<_> = world_net
            .landforms
            .iter()
            .filter(|f| f.kind == "waterfall")
            .collect();
        assert_eq!(
            world_swaths.len(),
            1,
            "world must defer escarpment as steep-reach swath"
        );
        assert_eq!(
            world_falls.len(),
            1,
            "extreme high-flow escarpment promotes one iconic Major Falls"
        );
        let giant_id = world_falls[0].subject.place_id.unwrap();
        assert_eq!(
            world_falls[0]
                .subject
                .profile
                .as_ref()
                .unwrap()
                .resolution
                .location,
            DimensionResolution::Approximate
        );

        // Regional Province map (1 km spacing) inherits the World giant and steep-reach swath,
        // and reveals TWO distinct caprock ledges far from the giant + a uniform steep rapids reach!
        let reg_lineage = world_lineage.refined(b"escarpment-province");
        let reg_pts: Vec<Point> = (0..=200).map(|i| [i as f64 * 1_000., 50_000.]).collect();
        let reg_dom = test_domain(
            &k,
            TestFrame {
                bounds: Bounds(0., 0., 200_000., 100_000.),
                spacing: 1_000.,
                detail: Detail::Region,
                lineage: reg_lineage,
            },
            |p| {
                let x = p[0];
                let base = (2_000. - 0.009 * x).max(50.);
                // Sharp drop near world giant (~100 km) + two regional drops at 35 km and 165 km.
                let d_giant = 45. / (1. + ((x - 101_000.) / 350.).exp());
                let d_west = 38. / (1. + ((x - 35_000.) / 300.).exp());
                let d_east = 42. / (1. + ((x - 165_000.) / 300.).exp());
                base + d_giant + d_west + d_east
            },
            |p| {
                // Hard caprock upstream of 35 km, 101 km, 165 km; softer rock downstream.
                let near_ledge = [35_000., 101_000., 165_000.]
                    .iter()
                    .any(|&lx| p[0] <= lx && p[0] >= lx - 3_000.);
                if near_ledge {
                    (0.82, 0.15)
                } else {
                    (0.45, 0.35)
                }
            },
        );
        let mut reg_net = WaterNetwork::default();
        reg_net.capture(&reg_dom, &world_net).unwrap();
        reg_net.reaches[0].geometry = trace(&reg_pts);
        reg_net
            .resolve_waterfalls_and_rapids(&reg_dom, &WaterControls::default(), 7)
            .unwrap();

        let reg_falls: Vec<_> = reg_net
            .landforms
            .iter()
            .filter(|f| f.kind == "waterfall" || f.kind == "cataract")
            .collect();
        assert!(
            reg_falls.len() >= 3,
            "single river must realize multiple falls/cataracts with no 1-per-river cap, got {}",
            reg_falls.len()
        );
        // World giant kept its exact place_id and advanced location to Determined!
        let settled_giant = reg_falls
            .iter()
            .find(|f| f.subject.place_id == Some(giant_id))
            .expect("inherited World giant must preserve its place_id");
        assert_eq!(
            settled_giant
                .subject
                .profile
                .as_ref()
                .unwrap()
                .resolution
                .location,
            DimensionResolution::Determined
        );
        // Every newly realized peer has a distinct place_id.
        let unique_ids: std::collections::BTreeSet<Id> = reg_falls
            .iter()
            .filter_map(|f| f.subject.place_id)
            .collect();
        assert_eq!(unique_ids.len(), reg_falls.len());
    }

    #[test]
    fn parent_waterfall_stays_put_and_never_teleports_to_sharper_distant_drop() {
        let k = NativeGeos::new(0.01).unwrap();
        let lineage = Lineage::of_world(99).refined(b"stay-put-child");
        let river_id = Id::from_name("paired-river");
        let pts: Vec<Point> = (0..=100).map(|i| [i as f64 * 200., 5_000.]).collect();

        // Inherited Determined parent waterfall sits at x = 4_000 m; its old step smoothed out
        // in the child DEM, while a brand-new sharper 60 m cliff appears down at x = 14_000 m!
        let old_id = Id::from_name("rowworth-falls");
        let mut parent_fall = HydroFeature::new(
            old_id,
            "rivers",
            "waterfall",
            point([4_000., 5_000.]),
            river_id,
        );
        parent_fall.subject = SubjectMeta::default()
            .with_place_id(old_id)
            .with_profile(GeographicProfile::new(
                Commitment::Established,
                ResolutionState {
                    existence: DimensionResolution::Determined,
                    location: DimensionResolution::Determined,
                    extent: DimensionResolution::Approximate,
                    structure: DimensionResolution::Open,
                    composition: DimensionResolution::Open,
                    relationships: DimensionResolution::Determined,
                },
                FeatureAuthority::generated(),
            ))
            .with_role(
                CourseStretch::new(river_id, trace(&[[3_800., 5_000.], [4_200., 5_000.]]))
                    .to_named_role("reach-stretch"),
            );

        let dom = test_domain(
            &k,
            TestFrame {
                bounds: Bounds(0., 0., 20_000., 10_000.),
                spacing: 400.,
                detail: Detail::Region,
                lineage,
            },
            |p| {
                let x = p[0];
                let base = 500. - 0.002 * x;
                // Smooth around x = 4_000; massive 60 m cliff at x = 14_000!
                let distant_cliff = 60. / (1. + ((x - 14_000.) / 120.).exp());
                base + distant_cliff
            },
            |_| (0.75, 0.2),
        );
        let mut net = WaterNetwork::default();
        net.reaches
            .push(make_reach(river_id, &pts, 12., 25., false));
        net.landforms.push(parent_fall);
        net.resolve_waterfalls_and_rapids(&dom, &WaterControls::default(), 13)
            .unwrap();

        let falls: Vec<_> = net
            .landforms
            .iter()
            .filter(|f| f.kind == "waterfall" || f.kind == "cataract")
            .collect();
        assert_eq!(
            falls.len(),
            2,
            "must retain old falls AND discover the distant cliff separately"
        );
        let retained = falls
            .iter()
            .find(|f| f.subject.place_id == Some(old_id))
            .expect("Rowworth Falls must keep its identity");
        let retained_x = xy(k.interior_position(&retained.geometry).unwrap())[0];
        assert!(
            (retained_x - 4_000.).abs() < 250.,
            "Rowworth Falls must stay put near x=4000, not teleport to x=14000 (got x={retained_x:.0})"
        );
        let discovered = falls
            .iter()
            .find(|f| f.subject.place_id != Some(old_id))
            .unwrap();
        let disc_x = xy(k.interior_position(&discovered.geometry).unwrap())[0];
        assert!(
            (disc_x - 14_000.).abs() < 400.,
            "distant cliff must get a fresh lineage ID near x=14000 (got x={disc_x:.0})"
        );
    }

    #[test]
    fn city_scale_articulates_island_split_crest_and_decomposes_cataract_part_of_steps() {
        let k = NativeGeos::new(0.01).unwrap();
        let lineage = Lineage::of_world(7).refined(b"city-cataract");
        let river_id = Id::from_name("island-river");
        let pts: Vec<Point> = (0..=40).map(|i| [i as f64 * 25., 0.]).collect();

        // Wide channel polygon with an island splitting the waterfall crest at x = 500 m.
        let outer = vec![
            Position::xy(0., -40.),
            Position::xy(1_000., -40.),
            Position::xy(1_000., 40.),
            Position::xy(0., 40.),
            Position::xy(0., -40.),
        ];
        let island = vec![
            Position::xy(470., -10.),
            Position::xy(530., -10.),
            Position::xy(530., 10.),
            Position::xy(470., 10.),
            Position::xy(470., -10.),
        ];
        let channel_surface = Geometry::Polygon {
            coordinates: vec![outer, island],
        };

        let falls_id = Id::from_name("twin-arm-falls");
        let mut parent_fall =
            HydroFeature::new(falls_id, "rivers", "waterfall", point([500., 0.]), river_id);
        parent_fall.subject = SubjectMeta::default()
            .with_place_id(falls_id)
            .with_profile(GeographicProfile::new(
                Commitment::Established,
                ResolutionState::determined(),
                FeatureAuthority::generated(),
            ))
            .with_role(
                CourseStretch::new(river_id, trace(&[[480., 0.], [520., 0.]]))
                    .to_named_role("reach-stretch"),
            );

        let cataract_id = Id::from_name("stepped-cataract");
        let mut parent_cat = HydroFeature::new(
            cataract_id,
            "rivers",
            "cataract",
            trace(&[[100., 0.], [320., 0.]]),
            river_id,
        );
        parent_cat.subject = SubjectMeta::default()
            .with_place_id(cataract_id)
            .with_profile(GeographicProfile::new(
                Commitment::Established,
                ResolutionState {
                    existence: DimensionResolution::Determined,
                    location: DimensionResolution::Determined,
                    extent: DimensionResolution::Approximate,
                    structure: DimensionResolution::Open,
                    composition: DimensionResolution::Open,
                    relationships: DimensionResolution::Determined,
                },
                FeatureAuthority::generated(),
            ))
            .with_role(
                CourseStretch::new(river_id, trace(&[[100., 0.], [320., 0.]]))
                    .to_named_role("reach-stretch"),
            );

        let dom = test_domain(
            &k,
            TestFrame {
                bounds: Bounds(0., -200., 1_000., 200.),
                spacing: 20.,
                detail: Detail::Metric,
                lineage,
            },
            |p| 200. - 0.004 * p[0],
            |_| (0.7, 0.2),
        );
        let mut net = WaterNetwork::default();
        net.reaches.push(make_reach(river_id, &pts, 30., 45., true));
        net.landforms.push(HydroFeature::new(
            Id::v5(river_id, b"channel-surface"),
            "rivers",
            "channel-surface",
            channel_surface,
            river_id,
        ));
        net.landforms.push(parent_fall);
        net.landforms.push(parent_cat);
        net.resolve_waterfalls_and_rapids(&dom, &WaterControls::default(), 5)
            .unwrap();

        let articulated = net
            .landforms
            .iter()
            .find(|f| f.subject.place_id == Some(falls_id))
            .expect("falls retained at city scale");
        assert_eq!(
            articulated
                .attributes
                .get("crestArms")
                .and_then(|v| v.as_u64()),
            Some(2),
            "channel island must split city waterfall crest into two arms"
        );
        assert!(
            matches!(articulated.geometry, Geometry::MultiLineString { .. }),
            "split crest should publish as MultiLineString across both arms"
        );
        assert!(articulated.subject.roles.iter().any(|r| r.name == "crest"));

        let steps: Vec<_> = net
            .landforms
            .iter()
            .filter(|f| f.kind == "cataract-step")
            .collect();
        assert!(
            steps.len() >= 2,
            "city cataract must decompose into constituent steps, got {}",
            steps.len()
        );
        assert!(steps.iter().all(|s| {
            s.subject
                .relations
                .contains(&crate::resolution::Relation::PartOf { whole: cataract_id })
        }));
        // Resolvable city waterfall emits a local ChannelBed plunge pool; cataract does not stamp
        // a single giant crater at its centroid.
        assert!(
            net.amendments
                .iter()
                .any(|a| a.kind == Earthwork::ChannelBed && a.cause == falls_id),
            "city waterfall must emit a resolvable ChannelBed plunge pool"
        );
        assert!(
            !net.amendments
                .iter()
                .any(|a| a.kind == Earthwork::ChannelBed && a.cause == cataract_id),
            "multi-step cataract must not stamp a single point crater at its centroid"
        );
    }

    #[test]
    fn retained_cataract_projects_stretch_and_steps_onto_meandering_child_river() {
        let k = NativeGeos::new(0.01).unwrap();
        let lineage = Lineage::of_world(11).refined(b"meander-city");
        let river_id = Id::from_name("meander-river");
        // Child river curves 120 m south of the coarse parent straight chord y = 0.
        let pts: Vec<Point> = (0..=40)
            .map(|i| {
                let x = i as f64 * 25.;
                let y = -120. * (std::f64::consts::PI * x / 1_000.).sin();
                [x, y]
            })
            .collect();
        let river_geom = trace(&pts);
        let channel_surface = k.buffer(&river_geom, 22.).unwrap().unwrap();

        // Inherited Province cataract still holds the coarse straight chord along y = 0.
        let cat_id = Id::from_name("southmere-cataract");
        let mut parent_cat = HydroFeature::new(
            cat_id,
            "rivers",
            "cataract",
            trace(&[[150., 0.], [850., 0.]]),
            river_id,
        );
        parent_cat.subject = SubjectMeta::default()
            .with_place_id(cat_id)
            .with_profile(GeographicProfile::new(
                Commitment::Established,
                ResolutionState::determined(),
                FeatureAuthority::generated(),
            ))
            .with_role(
                CourseStretch::new(river_id, trace(&[[150., 0.], [850., 0.]]))
                    .to_named_role("reach-stretch"),
            );
        parent_cat
            .attributes
            .insert("dropM".into(), serde_json::json!(120.));

        let dom = test_domain(
            &k,
            TestFrame {
                bounds: Bounds(0., -300., 1_000., 150.),
                spacing: 25.,
                detail: Detail::Metric,
                lineage,
            },
            |p| 400. - 0.015 * p[0],
            |_| (0.75, 0.2),
        );
        let mut net = WaterNetwork::default();
        net.reaches.push(make_reach(river_id, &pts, 44., 90., true));
        net.landforms.push(HydroFeature::new(
            Id::v5(river_id, b"channel-surface"),
            "rivers",
            "channel-surface",
            channel_surface.clone(),
            river_id,
        ));
        net.landforms.push(parent_cat);
        net.resolve_waterfalls_and_rapids(&dom, &WaterControls::default(), 19)
            .unwrap();

        let retained = net
            .landforms
            .iter()
            .find(|f| f.subject.place_id == Some(cat_id))
            .expect("retained cataract preserved");
        // Midpoint of the projected cataract must follow the southern bend (near y = -120), NOT y = 0!
        let (mid, _) = sample_line_fraction(&k, &retained.geometry, 0.5).unwrap();
        assert!(
            mid[1] < -90.,
            "retained cataract stretch must project onto meandering child river, got mid={mid:?}"
        );
        let steps: Vec<_> = net
            .landforms
            .iter()
            .filter(|f| f.kind == "cataract-step")
            .collect();
        assert!(steps.len() >= 2);
        for step in &steps {
            let dist = k.distance(&step.geometry, &channel_surface).unwrap();
            assert!(
                dist < 1.,
                "every cataract step must sit on the meandering channel surface, got dist={dist}"
            );
        }
    }
}
