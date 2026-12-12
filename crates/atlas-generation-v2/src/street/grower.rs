//! Unified continuous street-network grower driven by `StreetField`, resolved
//! `StreetStyle`, continuous spatial `intensity(p)`, and `atlas-chance` noise.
//!
//! One algorithm spans diffuse rural hamlets, feathering villages/towns, and all eight
//! distinct dense city-district street styles without any binary two-track split or
//! uniform global lattice.

use super::{
    access::{Builder, Link, StreetKind},
    network::{
        align_heading_to_axis, angle_diff, blend_directed, curve_street_trace, StreetField,
        TensorContext,
    },
    *,
};
use crate::chance::{Chance, Noise};
use atlas_catalogue::Closed;
use atlas_hpc::UnionFind;
use atlas_map::spatial::{AreaMask, BoundsIndex, Overlay, Predicate};
use std::{
    collections::VecDeque,
    f64::consts::{FRAC_PI_2, PI, TAU},
    rc::Rc,
};

/// Which orthogonal axis of the local directional tensor a growing tip follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AxisRole {
    /// Primary structural axis (concentric ring, contour terrace, waterfront spine, foundry spine, main grid axis).
    Major,
    /// Cross-street axis (radial spoke, steep cross-slope stair, inland comb slip, foundry cross-alley).
    Minor,
}

impl AxisRole {
    fn flip(self) -> Self {
        match self {
            Self::Major => Self::Minor,
            Self::Minor => Self::Major,
        }
    }
}

/// Active frontier tip in the continuous turtle street grower.
#[derive(Clone, Copy, Debug)]
struct GrowTip {
    node: usize,
    heading: f64,
    axis: AxisRole,
    tier: StreetKind,
    depth: u16,
    /// Alternates side (+1 / -1) for staggered T-junctions.
    stagger_side: f64,
    steps_since_branch: u8,
}

type StepTarget = (Option<usize>, Point, bool);
type CrossingResolution = (Option<(usize, Point)>, Option<usize>, Point, bool);

/// Per-neighborhood continuous growth parameters and noise fields.
struct AreaGrowContext<'a> {
    area: &'a Neighborhood,
    style: &'static StreetStyleFacts,
    grain: GrainProfile,
    focal: Point,
    base_angle: f64,
    /// Standalone falloff radius (m); `f64::INFINITY` for city districts (no radial decay).
    falloff_r: f64,
    mask: Rc<dyn AreaMask>,
    curl_noise: Noise,
    zone_noise: Noise,
    step_noise: Noise,
    bend_noise: Noise,
    intensity_noise: Noise,
    draw: Chance,
}

impl AreaGrowContext<'_> {
    /// Continuous local urban intensity in `[0, 1]` at point `p`.
    /// - City districts stay dense across the district, modulated gently by noise & ground drag.
    /// - Standalone settlements peak near their nucleus & incoming roads, decaying smoothly
    ///   outward with noise so hamlets and fringes feather naturally into countryside tracks.
    fn intensity_at(&self, field: &StreetField, p: Point) -> f64 {
        let drag_pen = (field.drag_at(p) * 0.065).min(0.32);
        let micro = self.intensity_noise.signed(p) * 0.16;
        if self.area.district.is_some() {
            return (self.grain.intensity + micro - drag_pen).clamp(0.18, 1.0);
        }
        let r = distance(p, self.focal);
        let radial = (-((r / self.falloff_r.max(40.)).powf(1.65))).exp();
        let (_, anchor_d) = field.anchor_at(p);
        let road_ribbon = if anchor_d.is_finite() {
            0.22 * (-(anchor_d / 62.)).exp() * (-(r / (self.falloff_r * 1.9).max(90.))).exp()
        } else {
            0.0
        };
        let core_share = (radial + road_ribbon).clamp(0.0, 1.15);
        (self.grain.intensity * (0.14 + 0.96 * core_share) + micro * 0.85 - drag_pen)
            .clamp(0.0, 1.0)
    }

    fn tensor(&self) -> TensorContext<'_> {
        TensorContext {
            style: self.style,
            focal: self.focal,
            base_angle: self.base_angle,
            effective_order: self.grain.effective_order,
            curl: &self.curl_noise,
            zone: &self.zone_noise,
        }
    }
}

/// Shared planar topology state maintained across areas during continuous growth.
pub(super) struct PlanarState {
    pub groups: UnionFind,
    pub deg: Vec<usize>,
    pub accepted_axes: Vec<Geometry>,
    pub accepted_bounds: BoundsIndex,
    /// Indices into `result.links` corresponding 1:1 with `accepted_axes`.
    pub link_indices: Vec<usize>,
}

impl Builder<'_, '_> {
    /// Run the unified continuous street grower across all inhabited neighborhoods.
    pub(super) fn grow_all_areas(
        &mut self,
        state: &mut PlanarState,
        seed: u64,
    ) -> Result<(), String> {
        let areas = self.result.areas.clone();
        for area in &areas {
            if area.farm.is_some() {
                continue;
            }
            self.grow_area(area, state, seed)?;
        }
        Ok(())
    }

