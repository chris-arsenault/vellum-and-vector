//! Compositional resolution primitives bridging catalogued material facts (`atlas_materials::Rock`),
//! orthogonal [`atlas_catalogue::Weighed`] morphology catalogues, and physical corridor/terrain
//! shapers — with every threshold derived continuously from physical carrier proportions and
//! `ScaleContext::detail_m` rather than fixed-metre floors.
use super::{
    organizers::CourseStationSample,
    runner::{sample_line_fraction, slice_line_fraction},
    shaping::{
        articulate_transverse_crest, carve_transverse_scarp, grade_sill_and_basin, BasinProfile,
        CorridorModulation, EarthworkPiece, TransverseScarpProfile,
    },
};
use crate::{chance::Chance, spatial::Point};
use atlas_catalogue::{Catalogue, Closed, Inputs, Weighed};
use atlas_hpc::PrefixProfile;
use atlas_map::{spatial::SpatialKernel, Geometry, Id, Position};
use atlas_materials::Rock;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// 1. Normalized Material & Carrier Context (`SiteContext`)
// ---------------------------------------------------------------------------

/// Normalized material, structural, geometric, and forcing context at a candidate site, used as
/// [`Inputs`] for orthogonal [`Weighed`] morphology catalogues.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SiteContext {
    pub hardness: f64,
    pub bedding: f64,
    pub jointing: f64,
    pub solubility: f64,
    pub permeability: f64,
    pub undercutting: f64,
    pub massive_cliff: f64,
    pub fracture_slot: f64,
    pub travertine: f64,
    pub aspect_relief_over_width: f64,
    pub confinement: f64,
    pub flux_power: f64,
    pub glaciation: f64,
    pub age_maturity: f64,
}

impl SiteContext {
    pub fn from_rocks(upper: Rock, lower: Rock) -> Self {
        let up = upper.item();
        let lo = lower.item();
        Self {
            hardness: up.hardness(),
            bedding: up.bedding.clamp(0., 1.),
            jointing: up.jointing.clamp(0., 1.),
            solubility: up.solubility.clamp(0., 1.),
            permeability: up.permeability(),
            undercutting: up.caprock_undercutting(lo),
            massive_cliff: up.massive_cliff_habit(),
            fracture_slot: up.fracture_slot_habit(),
            travertine: up.travertine_habit().max(0.7 * lo.travertine_habit()),
            aspect_relief_over_width: 0.5,
            confinement: 0.45,
            flux_power: 0.5,
            glaciation: 0.0,
            age_maturity: 0.55,
        }
    }

    pub fn with_geometry(mut self, relief_m: f64, width_m: f64, confinement: f64) -> Self {
        self.aspect_relief_over_width = (relief_m.max(0.) / width_m.max(1.)).clamp(0., 25.);
        self.confinement = confinement.clamp(0., 1.);
        self
    }

    pub fn with_forcing(mut self, flux_power: f64, glaciation: f64, age_maturity: f64) -> Self {
        self.flux_power = flux_power.clamp(0., 1.);
        self.glaciation = glaciation.clamp(0., 1.);
        self.age_maturity = age_maturity.clamp(0., 1.);
        self
    }
}

impl Inputs for SiteContext {
    fn typical() -> Self {
        Self::from_rocks(Rock::Sandstone, Rock::Shale)
            .with_geometry(18., 28., 0.5)
            .with_forcing(0.55, 0.0, 0.6)
    }
}

/// Deterministically draw one item from a [`Weighed`] [`Catalogue`] for `subject_id` using
/// `atlas_chance::Chance::item`.
pub fn draw_weighed<I, In>(
    catalogue: &'static Catalogue<I>,
    seed: u64,
    purpose: &str,
    subject_id: Id,
    inputs: &In,
) -> Option<&'static I>
where
    I: Weighed<In>,
    In: ?Sized,
{
    Chance::for_seed(seed, purpose)
        .about(&subject_id.to_bytes())
        .item(catalogue, [0., 0.], inputs)
}

// ---------------------------------------------------------------------------
// 2. Orthogonal Corridor Scarp Operator Algebra
// ---------------------------------------------------------------------------

/// Transverse crest or front planform operator across a corridor.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PlanformOp {
    BowedCrest {
        bow_per_width: f64,
    },
    SteppedTiers {
        min_tiers: u8,
        max_tiers: u8,
        spacing_per_width: f64,
        bow_per_width: f64,
    },
}

/// Lateral flow-division or upstream-impoundment operator across the front.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SplitOp {
    Unbroken {
        throat_width_share: f64,
        throat_span_per_width: f64,
    },
    /// Resistant mid-channel caprock island(s) splitting the channel and transverse crest into
    /// separate arms once carrier width spans `min_detail_spans * finest_m`.
    MidObstacle {
        min_detail_spans: f64,
        length_per_width: f64,
        width_share: f64,
        max_islands: u8,
    },
    UpstreamImpoundment {
        length_per_width: f64,
        width_mult: f64,
        sill_rise_share: f64,
        depression_share: f64,
    },
}

