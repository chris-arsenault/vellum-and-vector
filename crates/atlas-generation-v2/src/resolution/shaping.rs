//! Executable physical terrain and corridor shapers:
//! - [`carve_valley_corridor`] — 3-tier smoothed outer hillslope + inner wall + thalweg valley/canyon
//!   shaper (`ValleyCorridor` continuous evaluator + non-circular `EarthworkPiece` builders).
//! - [`carve_transverse_scarp`] — asymmetric resistant upper rim bench, sharp curved transverse drop,
//!   and 5-tier longitudinally graded lower trough/canyon (waterfall brinks, fault scarps, cuesta
//!   ledges, breached sills, marine/river terrace risers — zero circular bullseye craters).
//! - [`grade_sill_and_basin`] — obstructed flat basin behind an outlet sill ridge (tarns, wetlands,
//!   closed basins, crater lakes).
//! - [`sculpt_edifice_form`] & [`sculpt_sub_edifice_form`] — `landforms::Form` constructors that
//!   suppress relief double-application on `parent_baked` inherited edifices while adding crisp
//!   local caldera rims, craters, domes, and flank cones.
//! - [`shape_modulated_corridor`] & [`articulate_transverse_crest`] — world-warped variable-width
//!   corridor polygons (`Pinch`, `Flare`, `Island` cutouts) and transverse arc crests clipped
//!   cleanly against host polygons (river channels, braided eyots, estuary bars, canyon defiles,
//!   waterfall/weir crests, baymouth bars).
use crate::{
    forming::{corridor, Edge},
    landforms::{Form, Framework, Shape},
    spatial::{smooth, trace_paths, xy, Graph, LineIndex, Point},
};
use atlas_map::{
    regions::polygon,
    spatial::{Overlay, SpatialKernel},
    Geometry, Id, Position,
};

/// Kernel-ready earthwork piece (`axis`, `radius_m`, signed `displacement_m`) convertible directly
/// into `hydrology::Amendment` records without point-crater bullseyes.
#[derive(Clone, Debug)]
pub struct EarthworkPiece {
    pub axis: Geometry,
    pub radius_m: f64,
    pub displacement_m: f64,
}

// ---------------------------------------------------------------------------
// 1. Valley & Gorge Corridor Shaper (`carve_valley_corridor`)
// ---------------------------------------------------------------------------

/// Physical cross-section specification for a carved river valley or bedrock gorge.
#[derive(Clone, Copy, Debug)]
pub struct ValleyProfile {
    pub channel_width_m: f64,
    pub valley_half_width_m: f64,
    pub incision_depth_m: f64,
    /// Fraction `[0, 0.85]` of `valley_half_width_m` occupied by a flat inner valley/canyon floor.
    pub floor_flat_share: f64,
    /// Wall steepness in `[0, 1]` derived from rock competence (`1.0` = vertical gorge walls,
    /// `0.2` = gentle alluvial valley slopes).
    pub wall_steepness: f64,
}

/// Indexed continuous valley/gorge terrain displacement evaluator and corridor earthwork builder.
pub struct ValleyCorridor {
    axis: Geometry,
    lines: LineIndex,
    pub profile: ValleyProfile,
}

/// Build an indexed [`ValleyCorridor`] along `axis` for continuous terrain evaluation and
/// multi-width corridor earthworks.
pub fn carve_valley_corridor(axis: Geometry, profile: ValleyProfile) -> ValleyCorridor {
    let mut segments = Vec::new();
    for path in trace_paths(&axis) {
        for w in path.windows(2) {
            let a = xy(w[0]);
            let b = xy(w[1]);
            if a != b {
                segments.push((Id::NIL, a, b));
            }
        }
    }
    ValleyCorridor {
        axis,
        lines: LineIndex::new(segments),
        profile,
    }
}

