//! Reference consumer of the four-pillar [`crate::resolution`] library for waterfalls, cataracts,
//! rapids, and downstream recession gorges.
//!
//! ## Reference Pattern for Other Domains
//!
//! 1. **Persisted domain payload (`SubjectSet<CascadeDomain>`):** Keep only physical domain state
//!    (`drop_m`, `width_m`, `resistance`, constituent `steps`) on `D`; cross-scale identity
//!    (`place_id`), carrier coordinates (`CarrierAnchor`), spatial roles (`RoleSet`), and semantic
//!    provenance (`PartOf`, `ManifestationOf`) live on [`Subject<D>`].
//! 2. **Continuous scale derivation (`ScaleContext`):** Derive carrier floors, organizer windows,
//!    and discovery/landmark magnitudes continuously from `scale.spacing_m` and `scale.finest_m`
//!    with zero `Detail::{World, Region, Metric}` enum buckets or hard feature-count caps.
//! 3. **Manifold discovery (`organize_along_course` -> `Candidate<D>`):** Scan each eligible
//!    carrier with `atlas_hpc::PrefixProfile`, attach `CarrierAnchor`, `Locus`, `CourseStretch`,
//!    and `Influence`, and set `Salience::Landmark` vs `Salience::Subordinate`.
//! 4. **Multi-scale reconciliation (`refine_subjects`):** Re-project inherited parent subjects onto
//!    refined carrier geometry, match within stay-put `slack_m`, preserve authored
//!    `Authority::Required` pins, and decompose `decomposable` wholes (`cataract`) into
//!    `Salience::Subordinate` parts (`PartOf`) once local scale resolves individual steps.
//! 5. **Physical realization & secondary manifestations:** Reshape host corridors
//!    ([`shape_modulated_corridor`]), articulate bank-to-bank / island-split crests
//!    ([`articulate_transverse_crest`]), carve graded transverse escarpments
//!    ([`carve_transverse_scarp`]), and emit secondary landforms (`"gorge"` with
//!    `SemanticRelation::ManifestationOf`). The brink and the gorge walls are shaped below
//!    the river's width by the form each cascade draws from
//!    [`super::cascade_form::CASCADE_FORMS`].
use super::cascade_form::{CascadeFormFacts, CascadeGround, CascadeKind};
use super::cascade_lines::{cascade_form, shape_brink, shape_gorge, Shaping};
use super::*;
use crate::{
    chance::Chance,
    detail::DetailTrigger,
    forming::{corridor, Edge},
    resolution::{
        articulate_transverse_crest, carve_transverse_scarp, lineage_discovery_id,
        organize_along_course, project_onto_line, refine_subjects, sample_line_fraction,
        shape_modulated_corridor, slice_line_fraction, Authority, Candidate, CarrierAnchor,
        CarrierLookup, CorridorModulation, CourseOrganizeSpec, CourseRegime, CourseSegment,
        CourseStationSample, CourseStretch, Influence, Occupied, ProgressiveSpec,
        ReconciledSubject, RoleSet, Salience, SemanticRelation, Subject, SubjectMeta,
        TransverseScarpProfile,
    },
    scale::ScaleContext,
    spatial::trace_paths,
};
use atlas_hpc::PrefixProfile;
use serde_json::json;

// ---------------------------------------------------------------------------
// 1. Persisted Domain Payload (`SubjectSet<CascadeDomain>`)
// ---------------------------------------------------------------------------

/// Domain-specific physical state persisted in `WaterNetwork::cascades`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CascadeDomain {
    pub drop_m: f64,
    pub width_m: f64,
    pub resistance: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<CascadeLedge>,
}

/// One constituent ledge inside a multi-step cataract complex.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CascadeLedge {
    pub frac: f64,
    pub point: Point,
    pub tangent: Point,
    pub drop_m: f64,
}

// ---------------------------------------------------------------------------
// 2. Continuous Scale Parameters from `ScaleContext`
// ---------------------------------------------------------------------------

/// Continuous physical thresholds derived strictly from [`ScaleContext`] (`spacing_m`, `finest_m`).
struct CascadeScaleParams {
    scale: ScaleContext,
    min_carrier_width_m: f64,
    discovery_floor: f64,
    landmark_magnitude: f64,
    allow_rapids_texture: bool,
    shape_metric_corridors: bool,
    organize: CourseOrganizeSpec,
}

impl CascadeScaleParams {
    fn of(scale: ScaleContext) -> Self {
        let s = scale.spacing_m;
        let f = scale.finest_m;
        let step_m = (0.45 * f).max(4.0);
        let short_w = (2.4 * step_m).max(16.0);
        let bg_w = (8.5 * short_w).max(160.0);

        let min_impulse = 4.0 + 0.15 * s.sqrt() + 0.0021 * s;
        let min_sustained_rate = 0.022 + 0.055 * (1. - (-s / 4_500.).exp());
        let impulse_contrast = 1.85 + 0.50 * (1. - (-s / 1_200.).exp());

        Self {
            scale,
            min_carrier_width_m: 4.2 + 0.0042 * s,
            discovery_floor: 5.5 + 0.18 * s.sqrt() + 0.0023 * s,
            landmark_magnitude: 12.5 + 0.30 * s.sqrt() + 0.0025 * s,
            // Continental overviews promote landmark waterfalls/cataracts only; regional and local
            // maps also resolve unnamed rapids texture once finest sampling reaches <= 1 km.
            allow_rapids_texture: f <= 1_000.,
            shape_metric_corridors: scale.is_local(),
            organize: CourseOrganizeSpec {
                station_step_m: step_m,
                short_window_m: short_w,
                background_window_m: bg_w,
                min_impulse,
                min_sustained_rate,
                impulse_contrast,
                modifier_step_weight: 0.75,
                recovery_gap_m: short_w * 2.4,
                min_separation_m: short_w * 2.4,
            },
        }
    }
}