/// Vertical relief and longitudinal recession operator deforming the terrain surface.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DeformOp {
    /// Sharp transverse scarp face followed by a downslope trough or headward-recessed canyon
    /// when `emits_recession_gorge` holds and `drop / width >= min_drop_over_width`.
    RecessedScarp {
        recession_per_width: f64,
        recession_per_drop: f64,
        rim_bench_share: f64,
        emits_recession_gorge: bool,
        min_drop_over_width: f64,
    },
    SteppedBenches {
        bench_span_per_width: f64,
        bench_span_per_drop: f64,
        incision_share: f64,
    },
}

/// Downstream receiver / cliff-toe morphological response operator.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ToeOp {
    ScourFlare {
        offset_per_width: f64,
        length_per_width: f64,
        length_per_drop: f64,
        width_mult: f64,
        drop_width_bonus: f64,
        asymmetry: f64,
        extra_scour_share: f64,
        outlet_pinch_share: f64,
    },
    TalusRunout {
        length_per_width: f64,
        length_per_drop: f64,
        pinch_share: f64,
        apron_rise_share: f64,
    },
    DammedLowerPool {
        length_per_width: f64,
        width_mult: f64,
        depression_share: f64,
        sill_rise_share: f64,
    },
}

/// Orthogonal 4-part assembly defining a corridor scarp/locus without noun-level templates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LocusAssembly {
    pub planform: PlanformOp,
    pub split: SplitOp,
    pub deform: DeformOp,
    pub toe: ToeOp,
}

/// Physical carrier inputs at one locus passed to [`corridor_locus_modulations`] and
/// [`realize_corridor_locus`].
pub struct CorridorLocusSpec<'a> {
    pub seed: u64,
    pub place_id: Id,
    pub course: &'a Geometry,
    pub course_len_m: f64,
    pub frac: f64,
    pub locus_point: Point,
    pub corridor_width_m: f64,
    pub relief_m: f64,
    pub base_incision_m: f64,
    pub rim_competence: f64,
    pub detail_m: f64,
    pub shape_corridor: bool,
    pub assembly: LocusAssembly,
}

/// Mid-brink island geometry resolved during [`corridor_locus_modulations`], enabling `Decompose`
/// to expose divided brink islands and arms as addressable `PartOf` subjects (Essay §§07, 11).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrinkIsland {
    pub center: Point,
    pub length_m: f64,
    pub width_m: f64,
    pub bearing_rad: f64,
}

/// Geometric and terrain outputs composed by [`realize_corridor_locus`].
pub struct RealizedLocus {
    pub crest_geometry: Geometry,
    pub earthworks: Vec<EarthworkPiece>,
    pub recession_gorge_axis: Option<Geometry>,
    pub islands: Vec<BrinkIsland>,
}

/// Deterministic mid-brink island layout when `SplitOp::MidObstacle` resolves across `finest_m`.
pub fn resolve_brink_islands(spec: &CorridorLocusSpec<'_>) -> Vec<BrinkIsland> {
    let SplitOp::MidObstacle {
        min_detail_spans,
        length_per_width,
        width_share,
        max_islands,
    } = spec.assembly.split
    else {
        return Vec::new();
    };
    let w = spec.corridor_width_m.max(spec.detail_m);
    let threshold_m = min_detail_spans.max(2.5) * spec.detail_m;
    if !spec.shape_corridor || w < threshold_m {
        return Vec::new();
    }
    let (pt, tan) =
        sample_line_fraction(spec.course, spec.frac).unwrap_or((spec.locus_point, [1., 0.]));
    let normal = [-tan[1], tan[0]];
    let bearing_rad = tan[1].atan2(tan[0]);
    let roll = Chance::for_seed(spec.seed, "locus.mid_obstacle").about(&spec.place_id.to_bytes());
    let count = if max_islands >= 2 && w >= threshold_m * 2.1 && roll.happens([1., 0.], 0.45) {
        2
    } else {
        1
    };
    if count == 1 {
        let lat_jitter = roll.signed([2., 0.]) * 0.08 * w;
        vec![BrinkIsland {
            center: [
                pt[0] + normal[0] * lat_jitter,
                pt[1] + normal[1] * lat_jitter,
            ],
            length_m: (w * length_per_width).max(1.5 * spec.detail_m),
            width_m: (w * width_share).max(spec.detail_m),
            bearing_rad,
        }]
    } else {
        [-1.0_f64, 1.0_f64]
            .into_iter()
            .map(|side| {
                let offset = side * 0.22 * w;
                BrinkIsland {
                    center: [pt[0] + normal[0] * offset, pt[1] + normal[1] * offset],
                    length_m: (w * length_per_width * 0.82).max(1.5 * spec.detail_m),
                    width_m: (w * width_share * 0.62).max(spec.detail_m),
                    bearing_rad,
                }
            })
            .collect()
    }
}