impl ValleyCorridor {
    /// Continuous signed vertical displacement (`<= 0.`) at `p` from the cross-sectional valley profile.
    pub fn evaluate(&self, p: Point) -> f64 {
        let depth = self.profile.incision_depth_m.max(0.);
        let half_w = self
            .profile
            .valley_half_width_m
            .max(0.5 * self.profile.channel_width_m)
            .max(1.);
        if depth <= 0. {
            return 0.;
        }
        let Some((_, dist)) = self.lines.nearest(p) else {
            return 0.;
        };
        if dist >= half_w {
            return 0.;
        }
        let flat_w = (self.profile.floor_flat_share.clamp(0., 0.85) * half_w)
            .max(0.5 * self.profile.channel_width_m)
            .min(0.9 * half_w);
        if dist <= flat_w {
            return -depth;
        }
        let u = ((dist - flat_w) / (half_w - flat_w).max(1e-3)).clamp(0., 1.);
        // Competence-controlled exponent: steeper rock walls hold full depth near the rim before rising sharply.
        let gamma = 0.65 + 2.1 * self.profile.wall_steepness.clamp(0., 1.);
        let wall_rise = smooth(u).powf(gamma);
        -depth * (1. - wall_rise)
    }

    /// Emit nested multi-width `EarthworkPiece`s (generalized outer hillslope apron + inner valley
    /// floor / canyon wall + active thalweg cut) so `hydrology::Earthworks` carves a natural
    /// compound valley corridor on Metric rasters without flat-bottomed canal rims.
    pub fn earthwork_pieces(
        &self,
        _kernel: &dyn SpatialKernel,
        _edge: &Edge<'_>,
    ) -> Result<Vec<EarthworkPiece>, String> {
        let depth = self.profile.incision_depth_m.max(0.);
        if depth <= 0. {
            return Ok(Vec::new());
        }
        let ch_w = self.profile.channel_width_m.max(1.5);
        let half_w = self.profile.valley_half_width_m.max(0.9 * ch_w).max(3.);
        let steep = self.profile.wall_steepness.clamp(0., 1.);
        let flat_share = self.profile.floor_flat_share.clamp(0.15, 0.80);

        let outer_axis = generalize_valley_axis(&self.axis, 0.65 * half_w);
        let inner_half_w = ((0.30 + 0.28 * flat_share) * half_w)
            .max(0.95 * ch_w)
            .min(0.82 * half_w);
        let thalweg_r = (0.58 * ch_w).max(2.0);

        Ok(vec![
            // 1. Broad generalized outer valley hillslope apron sweeping smoothly around meander belts.
            EarthworkPiece {
                axis: outer_axis,
                radius_m: half_w,
                displacement_m: -((0.50 + 0.18 * steep) * depth),
            },
            // 2. Inner valley floor / canyon wall following the refined river course.
            EarthworkPiece {
                axis: self.axis.clone(),
                radius_m: inner_half_w,
                displacement_m: -(0.84 * depth),
            },
            // 3. Active channel thalweg cut nested inside the valley floor.
            EarthworkPiece {
                axis: self.axis.clone(),
                radius_m: thalweg_r,
                displacement_m: -depth,
            },
        ])
    }
}

/// Smooths high-frequency inner channel meanders over `window_m` so outer valley walls sweep around
/// the meander belt while keeping reach entry and exit endpoints pinned.
fn generalize_valley_axis(axis: &Geometry, window_m: f64) -> Geometry {
    let paths = trace_paths(axis);
    if paths.is_empty() || window_m <= 4. {
        return axis.clone();
    }
    let mut smoothed_paths: Vec<Vec<Position>> = Vec::with_capacity(paths.len());
    for path in paths {
        if path.len() < 4 {
            smoothed_paths.push(path);
            continue;
        }
        let pts: Vec<Point> = path.iter().copied().map(xy).collect();
        let mut cum = Vec::with_capacity(pts.len());
        cum.push(0.0_f64);
        for w in pts.windows(2) {
            cum.push(
                cum.last().copied().unwrap_or(0.) + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]),
            );
        }
        let total = cum.last().copied().unwrap_or(0.);
        if total <= window_m * 0.8 {
            smoothed_paths.push(path);
            continue;
        }
        let mut out = Vec::with_capacity(pts.len());
        out.push(Position::XY(pts[0]));
        for i in 1..(pts.len() - 1) {
            let s0 = cum[i];
            let end_dist = s0.min(total - s0);
            let eff_w = window_m.min(end_dist * 0.9);
            if eff_w <= 2. {
                out.push(Position::XY(pts[i]));
                continue;
            }
            let mut sx = 0.;
            let mut sy = 0.;
            let mut sw = 0.;
            for (j, &pj) in pts.iter().enumerate() {
                let ds = (cum[j] - s0).abs();
                if ds <= eff_w {
                    let w = 1. - smooth(ds / eff_w);
                    sx += pj[0] * w;
                    sy += pj[1] * w;
                    sw += w;
                }
            }
            if sw > 0. {
                out.push(Position::XY([sx / sw, sy / sw]));
            } else {
                out.push(Position::XY(pts[i]));
            }
        }
        out.push(Position::XY(*pts.last().unwrap()));
        smoothed_paths.push(out);
    }
    if smoothed_paths.len() == 1 {
        Geometry::LineString {
            coordinates: smoothed_paths.into_iter().next().unwrap(),
        }
    } else {
        Geometry::MultiLineString {
            coordinates: smoothed_paths,
        }
    }
}