// ---------------------------------------------------------------------------
// 3–5. Discovery, Multi-Scale Reconciliation, and Physical Realization
// ---------------------------------------------------------------------------

impl WaterNetwork {
    /// Progressively discover, reconcile, articulate, and carve waterfalls, cataracts, rapids, and
    /// downstream recession gorges across all flowing reaches on this map.
    pub(super) fn resolve_waterfalls_and_rapids(
        &mut self,
        d: &Domain<'_>,
        c: &WaterControls,
        seed: u64,
    ) -> Result<(), String> {
        // Clear any pre-reconciliation cascade/gorge landforms captured from parent `landforms`;
        // `self.cascades` (`SubjectSet<CascadeDomain>`) is the sole cross-scale authority.
        self.landforms.retain(|f| {
            !matches!(
                f.kind.as_str(),
                "waterfall" | "cataract" | "rapids" | "gorge"
            )
        });

        let params = CascadeScaleParams::of(d.scale_context());
        let parent_set = (!self.cascades.is_empty()).then(|| self.cascades.clone());

        // Stage 3: Manifold discovery along eligible perennial river carriers.
        let mut profile = PrefixProfile::with_capacity(256);
        let empty_occupied = Occupied::new();
        let mut candidates: Vec<Candidate<CascadeDomain>> = Vec::new();

        for r in &self.reaches {
            if !r.perennial || r.width_m < params.min_carrier_width_m {
                continue;
            }
            let segments = organize_along_course(
                r.id,
                &r.geometry,
                &mut profile,
                &empty_occupied,
                &params.organize,
                &|pt, _| {
                    let site = (d.sample)(pt)?;
                    let h = match &d.fine_height {
                        Some(fh) => fh(pt, params.scale.finest_m)?,
                        None => site.height,
                    };
                    let competence =
                        (0.7 * site.hardness + 0.3 * (1. - site.permeability)).clamp(0., 1.);
                    Ok(CourseStationSample {
                        value: h,
                        modifier: competence,
                        width_m: r.width_m,
                    })
                },
            )?;
            for seg in segments {
                if let Some(cand) = segment_to_candidate(d, r, seg, &params) {
                    candidates.push(cand);
                }
            }
        }

        // Stage 4: Multi-scale reconciliation, `Authority::Required` pins, and `PartOf` decomposition.
        let authored = authored_waterfall_subjects(d, c, &self.reaches);
        let reach_map: BTreeMap<Id, Geometry> = self
            .reaches
            .iter()
            .map(|r| (r.id, r.geometry.clone()))
            .collect();
        let course_lookup = |cid: Id| reach_map.get(&cid).cloned();

        let merge_fn = |prev: &Subject<CascadeDomain>, cand: &Candidate<CascadeDomain>| {
            let kind = if prev.kind == "waterfall" || prev.kind == "cataract" {
                prev.kind.clone()
            } else {
                cand.kind.clone()
            };
            (kind, cand.domain.clone())
        };
        let decompose_fn = |whole: &Subject<CascadeDomain>, ctx: ScaleContext| {
            if !ctx.is_local() || whole.kind != "cataract" {
                return Vec::new();
            }
            decompose_cataract_steps(whole, &reach_map, ctx)
        };

        let prog_spec = ProgressiveSpec {
            lineage: d.lineage,
            scale: params.scale,
            tag: "cascade",
            carriers: CarrierLookup {
                course: Some(&course_lookup),
                body: None,
            },
            landmark_magnitude: params.landmark_magnitude,
            discovery_floor: params.discovery_floor,
            course_pad_frac: 0.025,
            merge_domain: Some(&merge_fn),
            retained_magnitude: None,
            decompose: Some(&decompose_fn),
        };

        let outcome = refine_subjects(
            d.kernel,
            parent_set.as_ref(),
            authored,
            candidates,
            &prog_spec,
        )?;
        self.cascades = outcome.persisted.clone();

        // Stage 5: Physical water-corridor modulation (before bank-to-bank crest clipping),
        // transverse scarp earthworks, and secondary `ManifestationOf` gorge landforms.
        if params.shape_metric_corridors {
            self.modulate_cascade_corridors(d, seed, params.scale, &outcome.records)?;
        }
        self.emit_reconciled_cascades(d, c, seed, &params, &outcome.records)
    }