/// Compute all [`CorridorModulation`]s (`Pinch`, `Flare`, `Island`) contributed by `spec.assembly`
/// along `spec.course` so the host corridor polygon can be shaped prior to crest clipping.
pub fn corridor_locus_modulations(spec: &CorridorLocusSpec<'_>) -> Vec<CorridorModulation> {
    if !spec.shape_corridor {
        return Vec::new();
    }
    let w = spec.corridor_width_m.max(spec.detail_m);
    let drop = spec.relief_m.max(0.5 * spec.detail_m);
    let total_m = spec.course_len_m.max(1.);
    let along_m = spec.frac.clamp(0., 1.) * total_m;

    let mut mods = Vec::with_capacity(6);

    match spec.assembly.split {
        SplitOp::Unbroken {
            throat_width_share,
            throat_span_per_width,
        } => {
            mods.push(CorridorModulation::Pinch {
                along_m,
                span_m: (w * throat_span_per_width.max(0.8)).max(2.0 * spec.detail_m),
                width_share: throat_width_share.clamp(0.38, 0.96),
            });
        }
        SplitOp::MidObstacle { .. } => {
            let islands = resolve_brink_islands(spec);
            if islands.is_empty() {
                mods.push(CorridorModulation::Pinch {
                    along_m,
                    span_m: (w * 1.4).max(2.0 * spec.detail_m),
                    width_share: 0.86,
                });
            } else {
                for isl in islands {
                    mods.push(CorridorModulation::Island {
                        center: isl.center,
                        length_m: isl.length_m,
                        width_m: isl.width_m,
                        bearing_rad: isl.bearing_rad,
                    });
                }
            }
        }
        SplitOp::UpstreamImpoundment {
            length_per_width,
            width_mult,
            ..
        } => {
            let pond_len = (w * length_per_width.max(1.2)).max(3.0 * spec.detail_m);
            mods.push(CorridorModulation::Flare {
                along_m: (along_m - 0.92 * pond_len).max(0.),
                length_m: pond_len,
                flare_width_m: w * width_mult.max(1.15),
                asymmetry: -0.25,
            });
            mods.push(CorridorModulation::Pinch {
                along_m,
                span_m: (w * 0.9).max(2.0 * spec.detail_m),
                width_share: 0.88,
            });
        }
    }

    if let PlanformOp::SteppedTiers {
        min_tiers,
        max_tiers,
        spacing_per_width,
        ..
    } = spec.assembly.planform
    {
        let tiers = resolved_tier_count(spec, min_tiers, max_tiers);
        let step_m = (w * spacing_per_width.max(0.6)).max(spec.detail_m * 1.2);
        for k in 0..tiers {
            let s_k = along_m + (k as f64) * step_m;
            if s_k < total_m {
                mods.push(CorridorModulation::Flare {
                    along_m: s_k + 0.25 * step_m,
                    length_m: (0.75 * step_m).max(1.5 * spec.detail_m),
                    flare_width_m: w * 1.24,
                    asymmetry: 0.0,
                });
            }
        }
    }

    match spec.assembly.toe {
        ToeOp::ScourFlare {
            offset_per_width,
            length_per_width,
            length_per_drop,
            width_mult,
            drop_width_bonus,
            asymmetry,
            outlet_pinch_share,
            ..
        } => {
            let flare_start = along_m + offset_per_width * w;
            let flare_len =
                (w * length_per_width + drop * length_per_drop).max(3.0 * spec.detail_m);
            let aspect = (drop / w.max(1.)).min(1.6);
            let flare_w = w * (width_mult + drop_width_bonus * aspect).max(1.08);
            mods.push(CorridorModulation::Flare {
                along_m: flare_start,
                length_m: flare_len,
                flare_width_m: flare_w,
                asymmetry,
            });
            if outlet_pinch_share < 0.95 {
                mods.push(CorridorModulation::Pinch {
                    along_m: (flare_start + 0.92 * flare_len).min(total_m),
                    span_m: (w * 1.3).max(2.0 * spec.detail_m),
                    width_share: outlet_pinch_share.clamp(0.45, 0.95),
                });
            }
        }
        ToeOp::TalusRunout {
            length_per_width,
            length_per_drop,
            pinch_share,
            ..
        } => {
            let runout_len =
                (w * length_per_width + drop * length_per_drop).max(2.5 * spec.detail_m);
            mods.push(CorridorModulation::Pinch {
                along_m: (along_m + 0.45 * runout_len).min(total_m),
                span_m: runout_len,
                width_share: pinch_share.clamp(0.45, 0.92),
            });
        }
        ToeOp::DammedLowerPool {
            length_per_width,
            width_mult,
            ..
        } => {
            let pool_len = (w * length_per_width.max(1.5)).max(3.0 * spec.detail_m);
            let pool_start = along_m + 0.40 * w;
            mods.push(CorridorModulation::Flare {
                along_m: pool_start,
                length_m: pool_len,
                flare_width_m: w * width_mult.max(1.25),
                asymmetry: 0.1,
            });
            mods.push(CorridorModulation::Pinch {
                along_m: (pool_start + pool_len).min(total_m),
                span_m: (w * 1.1).max(2.0 * spec.detail_m),
                width_share: 0.72,
            });
        }
    }

    mods
}