// ---------------------------------------------------------------------------
// 2. Transverse Scarp & Recessed Trough Shaper (`carve_transverse_scarp`)
// ---------------------------------------------------------------------------

/// Asymmetric physical profile for a transverse escarpment step across a corridor or slope
/// (e.g. waterfall knickpoint, fault scarp, cuesta/mesa ledge, breached caldera/moraine sill,
/// or marine/river terrace riser).
#[derive(Clone, Copy, Debug)]
pub struct TransverseScarpProfile {
    pub crest_center: Point,
    /// Unit downslope/downstream direction perpendicular to the scarp crest.
    pub downslope_dir: Point,
    pub corridor_width_m: f64,
    pub drop_m: f64,
    /// Ambient corridor incision already carved along the host corridor so the lower trough cuts
    /// `drop_m` below the upper bench under `Earthworks` envelope-minimum blending.
    pub base_incision_m: f64,
    /// Normalized upper-rim competence in `[0, 1]` controlling crest sharpness and concave bow.
    pub rim_competence: f64,
    /// Downslope length of the graded lower trough/canyon cut below the scarp crest.
    pub recession_length_m: f64,
}

/// Executable asymmetric transverse scarp shaper (resistant upper rim bench + sharp transverse drop
/// face + 5-tier longitudinally graded lower trough/canyon).
#[derive(Clone, Copy, Debug)]
pub struct TransverseScarp {
    pub profile: TransverseScarpProfile,
    downslope: Point,
    normal: Point,
}

pub fn carve_transverse_scarp(profile: TransverseScarpProfile) -> TransverseScarp {
    let len = profile.downslope_dir[0]
        .hypot(profile.downslope_dir[1])
        .max(1e-9);
    let downslope = [
        profile.downslope_dir[0] / len,
        profile.downslope_dir[1] / len,
    ];
    let normal = [-downslope[1], downslope[0]];
    TransverseScarp {
        profile,
        downslope,
        normal,
    }
}