    fn emit_reconciled_cascades(
        &mut self,
        d: &Domain<'_>,
        c: &WaterControls,
        seed: u64,
        params: &CascadeScaleParams,
        records: &[ReconciledSubject<CascadeDomain>],
    ) -> Result<(), String> {
        let surfaces_by_reach: BTreeMap<Id, Geometry> = self
            .landforms
            .iter()
            .filter(|f| f.kind == "channel-surface")
            .map(|f| (f.cause, f.geometry.clone()))
            .collect();
        let reaches_by_id: BTreeMap<Id, Reach> =
            self.reaches.iter().map(|r| (r.id, r.clone())).collect();
        let mut base_incision_by_reach: BTreeMap<Id, f64> = BTreeMap::new();
        if params.shape_metric_corridors {
            for r in &self.reaches {
                if let Ok(vp) = super::water_forms::metric_valley_profile(d, c, r) {
                    base_incision_by_reach.insert(r.id, vp.incision_depth_m);
                }
            }
        }

        let mut cascade_features: Vec<HydroFeature> = Vec::new();
        let mut gorge_features: Vec<HydroFeature> = Vec::new();

        for rec in records {
            let subj = &rec.subject;
            let CarrierAnchor::OnCourse { course_id, .. } = subj.anchor else {
                continue;
            };
            let Some(reach) = reaches_by_id.get(&course_id) else {
                continue;
            };
            let reach_len_m = d.kernel.length(&reach.geometry)?.max(1.);
            let base_incision_m = base_incision_by_reach
                .get(&course_id)
                .copied()
                .unwrap_or(reach.depth_m);
            let is_part = subj
                .relations
                .iter()
                .any(|r| matches!(r, SemanticRelation::PartOf { .. }));

            let (geom, maybe_gorge) = self.shape_cascade_geometry_and_earthworks(
                (d, c, seed, params),
                subj,
                reach,
                (reach_len_m, base_incision_m, is_part),
                surfaces_by_reach.get(&course_id),
            )?;
            if let Some(gf) = maybe_gorge {
                gorge_features.push(gf);
            }

            let mut hf = HydroFeature::new(subj.place_id, "rivers", &subj.kind, geom, course_id);
            hf.attributes
                .insert("dropMetres".into(), json!(subj.domain.drop_m));
            hf.attributes
                .insert("widthMetres".into(), json!(reach.width_m));
            hf.subject = subj.to_meta();
            cascade_features.push(hf);

            if !is_part && (subj.kind == "waterfall" || subj.kind == "cataract") {
                self.detail_triggers.push(DetailTrigger::disc(
                    subj.locus_point(),
                    (reach.width_m * 3.5 + 120.).max(params.scale.finest_m * 1.5),
                ));
            }
        }

        self.landforms.extend(cascade_features);
        self.landforms.extend(gorge_features);
        Ok(())
    }