/// Realize the composed crest geometry, non-circular terrain [`EarthworkPiece`]s, optional
/// downstream recession-gorge axis, and resolved [`BrinkIsland`]s for any [`LocusAssembly`].
pub fn realize_corridor_locus(
    kernel: &dyn SpatialKernel,
    spec: &CorridorLocusSpec<'_>,
    host_corridor: Option<&Geometry>,
) -> Result<RealizedLocus, String> {
    let w = spec.corridor_width_m.max(spec.detail_m);
    let drop = spec.relief_m.max(0.25 * spec.detail_m);
    let total_m = spec.course_len_m.max(1.);
    let frac = spec.frac.clamp(0., 1.);
    let (pt, flow_dir) =
        sample_line_fraction(spec.course, frac).unwrap_or((spec.locus_point, [1., 0.]));
    let normal = [-flow_dir[1], flow_dir[0]];
    let islands = resolve_brink_islands(spec);

    let crest_geometry = if spec.shape_corridor {
        match spec.assembly.planform {
            PlanformOp::BowedCrest { bow_per_width } => articulate_transverse_crest(
                kernel,
                pt,
                flow_dir,
                w,
                (bow_per_width * w).max(0.),
                host_corridor,
            )?,
            PlanformOp::SteppedTiers {
                min_tiers,
                max_tiers,
                spacing_per_width,
                bow_per_width,
            } => {
                let tiers = resolved_tier_count(spec, min_tiers, max_tiers);
                let step_frac =
                    ((w * spacing_per_width.max(0.6)).max(spec.detail_m * 1.1) / total_m).min(0.12);
                let mut lines: Vec<Vec<Position>> = Vec::new();
                for k in 0..tiers {
                    let fk = (frac + (k as f64) * step_frac).min(0.995);
                    let (tk_pt, tk_dir) =
                        sample_line_fraction(spec.course, fk).unwrap_or((pt, flow_dir));
                    let tier_crest = articulate_transverse_crest(
                        kernel,
                        tk_pt,
                        tk_dir,
                        w,
                        (bow_per_width * w).max(0.),
                        host_corridor,
                    )?;
                    lines.extend(
                        crate::spatial::trace_paths(&tier_crest)
                            .into_iter()
                            .filter(|p| p.len() >= 2),
                    );
                }
                match lines.len() {
                    0 => Geometry::Point {
                        coordinates: Position::XY(pt),
                    },
                    1 => Geometry::LineString {
                        coordinates: lines.into_iter().next().unwrap(),
                    },
                    _ => Geometry::MultiLineString { coordinates: lines },
                }
            }
        }
    } else {
        Geometry::Point {
            coordinates: Position::XY(pt),
        }
    };

    let mut earthworks: Vec<EarthworkPiece> = Vec::new();
    let mut recession_gorge_axis: Option<Geometry> = None;

    if spec.shape_corridor {
        if let SplitOp::UpstreamImpoundment {
            length_per_width,
            sill_rise_share,
            depression_share,
            ..
        } = spec.assembly.split
        {
            let pond_len = (w * length_per_width.max(1.2)).max(2.5 * spec.detail_m);
            let up_start = (frac - pond_len / total_m).clamp(0., frac);
            let basin_area =
                slice_line_fraction(spec.course, up_start, frac).unwrap_or_else(|| {
                    Geometry::Point {
                        coordinates: Position::XY([
                            pt[0] - flow_dir[0] * 0.5 * pond_len,
                            pt[1] - flow_dir[1] * 0.5 * pond_len,
                        ]),
                    }
                });
            let sill_half = 0.72 * w;
            let sill_axis = Geometry::LineString {
                coordinates: vec![
                    Position::XY([pt[0] - normal[0] * sill_half, pt[1] - normal[1] * sill_half]),
                    Position::XY([pt[0] + normal[0] * sill_half, pt[1] + normal[1] * sill_half]),
                ],
            };
            earthworks.extend(grade_sill_and_basin(&BasinProfile {
                basin_area,
                sill_axis: Some(sill_axis),
                floor_depression_m: spec.base_incision_m + depression_share.max(0.) * drop,
                sill_rise_m: sill_rise_share.max(0.) * drop,
                margin_taper_m: (0.85 * w).max(spec.detail_m),
            }));
        }
    }

    match spec.assembly.deform {
        DeformOp::RecessedScarp {
            recession_per_width,
            recession_per_drop,
            rim_bench_share,
            emits_recession_gorge,
            min_drop_over_width,
        } => {
            let recession_m = (w * recession_per_width + drop * recession_per_drop).max(1.4 * w);
            let lip_offset_frac = (0.35 * w / total_m).clamp(0., 0.18);
            let gorge_start = (frac + lip_offset_frac).min(1.);
            let gorge_end = (frac + recession_m / total_m).clamp(gorge_start, 1.);

            if spec.shape_corridor {
                let earthwork_m = (recession_m * 1.85).max(2.4 * w);
                let ew_end = (frac + earthwork_m / total_m).clamp(gorge_start, 1.);
                let graded_axis = slice_line_fraction(spec.course, gorge_start, ew_end);
                let scarp = carve_transverse_scarp(TransverseScarpProfile {
                    crest_center: pt,
                    downslope_dir: flow_dir,
                    corridor_width_m: w,
                    drop_m: drop,
                    base_incision_m: spec.base_incision_m,
                    rim_competence: (spec.rim_competence * rim_bench_share).clamp(0., 1.),
                    recession_length_m: earthwork_m,
                });
                earthworks.extend(scarp.earthwork_pieces_along(graded_axis.as_ref()));
            }

            if emits_recession_gorge
                && spec.relief_m >= min_drop_over_width * w
                && recession_m >= spec.detail_m * 2.4
            {
                recession_gorge_axis = slice_line_fraction(spec.course, gorge_start, gorge_end);
            }
        }
        DeformOp::SteppedBenches {
            bench_span_per_width,
            bench_span_per_drop,
            incision_share,
        } => {
            if spec.shape_corridor {
                let tiers = match spec.assembly.planform {
                    PlanformOp::SteppedTiers {
                        min_tiers,
                        max_tiers,
                        ..
                    } => resolved_tier_count(spec, min_tiers, max_tiers),
                    PlanformOp::BowedCrest { .. } => 3,
                };
                let total_span_m =
                    (w * bench_span_per_width + drop * bench_span_per_drop).max(3.0 * w);
                let step_m = (total_span_m / tiers.max(2) as f64).max(1.2 * w);
                let per_step_drop = drop * incision_share.clamp(0.35, 1.0) / tiers.max(1) as f64;
                for k in 0..tiers {
                    let fk = (frac + (k as f64 * step_m) / total_m).min(0.995);
                    let (tk_pt, tk_dir) =
                        sample_line_fraction(spec.course, fk).unwrap_or((pt, flow_dir));
                    let step_end = (fk + (step_m * 1.6) / total_m).clamp(fk, 1.);
                    let step_axis = slice_line_fraction(spec.course, fk, step_end);
                    let scarp = carve_transverse_scarp(TransverseScarpProfile {
                        crest_center: tk_pt,
                        downslope_dir: tk_dir,
                        corridor_width_m: w,
                        drop_m: per_step_drop,
                        base_incision_m: spec.base_incision_m + (k as f64) * 0.35 * per_step_drop,
                        rim_competence: (0.6 * spec.rim_competence).clamp(0.15, 0.85),
                        recession_length_m: (step_m * 1.6).max(2.4 * w),
                    });
                    earthworks.extend(scarp.earthwork_pieces_along(step_axis.as_ref()));
                }
            }
        }
    }

    if spec.shape_corridor {
        match spec.assembly.toe {
            ToeOp::ScourFlare {
                offset_per_width,
                extra_scour_share,
                ..
            } if extra_scour_share > 0.01 => {
                let bowl_center = [
                    pt[0] + flow_dir[0] * (offset_per_width + 0.85) * w,
                    pt[1] + flow_dir[1] * (offset_per_width + 0.85) * w,
                ];
                let cross_half = 0.55 * w;
                let bowl_bar = Geometry::LineString {
                    coordinates: vec![
                        Position::XY([
                            bowl_center[0] - normal[0] * cross_half,
                            bowl_center[1] - normal[1] * cross_half,
                        ]),
                        Position::XY([
                            bowl_center[0] + normal[0] * cross_half,
                            bowl_center[1] + normal[1] * cross_half,
                        ]),
                    ],
                };
                earthworks.push(EarthworkPiece {
                    axis: bowl_bar,
                    radius_m: (0.78 * w).max(spec.detail_m),
                    displacement_m: -(spec.base_incision_m + (1.0 + extra_scour_share) * drop),
                });
            }
            ToeOp::TalusRunout {
                length_per_width,
                length_per_drop,
                apron_rise_share,
                ..
            } if apron_rise_share > 0.01 => {
                let runout_m =
                    (w * length_per_width + drop * length_per_drop).max(2.5 * spec.detail_m);
                for side in [-1.0_f64, 1.0_f64] {
                    let lat = side * 0.92 * w;
                    let start = [
                        pt[0] + flow_dir[0] * 0.65 * w + normal[0] * lat,
                        pt[1] + flow_dir[1] * 0.65 * w + normal[1] * lat,
                    ];
                    let end = [
                        pt[0] + flow_dir[0] * runout_m + normal[0] * lat * 1.15,
                        pt[1] + flow_dir[1] * runout_m + normal[1] * lat * 1.15,
                    ];
                    earthworks.push(EarthworkPiece {
                        axis: Geometry::LineString {
                            coordinates: vec![Position::XY(start), Position::XY(end)],
                        },
                        radius_m: (0.55 * w).max(spec.detail_m),
                        displacement_m: apron_rise_share * drop,
                    });
                }
            }
            ToeOp::DammedLowerPool {
                length_per_width,
                depression_share,
                sill_rise_share,
                ..
            } => {
                let pool_len = (w * length_per_width.max(1.5)).max(3.0 * spec.detail_m);
                let start_f = (frac + 0.45 * w / total_m).min(1.);
                let end_f = (start_f + pool_len / total_m).clamp(start_f, 1.);
                let basin_area =
                    slice_line_fraction(spec.course, start_f, end_f).unwrap_or_else(|| {
                        Geometry::Point {
                            coordinates: Position::XY([
                                pt[0] + flow_dir[0] * (0.45 * w + 0.5 * pool_len),
                                pt[1] + flow_dir[1] * (0.45 * w + 0.5 * pool_len),
                            ]),
                        }
                    });
                let (dam_pt, dam_dir) =
                    sample_line_fraction(spec.course, end_f).unwrap_or((pt, flow_dir));
                let dam_n = [-dam_dir[1], dam_dir[0]];
                let sill_half = 0.85 * w;
                let sill_axis = Geometry::LineString {
                    coordinates: vec![
                        Position::XY([
                            dam_pt[0] - dam_n[0] * sill_half,
                            dam_pt[1] - dam_n[1] * sill_half,
                        ]),
                        Position::XY([
                            dam_pt[0] + dam_n[0] * sill_half,
                            dam_pt[1] + dam_n[1] * sill_half,
                        ]),
                    ],
                };
                earthworks.extend(grade_sill_and_basin(&BasinProfile {
                    basin_area,
                    sill_axis: Some(sill_axis),
                    floor_depression_m: spec.base_incision_m + (0.85 + depression_share) * drop,
                    sill_rise_m: sill_rise_share.max(0.) * drop,
                    margin_taper_m: (0.95 * w).max(spec.detail_m),
                }));
            }
            _ => {}
        }
    }

    Ok(RealizedLocus {
        crest_geometry,
        earthworks,
        recession_gorge_axis,
        islands,
    })
}