    fn grow_area(
        &mut self,
        area: &Neighborhood,
        state: &mut PlanarState,
        seed: u64,
    ) -> Result<(), String> {
        let k = self.input.urban.kernel;
        let area_m2 = k.area(&area.geometry)?;
        if area_m2 < 450. {
            return Ok(());
        }
        let style = area.style.item();
        let mut grain = GrainProfile::resolve(area, self.c);
        // On compact enclosed sites (< 4 ha), cap lane spacing proportionally to site width.
        if area.district.is_none() && area_m2 < 45_000. {
            let cap = (area_m2.sqrt() * 0.31).clamp(32., 75.);
            grain.block_span_m = grain.block_span_m.min(cap);
            grain.cross_span_m = grain.cross_span_m.min(cap);
        }
        let focal = self.area_focal_anchor(area)?;
        let draw = Chance::for_seed(seed, "street grower").about(&area.id.to_bytes());
        let (anchor_ang, anchor_d) = self.field.anchor_at(focal);
        let base_angle = if anchor_d < 220. {
            anchor_ang
        } else {
            draw.unit([1., 2.]) * PI
        };
        let pop = area.census.unwrap_or(180).max(20) as f64;
        let falloff_r = if area.district.is_some() {
            f64::INFINITY
        } else {
            // Smoothly scales from ~75 m for a 40-person hamlet to ~260 m for a 2,200-person town.
            (32. + 17. * pop.sqrt().clamp(5., 55.) * (0.75 + 0.50 * self.c.density))
                .clamp(68., 340.)
        };
        let ctx = AreaGrowContext {
            area,
            style,
            grain,
            focal,
            base_angle,
            falloff_r,
            mask: k.prepare_area(&area.geometry)?,
            curl_noise: Noise::new(
                Chance::for_seed(seed, "street tensor curl").about(&area.id.to_bytes()),
                115.,
                3,
            ),
            zone_noise: Noise::new(
                Chance::for_seed(seed, "street veil zones").about(&area.id.to_bytes()),
                82.,
                2,
            ),
            step_noise: Noise::new(
                Chance::for_seed(seed, "street step modulation").about(&area.id.to_bytes()),
                74.,
                2,
            ),
            bend_noise: Noise::new(
                Chance::for_seed(seed, "street curve field").about(&area.id.to_bytes()),
                68.,
                3,
            ),
            intensity_noise: Noise::new(
                Chance::for_seed(seed, "street intensity noise").about(&area.id.to_bytes()),
                95.,
                3,
            ),
            draw,
        };

        let mut spine_queue: VecDeque<GrowTip> = VecDeque::new();
        let mut local_queue: VecDeque<GrowTip> = VecDeque::new();
        self.seed_area_tips(&ctx, state, &mut spine_queue, &mut local_queue)?;

        let max_links = if area.district.is_some() {
            ((area_m2 / (grain.block_span_m * grain.cross_span_m).max(500.) * 5.2).round() as usize)
                .clamp(40, 2_200)
        } else {
            // Standalone villages stay airy (~14-30 curving lane segments for a 400-pop village).
            ((6. + pop.sqrt() * 1.15 * (0.45 + 0.95 * grain.intensity)).round() as usize)
                .clamp(12, 95)
        };
        let mut added = 0usize;
        let mut iters = 0usize;
        let max_iters = max_links * 8 + 60;

        while added < max_links && iters < max_iters {
            let Some(tip) = spine_queue.pop_front().or_else(|| local_queue.pop_front()) else {
                // For city districts, if large blank pockets remain inside the tract, seed a new
                // interior hub at the deepest unreached pocket so districts fill cleanly to their borders.
                if area.district.is_some()
                    && self.seed_unreached_district_pocket(&ctx, state, &mut local_queue)?
                {
                    continue;
                }
                break;
            };
            iters += 1;
            if self.step_tip(&ctx, tip, state, &mut spine_queue, &mut local_queue)? {
                added += 1;
            }
        }
        Ok(())
    }

    fn area_focal_anchor(&self, area: &Neighborhood) -> Result<Point, String> {
        let k = self.input.urban.kernel;
        // Prefer an accepted square inside this area as the focal hub (crucial for RadialCompass!).
        if let Some(sq) = self
            .result
            .squares
            .iter()
            .find(|s| s.settlement == area.settlement && s.district == area.district)
        {
            if k.relation(&area.geometry, &pt(sq.center), Predicate::Covers)? {
                return Ok(sq.center);
            }
        }
        if area.district.is_none() {
            if let Some(s) = self
                .input
                .urban
                .settlements
                .centers
                .iter()
                .find(|s| s.id == area.settlement)
            {
                if k.relation(&area.geometry, &pt(s.center), Predicate::Covers)? {
                    return Ok(s.center);
                }
            }
        }
        Ok(xy(k.interior_position(&area.geometry)?))
    }

    fn seed_area_tips(
        &mut self,
        ctx: &AreaGrowContext<'_>,
        state: &mut PlanarState,
        spine_queue: &mut VecDeque<GrowTip>,
        local_queue: &mut VecDeque<GrowTip>,
    ) -> Result<(), String> {
        self.seed_square_tips(ctx, spine_queue);
        self.seed_fixed_road_tips(ctx, state, spine_queue, local_queue);
        if ctx.style.entry.key == StreetStyle::WaterfrontComb {
            self.seed_waterfront_tips(ctx, state, spine_queue)?;
        }
        if spine_queue.is_empty()
            || ctx.style.entry.key == StreetStyle::RadialCompass
            || ctx.area.district.is_some()
        {
            self.seed_focal_tips(ctx, ctx.focal, state, spine_queue)?;
        }
        self.seed_secondary_district_tips(ctx, state, local_queue)
    }

    /// Locate the deepest dry unreached pocket inside a city tract (`> 1.5 * block_span_m` from
    /// existing nodes) and seed a fresh growth hub there so large city tracts never leave blank slabs.
    fn seed_unreached_district_pocket(
        &mut self,
        ctx: &AreaGrowContext<'_>,
        state: &mut PlanarState,
        queue: &mut VecDeque<GrowTip>,
    ) -> Result<bool, String> {
        let k = self.input.urban.kernel;
        let Bounds(x0, y0, x1, y1) = k.bounds(&ctx.area.geometry)?;
        let threshold = (ctx.grain.block_span_m * 1.45).clamp(48., 115.);
        let step = (threshold * 0.65).clamp(28., 65.);
        let cols = (((x1 - x0) / step).ceil() as usize).clamp(2, 32);
        let rows = (((y1 - y0) / step).ceil() as usize).clamp(2, 32);
        let mut best: Option<(f64, Point)> = None;
        for row in 0..rows {
            let y = y0 + (row as f64 + 0.5) * (y1 - y0) / rows as f64;
            for col in 0..cols {
                let x = x0 + (col as f64 + 0.5) * (x1 - x0) / cols as f64;
                let p = [x, y];
                if !ctx.mask.covers(&pt(p))? || !self.allowed(p)? {
                    continue;
                }
                let nearest = self
                    .nodes
                    .iter()
                    .map(|&q| distance(p, q))
                    .fold(f64::INFINITY, f64::min);
                if nearest > threshold && best.is_none_or(|(bd, _)| nearest > bd) {
                    best = Some((nearest, p));
                }
            }
        }
        let Some((_, pocket)) = best else {
            return Ok(false);
        };
        // For RadialCompass districts, seed orthogonal continuation tips aligned to the local ring/radial
        // tensor rather than stamping a second disconnected hub wheel!
        let n = self.ensure_node(pocket, state);
        let tensor = ctx.tensor();
        let (major, minor) = self.field.tensor_axes_at(pocket, &tensor);
        for (i, (ang, axis)) in [
            (major, AxisRole::Major),
            (major + PI, AxisRole::Major),
            (minor, AxisRole::Minor),
            (minor + PI, AxisRole::Minor),
        ]
        .into_iter()
        .enumerate()
        {
            queue.push_back(GrowTip {
                node: n,
                heading: ang,
                axis,
                tier: if axis == AxisRole::Major {
                    StreetKind::Street
                } else {
                    StreetKind::Lane
                },
                depth: 0,
                stagger_side: if i.is_multiple_of(2) { 1. } else { -1. },
                steps_since_branch: 0,
            });
        }
        Ok(true)
    }