impl TransverseScarp {
    /// Continuous signed elevation displacement at `p`.
    ///
    /// Upslope of the bowed crest (`u < u_crest`), resistant rim rock holds its bench without
    /// circular drawdown; downslope (`u > u_crest`), elevation drops sharply into an elongated
    /// graded trough rather than a bullseye pit.
    pub fn evaluate(&self, p: Point) -> f64 {
        let drop = self.profile.drop_m.max(0.);
        if drop <= 0. {
            return 0.;
        }
        let w = self.profile.corridor_width_m.max(4.);
        let dx = p[0] - self.profile.crest_center[0];
        let dy = p[1] - self.profile.crest_center[1];
        let u = dx * self.downslope[0] + dy * self.downslope[1];
        let v = dx * self.normal[0] + dy * self.normal[1];

        let comp = self.profile.rim_competence.clamp(0., 1.);
        let trough_half_w = (0.95 * w).max(6.);
        let outer_half_w = trough_half_w * (1.85 - 0.55 * comp);
        if v.abs() >= outer_half_w {
            return 0.;
        }

        // Concave headward recession at corridor center (`v = 0` bows slightly upslope into the rim).
        let center_share = (1. - (v.abs() / trough_half_w).min(1.).powi(2)).max(0.);
        let u_crest = -0.18 * w * comp * center_share;
        let face_thickness = (0.28 * w * (1.25 - 0.6 * comp)).max(2.5);
        let trough_len = self.profile.recession_length_m.max(1.8 * w);

        if u < u_crest - 0.6 * w || u > trough_len {
            return 0.;
        }

        let cross_weight = if v.abs() <= 0.65 * trough_half_w {
            1.
        } else {
            1. - smooth(
                (v.abs() - 0.65 * trough_half_w) / (outer_half_w - 0.65 * trough_half_w).max(1.),
            )
        };

        if u < u_crest {
            let up_t = 1. - smooth((u_crest - u) / (0.6 * w).max(1.));
            0.08 * drop * comp * up_t * cross_weight
        } else {
            let step_t = smooth(((u - u_crest) / face_thickness).clamp(0., 1.));
            let tail_t = 1. - smooth(((u - u_crest) / trough_len).clamp(0., 1.).powf(1.4));
            let toe_bonus = 0.22 * (-((u - (u_crest + 0.7 * w)) / (0.65 * w)).powi(2)).exp();
            -drop * step_t * (tail_t + toe_bonus).min(1.22) * cross_weight
        }
    }

    /// Emit non-circular `EarthworkPiece`s (upslope rim bench + transverse toe-trough bar + 5-tier
    /// graded downslope canyon corridor) so `Earthworks` carves a crisp scarp step that opens
    /// monotonically downslope without closed contour dams or circular bullseyes.
    pub fn earthwork_pieces(&self) -> Vec<EarthworkPiece> {
        self.earthwork_pieces_along(None)
    }

    pub fn earthwork_pieces_along(&self, downslope_axis: Option<&Geometry>) -> Vec<EarthworkPiece> {
        let drop = self.profile.drop_m.max(0.);
        if drop <= 0. {
            return Vec::new();
        }
        let base = self.profile.base_incision_m.max(0.);
        let w = self.profile.corridor_width_m.max(4.);
        let trough_len = self.profile.recession_length_m.max(2.4 * w);

        // 1. Transverse toe trough situated immediately downslope of the crest (`+0.5 * w`) so its
        //    quartic upslope falloff drops sharply across the scarp brink (`u = 0`).
        let trough_center = [
            self.profile.crest_center[0] + self.downslope[0] * (0.50 * w),
            self.profile.crest_center[1] + self.downslope[1] * (0.50 * w),
        ];
        let half_bar = 0.62 * w;
        let bar_a = [
            trough_center[0] - self.normal[0] * half_bar,
            trough_center[1] - self.normal[1] * half_bar,
        ];
        let bar_b = [
            trough_center[0] + self.normal[0] * half_bar,
            trough_center[1] + self.normal[1] * half_bar,
        ];

        // 2. Graded downslope trough/canyon following a curved corridor path when supplied.
        let trough_axis = match downslope_axis {
            Some(curved)
                if matches!(
                    curved,
                    Geometry::LineString { .. } | Geometry::MultiLineString { .. }
                ) =>
            {
                curved.clone()
            }
            _ => {
                let start = [
                    self.profile.crest_center[0] + self.downslope[0] * (0.45 * w),
                    self.profile.crest_center[1] + self.downslope[1] * (0.45 * w),
                ];
                let end = [
                    self.profile.crest_center[0] + self.downslope[0] * trough_len,
                    self.profile.crest_center[1] + self.downslope[1] * trough_len,
                ];
                Geometry::LineString {
                    coordinates: vec![Position::XY(start), Position::XY(end)],
                }
            }
        };

        let comp = self.profile.rim_competence.clamp(0., 1.);
        let sill_center = [
            self.profile.crest_center[0] - self.downslope[0] * (0.55 * w),
            self.profile.crest_center[1] - self.downslope[1] * (0.55 * w),
        ];
        let sill_half = 0.72 * w;
        let sill_a = [
            sill_center[0] - self.normal[0] * sill_half,
            sill_center[1] - self.normal[1] * sill_half,
        ];
        let sill_b = [
            sill_center[0] + self.normal[0] * sill_half,
            sill_center[1] + self.normal[1] * sill_half,
        ];

        let mut pieces = Vec::with_capacity(18);
        if comp > 0.15 {
            pieces.push(EarthworkPiece {
                axis: Geometry::LineString {
                    coordinates: vec![Position::XY(sill_a), Position::XY(sill_b)],
                },
                radius_m: (0.45 * w).max(3.5),
                displacement_m: 0.11 * drop * comp,
            });
        }
        pieces.push(EarthworkPiece {
            axis: Geometry::LineString {
                coordinates: vec![Position::XY(bar_a), Position::XY(bar_b)],
            },
            radius_m: (0.52 * w).max(3.5),
            displacement_m: -(base + 0.96 * drop),
        });
        // Grade the downslope recessed trough smoothly across 8 half-overlapping tiers so the
        // quartic radial falloff between tiers produces a strictly smooth canyon profile that
        // opens monotonically downhill into the ambient `-base` valley floor.
        let inner_r = (0.76 * w + 0.16 * drop).max(5.);
        let outer_r = (1.55 * w + 0.42 * drop).max(9.);
        const TIERS: usize = 8;
        for k in 0..TIERS {
            let u = k as f64 / TIERS as f64;
            let sf = (u - 0.04).max(0.);
            let ef = ((k as f64 + 1.45) / TIERS as f64).min(1.);
            let share = 0.90 * ((TIERS - k) as f64 / (TIERS + 1) as f64);
            let flare = 1.0 + 0.32 * u;
            let seg = super::runner::slice_line_fraction(&trough_axis, sf, ef)
                .unwrap_or_else(|| trough_axis.clone());
            pieces.push(EarthworkPiece {
                axis: seg.clone(),
                radius_m: inner_r * flare,
                displacement_m: -(base + share * drop),
            });
            pieces.push(EarthworkPiece {
                axis: seg,
                radius_m: outer_r * flare,
                displacement_m: -(base + 0.62 * share * drop),
            });
        }
        pieces
    }
}