fn resolved_tier_count(spec: &CorridorLocusSpec<'_>, min_tiers: u8, max_tiers: u8) -> usize {
    let lo = usize::from(min_tiers.max(2));
    let hi = usize::from(max_tiers.max(min_tiers).max(2));
    if hi <= lo {
        return lo;
    }
    let roll = Chance::for_seed(spec.seed, "locus.tier_count").about(&spec.place_id.to_bytes());
    let u = roll.unit([spec.relief_m, spec.corridor_width_m]);
    (lo + ((u * (hi - lo + 1) as f64).floor() as usize)).clamp(lo, hi)
}

// ---------------------------------------------------------------------------
// 4. Profile-Driven Stretch Decomposer (`decompose_course_stretch`)
// ---------------------------------------------------------------------------

/// One constituent sub-step discovered inside a parent stretch by [`decompose_course_stretch`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecomposedCourseStep {
    pub frac: f64,
    pub point: Point,
    pub tangent: Point,
    pub drop_m: f64,
    pub modifier: f64,
}

/// Specification for [`decompose_course_stretch`].
pub struct StretchDecomposeSpec<'a> {
    pub seed: u64,
    pub whole_id: Id,
    pub course: &'a Geometry,
    pub course_len_m: f64,
    pub start_frac: f64,
    pub end_frac: f64,
    pub total_drop_m: f64,
    pub corridor_width_m: f64,
    pub detail_m: f64,
}