    fn seed_square_tips(&self, ctx: &AreaGrowContext<'_>, spine_queue: &mut VecDeque<GrowTip>) {
        let k = self.input.urban.kernel;
        let tensor = ctx.tensor();
        for sq in self
            .result
            .squares
            .iter()
            .filter(|s| s.settlement == ctx.area.settlement && s.district == ctx.area.district)
        {
            let sq_nodes: Vec<usize> = self
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, &p)| {
                    distance(p, sq.center) < 75.
                        && k.distance(&pt(p), &sq.geometry).unwrap_or(99.) < 3.5
                })
                .map(|(idx, _)| idx)
                .collect();
            for (i, &n) in sq_nodes.iter().enumerate() {
                let p = self.nodes[n];
                let out_ang = (p[1] - sq.center[1]).atan2(p[0] - sq.center[0]);
                let (major, minor) = self.field.tensor_axes_at(p, &tensor);
                let (axis, heading) = if ctx.style.entry.key == StreetStyle::RadialCompass {
                    (AxisRole::Minor, out_ang)
                } else {
                    closest_tensor_axis(out_ang, major, minor)
                };
                spine_queue.push_back(GrowTip {
                    node: n,
                    heading,
                    axis,
                    tier: StreetKind::Street,
                    depth: 0,
                    stagger_side: if i.is_multiple_of(2) { 1. } else { -1. },
                    steps_since_branch: 0,
                });
            }
        }
    }

    fn seed_fixed_road_tips(
        &self,
        ctx: &AreaGrowContext<'_>,
        state: &PlanarState,
        spine_queue: &mut VecDeque<GrowTip>,
        local_queue: &mut VecDeque<GrowTip>,
    ) {
        let tensor = ctx.tensor();
        let fixed_nodes: Vec<usize> = (0..self.fixed_node_count)
            .filter(|&idx| {
                ctx.mask.covers(&pt(self.nodes[idx])).unwrap_or(false) && state.deg[idx] < 4
            })
            .collect();
        let stride = if (ctx.area.district.is_none() || ctx.grain.intensity < 0.30)
            && fixed_nodes.len() > 6
        {
            2
        } else {
            1
        };
        for (order_i, &n) in fixed_nodes.iter().step_by(stride).enumerate() {
            let p = self.nodes[n];
            let loc_int = ctx.intensity_at(self.field, p);
            if loc_int < 0.08 {
                continue;
            }
            let (road_ang, _) = self.field.anchor_at(p);
            let side_flip = if order_i.is_multiple_of(2) { 1. } else { -1. };
            let sides: &[f64] = if loc_int < 0.32
                || (fixed_nodes.len() > 6
                    && ctx.draw.unit([p[0] * 0.1, p[1] * 0.1]) < ctx.style.stagger_share)
            {
                &[side_flip]
            } else {
                &[1., -1.]
            };
            let tier = fixed_branch_tier(loc_int, order_i);
            for &side in sides {
                let perp = road_ang + side * FRAC_PI_2;
                let (major, minor) = self.field.tensor_axes_at(p, &tensor);
                let target_ang = if ctx.style.anisotropic {
                    align_heading_to_axis(perp, minor)
                } else {
                    closest_tensor_axis(perp, major, minor).1
                };
                let jitter = ctx.style.branch_jitter_rad
                    * (1. - 0.65 * ctx.grain.effective_order)
                    * ctx.draw.signed([p[0] + side * 7., p[1]]);
                let tip = GrowTip {
                    node: n,
                    heading: blend_directed(perp, target_ang, 0.55) + jitter,
                    axis: AxisRole::Minor,
                    tier,
                    depth: 0,
                    stagger_side: side,
                    steps_since_branch: 0,
                };
                push_tip(tip, spine_queue, local_queue);
            }
        }
    }

    fn seed_secondary_district_tips(
        &mut self,
        ctx: &AreaGrowContext<'_>,
        state: &mut PlanarState,
        local_queue: &mut VecDeque<GrowTip>,
    ) -> Result<(), String> {
        let k = self.input.urban.kernel;
        let area_m2 = k.area(&ctx.area.geometry)?;
        if ctx.area.district.is_none()
            || area_m2 <= 110_000.
            || ctx.style.entry.key == StreetStyle::RadialCompass
        {
            return Ok(());
        }
        let Bounds(x0, y0, x1, y1) = k.bounds(&ctx.area.geometry)?;
        let extra = ((area_m2 / 85_000.).floor() as usize).clamp(1, 6);
        for i in 0..extra {
            for attempt in 0..10 {
                let rx = ctx.draw.unit([i as f64 * 13. + attempt as f64, 91.]);
                let ry = ctx.draw.unit([i as f64 * 17. + attempt as f64, 137.]);
                let p = [x0 + rx * (x1 - x0), y0 + ry * (y1 - y0)];
                if ctx.mask.covers(&pt(p))?
                    && self.allowed(p)?
                    && distance(p, ctx.focal) > ctx.grain.block_span_m * 2.2
                    && self.far_enough(p, ctx.grain.block_span_m * 0.9)
                {
                    self.seed_focal_tips(ctx, p, state, local_queue)?;
                    break;
                }
            }
        }
        Ok(())
    }

    fn seed_waterfront_tips(
        &mut self,
        ctx: &AreaGrowContext<'_>,
        state: &mut PlanarState,
        spine_queue: &mut VecDeque<GrowTip>,
    ) -> Result<(), String> {
        let Bounds(x0, y0, x1, y1) = self.input.urban.kernel.bounds(&ctx.area.geometry)?;
        let mut best: Option<(f64, Point, f64)> = None;
        for gy in 0..8 {
            for gx in 0..8 {
                let p = [
                    x0 + (gx as f64 + 0.5) * (x1 - x0) / 8.,
                    y0 + (gy as f64 + 0.5) * (y1 - y0) / 8.,
                ];
                if !ctx.mask.covers(&pt(p))? || !self.allowed(p)? {
                    continue;
                }
                let (w_ang, w_dist) = self.field.water_at(p);
                if (12.0..=55.0).contains(&w_dist)
                    && best.is_none_or(|(bd, _, _)| (w_dist - 24.).abs() < (bd - 24.).abs())
                {
                    best = Some((w_dist, p, w_ang));
                }
            }
        }
        if let Some((_, p, w_ang)) = best {
            let n = self.ensure_node(p, state);
            for dir in [w_ang, w_ang + PI] {
                spine_queue.push_back(GrowTip {
                    node: n,
                    heading: dir,
                    axis: AxisRole::Major,
                    tier: StreetKind::Street,
                    depth: 0,
                    stagger_side: 1.,
                    steps_since_branch: 0,
                });
            }
        }
        Ok(())
    }

    fn seed_focal_tips(
        &mut self,
        ctx: &AreaGrowContext<'_>,
        at: Point,
        state: &mut PlanarState,
        queue: &mut VecDeque<GrowTip>,
    ) -> Result<(), String> {
        let seed_pt = if self.allowed(at)? {
            at
        } else if let Some(near) = self
            .nodes
            .iter()
            .copied()
            .filter(|&p| ctx.mask.covers(&pt(p)).unwrap_or(false))
            .min_by(|a, b| distance(*a, at).total_cmp(&distance(*b, at)))
        {
            near
        } else {
            return Ok(());
        };
        let n = self.ensure_node(seed_pt, state);
        if state.deg[n] >= 4 {
            return Ok(());
        }
        let tensor = ctx.tensor();
        let (major, minor) = self.field.tensor_axes_at(seed_pt, &tensor);
        if ctx.style.entry.key == StreetStyle::RadialCompass {
            // Emit 4-6 radial avenues outward from the hub.
            let spokes: usize = if ctx.grain.intensity >= 0.55 { 6 } else { 4 };
            let start = if ctx.style.compass_weight > 0.15 {
                0.0
            } else {
                ctx.base_angle
            };
            for i in 0..spokes {
                let ang = start + TAU * (i as f64) / (spokes as f64);
                queue.push_back(GrowTip {
                    node: n,
                    heading: ang,
                    axis: AxisRole::Minor,
                    tier: StreetKind::Street,
                    depth: 0,
                    stagger_side: if i.is_multiple_of(2) { 1. } else { -1. },
                    steps_since_branch: 0,
                });
            }
            return Ok(());
        }
        let primary_tier = if ctx.grain.intensity >= 0.34 {
            StreetKind::Street
        } else {
            StreetKind::Lane
        };
        for (i, (ang, axis)) in [
            (major, AxisRole::Major),
            (major + PI, AxisRole::Major),
            (minor, AxisRole::Minor),
            (minor + PI, AxisRole::Minor),
        ]
        .into_iter()
        .enumerate()
        {
            queue.push_back(GrowTip {
                node: n,
                heading: ang,
                axis,
                tier: if axis == AxisRole::Major {
                    primary_tier
                } else {
                    StreetKind::Lane
                },
                depth: 0,
                stagger_side: if i % 2 == 0 { 1. } else { -1. },
                steps_since_branch: 0,
            });
        }
        Ok(())
    }

    pub(super) fn ensure_node(&mut self, p: Point, state: &mut PlanarState) -> usize {
        let before = self.nodes.len();
        let idx = self.node(p);
        if self.nodes.len() > before {
            let pushed = state.groups.push_active();
            debug_assert_eq!(pushed, idx);
            state.deg.push(0);
        }
        idx
    }

    fn step_tip(
        &mut self,
        ctx: &AreaGrowContext<'_>,
        tip: GrowTip,
        state: &mut PlanarState,
        spine_queue: &mut VecDeque<GrowTip>,
        local_queue: &mut VecDeque<GrowTip>,
    ) -> Result<bool, String> {
        if state.deg[tip.node] >= 4 {
            return Ok(false);
        }
        let p = self.nodes[tip.node];
        let loc_int = ctx.intensity_at(self.field, p);
        let max_depth = if ctx.area.district.is_some() {
            42u16
        } else {
            (2. + 9. * loc_int + 3. * ctx.grain.intensity).round() as u16
        };
        if tip.depth >= max_depth || (ctx.area.district.is_none() && loc_int < 0.05) {
            return Ok(false);
        }

        // Compute tensor-steered direction at `p`.
        let tensor = ctx.tensor();
        let (major, minor) = self.field.tensor_axes_at(p, &tensor);
        let desired_axis = match tip.axis {
            AxisRole::Major => major,
            AxisRole::Minor => minor,
        };
        let aligned = align_heading_to_axis(tip.heading, desired_axis);
        // Stronger tensor steering for formal/radial/hillside/waterfront; gentler inertia for organic/grove.
        let steer = if ctx.style.anisotropic {
            0.78
        } else {
            (0.42 + 0.48 * ctx.grain.effective_order).clamp(0.35, 0.92)
        };
        let mut heading = blend_directed(tip.heading, aligned, steer);
        // On RadialCompass concentric rings, gently curve around the focal center each step.
        if ctx.style.entry.key == StreetStyle::RadialCompass && tip.axis == AxisRole::Major {
            let r = distance(p, ctx.focal).max(20.);
            let tang = (p[1] - ctx.focal[1]).atan2(p[0] - ctx.focal[0]) + FRAC_PI_2;
            let ring_dir = align_heading_to_axis(tip.heading, tang);
            let arc_corr = (ctx.grain.block_span_m / (2. * r)).clamp(0., 0.35);
            let sign = if angle_diff(tang, ring_dir).abs() < FRAC_PI_2 {
                1.
            } else {
                -1.
            };
            heading = ring_dir + sign * arc_corr;
        }

        // Local step length varies smoothly with axis role, intensity(p), and atlas-chance noise.
        let base_span = match tip.axis {
            AxisRole::Major => ctx.grain.block_span_m,
            AxisRole::Minor => ctx.grain.cross_span_m,
        };
        let n_mod =
            1. + (0.28 * (1. - 0.65 * ctx.grain.effective_order)) * ctx.step_noise.signed(p);
        let diffuse_stretch = 1. + 0.30 * (1. - loc_int);
        let max_step = if ctx.area.district.is_some() {
            95.
        } else {
            118.
        };
        let step_m = (base_span * n_mod * diffuse_stretch).clamp(20., max_step);

        // Try candidate heading; on steep hillside terraces, allow ±24° contour recovery.
        let candidate_angles: &[f64] = if ctx.style.entry.key == StreetStyle::TerracedHillside
            && tip.axis == AxisRole::Major
        {
            &[0., 0.32, -0.32, 0.56, -0.56]
        } else {
            &[0., 0.22, -0.22]
        };

        let eff_loop = (ctx.grain.loop_share * (0.35 + 0.75 * loc_int)).clamp(0.05, 0.95);

        for &delta in candidate_angles {
            let try_h = heading + delta;
            let q_raw = [p[0] + step_m * try_h.cos(), p[1] + step_m * try_h.sin()];
            if let Some((next_node, closed_loop, end_heading)) =
                self.try_advance_segment(ctx, tip, p, q_raw, try_h, step_m, eff_loop, state)?
            {
                if !closed_loop && state.deg[next_node] < 4 {
                    self.enqueue_children(
                        ctx,
                        tip,
                        next_node,
                        end_heading,
                        state,
                        spine_queue,
                        local_queue,
                    );
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Advancing one street step checks snapping, planar T-junction splits, curved terrain/water feasibility, and records the link"
    )]
    fn try_advance_segment(
        &mut self,
        ctx: &AreaGrowContext<'_>,
        tip: GrowTip,
        p: Point,
        q_raw: Point,
        heading: f64,
        step_m: f64,
        eff_loop: f64,
        state: &mut PlanarState,
    ) -> Result<Option<(usize, bool, f64)>, String> {
        let k = self.input.urban.kernel;
        let loc_int = ctx.intensity_at(self.field, between(p, q_raw, 0.5));
        let roll = ctx
            .draw
            .unit([q_raw[0] * 0.13, q_raw[1] * 0.13 + tip.depth as f64]);
        let Some((mut target_node, mut target_pt, mut closed_loop)) =
            self.resolve_step_target(ctx, tip, p, q_raw, heading, step_m, eff_loop, roll, state)?
        else {
            return Ok(None);
        };
        let tier = if ctx.area.district.is_none() && loc_int < 0.24 {
            StreetKind::Track
        } else {
            tip.tier
        };
        let tier_spec = tier.item();
        let mut path = curve_street_trace(
            p,
            target_pt,
            self.field,
            ctx.grain.effective_order,
            tier_spec.curve_share,
            ctx.style.meander_mult,
            &ctx.bend_noise,
            k,
            self.input.urban.selection,
        )?;
        let mut axis = polyline_geom(&path);
        let Some((split_target, new_node, new_pt, hit_closed)) = self.resolve_planar_crossing(
            ctx,
            tip.node,
            p,
            heading,
            &mut path,
            &mut axis,
            target_node,
            target_pt,
            tier_spec.curve_share,
            roll <= eff_loop,
            state,
        )?
        else {
            return Ok(None);
        };
        target_node = new_node;
        target_pt = new_pt;
        closed_loop |= hit_closed;
        if target_node.is_none()
            && split_target.is_none()
            && !self.far_enough(target_pt, ctx.grain.cramped_min_m)
        {
            return Ok(None);
        }
        let Some(end_node) = self.commit_feasible_step(
            tip.node,
            target_node,
            split_target,
            target_pt,
            path,
            axis,
            tier,
            state,
        )?
        else {
            return Ok(None);
        };
        let end_heading = (target_pt[1] - p[1]).atan2(target_pt[0] - p[0]);
        Ok(Some((end_node, closed_loop, end_heading)))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Resolving a step target checks junction snapping, cul-de-sac trimming, acute departure angle, and neighborhood boundary trimming"
    )]
    fn resolve_step_target(
        &self,
        ctx: &AreaGrowContext<'_>,
        tip: GrowTip,
        p: Point,
        q_raw: Point,
        heading: f64,
        step_m: f64,
        eff_loop: f64,
        roll: f64,
        state: &PlanarState,
    ) -> Result<Option<StepTarget>, String> {
        let k = self.input.urban.kernel;
        let snap_r = (step_m * 0.46).clamp(12., 28.);
        let mut target_node = None;
        let mut target_pt = q_raw;
        let mut closed_loop = false;
        let near = (0..self.nodes.len())
            .filter(|&m| m != tip.node && !self.edges.contains(&(tip.node.min(m), tip.node.max(m))))
            .map(|m| (m, distance(self.nodes[m], q_raw)))
            .filter(|&(_, d)| d < snap_r)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((m, d_near)) = near {
            let allow_close = state.deg[m] < 4
                && roll <= eff_loop
                && !super::access::has_acute_incident_angle(
                    &self.result.links,
                    p,
                    self.nodes[m],
                    0.74,
                );
            if allow_close {
                target_node = Some(m);
                target_pt = self.nodes[m];
                closed_loop = true;
            } else {
                let short =
                    (step_m - d_near.max(12.) * 0.55).clamp(MIN_LINK_LENGTH_M + 2., step_m * 0.62);
                target_pt = [p[0] + short * heading.cos(), p[1] + short * heading.sin()];
                closed_loop = true;
            }
        }
        if super::access::has_acute_incident_angle(&self.result.links, p, target_pt, 0.74) {
            return Ok(None);
        }
        if target_node.is_none() {
            let Some(valid_pt) = self.trim_point_to_area(ctx, p, target_pt, heading, step_m)?
            else {
                return Ok(None);
            };
            target_pt = valid_pt;
        } else if !k.relation(
            self.input.urban.selection,
            &pt(target_pt),
            Predicate::Covers,
        )? {
            return Ok(None);
        }
        Ok(Some((target_node, target_pt, closed_loop)))
    }

    fn trim_point_to_area(
        &self,
        ctx: &AreaGrowContext<'_>,
        p: Point,
        target_pt: Point,
        heading: f64,
        step_m: f64,
    ) -> Result<Option<Point>, String> {
        let k = self.input.urban.kernel;
        let valid = |cand: Point| -> Result<bool, String> {
            Ok(
                k.relation(self.input.urban.selection, &pt(cand), Predicate::Covers)?
                    && ctx.mask.covers(&pt(cand))?
                    && self.allowed(cand)?,
            )
        };
        if valid(target_pt)? {
            return Ok(Some(target_pt));
        }
        for frac in [0.68, 0.46] {
            let shorter = (step_m * frac).max(MIN_LINK_LENGTH_M + 2.);
            let cand = [
                p[0] + shorter * heading.cos(),
                p[1] + shorter * heading.sin(),
            ];
            if valid(cand)? {
                return Ok(Some(cand));
            }
        }
        Ok(None)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Resolving a planar crossing inspects the hit link, snaps or splits into a T-junction, and re-traces the trimmed curve"
    )]
    fn resolve_planar_crossing(
        &self,
        ctx: &AreaGrowContext<'_>,
        from_node: usize,
        p: Point,
        heading: f64,
        path: &mut Vec<Point>,
        axis: &mut Geometry,
        target_node: Option<usize>,
        target_pt: Point,
        curve_share: f64,
        allow_loop: bool,
        state: &PlanarState,
    ) -> Result<Option<CrossingResolution>, String> {
        let k = self.input.urban.kernel;
        let Some((hit_idx, hit_pt)) = first_crossing(
            k,
            axis,
            p,
            target_pt,
            &state.accepted_bounds,
            &state.accepted_axes,
        )?
        else {
            return Ok(Some((None, target_node, target_pt, false)));
        };
        if distance(p, hit_pt) < MIN_LINK_LENGTH_M || !allow_loop {
            return Ok(None);
        }
        let hit_link = &self.result.links[state.link_indices[hit_idx]];
        let (split_target, new_node, new_pt) = if distance(hit_pt, hit_link.from) < 8.5 {
            let end_n = self.indices[&super::access::key(hit_link.from)];
            if end_n == from_node || state.deg[end_n] >= 4 {
                return Ok(None);
            }
            (None, Some(end_n), self.nodes[end_n])
        } else if distance(hit_pt, hit_link.to) < 8.5 {
            let end_n = self.indices[&super::access::key(hit_link.to)];
            if end_n == from_node || state.deg[end_n] >= 4 {
                return Ok(None);
            }
            (None, Some(end_n), self.nodes[end_n])
        } else {
            let l_ang =
                (hit_link.to[1] - hit_link.from[1]).atan2(hit_link.to[0] - hit_link.from[0]);
            let cross = angle_diff(heading, l_ang).abs();
            if cross.min((PI - cross).abs()) < 0.66 || !self.allowed(hit_pt)? {
                return Ok(None);
            }
            (Some((hit_idx, hit_pt)), None, hit_pt)
        };
        *path = curve_street_trace(
            p,
            new_pt,
            self.field,
            ctx.grain.effective_order,
            curve_share * 0.7,
            ctx.style.meander_mult,
            &ctx.bend_noise,
            k,
            self.input.urban.selection,
        )?;
        *axis = polyline_geom(path);
        if let Some((other_hit, _)) = first_crossing(
            k,
            axis,
            p,
            new_pt,
            &state.accepted_bounds,
            &state.accepted_axes,
        )? {
            if split_target.is_none_or(|(h, _)| other_hit != h) {
                return Ok(None);
            }
        }
        Ok(Some((split_target, new_node, new_pt, true)))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Committing a feasible street step validates slope, stairs, grading, obstacles, and water before pushing link, crossing, and grade"
    )]
    fn commit_feasible_step(
        &mut self,
        from_node: usize,
        target_node: Option<usize>,
        split_target: Option<(usize, Point)>,
        target_pt: Point,
        path: Vec<Point>,
        axis: Geometry,
        tier: StreetKind,
        state: &mut PlanarState,
    ) -> Result<Option<usize>, String> {
        let k = self.input.urban.kernel;
        let stats = self.measure_grade(&path)?;
        let stairs = tier != StreetKind::Track
            && stats.max_grade > STAIRS_GRADE
            && stats.max_grade <= MAX_STAIRS_GRADE
            && stats.length <= 68.;
        if (!stairs && stats.max_grade > 0.24) || stats.max_grade > MAX_STAIRS_GRADE {
            return Ok(None);
        }
        let needs_grade = !stairs
            && stats.crest.abs() > 0.45
            && super::access::gradeline(stats.ends, stats.crest, stats.length) > 0.16;
        if needs_grade && stats.crest.abs() > MAX_GRADE_CUT_M {
            return Ok(None);
        }
        let final_kind = if stairs { StreetKind::Alley } else { tier };
        let half_w = self.c.width_m * final_kind.item().width_share * 0.46;
        let corridor = k.buffer(&axis, half_w)?.ok_or("Invalid access width")?;
        if self.obstacle.is_some_and(|g| {
            k.relation(&corridor, g, Predicate::Intersects)
                .unwrap_or(true)
        }) || self
            .square_obstacle
            .as_ref()
            .is_some_and(|sq| k.relation(&axis, sq, Predicate::Intersects).unwrap_or(true))
        {
            return Ok(None);
        }
        let water = self.check_water_crossing(&axis)?;
        if water.is_none()
            && self
                .waters
                .iter()
                .any(|(_, g, _)| k.relation(&axis, g, Predicate::Intersects).unwrap_or(false))
        {
            return Ok(None);
        }
        if final_kind == StreetKind::Track && water.as_ref().is_some_and(|(_, _, br)| *br) {
            return Ok(None);
        }
        let end_node = if let Some((hit_idx, hit_pt)) = split_target {
            self.split_accepted_link(hit_idx, hit_pt, state)?
        } else if let Some(m) = target_node {
            m
        } else {
            self.ensure_node(target_pt, state)
        };
        if end_node == from_node
            || self
                .edges
                .contains(&(from_node.min(end_node), from_node.max(end_node)))
        {
            return Ok(None);
        }
        let width = self.c.width_m * final_kind.item().width_share;
        let Some(id) = self.push_link(
            [from_node, end_node],
            path,
            width,
            final_kind,
            None,
            false,
            stairs,
            false,
        ) else {
            return Ok(None);
        };
        let link_idx = self.result.links.len() - 1;
        state.groups.union(from_node, end_node);
        state.deg[from_node] += 1;
        state.deg[end_node] += 1;
        state.accepted_bounds.push(k.bounds(&axis)?);
        state.accepted_axes.push(axis.clone());
        state.link_indices.push(link_idx);
        let crossed = water.is_some();
        if let Some((w_id, geom, bridge)) = water {
            self.result.crossings.push(StreetCrossing {
                id: child(id, "crossing"),
                link: id,
                water: w_id,
                geometry: geom,
                bridge,
                inherited: false,
            });
        }
        if needs_grade && !crossed {
            self.result.grades.push(RoadGrade {
                cause: id,
                support: k
                    .buffer(&axis, width * 0.5)?
                    .ok_or("Invalid grade support")?,
                axis,
                ends_m: stats.ends,
            });
        }
        Ok(Some(end_node))
    }

    /// Split an accepted link at point `split_pt`, replacing it with two planar sub-links so
    /// incoming branches form genuine T-junctions without overlapping crossings.
    fn split_accepted_link(
        &mut self,
        accepted_idx: usize,
        split_pt: Point,
        state: &mut PlanarState,
    ) -> Result<usize, String> {
        let k = self.input.urban.kernel;
        let link_idx = state.link_indices[accepted_idx];
        let old = self.result.links[link_idx].clone();
        let u = self.indices[&super::access::key(old.from)];
        let v = self.indices[&super::access::key(old.to)];
        let mid_n = self.ensure_node(split_pt, state);
        if mid_n == u || mid_n == v {
            return Ok(mid_n);
        }
        // Split polyline into `u -> split_pt` and `split_pt -> v`.
        let (path_a, path_b) = split_polyline_at(&old.path, split_pt);
        self.edges.remove(&(u.min(v), u.max(v)));
        self.edges.insert((u.min(mid_n), u.max(mid_n)));
        self.edges.insert((mid_n.min(v), mid_n.max(v)));

        let mid_id = self.node_id(self.nodes[mid_n]);
        let id_a = child(
            old.source.unwrap_or(self.input.lineage.area),
            &format!("street span/{}/{}", old.from_node, mid_id),
        );
        let id_b = child(
            old.source.unwrap_or(self.input.lineage.area),
            &format!("street span/{}/{}", mid_id, old.to_node),
        );
        let link_a = Link {
            id: id_a,
            from: old.from,
            to: self.nodes[mid_n],
            path: path_a,
            from_node: old.from_node,
            to_node: mid_id,
            ..old.clone()
        };
        let link_b = Link {
            id: id_b,
            from: self.nodes[mid_n],
            to: old.to,
            path: path_b,
            from_node: mid_id,
            to_node: old.to_node,
            ..old
        };
        let axis_a = link_a.axis();
        let axis_b = link_b.axis();
        self.result.links[link_idx] = link_a;
        self.result.links.push(link_b);
        let new_link_idx = self.result.links.len() - 1;

        state.accepted_axes[accepted_idx] = axis_a;
        state.accepted_bounds.push(k.bounds(&axis_b)?);
        state.accepted_axes.push(axis_b);
        state.link_indices.push(new_link_idx);
        state.deg[mid_n] += 2;
        state.groups.union(u, mid_n);
        state.groups.union(mid_n, v);
        Ok(mid_n)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Enqueuing forward continuation and staggered side branches reads area style, local intensity, and priority queues"
    )]
    fn enqueue_children(
        &self,
        ctx: &AreaGrowContext<'_>,
        parent: GrowTip,
        node: usize,
        end_heading: f64,
        state: &PlanarState,
        spine_queue: &mut VecDeque<GrowTip>,
        local_queue: &mut VecDeque<GrowTip>,
    ) {
        let p = self.nodes[node];
        let loc_int = ctx.intensity_at(self.field, p);
        enqueue_forward_tip(
            ctx,
            parent,
            node,
            p,
            end_heading,
            loc_int,
            spine_queue,
            local_queue,
        );
        if state.deg[node] < 3 {
            self.enqueue_side_branches(
                ctx,
                parent,
                node,
                p,
                end_heading,
                loc_int,
                spine_queue,
                local_queue,
            );
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Enqueuing staggered side branches reads tensor axes, local intensity, and priority queues"
    )]
    fn enqueue_side_branches(
        &self,
        ctx: &AreaGrowContext<'_>,
        parent: GrowTip,
        node: usize,
        p: Point,
        end_heading: f64,
        loc_int: f64,
        spine_queue: &mut VecDeque<GrowTip>,
        local_queue: &mut VecDeque<GrowTip>,
    ) {
        let r_br = ctx.draw.unit([p[0] * 0.19, p[1] * 0.19 + 5.]);
        let r_stag = ctx.draw.unit([p[0] * 0.23, p[1] * 0.23 + 9.]);
        let first_step_boost = if parent.depth == 0 { 0.20 } else { 0.0 };
        let branch_odds = match parent.tier {
            StreetKind::Street => (0.32 + 0.75 * loc_int + first_step_boost).clamp(0.18, 0.96),
            StreetKind::Lane => (0.26 + 0.76 * loc_int + first_step_boost).clamp(0.14, 0.90),
            _ => (0.06 + 0.32 * loc_int).clamp(0.04, 0.42),
        };
        if r_br >= branch_odds {
            return;
        }
        let other_axis = parent.axis.flip();
        let tensor = ctx.tensor();
        let (major, minor) = self.field.tensor_axes_at(p, &tensor);
        let branch_axis_ang = match other_axis {
            AxisRole::Major => major,
            AxisRole::Minor => minor,
        };
        let stagger = r_stag < ctx.style.stagger_share || loc_int < 0.38;
        let sides: &[f64] = if stagger {
            &[parent.stagger_side]
        } else {
            &[1., -1.]
        };
        let child_tier = side_branch_tier(ctx, parent, loc_int);
        for &side in sides {
            let perp = end_heading + side * FRAC_PI_2;
            let aligned = align_heading_to_axis(perp, branch_axis_ang);
            let jitter = ctx.style.branch_jitter_rad
                * (1. - 0.65 * ctx.grain.effective_order)
                * ctx
                    .draw
                    .signed([p[0] + side * 11., p[1] + parent.depth as f64]);
            let child_tip = GrowTip {
                node,
                heading: blend_directed(perp, aligned, 0.68) + jitter,
                axis: other_axis,
                tier: child_tier,
                depth: parent.depth + 1,
                stagger_side: side,
                steps_since_branch: 0,
            };
            push_tip(child_tip, spine_queue, local_queue);
        }
    }
}