    fn shape_cascade_geometry_and_earthworks(
        &mut self,
        (d, c, seed, params): (&Domain<'_>, &WaterControls, u64, &CascadeScaleParams),
        subj: &Subject<CascadeDomain>,
        reach: &Reach,
        (reach_len_m, base_incision_m, is_part): (f64, f64, bool),
        channel_surface: Option<&Geometry>,
    ) -> Result<(Geometry, Option<HydroFeature>), String> {
        let mut geom = subj.geometry.clone();
        let mut gorge = None;
        // The form this cascade takes shapes its brink and gorge below the river's width.
        let form = cascade_form(
            seed,
            subj.place_id,
            &CascadeGround {
                kind: if subj.kind == "cataract" {
                    CascadeKind::Cataract
                } else if is_part {
                    CascadeKind::Step
                } else {
                    CascadeKind::Fall
                },
                drop_m: subj.domain.drop_m,
                width_m: reach.width_m,
                resistance: subj.domain.resistance,
            },
        );

        if subj.kind == "waterfall" {
            let pt = subj.locus_point();
            let frac = match subj.anchor {
                CarrierAnchor::OnCourse { start_frac, .. } => start_frac,
                _ => 0.5,
            };
            let flow_dir =
                sample_line_fraction(&reach.geometry, frac).map_or([1., 0.], |(_, tan)| tan);
            let gorge_recession_m =
                (reach.width_m * 6.5 + subj.domain.drop_m * 8.5).max(reach.width_m * 2.5);
            let lip_offset_frac = (0.35 * reach.width_m / reach_len_m).clamp(0., 0.18);
            let end_gorge_frac =
                (frac + gorge_recession_m / reach_len_m).clamp(frac + lip_offset_frac, 1.);
            let curved_gorge = slice_line_fraction(
                &reach.geometry,
                (frac + lip_offset_frac).min(end_gorge_frac),
                end_gorge_frac,
            );

            if params.shape_metric_corridors {
                let bow_m = form.map_or(0.18, |f| f.bow) * reach.width_m * subj.domain.resistance;
                geom = articulate_transverse_crest(
                    d.kernel,
                    pt,
                    flow_dir,
                    reach.width_m,
                    bow_m,
                    channel_surface,
                )?;
                if let Some(form) = form {
                    geom = shape_brink(
                        d.kernel,
                        &geom,
                        flow_dir,
                        channel_surface,
                        Shaping {
                            form,
                            place_id: subj.place_id,
                            seed,
                            finest_m: params.scale.finest_m,
                        },
                    )?;
                }

                let earthwork_gorge_m = gorge_recession_m * 2.1;
                let end_earthwork_frac =
                    (frac + earthwork_gorge_m / reach_len_m).clamp(frac + lip_offset_frac, 1.);
                let graded_gorge = slice_line_fraction(
                    &reach.geometry,
                    (frac + lip_offset_frac).min(end_earthwork_frac),
                    end_earthwork_frac,
                );
                let scarp = carve_transverse_scarp(TransverseScarpProfile {
                    crest_center: pt,
                    downslope_dir: flow_dir,
                    corridor_width_m: reach.width_m,
                    drop_m: subj.domain.drop_m.max(3.),
                    base_incision_m,
                    rim_competence: subj.domain.resistance,
                    recession_length_m: earthwork_gorge_m,
                });
                for piece in scarp.earthwork_pieces_along(graded_gorge.as_ref()) {
                    if let Some(work) = c.shaping.amendment(
                        d,
                        subj.place_id,
                        Earthwork::ChannelBed,
                        &piece.axis,
                        piece.radius_m,
                        piece.displacement_m,
                    )? {
                        self.amendments.push(work);
                    }
                }
            }

            // Emit a downstream `"gorge"` landform whenever physical recession length resolves
            // across at least `1.8×` the map's finest sampling cell.
            if !is_part
                && subj.domain.drop_m >= 12.
                && subj.domain.resistance >= 0.34
                && gorge_recession_m >= params.scale.finest_m * 1.8
            {
                if let Some(axis) = &curved_gorge {
                    gorge = build_gorge_feature(
                        d,
                        seed,
                        params.scale,
                        (subj.place_id, form),
                        axis,
                        (reach.width_m, subj.domain.drop_m),
                    )?;
                }
            }
        } else if subj.kind == "cataract" && subj.domain.drop_m >= 14. {
            let (sf, ef) = match subj.anchor {
                CarrierAnchor::OnCourse {
                    start_frac,
                    end_frac,
                    ..
                } => (start_frac, end_frac),
                _ => (0.4, 0.6),
            };
            let tail_m = reach.width_m * 5.0 + subj.domain.drop_m * 5.0;
            let tail_frac = (tail_m / reach_len_m).clamp(0.01, 0.35);
            if let Some(gorge_axis) =
                slice_line_fraction(&reach.geometry, sf, (ef + tail_frac).min(1.))
            {
                if params.shape_metric_corridors {
                    if let Some(work) = c.shaping.amendment(
                        d,
                        subj.place_id,
                        Earthwork::ChannelBed,
                        &gorge_axis,
                        (reach.width_m * 1.15 + 0.35 * subj.domain.drop_m).max(8.),
                        -(base_incision_m + 0.72 * subj.domain.drop_m),
                    )? {
                        self.amendments.push(work);
                    }
                }
                let span_m = d.kernel.length(&gorge_axis)?;
                if subj.domain.resistance >= 0.34 && span_m >= params.scale.finest_m * 1.8 {
                    gorge = build_gorge_feature(
                        d,
                        seed,
                        params.scale,
                        (subj.place_id, form),
                        &gorge_axis,
                        (reach.width_m, subj.domain.drop_m),
                    )?;
                }
            }
        }

        Ok((geom, gorge))
    }

    fn modulate_cascade_corridors(
        &mut self,
        d: &Domain<'_>,
        seed: u64,
        scale: ScaleContext,
        records: &[ReconciledSubject<CascadeDomain>],
    ) -> Result<(), String> {
        let mut by_reach: BTreeMap<Id, Vec<&Subject<CascadeDomain>>> = BTreeMap::new();
        for rec in records {
            if rec.subject.kind == "waterfall" {
                if let CarrierAnchor::OnCourse { course_id, .. } = rec.subject.anchor {
                    by_reach.entry(course_id).or_default().push(&rec.subject);
                }
            }
        }
        if by_reach.is_empty() {
            return Ok(());
        }

        let mesh_m = scale.finest_m.max(4.);
        for (course_id, subjects) in by_reach {
            let Some(reach) = self.reaches.iter().find(|r| r.id == course_id) else {
                continue;
            };
            let total_m = d.kernel.length(&reach.geometry)?.max(1.);
            let mut mods: Vec<CorridorModulation> = Vec::new();
            for subj in subjects {
                let CarrierAnchor::OnCourse { start_frac, .. } = subj.anchor else {
                    continue;
                };
                let along_m = start_frac * total_m;
                let w = reach.width_m.max(4.);
                let is_part = subj
                    .relations
                    .iter()
                    .any(|r| matches!(r, SemanticRelation::PartOf { .. }));

                mods.push(CorridorModulation::Pinch {
                    along_m,
                    span_m: (w * 1.7).max(16.),
                    width_share: (0.86 - 0.16 * subj.domain.resistance).clamp(0.68, 0.90),
                });
                mods.push(CorridorModulation::Flare {
                    along_m: along_m + 0.35 * w,
                    length_m: (w * 2.6 + subj.domain.drop_m * 1.8).max(22.),
                    flare_width_m: w * (1.42 + 0.32 * (subj.domain.drop_m / 24.).min(1.5)),
                    asymmetry: 0.22,
                });

                let island_roll = Chance::for_seed(seed, "caprock island")
                    .about(&subj.place_id.to_bytes())
                    .between([1., 1.], [0., 1.]);
                let island_min_w = 20. + 14. * (1. - subj.domain.resistance);
                if w >= island_min_w
                    && subj.domain.resistance >= 0.38
                    && (!is_part || island_roll > 0.38)
                    && island_roll > 0.22
                {
                    let (pt, tan) = sample_line_fraction(&reach.geometry, start_frac)
                        .unwrap_or((subj.locus_point(), [1., 0.]));
                    mods.push(CorridorModulation::Island {
                        center: pt,
                        length_m: (w * 0.72).max(14.),
                        width_m: (w * 0.28).max(6.),
                        bearing_rad: tan[1].atan2(tan[0]),
                    });
                }
            }
            if mods.is_empty() {
                continue;
            }
            let edge = Edge::of_map(seed ^ 0x51a7_ca5c, "cascade channel surface", mesh_m);
            let base_w = reach.width_m.max(2.);
            if let Some(modulated) = shape_modulated_corridor(
                d.kernel,
                &reach.geometry,
                &|pt, _| reach.section(pt).map_or(base_w, |(sw, _)| sw.max(2.)),
                &mods,
                &edge,
            )? {
                if let Some(existing) = self
                    .landforms
                    .iter_mut()
                    .find(|f| f.kind == "channel-surface" && f.cause == course_id)
                {
                    existing.geometry = modulated;
                } else {
                    self.landforms.push(HydroFeature::new(
                        Id::v5(course_id, b"channel-surface"),
                        "rivers",
                        "channel-surface",
                        modulated,
                        course_id,
                    ));
                }
            }
        }
        Ok(())
    }
}

fn segment_to_candidate(
    d: &Domain<'_>,
    r: &Reach,
    seg: CourseSegment,
    params: &CascadeScaleParams,
) -> Option<Candidate<CascadeDomain>> {
    if !params.allow_rapids_texture && seg.regime == CourseRegime::SustainedSpan {
        return None;
    }
    let sample = (d.sample)(seg.center).ok()?;
    let center_comp = (0.7 * sample.hardness + 0.3 * (1. - sample.permeability)).clamp(0., 1.);
    // Include upstream modifier contrast so a hard caprock ledge over softer plunge-pool rock
    // retains its caprock competence even when `seg.center` sits right on the contact.
    let competence = (center_comp + 0.7 * seg.modifier_delta).clamp(0., 1.);

    // Weak, permeable beds grade out into rapids rather than holding vertical waterfall brinks.
    let regime = if competence < 0.26 && seg.total_change < 35. && seg.modifier_delta < 0.15 {
        if seg.mean_rate >= 0.025 {
            CourseRegime::SustainedSpan
        } else {
            return None;
        }
    } else {
        seg.regime
    };
    if !params.allow_rapids_texture && regime == CourseRegime::SustainedSpan {
        return None;
    }

    let (kind, salience, decomposable) = match regime {
        CourseRegime::LocalizedImpulse => ("waterfall", Salience::Landmark, false),
        CourseRegime::SteppedCluster => ("cataract", Salience::Landmark, true),
        CourseRegime::SustainedSpan => ("rapids", Salience::Subordinate, false),
    };

    let anchor = if regime == CourseRegime::LocalizedImpulse {
        CarrierAnchor::course_point(r.id, 0.5 * (seg.start_frac + seg.end_frac))
    } else {
        CarrierAnchor::course_stretch(r.id, seg.start_frac, seg.end_frac)
    };

    let slack_m = (0.85 * params.scale.spacing_m).max(params.scale.finest_m * 1.2);
    let mut roles = RoleSet::default().with_locus(seg.center, slack_m);
    if regime != CourseRegime::LocalizedImpulse {
        roles = roles.with_stretch(CourseStretch {
            course_id: r.id,
            geometry: seg.geometry.clone(),
            drop_m: seg.total_change,
            width_m: r.width_m,
        });
    }
    if regime != CourseRegime::SustainedSpan {
        let mist_reach = r.width_m * 4.0 + seg.total_change * 6.0;
        roles = roles.with_influence(Influence::new(
            seg.center,
            mist_reach,
            1. - (-seg.total_change / 40.).exp(),
        ));
    }

    let steps = seg
        .impulses
        .iter()
        .map(|s| CascadeLedge {
            frac: s.frac,
            point: s.point,
            tangent: s.tangent,
            drop_m: s.impulse,
        })
        .collect();
    let magnitude =
        seg.total_change * (0.65 + 0.35 * seg.peak_contrast.min(3.5)) * (0.7 + 0.3 * competence);

    Some(Candidate {
        kind: kind.into(),
        cause_id: r.id,
        geometry: seg.geometry,
        anchor,
        roles,
        salience,
        decomposable,
        magnitude,
        clearance_m: (params.scale.finest_m * 1.5).max(r.width_m * 1.5),
        domain: CascadeDomain {
            drop_m: seg.total_change,
            width_m: r.width_m,
            resistance: competence,
            steps,
        },
    })
}

fn decompose_cataract_steps(
    whole: &Subject<CascadeDomain>,
    reach_map: &BTreeMap<Id, Geometry>,
    ctx: ScaleContext,
) -> Vec<Candidate<CascadeDomain>> {
    let CarrierAnchor::OnCourse {
        course_id,
        start_frac,
        end_frac,
    } = whole.anchor
    else {
        return Vec::new();
    };
    let Some(course_geom) = reach_map.get(&course_id) else {
        return Vec::new();
    };

    let ledges: Vec<CascadeLedge> = if whole.domain.steps.len() >= 2 {
        whole
            .domain
            .steps
            .iter()
            .filter_map(|s| {
                let frac = s.frac.clamp(start_frac, end_frac);
                let (pt, tan) = sample_line_fraction(course_geom, frac)?;
                Some(CascadeLedge {
                    frac,
                    point: pt,
                    tangent: tan,
                    drop_m: s.drop_m,
                })
            })
            .collect()
    } else {
        let count = ((whole.domain.drop_m / 9.).round() as usize).clamp(2, 6);
        let span = (end_frac - start_frac).max(1e-3);
        (0..count)
            .filter_map(|i| {
                let u = (i as f64 + 0.5) / count as f64;
                let frac = (start_frac + span * u).clamp(0., 1.);
                let (pt, tan) = sample_line_fraction(course_geom, frac)?;
                Some(CascadeLedge {
                    frac,
                    point: pt,
                    tangent: tan,
                    drop_m: (whole.domain.drop_m / count as f64).max(2.0),
                })
            })
            .collect()
    };

    ledges
        .into_iter()
        .map(|ledge| Candidate {
            kind: "waterfall".into(),
            cause_id: whole.place_id,
            geometry: Geometry::Point {
                coordinates: Position::XY(ledge.point),
            },
            anchor: CarrierAnchor::course_point(course_id, ledge.frac),
            roles: RoleSet::default().with_locus(ledge.point, (0.4 * ctx.finest_m).max(6.)),
            salience: Salience::Subordinate,
            decomposable: false,
            magnitude: ledge.drop_m,
            clearance_m: (whole.domain.width_m * 0.8).max(12.),
            domain: CascadeDomain {
                drop_m: ledge.drop_m,
                width_m: whole.domain.width_m,
                resistance: whole.domain.resistance,
                steps: Vec::new(),
            },
        })
        .collect()
}

fn authored_waterfall_subjects(
    d: &Domain<'_>,
    c: &WaterControls,
    reaches: &[Reach],
) -> Vec<Subject<CascadeDomain>> {
    let mut out = Vec::new();
    for (idx, req) in c.requirements.iter().enumerate() {
        let WaterRequirement::Waterfall { near, tolerance_m } = *req else {
            continue;
        };
        let mut best: Option<(Id, Point, f64, f64, f64)> = None;
        for r in reaches.iter().filter(|r| r.perennial) {
            if let Some((proj, frac, dist)) = project_onto_line(&r.geometry, near) {
                if dist <= tolerance_m && best.is_none_or(|(_, _, _, best_d, _)| dist < best_d) {
                    best = Some((r.id, proj, frac, dist, r.width_m));
                }
            }
        }
        if let Some((course_id, proj, frac, _, width_m)) = best {
            let pid = lineage_discovery_id(d.lineage, course_id, "authored-waterfall", idx);
            out.push(
                Subject::new(
                    pid,
                    "waterfall",
                    Geometry::Point {
                        coordinates: Position::XY(proj),
                    },
                    CascadeDomain {
                        drop_m: 16.,
                        width_m,
                        resistance: 0.75,
                        steps: Vec::new(),
                    },
                )
                .with_anchor(CarrierAnchor::course_point(course_id, frac))
                .with_slack(tolerance_m.min(d.spacing).max(20.))
                .with_authority(Authority::Required),
            );
        }
    }
    out
}

fn build_gorge_feature(
    d: &Domain<'_>,
    seed: u64,
    scale: ScaleContext,
    (cascade_place_id, form): (Id, Option<&CascadeFormFacts>),
    gorge_axis: &Geometry,
    (width_m, drop_m): (f64, f64),
) -> Result<Option<HydroFeature>, String> {
    let mesh_m = scale.finest_m.max(4.);
    let axis_len_m = d.kernel.length(gorge_axis)?.max(1.);
    let gorge_half_w = (0.68 * width_m + 0.22 * drop_m)
        .max(mesh_m * 0.9)
        .min(0.24 * axis_len_m);
    if axis_len_m < gorge_half_w * 2.2 {
        return Ok(None);
    }
    let edge = Edge::of_map(
        seed ^ 0x6076_e5ca,
        "waterfall gorge",
        mesh_m.min(gorge_half_w),
    );
    let Some(mut raw) = corridor(d.kernel, gorge_axis, &|_, _| gorge_half_w, &edge)? else {
        return Ok(None);
    };
    if let Some(form) = form {
        let path: Vec<Point> = trace_paths(gorge_axis)
            .into_iter()
            .flatten()
            .map(xy)
            .collect();
        if let (Some(a), Some(b)) = (path.first(), path.last()) {
            let shaping = Shaping {
                form,
                place_id: cascade_place_id,
                seed,
                finest_m: mesh_m,
            };
            let along = [b[0] - a[0], b[1] - a[1]];
            if let Some(shaped) = shape_gorge(&raw, along, 2. * gorge_half_w, shaping) {
                raw = shaped;
            }
        }
    }
    let Some(clipped) = d.clip(&raw)?.and_then(atlas_map::regions::polygon) else {
        return Ok(None);
    };
    let gorge_id = lineage_discovery_id(d.lineage, cascade_place_id, "gorge", 0);
    let mut hf = HydroFeature::new(
        gorge_id,
        "geology",
        "gorge",
        clipped.clone(),
        cascade_place_id,
    );
    hf.attributes
        .insert("depthMetres".into(), json!((drop_m * 0.85).max(8.)));
    hf.subject = SubjectMeta::default()
        .with_place_id(gorge_id)
        .with_footprint(clipped)
        .with_relation(SemanticRelation::ManifestationOf {
            cause: cascade_place_id,
        });
    Ok(Some(hf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolution::SubjectSet;
    use atlas_gis::geometry::NativeGeos;

    fn test_reach(id: Id, coords: Vec<Point>, width_m: f64, metric: bool) -> Reach {
        Reach {
            id,
            pinned: false,
            downstream: None,
            outlet: Outlet {
                id: Id::from_name("sea"),
                kind: OutletKind::Ocean,
                position: *coords.last().unwrap(),
            },
            geometry: Geometry::LineString {
                coordinates: coords.into_iter().map(Position::XY).collect(),
            },
            contributing_area_m2: 2.5e9,
            runoff_m3_s: 140.,
            perennial: true,
            width_m,
            depth_m: 4.5,
            stages_m: [180., 10.],
            slope: 0.01,
            metric,
        }
    }

    #[test]
    fn metric_cataract_reprojects_onto_meander_modulates_channel_and_decomposes_into_subordinate_waterfalls(
    ) {
        let k = Box::leak(Box::new(NativeGeos::new(0.01).unwrap()));
        let reach_id = Id::from_name("southmere-river");
        let cat_id = Id::from_name("southmere-cataract");

        let mut net = WaterNetwork {
            reaches: vec![test_reach(
                reach_id,
                vec![[0., 0.], [400., -120.], [800., -120.], [1_200., 0.]],
                54.,
                true,
            )],
            ..Default::default()
        };
        let parent_subj = Subject::new(
            cat_id,
            "cataract",
            Geometry::LineString {
                coordinates: vec![Position::XY([380., 0.]), Position::XY([820., 0.])],
            },
            CascadeDomain {
                drop_m: 28.,
                width_m: 54.,
                resistance: 0.8,
                steps: Vec::new(),
            },
        )
        .with_anchor(CarrierAnchor::course_stretch(reach_id, 0.32, 0.68))
        .with_slack(250.)
        .with_decomposable(true);
        net.cascades = SubjectSet::from_subjects(vec![parent_subj]);

        let bounds = Bounds(-200., -400., 1_400., 400.);
        let dom = Domain {
            kernel: k,
            bounds,
            outline: rectangle(bounds),
            spacing: 24.,
            adaptive: 1,
            lineage: Lineage::of_world(19).refined(b"city"),
            detail: Detail::Metric,
            wrap: None,
            protected: Vec::new(),
            coast_distance: None,
            bed_height: None,
            fine_height: Some(Box::new(|pt, _| Ok(120. - 0.04 * pt[0]))),
            volcanic_thermal: None,
            sample: Box::new(|pt| {
                Ok(Site {
                    height: 120. - 0.04 * pt[0],
                    coast: 5_000.,
                    inland_sea: false,
                    permeability: 0.15,
                    hardness: 0.85,
                    crater: false,
                    climate: HydroClimate {
                        temperature_c: 12.,
                        seasonal_range_c: 8.,
                        rainfall_mm_year: 950.,
                        ..Default::default()
                    },
                })
            }),
        };

        net.resolve_waterfalls_and_rapids(&dom, &WaterControls::default(), 19)
            .unwrap();

        assert!(
            !net.landforms
                .iter()
                .any(|f| f.kind == "steep-reach" || f.kind == "cataract-step"),
            "retired steep-reach and cataract-step kinds must never be emitted"
        );
        let retained = net
            .landforms
            .iter()
            .find(|f| f.subject.place_id == Some(cat_id))
            .expect("cataract place_id preserved");
        let mid = xy(k.line_at(&retained.geometry, 0.5).unwrap());
        assert!(
            mid[1] < -80.,
            "reprojected cataract stretch must follow southern meander bend, got {mid:?}"
        );

        let parts: Vec<&HydroFeature> = net
            .landforms
            .iter()
            .filter(|f| {
                f.kind == "waterfall"
                    && f.subject
                        .relations
                        .contains(&SemanticRelation::PartOf { whole: cat_id })
            })
            .collect();
        assert!(parts.len() >= 2);
        assert!(
            parts
                .iter()
                .all(|p| p.subject.salience == Salience::Subordinate),
            "constituent cataract steps must be Salience::Subordinate so they do not spam regional labels"
        );
        assert!(
            net.landforms.iter().any(|f| f.kind == "channel-surface"),
            "modulated channel-surface polygon must be emitted on Metric waterfall/cataract reaches"
        );
    }

    #[test]
    fn inherited_metric_river_seats_into_curved_thalweg_and_carves_valley_escarpment_and_gorge() {
        let k = Box::leak(Box::new(NativeGeos::new(0.01).unwrap()));
        let reach_id = Id::from_name("escarpment-river");

        let parent_net = WaterNetwork {
            reaches: vec![test_reach(
                reach_id,
                vec![[0., 0.], [2_000., 0.]],
                38.,
                false,
            )],
            ..Default::default()
        };

        let terrain_h = |pt: Point| -> f64 {
            let valley_y = -160. * (std::f64::consts::PI * (pt[0] / 2_000.).clamp(0., 1.)).sin();
            let cross = (pt[1] - valley_y).abs();
            let valley_wall = 0.22 * cross + 0.0004 * cross * cross;
            let step = if pt[0] < 985. {
                0.
            } else if pt[0] > 1_015. {
                -26.
            } else {
                -26. * ((pt[0] - 985.) / 30.)
            };
            220. - 0.012 * pt[0] + step + valley_wall
        };

        let bounds = Bounds(0., -500., 2_000., 500.);
        let dom = Domain {
            kernel: k,
            bounds,
            outline: rectangle(bounds),
            spacing: 45.,
            adaptive: 8,
            lineage: Lineage::of_world(23).refined(b"escarpment-city"),
            detail: Detail::Metric,
            wrap: None,
            protected: Vec::new(),
            coast_distance: Some(Box::new(|pt| Ok(3_000. - pt[0]))),
            bed_height: Some(Box::new(move |pt| Ok(terrain_h(pt)))),
            fine_height: Some(Box::new(move |pt, _| Ok(terrain_h(pt)))),
            volcanic_thermal: None,
            sample: Box::new(move |pt| {
                let hard = if pt[0] <= 1_005. { 0.88 } else { 0.42 };
                Ok(Site {
                    height: terrain_h(pt),
                    coast: 3_000. - pt[0],
                    inland_sea: false,
                    permeability: 0.14,
                    hardness: hard,
                    crater: false,
                    climate: HydroClimate {
                        temperature_c: 11.,
                        seasonal_range_c: 7.,
                        rainfall_mm_year: 920.,
                        ..Default::default()
                    },
                })
            }),
        };

        let ice = IceGeography::default();
        let up =
            crate::geography::Upstream::of(crate::processes::ProcessId::RiversLakes).with(&ice);
        let child_net =
            WaterNetwork::generate(&dom, &up, 23, &WaterControls::default(), Some(&parent_net))
                .unwrap();

        let refined_reach = child_net
            .reaches
            .iter()
            .find(|r| r.id == reach_id)
            .expect("inherited trunk reach retained");
        let mid = xy(k.line_at(&refined_reach.geometry, 0.5).unwrap());
        assert!(
            mid[1] < -110.,
            "inherited straight chord must seat into southern valley thalweg (y ≈ -160), got {mid:?}"
        );

        let falls = child_net
            .landforms
            .iter()
            .find(|f| f.kind == "waterfall" && f.cause == reach_id)
            .expect("caprock escarpment on trunk river must discover a waterfall");
        let falls_place = falls.subject.place_id.unwrap();
        let gorge = child_net
            .landforms
            .iter()
            .find(|f| f.kind == "gorge" && f.cause == falls_place)
            .expect("competent waterfall escarpment must emit a downstream gorge feature");
        assert!(gorge
            .subject
            .relations
            .contains(&SemanticRelation::ManifestationOf { cause: falls_place }));

        let works = Earthworks::new(k, &child_net.amendments).unwrap();
        let lip_pt = falls
            .subject
            .place_id
            .and_then(|pid| {
                child_net
                    .cascades
                    .get(pid)
                    .ok()
                    .flatten()
                    .map(|s| s.locus_point())
            })
            .unwrap();
        let up_pt = [lip_pt[0] - 45., lip_pt[1]];
        let plunge_pt = [lip_pt[0] + 22., lip_pt[1]];
        let far_bank = [lip_pt[0], lip_pt[1] + 380.];
        let d_up = works.displacement(up_pt).unwrap();
        let d_plunge = works.displacement(plunge_pt).unwrap();
        let d_far = works.displacement(far_bank).unwrap();
        assert!(
            d_up < -4. && d_far == 0.,
            "carve_valley_corridor must incise the valley floor while leaving distant hillsides untouched: d_up={d_up}, d_far={d_far}"
        );
        assert!(
            d_plunge < d_up - 12.,
            "carve_transverse_scarp must cut a sharp step below the upstream valley floor: d_plunge={d_plunge} vs d_up={d_up}"
        );
    }
}