/// Decompose a parent course stretch `[start_frac, end_frac]` into constituent sub-steps by
/// scanning the fine local elevation and substrate-modifier profile, scaling constituent spacing
/// continuously with physical corridor width and `finest_m`.
pub fn decompose_course_stretch(
    spec: &StretchDecomposeSpec<'_>,
    sample_station: &dyn Fn(Point, f64) -> Result<CourseStationSample, String>,
) -> Result<Vec<DecomposedCourseStep>, String> {
    let sf = spec.start_frac.clamp(0., 1.);
    let ef = spec.end_frac.clamp(sf, 1.);
    let span_frac = (ef - sf).max(1e-4);
    let span_m = (span_frac * spec.course_len_m.max(1.)).max(spec.detail_m);
    let step_m = (0.5 * spec.detail_m)
        .max(0.25 * spec.corridor_width_m)
        .max(1.0);
    let samples = ((span_m / step_m).ceil() as usize + 1).max(5);

    let mut arc = Vec::with_capacity(samples);
    let mut vals = Vec::with_capacity(samples);
    let mut fracs = Vec::with_capacity(samples);
    let mut pts = Vec::with_capacity(samples);
    let mut tans = Vec::with_capacity(samples);
    let mut mods = Vec::with_capacity(samples);

    for i in 0..samples {
        let u = i as f64 / (samples - 1) as f64;
        let f = (sf + span_frac * u).clamp(0., 1.);
        let Some((pt, tan)) = sample_line_fraction(spec.course, f) else {
            continue;
        };
        let s = sample_station(pt, f)?;
        arc.push(u * span_m);
        vals.push(s.value);
        fracs.push(f);
        pts.push(pt);
        tans.push(tan);
        mods.push(s.modifier.clamp(0., 1.));
    }
    if arc.len() < 3 {
        return Ok(Vec::new());
    }

    let mut profile = PrefixProfile::with_capacity(arc.len());
    profile.rebuild(&arc, &vals);
    let short_w = (2.0 * step_m)
        .max(2.0 * spec.corridor_width_m)
        .min(0.35 * span_m);
    let min_sep_m = (3.5 * spec.corridor_width_m)
        .max(2.5 * spec.detail_m)
        .min(0.42 * span_m);
    let capacity_by_span = (span_m / min_sep_m.max(1.)).floor() as usize;
    let step_relief_unit = (0.35 * spec.corridor_width_m)
        .max(0.5 * spec.detail_m)
        .max(1.0);
    let capacity_by_drop = (spec.total_drop_m / step_relief_unit).round() as usize;
    let target_max = capacity_by_span.min(capacity_by_drop.max(2)).max(2);

    let roll = Chance::for_seed(spec.seed, "stretch.decompose").about(&spec.whole_id.to_bytes());
    let warp = roll.noise((short_w * 2.5).max(4.0 * spec.detail_m), 2);

    let look = ((0.5 * short_w / step_m).ceil() as usize).max(1);
    let mut scored: Vec<(usize, f64)> = (1..(arc.len() - 1))
        .map(|i| {
            let s_m = arc[i];
            let local_drop = profile.positive_drop(
                (s_m - 0.5 * short_w).max(0.),
                (s_m + 0.5 * short_w).min(span_m),
            );
            let center_drop =
                profile.positive_drop((s_m - step_m).max(0.), (s_m + step_m).min(span_m));
            let mod_step =
                (mods[i.saturating_sub(look)] - mods[(i + look).min(mods.len() - 1)]).max(0.);
            let shelf_bias = (1.0 + 0.35 * warp.signed(pts[i])).max(0.2);
            let score = (0.65 * local_drop
                + 1.35 * center_drop
                + 6.0 * mod_step
                + 0.15 * spec.total_drop_m / target_max as f64)
                * shelf_bias;
            (i, score)
        })
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut picked: Vec<(usize, f64)> = Vec::new();
    for (idx, score) in scored {
        if picked.len() >= target_max {
            break;
        }
        if picked
            .iter()
            .all(|&(other, _)| (arc[idx] - arc[other]).abs() >= min_sep_m)
        {
            picked.push((idx, score.max(0.1)));
        }
    }
    picked.sort_by_key(|&(idx, _)| idx);

    let weight_sum: f64 = picked.iter().map(|&(_, w)| w).sum::<f64>().max(1e-6);
    Ok(picked
        .into_iter()
        .map(|(idx, w)| DecomposedCourseStep {
            frac: fracs[idx],
            point: pts[idx],
            tangent: tans[idx],
            drop_m: spec.total_drop_m * (w / weight_sum),
            modifier: mods[idx],
        })
        .collect())
}