// ---------------------------------------------------------------------------
// 3. Obstructed Basin & Sill Shaper (`grade_sill_and_basin`)
// ---------------------------------------------------------------------------

/// Specification for an obstructed flat basin impounded behind an outlet sill ridge.
#[derive(Clone, Debug)]
pub struct BasinProfile {
    pub basin_area: Geometry,
    pub sill_axis: Option<Geometry>,
    pub floor_depression_m: f64,
    pub sill_rise_m: f64,
    pub margin_taper_m: f64,
}

/// Build paired areal-depression and transverse-sill `EarthworkPiece`s for tarns, wetlands, and
/// obstructed basins.
pub fn grade_sill_and_basin(profile: &BasinProfile) -> Vec<EarthworkPiece> {
    let mut out = Vec::new();
    if profile.floor_depression_m > 0. {
        out.push(EarthworkPiece {
            axis: profile.basin_area.clone(),
            radius_m: profile.margin_taper_m.max(4.),
            displacement_m: -profile.floor_depression_m,
        });
    }
    if profile.sill_rise_m > 0. {
        if let Some(sill) = &profile.sill_axis {
            out.push(EarthworkPiece {
                axis: sill.clone(),
                radius_m: (0.6 * profile.margin_taper_m).max(4.),
                displacement_m: profile.sill_rise_m,
            });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 4. Volcanic & Structural Edifice Shapers (`sculpt_edifice_form`)
// ---------------------------------------------------------------------------

/// Physical parameters for a primary volcanic/structural edifice or a decomposed constituent
/// (caldera rim, crater, lava dome, flank cinder cone).
#[derive(Clone, Copy, Debug)]
pub struct EdificeProfile {
    pub id: Id,
    pub center: Point,
    pub kind: Shape,
    pub radius_m: f64,
    pub elongation: f64,
    pub height_m: f64,
    pub bearing_rad: f64,
    pub asymmetry: f64,
    pub flat_floor_share: f64,
    pub wall_steepness: f64,
    pub polarity: f64,
    pub last_eruption_years: f64,
    pub pinned: bool,
    /// True when this edifice's macro relief is already baked into the parent elevation handoff.
    pub parent_baked: bool,
}

/// Construct a macro [`Form`] (`Framework::Edifice`) while automatically suppressing relief
/// double-application when `profile.parent_baked == true` (e.g. an inherited or off-map parent
/// volcano whose cone is already baked into `BakedParent`).
pub fn sculpt_edifice_form(profile: &EdificeProfile) -> Result<Option<Form>, String> {
    if profile.parent_baked || profile.height_m.abs() <= 1e-3 || profile.radius_m <= 1. {
        return Ok(None);
    }
    let width = (2.0 * profile.radius_m).max(4.);
    let length = (width * profile.elongation.max(0.5)).max(width);
    let half_spine = 0.22 * length;
    let dx = half_spine * profile.bearing_rad.cos();
    let dy = half_spine * profile.bearing_rad.sin();
    let ridges = Graph::drawn(
        profile.id,
        &[
            [profile.center[0] - dx, profile.center[1] - dy],
            [profile.center[0] + dx, profile.center[1] + dy],
        ],
        1.,
    )?;
    Ok(Some(Form {
        id: profile.id,
        center: profile.center,
        kind: profile.kind,
        length,
        width,
        height: profile.height_m.abs(),
        bearing: profile.bearing_rad,
        asymmetry: profile.asymmetry,
        pinned: profile.pinned,
        ridges,
        framework: Some(Framework::Edifice {
            summit: (1. - profile.flat_floor_share.clamp(0., 0.85)).clamp(0.15, 1.),
            apron_bearing: profile.bearing_rad,
            last_eruption_years: profile.last_eruption_years.max(1.),
        }),
    }))
}

/// Construct a scale-native constituent [`Form`] such as a breached flank cinder cone
/// (`Shape::CinderCone`), rimmed summit/collapse crater (`Shape::Crater`), intracaldera lava dome,
/// or sculpted volcanic bench (`Framework::Sculpted`).
pub fn sculpt_sub_edifice_form(profile: &EdificeProfile) -> Result<Option<Form>, String> {
    if profile.height_m.abs() <= 1e-3 || profile.radius_m <= 1. {
        return Ok(None);
    }
    let width = (2.0 * profile.radius_m).max(4.);
    let length = (width * profile.elongation.max(0.5)).max(width);
    // Radial volcanic cones and craters keep their native breached-cone / rimmed-crater profiles
    // in `Form::sample_profile` rather than flattening into generic flat-topped `Sculpted` mounds.
    if matches!(profile.kind, Shape::CinderCone | Shape::Crater) {
        return Ok(Some(Form {
            id: profile.id,
            center: profile.center,
            kind: profile.kind,
            length,
            width,
            height: profile.height_m.abs(),
            bearing: profile.bearing_rad,
            asymmetry: profile.asymmetry,
            pinned: profile.pinned,
            ridges: Graph::default(),
            framework: None,
        }));
    }
    let half_spine = 0.25 * (length - width).max(0.15 * width);
    let dx = half_spine * profile.bearing_rad.cos();
    let dy = half_spine * profile.bearing_rad.sin();
    let ridges = Graph::drawn(
        profile.id,
        &[
            [profile.center[0] - dx, profile.center[1] - dy],
            [profile.center[0] + dx, profile.center[1] + dy],
        ],
        1.,
    )?;
    let stations = ridges.edges.iter().map(|e| (e.id, [1.0, 1.0])).collect();
    Ok(Some(Form {
        id: profile.id,
        center: profile.center,
        kind: profile.kind,
        length,
        width,
        height: profile.height_m.abs(),
        bearing: profile.bearing_rad,
        asymmetry: profile.asymmetry,
        pinned: profile.pinned,
        ridges,
        framework: Some(Framework::Sculpted {
            polarity: if profile.polarity < 0. { -1. } else { 1. },
            wall: profile.wall_steepness.clamp(0.15, 0.95),
            flat: profile.flat_floor_share.clamp(0., 0.85),
            steps: 0,
            tilt: profile.asymmetry.clamp(-0.5, 0.5),
            stations,
        }),
    }))
}

// ---------------------------------------------------------------------------
// 5. Variable-Width Corridor Polygon & Transverse Crest Shapers
// ---------------------------------------------------------------------------

/// Longitudinal width modulation or mid-corridor obstacle cutout applied by [`shape_modulated_corridor`].
///
/// Reach for this across any linear corridor domain: river channels (lip pinches, plunge-pool
/// flares, braided eyots/caprock islands), estuary sandbars, canyon defiles, lava channels, or
/// boulevard/plaza corridors.
#[derive(Clone, Copy, Debug)]
pub enum CorridorModulation {
    /// Local constriction narrowing total corridor width toward `width_share * base_width`
    /// (`width_share` in `[0.35, 0.98]`; e.g. canyon narrows, waterfall lip, strait neck, defile).
    Pinch {
        along_m: f64,
        span_m: f64,
        width_share: f64,
    },
    /// Asymmetric tear-drop widening (`flare_width_m > base_width`; e.g. plunge pool, estuary
    /// funnel, alluvial apron, cove embayment, market plaza).
    Flare {
        along_m: f64,
        length_m: f64,
        flare_width_m: f64,
        asymmetry: f64,
    },
    /// Resistant mid-corridor island/bar bowing outer margins outward for conveyance while
    /// subtracting a world-warped dry interior cutout (e.g. caprock brink island, braided river
    /// eyot, estuary bar, volcanic kipuka).
    Island {
        center: Point,
        length_m: f64,
        width_m: f64,
        bearing_rad: f64,
    },
}

/// Build a world-warped corridor polygon along `course` from a **total bank-to-bank** `base_width`
/// function (`metres`), applying [`CorridorModulation`] pinches, flares, and interior island cutouts.
///
/// Handles `forming::corridor`'s half-width (`0.5 * total_width`) contract internally so callers
/// always work in physical total width.
pub fn shape_modulated_corridor(
    kernel: &dyn SpatialKernel,
    course: &Geometry,
    base_width: &dyn Fn(Point, f64) -> f64,
    modulations: &[CorridorModulation],
    edge: &Edge<'_>,
) -> Result<Option<Geometry>, String> {
    let width_fn = |pt: Point, s_m: f64| -> f64 {
        let mut w = base_width(pt, s_m).max(1.);
        for m in modulations {
            match *m {
                CorridorModulation::Pinch {
                    along_m,
                    span_m,
                    width_share,
                } => {
                    let half = 0.5 * span_m.max(2.);
                    let d = (s_m - along_m).abs();
                    if d < half {
                        let bell = 1. - smooth(d / half);
                        let target = w * width_share.clamp(0.35, 0.98);
                        w -= (w - target) * bell;
                    }
                }
                CorridorModulation::Flare {
                    along_m,
                    length_m,
                    flare_width_m,
                    asymmetry,
                } => {
                    let len = length_m.max(4.);
                    let rel = s_m - along_m;
                    if rel >= -0.2 * len && rel <= len {
                        let u = if rel < 0. {
                            1. - smooth((-rel) / (0.2 * len).max(1.))
                        } else {
                            1. - smooth((rel / len).powf(0.85 + 0.35 * asymmetry.clamp(-0.5, 0.5)))
                        };
                        let extra = (flare_width_m - w).max(0.);
                        w += extra * u;
                    }
                }
                CorridorModulation::Island {
                    center,
                    length_m,
                    width_m,
                    ..
                } => {
                    // Gently bow outer margins around the island so total corridor conveyance holds.
                    let reach = (length_m.max(width_m) * 0.9).max(4.);
                    let d = (pt[0] - center[0]).hypot(pt[1] - center[1]);
                    if d < reach {
                        let bell = 1. - smooth(d / reach);
                        w += 0.85 * width_m * bell;
                    }
                }
            }
        }
        w.max(1.)
    };

    let Some(mut corridor_poly) = corridor(
        kernel,
        course,
        &|pt, s_m| (0.5 * width_fn(pt, s_m)).max(0.75),
        edge,
    )?
    else {
        return Ok(None);
    };

    for m in modulations {
        if let CorridorModulation::Island {
            center,
            length_m,
            width_m,
            bearing_rad,
        } = *m
        {
            let half_spine = 0.5 * (length_m - width_m).max(0.35 * length_m).max(1.);
            let dx = half_spine * bearing_rad.cos();
            let dy = half_spine * bearing_rad.sin();
            let spine = Geometry::LineString {
                coordinates: vec![
                    Position::XY([center[0] - dx, center[1] - dy]),
                    Position::XY([center[0] + dx, center[1] + dy]),
                ],
            };
            let island_half_w = (0.5 * width_m).max(1.25);
            let island_edge = Edge {
                seed: edge.seed.wrapping_add(0x9e37_79b9),
                purpose: edge.purpose,
                pull_m: (0.22 * island_half_w).min(edge.pull_m.max(1.5)),
                scale_m: length_m.max(6.),
                mesh_m: edge.mesh_m.min(island_half_w.max(1.)),
                detail: edge.detail,
            };
            if let Some(island) = corridor(kernel, &spine, &|_, _| island_half_w, &island_edge)? {
                if let Some(diff) = kernel
                    .overlay(&corridor_poly, &island, Overlay::Difference)
                    .ok()
                    .flatten()
                    .and_then(polygon)
                {
                    corridor_poly = diff;
                }
            }
        }
    }

    Ok(Some(corridor_poly))
}

/// Articulate a curved transverse crest line across `center` perpendicular to `downslope_dir`
/// (bowing upslope by `upslope_bow_m`) and clip margin-to-margin against an optional `host_corridor`
/// polygon (automatically splitting into `MultiLineString` arms around [`CorridorModulation::Island`]s).
///
/// Reach for this for waterfall/weir brinks, dam/bridge crossings, baymouth bars, or terminal moraine arcs.
pub fn articulate_transverse_crest(
    kernel: &dyn SpatialKernel,
    center: Point,
    downslope_dir: Point,
    corridor_width_m: f64,
    upslope_bow_m: f64,
    host_corridor: Option<&Geometry>,
) -> Result<Geometry, String> {
    let len = downslope_dir[0].hypot(downslope_dir[1]).max(1e-9);
    let downslope = [downslope_dir[0] / len, downslope_dir[1] / len];
    let normal = [-downslope[1], downslope[0]];
    let half_span = (corridor_width_m.max(4.) * 1.45).max(8.);
    let bow = upslope_bow_m.clamp(0., 0.45 * corridor_width_m.max(4.));

    let raw_crest = Geometry::LineString {
        coordinates: (-3..=3)
            .map(|k| {
                let u = k as f64 / 3.0;
                let lat = u * half_span;
                let long = -bow * (1. - u * u);
                Position::XY([
                    center[0] + normal[0] * lat + downslope[0] * long,
                    center[1] + normal[1] * lat + downslope[1] * long,
                ])
            })
            .collect(),
    };

    if let Some(surface) = host_corridor {
        if let Some(clipped) = kernel.overlay(&raw_crest, surface, Overlay::Intersection)? {
            let paths: Vec<Vec<Position>> = trace_paths(&clipped)
                .into_iter()
                .filter(|p| p.len() >= 2)
                .collect();
            if paths.len() == 1 {
                return Ok(Geometry::LineString {
                    coordinates: paths.into_iter().next().unwrap(),
                });
            } else if paths.len() > 1 {
                return Ok(Geometry::MultiLineString { coordinates: paths });
            }
        }
    }

    let fallback_half = 0.5 * corridor_width_m.max(4.);
    Ok(Geometry::LineString {
        coordinates: (-2..=2)
            .map(|k| {
                let u = k as f64 / 2.0;
                let lat = u * fallback_half;
                let long = -0.5 * bow * (1. - u * u);
                Position::XY([
                    center[0] + normal[0] * lat + downslope[0] * long,
                    center[1] + normal[1] * lat + downslope[1] * long,
                ])
            })
            .collect(),
    })
}