fn push_tip(
    tip: GrowTip,
    spine_queue: &mut VecDeque<GrowTip>,
    local_queue: &mut VecDeque<GrowTip>,
) {
    if tip.tier == StreetKind::Street {
        spine_queue.push_back(tip);
    } else {
        local_queue.push_back(tip);
    }
}

fn closest_tensor_axis(heading: f64, major: f64, minor: f64) -> (AxisRole, f64) {
    let h_maj = align_heading_to_axis(heading, major);
    let h_min = align_heading_to_axis(heading, minor);
    if angle_diff(heading, h_maj).abs() <= angle_diff(heading, h_min).abs() {
        (AxisRole::Major, h_maj)
    } else {
        (AxisRole::Minor, h_min)
    }
}

fn fixed_branch_tier(loc_int: f64, order_i: usize) -> StreetKind {
    if loc_int >= 0.45 && order_i.is_multiple_of(2) {
        StreetKind::Street
    } else if loc_int < 0.24 {
        StreetKind::Track
    } else {
        StreetKind::Lane
    }
}

fn side_branch_tier(ctx: &AreaGrowContext<'_>, parent: GrowTip, loc_int: f64) -> StreetKind {
    if ctx.area.district.is_none() && loc_int < 0.25 {
        StreetKind::Track
    } else if parent.tier == StreetKind::Street
        && parent.steps_since_branch >= 2
        && loc_int >= 0.60
        && matches!(
            ctx.style.entry.key,
            StreetStyle::FormalOrthogonal | StreetStyle::RadialCompass | StreetStyle::FoundrySpines
        )
    {
        StreetKind::Street
    } else {
        StreetKind::Lane
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Enqueuing forward continuation evaluates local intensity and continuation odds into spine/local queues"
)]
fn enqueue_forward_tip(
    ctx: &AreaGrowContext<'_>,
    parent: GrowTip,
    node: usize,
    p: Point,
    end_heading: f64,
    loc_int: f64,
    spine_queue: &mut VecDeque<GrowTip>,
    local_queue: &mut VecDeque<GrowTip>,
) {
    let r_cont = ctx.draw.unit([p[0] * 0.17, p[1] * 0.17 + 1.]);
    let is_district = ctx.area.district.is_some();
    let cont_odds = match parent.tier {
        StreetKind::Street => {
            if is_district {
                0.96
            } else {
                (0.48 + 0.45 * loc_int).clamp(0.30, 0.94)
            }
        }
        StreetKind::Lane => {
            if is_district {
                (0.56 + 0.42 * loc_int).clamp(0.45, 0.96)
            } else {
                (0.28 + 0.60 * loc_int).clamp(0.18, 0.88)
            }
        }
        StreetKind::Track => (0.18 + 0.42 * loc_int).clamp(0.12, 0.64),
        _ => (0.16 + 0.40 * loc_int).clamp(0.10, 0.56),
    };
    if r_cont >= cont_odds {
        return;
    }
    let next_tier = if ctx.area.district.is_none() && loc_int < 0.24 {
        StreetKind::Track
    } else if parent.tier == StreetKind::Street && parent.depth >= 5 && loc_int < 0.48 {
        StreetKind::Lane
    } else {
        parent.tier
    };
    let forward = GrowTip {
        node,
        heading: end_heading,
        axis: parent.axis,
        tier: next_tier,
        depth: parent.depth + 1,
        stagger_side: -parent.stagger_side,
        steps_since_branch: parent.steps_since_branch.saturating_add(1),
    };
    push_tip(forward, spine_queue, local_queue);
}