// ---------------------------------------------------------------------------
// 5. General Corridor Regime Scanner (`scan_corridor_regimes`)
// ---------------------------------------------------------------------------

/// Specification for [`scan_corridor_regimes`].
pub struct CorridorRegimeSpec<'a> {
    pub seed: u64,
    pub course_id: Id,
    pub course: &'a Geometry,
    pub course_len_m: f64,
    pub base_width_m: f64,
    pub detail_m: f64,
    pub excluded_along_m: &'a [f64],
}

/// Scan a resolved river or linear corridor for bedrock water-gap constrictions and low-gradient
/// alluvial braided bars, scaling thresholds continuously with carrier width and `finest_m`.
pub fn scan_corridor_regimes(
    spec: &CorridorRegimeSpec<'_>,
    sample_station: &dyn Fn(Point, f64) -> Result<CourseStationSample, String>,
) -> Result<Vec<CorridorModulation>, String> {
    let w = spec.base_width_m.max(0.5 * spec.detail_m);
    if w < 1.5 * spec.detail_m || spec.course_len_m < 7.0 * w {
        return Ok(Vec::new());
    }
    let step_m = (w * 2.2).max(2.5 * spec.detail_m);
    let count = ((spec.course_len_m / step_m).ceil() as usize + 1).max(5);

    let mut s_m = Vec::with_capacity(count);
    let mut elev = Vec::with_capacity(count);
    let mut comp = Vec::with_capacity(count);
    let mut pts = Vec::with_capacity(count);
    let mut tans = Vec::with_capacity(count);

    for i in 0..count {
        let frac = i as f64 / (count - 1) as f64;
        let Some((pt, tan)) = sample_line_fraction(spec.course, frac) else {
            continue;
        };
        let reading = sample_station(pt, frac)?;
        s_m.push(frac * spec.course_len_m);
        elev.push(reading.value);
        comp.push(reading.modifier.clamp(0., 1.));
        pts.push(pt);
        tans.push(tan);
    }
    if s_m.len() < 5 {
        return Ok(Vec::new());
    }

    let mean_comp = comp.iter().sum::<f64>() / comp.len() as f64;
    let clearance_m = (w * 4.0).max(5.0 * spec.detail_m);
    let roll = Chance::for_seed(spec.seed, "corridor.regimes").about(&spec.course_id.to_bytes());
    let is_excluded = |along: f64| {
        spec.excluded_along_m
            .iter()
            .any(|&ex| (along - ex).abs() < clearance_m)
    };

    let mut mods: Vec<CorridorModulation> = Vec::new();
    let mut blocked_intervals: Vec<(f64, f64)> = Vec::new();

    let mut i = 1;
    while i < s_m.len() - 1 {
        let is_rib = comp[i] >= 0.68 && (comp[i] - mean_comp) >= 0.12 && !is_excluded(s_m[i]);
        if !is_rib {
            i += 1;
            continue;
        }
        let start_i = i;
        let mut peak_c = comp[i];
        while i + 1 < s_m.len() - 1
            && comp[i + 1] >= 0.68
            && (comp[i + 1] - mean_comp) >= 0.10
            && !is_excluded(s_m[i + 1])
        {
            i += 1;
            peak_c = peak_c.max(comp[i]);
        }
        let end_i = i;
        let rib_center = 0.5 * (s_m[start_i] + s_m[end_i]);
        let rib_len = (s_m[end_i] - s_m[start_i]).max(0.);
        let span = (rib_len + 2.4 * w).max(step_m * 1.5);
        let share = (0.80 - 0.28 * peak_c).clamp(0.50, 0.76);
        mods.push(CorridorModulation::Pinch {
            along_m: rib_center,
            span_m: span,
            width_share: share,
        });
        if comp[end_i + 1] < peak_c - 0.12 && s_m[end_i] + 1.2 * w < spec.course_len_m {
            mods.push(CorridorModulation::Flare {
                along_m: s_m[end_i] + 0.65 * w,
                length_m: (w * 2.8).max(3.0 * spec.detail_m),
                flare_width_m: w * 1.28,
                asymmetry: 0.15,
            });
        }
        blocked_intervals.push((s_m[start_i] - clearance_m, s_m[end_i] + clearance_m));
        i += 1;
    }

    let braid_width_threshold = 4.5 * spec.detail_m;
    let mut last_bar_m = -1e9_f64;
    for j in 1..(s_m.len() - 1) {
        let along = s_m[j];
        if along - last_bar_m < clearance_m
            || is_excluded(along)
            || blocked_intervals
                .iter()
                .any(|&(lo, hi)| along >= lo && along <= hi)
        {
            continue;
        }
        let ds = (s_m[j + 1] - s_m[j - 1]).max(1.);
        let local_grade = ((elev[j - 1] - elev[j + 1]).max(0.)) / ds;
        let here = pts[j];
        if w >= braid_width_threshold
            && comp[j] <= 0.46
            && local_grade <= 0.0045
            && roll.happens(here, 0.34)
        {
            let bar_len =
                (w * roll.between([here[0], here[1] + 17.], [0.85, 1.45])).max(2.0 * spec.detail_m);
            let bar_w =
                (w * roll.between([here[0] + 31., here[1]], [0.24, 0.36])).max(spec.detail_m);
            mods.push(CorridorModulation::Island {
                center: here,
                length_m: bar_len,
                width_m: bar_w,
                bearing_rad: tans[j][1].atan2(tans[j][0]),
            });
            last_bar_m = along;
        }
    }

    Ok(mods)
}