/// Find the closest interior crossing of `axis` (from `p` to `q`) against accepted street axes.
fn first_crossing(
    k: &dyn SpatialKernel,
    axis: &Geometry,
    p: Point,
    q: Point,
    index: &BoundsIndex,
    accepted: &[Geometry],
) -> Result<Option<(usize, Point)>, String> {
    let mut best: Option<(f64, usize, Point)> = None;
    for idx in index.query(k.bounds(axis)?) {
        if let Some(inter) = k.overlay(axis, &accepted[idx], Overlay::Intersection)? {
            let cut = xy(k.interior_position(&inter)?);
            let dp = distance(cut, p);
            let dq = distance(cut, q);
            if dp > 0.35 && dq > 0.35 && best.is_none_or(|(bd, _, _)| dp < bd) {
                best = Some((dp, idx, cut));
            }
        }
    }
    Ok(best.map(|(_, idx, pt)| (idx, pt)))
}

/// Split a polyline cleanly at the projection of `split_pt` along its segments.
fn split_polyline_at(pts: &[Point], split_pt: Point) -> (Vec<Point>, Vec<Point>) {
    if pts.len() < 2 {
        return (vec![split_pt], vec![split_pt]);
    }
    let mut best_seg = 0usize;
    let mut best_d = f64::INFINITY;
    for (i, w) in pts.windows(2).enumerate() {
        let dx = w[1][0] - w[0][0];
        let dy = w[1][1] - w[0][1];
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 1e-8 {
            (((split_pt[0] - w[0][0]) * dx + (split_pt[1] - w[0][1]) * dy) / len2).clamp(0., 1.)
        } else {
            0.
        };
        let proj = [w[0][0] + t * dx, w[0][1] + t * dy];
        let d = distance(split_pt, proj);
        if d < best_d {
            best_d = d;
            best_seg = i;
        }
    }
    let mut a = pts[..=best_seg].to_vec();
    if a.last().is_none_or(|&last| distance(last, split_pt) > 0.1) {
        a.push(split_pt);
    }
    let mut b = vec![split_pt];
    for &p in &pts[best_seg + 1..] {
        if distance(*b.last().unwrap(), p) > 0.1 {
            b.push(p);
        }
    }
    if a.len() < 2 {
        a = vec![pts[0], split_pt];
    }
    if b.len() < 2 {
        b = vec![split_pt, *pts.last().unwrap()];
    }
    (a, b)
}
