//! `city-layout` (`city-network-and-partition`): organic built city body, non-circular
//! parks and architectural major-work compounds, curved graded thoroughfares with
//! countryside approaches, walked emergent multi-era walls and gates, and wall- and
//! terrain-aware district/tract partitioning.
use super::*;
use crate::civilization::catalogues::places::CompoundFootprint;
use crate::forming::{self, Edge as FormEdge};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkKind {
    PrincipalWay,
    Bridge,
    Wall,
    Gate,
    Park,
    Reservation,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CityWork {
    pub id: Id,
    pub settlement: Id,
    pub kind: WorkKind,
    pub geometry: Geometry,
    pub width_m: f64,
    pub related: Vec<Id>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct District {
    pub id: Id,
    pub settlement: Id,
    pub geometry: Geometry,
    pub population: Option<u64>,
    pub demand: Demand,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CityTract {
    pub id: Id,
    pub district: Id,
    pub geometry: Geometry,
    pub population: Option<u64>,
    pub demand: Demand,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CityLayout {
    pub bodies: BTreeMap<Id, Geometry>,
    pub districts: Vec<District>,
    pub tracts: Vec<CityTract>,
    pub works: Vec<CityWork>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LayoutControls {
    pub road_density: f64,
    pub hierarchy: f64,
    pub enclosure: f64,
    pub circularity: f64,
    pub park_scale: f64,
    pub boundary_flexibility: f64,
    pub road_grain_m: f64,
    pub bridge_span_m: f64,
    pub district_pins: Vec<District>,
    pub works: Vec<CityWork>,
}
impl Default for LayoutControls {
    fn default() -> Self {
        Self {
            road_density: 0.5,
            hierarchy: 0.55,
            enclosure: 0.72,
            circularity: 0.,
            park_scale: 1.,
            boundary_flexibility: 0.65,
            road_grain_m: 180.,
            bridge_span_m: 110.,
            district_pins: vec![],
            works: vec![],
        }
    }
}

impl CityLayout {
    pub fn generate(
        input: &UrbanInputs<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &LayoutControls,
    ) -> Result<Self, String> {
        let program = up.get::<CityProgram>()?;
        validate_layout_controls(c)?;
        let mut result = Self::default();
        for s in &input.settlements.centers {
            let districts: Vec<_> = program
                .districts
                .iter()
                .filter(|d| d.settlement == s.id)
                .collect();
            if districts.is_empty() {
                continue;
            }
            let Some(body) = body::form_body(input, s, &districts, c, seed)? else {
                continue;
            };
            // Snap any unpinned district center that fell outside the organic body cleanly
            // onto dry ground inside `body` so every ward keeps road access without detached discs.
            let snapped_districts = snap_districts_to_body(input.kernel, s, &body, &districts)?;
            let districts: Vec<&DistrictProgram> = snapped_districts.iter().collect();
            // Query rivers/lakes bordering or bisecting the dry city body (centerlines sit half a
            // channel width outside dry ground).
            let water_scope = input
                .kernel
                .buffer(&body, c.bridge_span_m.max(120.) + 40.)?
                .unwrap_or_else(|| body.clone());
            let water = input.selected_water(&water_scope)?;
            let start = result.works.len();
            add_pinned_works(input, s, &body, c, &mut result.works)?;

            let charter = program.charter(s.id);
            let raw_destinations: Vec<_> = program
                .destinations
                .iter()
                .filter(|p| p.settlement == s.id)
                .collect();
            let snapped_destinations =
                snap_destinations_to_body(input.kernel, s, &body, &raw_destinations)?;
            let destinations: Vec<&Destination> = snapped_destinations.iter().collect();
            reserve(
                input,
                s,
                &body,
                &destinations,
                c,
                &water,
                seed,
                &mut result.works,
            )?;
            ways::connect(
                input,
                s,
                &body,
                &districts,
                &destinations,
                charter,
                &water,
                c,
                seed,
                &mut result.works,
            )?;
            let enclosure = walls::enclose(
                input,
                s,
                &body,
                charter,
                &water,
                c,
                seed,
                &mut result.works,
                start,
            )?;
            validate_pinned_gates(input, s, c, &result.works[start..])?;
            let (territories, tracts) = super::partition::partition(
                input,
                s,
                &body,
                &districts,
                charter,
                enclosure.sheltered.as_ref(),
                c,
                seed,
                &water,
                &result.works[start..],
            )?;
            result.bodies.insert(s.id, body);
            result.districts.extend(territories);
            result.tracts.extend(tracts);
        }
        if c.works
            .iter()
            .any(|w| !result.works.iter().any(|x| x.id == w.id))
            || c.district_pins
                .iter()
                .any(|d| !result.districts.iter().any(|x| x.id == d.id))
        {
            return Err("A pinned city feature lacks a selected district or settlement".into());
        }
        Ok(result)
    }

    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out: Vec<_> = self
            .bodies
            .iter()
            .map(|(id, g)| {
                feature(
                    child(*id, "city body"),
                    "plots",
                    "urbanGround",
                    g.clone(),
                    json!({"settlement":id}),
                )
            })
            .collect();
        out.extend(self.districts.iter().map(|d| {
            feature(
                d.id,
                "settlements",
                "district",
                d.geometry.clone(),
                json!({"settlement":d.settlement,"district":d.id,"population":d.population,"demand":d.demand}),
            )
        }));
        out.extend(self.tracts.iter().map(|d| {
            feature(
                d.id,
                "plots",
                "city-tract",
                d.geometry.clone(),
                json!({"district":d.district,"population":d.population,"demand":d.demand,"groundUse":d.demand.ground_use()}),
            )
        }));
        out.extend(self.works.iter().map(|w| {
            let (layer, kind) = match w.kind {
                WorkKind::PrincipalWay => ("roads", "thoroughfare"),
                WorkKind::Bridge => ("roads", "bridge"),
                WorkKind::Wall => ("structures", "cityWall"),
                WorkKind::Gate => ("structures", "cityGate"),
                WorkKind::Park => ("plots", "park"),
                WorkKind::Reservation => ("settlements", "cityPlace"),
            };
            feature(
                w.id,
                layer,
                kind,
                w.geometry.clone(),
                json!({"settlement":w.settlement,"widthM":w.width_m,"related":w.related}),
            )
        }));
        out
    }
}

fn validate_layout_controls(c: &LayoutControls) -> Result<(), String> {
    shares(&[
        c.road_density,
        c.hierarchy,
        c.enclosure,
        c.circularity,
        c.boundary_flexibility,
    ])?;
    if [c.road_grain_m, c.bridge_span_m]
        .iter()
        .any(|v| !v.is_finite() || *v <= 0.)
        || !c.park_scale.is_finite()
        || c.park_scale < 0.
    {
        return Err(
            "Choose positive principal way grain and bridge span, and a nonnegative park scale"
                .into(),
        );
    }
    Ok(())
}

fn add_pinned_works(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    c: &LayoutControls,
    out: &mut Vec<CityWork>,
) -> Result<(), String> {
    for w in c.works.iter().filter(|w| w.settlement == s.id) {
        let shape_ok = match w.kind {
            WorkKind::Gate => matches!(w.geometry, Geometry::Point { .. }),
            WorkKind::Park | WorkKind::Reservation => input.kernel.area(&w.geometry)? > 0.,
            _ => !crate::spatial::trace_paths(&w.geometry).is_empty(),
        };
        if !shape_ok {
            return Err(format!(
                "Fixed city work {} has incompatible geometry",
                w.id
            ));
        }
        if !input
            .kernel
            .relation(body, &w.geometry, Predicate::Covers)?
        {
            return Err(format!(
                "Fixed city work {} extends outside its settlement",
                w.id
            ));
        }
        if w.id == Id::NIL
            || !w.width_m.is_finite()
            || w.width_m < 0.
            || out.iter().any(|old| old.id == w.id)
        {
            return Err("City works require distinct identities and finite widths".into());
        }
        out.push(w.clone());
    }
    Ok(())
}

fn validate_pinned_gates(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    c: &LayoutControls,
    local: &[CityWork],
) -> Result<(), String> {
    for gate in c
        .works
        .iter()
        .filter(|w| w.settlement == s.id && w.kind == WorkKind::Gate)
    {
        for kind in [WorkKind::Wall, WorkKind::PrincipalWay] {
            let mut dist = f64::INFINITY;
            for w in local.iter().filter(|w| w.kind == kind) {
                dist = dist.min(input.kernel.distance(&gate.geometry, &w.geometry)?);
            }
            let tolerance = if kind == WorkKind::Wall {
                gate.width_m.max(12.)
            } else {
                0.1
            };
            if dist > tolerance {
                return Err(format!(
                    "Gate {} needs a viable opening connected to a principal way",
                    gate.id
                ));
            }
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "Reservation siting shapes organic parks and site-oriented architectural major-work compounds inside the dry body"
)]
fn reserve(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    destinations: &[&Destination],
    c: &LayoutControls,
    water: &[(Id, Geometry)],
    seed: u64,
    out: &mut Vec<CityWork>,
) -> Result<(), String> {
    let k = input.kernel;
    let water_union = union(k, &water.iter().map(|(_, g)| g.clone()).collect::<Vec<_>>())?;
    let mut excluded = reservation_exclusions(input, s, body, c, water, out)?;
    for d in destinations {
        if d.kind == DestinationKind::Hotspot || out.iter().any(|w| w.id == d.id) {
            continue;
        }
        let Some(g) = reservation(
            input,
            d,
            body,
            water_union.as_ref(),
            c,
            excluded.as_ref(),
            seed,
        )?
        else {
            continue;
        };
        excluded = match excluded {
            Some(e) => k.overlay(&e, &g, Overlay::Union)?,
            None => Some(g.clone()),
        };
        out.push(CityWork {
            id: d.id,
            settlement: s.id,
            kind: if d.is_park() {
                WorkKind::Park
            } else {
                WorkKind::Reservation
            },
            geometry: g,
            width_m: 0.,
            related: d.source.into_iter().collect(),
        });
    }
    Ok(())
}

fn reservation_exclusions(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    c: &LayoutControls,
    water: &[(Id, Geometry)],
    out: &[CityWork],
) -> Result<Option<Geometry>, String> {
    let k = input.kernel;
    let mut excluded: Vec<_> = water
        .iter()
        .map(|(_, g)| g.clone())
        .chain(
            out.iter()
                .filter(|w| {
                    w.settlement == s.id && matches!(w.kind, WorkKind::Park | WorkKind::Reservation)
                })
                .map(|w| w.geometry.clone()),
        )
        .collect();
    for w in &input.ways.segments {
        if w.mode.overland() {
            if let Some(trace) = k.clip_trace(&w.geometry, body)? {
                if let Some(bed) = k.buffer(&trace, (5. + w.use_weight.min(8.)) * 0.5)? {
                    excluded.push(bed);
                }
            }
        }
    }
    for w in c.works.iter().filter(|w| {
        w.settlement == s.id
            && matches!(
                w.kind,
                WorkKind::PrincipalWay | WorkKind::Wall | WorkKind::Bridge
            )
    }) {
        if let Some(bed) = k.buffer(&w.geometry, w.width_m.max(1.) * 0.5)? {
            excluded.push(bed);
        }
    }
    union(k, &excluded)
}

#[expect(
    clippy::too_many_arguments,
    reason = "Shapes a non-circular organic park or architectural MajorWork compound oriented to terrain, water, and nearby roads"
)]
fn reservation(
    input: &UrbanInputs<'_>,
    d: &Destination,
    body: &Geometry,
    water_union: Option<&Geometry>,
    c: &LayoutControls,
    excluded: Option<&Geometry>,
    seed: u64,
) -> Result<Option<Geometry>, String> {
    let k = input.kernel;
    let target_area = d.area_m2 * if d.is_park() { c.park_scale } else { 1. };
    if !target_area.is_finite() || target_area <= 0. {
        return Ok(None);
    }
    let orient = site_orientation(input, d.center, water_union, seed, d.id)?;
    let raw = if d.is_park() {
        shape_organic_park(input, d, target_area, orient, water_union, seed)?
    } else {
        let kind = compound_footprint_for_destination(d, input.places);
        shape_work_compound(k, d, target_area, kind, orient, seed)?
    };
    let Some(geometry) = raw else {
        return Ok(None);
    };
    let Some(g) = k.overlay(&geometry, body, Overlay::Intersection)? else {
        return Ok(None);
    };
    match excluded {
        Some(e) => area_only(k, k.overlay(&g, e, Overlay::Difference)?),
        None => area_only(k, Some(g)),
    }
}

/// Align a compound or park to nearby water shoreline, nearest highway, or terrain contour.
fn site_orientation(
    input: &UrbanInputs<'_>,
    center: Point,
    water_union: Option<&Geometry>,
    seed: u64,
    id: Id,
) -> Result<f64, String> {
    let k = input.kernel;
    if let Some(w) = water_union {
        let d = k.distance(&point(center), w)?;
        if d < 280. {
            let bank = xy(k.nearest_points(w, &point(center))?[0]);
            let dx = bank[0] - center[0];
            let dy = bank[1] - center[1];
            if dx.hypot(dy) > 1. {
                // Parallel to the shoreline tangent.
                return Ok(dy.atan2(dx) + PI * 0.5);
            }
        }
    }
    let mut best_road: Option<(f64, f64)> = None;
    for way in input.ways.segments.iter().filter(|w| w.mode.overland()) {
        let d = k.distance(&point(center), &way.geometry)?;
        if d < 350. && best_road.is_none_or(|(bd, _)| d < bd) {
            if let Some(path) = crate::spatial::trace_paths(&way.geometry)
                .into_iter()
                .next()
            {
                if path.len() >= 2 {
                    let a = xy(path[0]);
                    let b = xy(*path.last().unwrap());
                    best_road = Some((d, (b[1] - a[1]).atan2(b[0] - a[0])));
                }
            }
        }
    }
    if let Some((_, angle)) = best_road {
        return Ok(angle);
    }
    let step = 40.;
    let gx = ((input.height)([center[0] + step, center[1]])?
        - (input.height)([center[0] - step, center[1]])?)
        / (2. * step);
    let gy = ((input.height)([center[0], center[1] + step])?
        - (input.height)([center[0], center[1] - step])?)
        / (2. * step);
    if gx.hypot(gy) > 0.03 {
        // Along contour perpendicular to steepest gradient.
        return Ok(gy.atan2(gx) + PI * 0.5);
    }
    let draw = Chance::for_seed(seed, "city site orientation").about(&id.to_bytes());
    Ok(draw.unit([0., 0.]) * PI)
}

/// Shape an organic multi-lobe park / meadow / promenade via `forming::halo` (never a
/// circle and never a pinched `cos^2` peanut).
fn shape_organic_park(
    input: &UrbanInputs<'_>,
    d: &Destination,
    target_area: f64,
    orient: f64,
    water_union: Option<&Geometry>,
    seed: u64,
) -> Result<Option<Geometry>, String> {
    let r = (target_area / PI).sqrt();
    let base_h = (input.height)(d.center)?;
    let draw = Chance::for_seed(seed, "city park shape").about(&d.id.to_bytes());
    let p1 = draw.unit([1., 2.]) * TAU;
    let p2 = draw.unit([3., 4.]) * TAU;
    let p3 = draw.unit([5., 6.]) * TAU;
    let aspect = 1.12 + 0.34 * draw.unit([7., 8.]);
    let water_dir = match water_union {
        Some(w) if input.kernel.distance(&point(d.center), w)? < r * 2.5 => {
            let bank = xy(input.kernel.nearest_points(w, &point(d.center))?[0]);
            let dx = bank[0] - d.center[0];
            let dy = bank[1] - d.center[1];
            (dx.hypot(dy) > 1.).then(|| dy.atan2(dx))
        }
        _ => None,
    };
    let reach = |dir: Point| -> f64 {
        let a = dir[1].atan2(dir[0]);
        let da = a - orient;
        // True ellipse radius avoids the pinched figure-8 waist of `cos^2`.
        let ellipse = 1.0 / (da.cos().powi(2) / aspect + da.sin().powi(2) * aspect).sqrt();
        let lobe = 1.0
            + 0.16 * (da + p1).cos()
            + 0.13 * (3. * da + p2).sin()
            + 0.09 * (4. * da + p3).cos();
        let probe = [d.center[0] + dir[0] * r, d.center[1] + dir[1] * r];
        let grade = (input.height)(probe)
            .map(|h| ((h - base_h).abs() / r.max(1.)).min(1.))
            .unwrap_or(0.);
        let water_pull = water_dir.map_or(1., |wa| 1. + 0.18 * (a - wa).cos().max(0.));
        (r * ellipse * lobe * water_pull / (1. + 2.8 * grade)).max(r * 0.42)
    };
    let edge = FormEdge {
        seed: seed ^ u64::from_le_bytes(d.id.to_bytes()[..8].try_into().unwrap_or([0; 8])),
        purpose: "city park shape",
        pull_m: (r * 0.24).clamp(14., 140.),
        scale_m: (r * 0.65).clamp(50., 380.),
        mesh_m: (r * 0.08).clamp(8., 44.),
        detail: None,
    };
    forming::halo(input.kernel, d.center, &reach, &edge)
}

/// Shape a non-circular, site-oriented architectural compound matching `CompoundFootprint`.
fn shape_work_compound(
    k: &dyn SpatialKernel,
    d: &Destination,
    target_area: f64,
    kind: CompoundFootprint,
    orient: f64,
    seed: u64,
) -> Result<Option<Geometry>, String> {
    let draw = Chance::for_seed(seed, "city work compound").about(&d.id.to_bytes());
    let local_pts: Vec<Point> = match kind {
        CompoundFootprint::Courtyard => {
            // Elongated chamfered architectural compound with recessed forecourt wing.
            let aspect = 1.45 + 0.45 * draw.unit([0., 1.]);
            let half_w = (target_area * aspect).sqrt() * 0.52;
            let half_h = (target_area / aspect).sqrt() * 0.52;
            let ch = half_h * 0.22;
            let notch_w = half_w * 0.36;
            let notch_d = half_h * 0.34;
            vec![
                [-half_w + ch, -half_h],
                [-notch_w, -half_h],
                [-notch_w, -half_h + notch_d],
                [notch_w, -half_h + notch_d],
                [notch_w, -half_h],
                [half_w - ch, -half_h],
                [half_w, -half_h + ch],
                [half_w, half_h - ch],
                [half_w - ch, half_h],
                [-half_w + ch, half_h],
                [-half_w, half_h - ch],
                [-half_w, -half_h + ch],
            ]
        }
        CompoundFootprint::Bastion => {
            // 5- or 6-pointed star-keep / ravelin bastion silhouette.
            let sides = if draw.unit([1., 0.]) < 0.5 { 5 } else { 6 };
            let r_outer = (target_area / PI).sqrt() * 1.28;
            let r_inner = r_outer * 0.68;
            let mut pts = Vec::with_capacity(sides * 2);
            for i in 0..(sides * 2) {
                let a = TAU * i as f64 / (sides * 2) as f64;
                let rad = if i % 2 == 0 { r_outer } else { r_inner };
                pts.push([rad * a.cos(), rad * a.sin()]);
            }
            pts
        }
        CompoundFootprint::Quay => {
            // Elongated waterfront harbor quay with stepped pier shoulders.
            let aspect = 2.3 + 0.5 * draw.unit([2., 1.]);
            let half_w = (target_area * aspect).sqrt() * 0.54;
            let half_h = (target_area / aspect).sqrt() * 0.54;
            vec![
                [-half_w, -half_h * 0.65],
                [-half_w * 0.55, -half_h],
                [half_w * 0.55, -half_h],
                [half_w, -half_h * 0.65],
                [half_w, half_h * 0.85],
                [half_w * 0.35, half_h * 0.85],
                [half_w * 0.25, half_h * 0.45],
                [-half_w * 0.25, half_h * 0.45],
                [-half_w * 0.35, half_h * 0.85],
                [-half_w, half_h * 0.85],
            ]
        }
        CompoundFootprint::Precinct => {
            let r = (target_area / PI).sqrt();
            let phase = draw.unit([3., 2.]) * TAU;
            let reach = |dir: Point| -> f64 {
                let a = dir[1].atan2(dir[0]);
                let elong = 0.78 + 0.46 * (a - orient).cos().powi(2);
                let asym = 1. + 0.20 * (3. * (a - orient) + phase).sin();
                (r * elong * asym).max(r * 0.42)
            };
            let edge = FormEdge {
                seed: seed ^ u64::from_le_bytes(d.id.to_bytes()[..8].try_into().unwrap_or([0; 8])),
                purpose: "city work compound",
                pull_m: (r * 0.22).clamp(10., 80.),
                scale_m: (r * 0.65).clamp(35., 260.),
                mesh_m: (r * 0.10).clamp(6., 32.),
                detail: None,
            };
            return forming::halo(k, d.center, &reach, &edge);
        }
    };

    // Normalize polygon area to match target_area exactly and rotate/translate to d.center.
    let raw_area = polygon_ring_area(&local_pts).abs().max(1.);
    let scale = (target_area / raw_area).sqrt();
    let (cos_a, sin_a) = (orient.cos(), orient.sin());
    let mut ring: Vec<Position> = local_pts
        .into_iter()
        .map(|[lx, ly]| {
            let sx = lx * scale;
            let sy = ly * scale;
            Position::XY([
                d.center[0] + sx * cos_a - sy * sin_a,
                d.center[1] + sx * sin_a + sy * cos_a,
            ])
        })
        .collect();
    if let Some(&first) = ring.first() {
        ring.push(first);
    }
    Ok(Some(Geometry::Polygon {
        coordinates: vec![ring],
    }))
}

fn polygon_ring_area(pts: &[Point]) -> f64 {
    if pts.len() < 3 {
        return 0.;
    }
    let mut sum = 0.;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    sum * 0.5
}

fn snap_districts_to_body(
    k: &dyn SpatialKernel,
    s: &Settlement,
    body: &Geometry,
    districts: &[&DistrictProgram],
) -> Result<Vec<DistrictProgram>, String> {
    let body_mask = k.prepare_area(body)?;
    let fallback = if body_mask.covers(&point(s.center))? {
        s.center
    } else {
        xy(k.interior_position(body)?)
    };
    let mut out = Vec::with_capacity(districts.len());
    for d in districts {
        let mut copy = (*d).clone();
        if !body_mask.covers(&point(copy.center))? {
            let edge = xy(k.nearest_points(body, &point(copy.center))?[0]);
            let dx = fallback[0] - edge[0];
            let dy = fallback[1] - edge[1];
            let len = dx.hypot(dy);
            let nudged = if len > 1. {
                let step = 45.0_f64.min(len * 0.5);
                [edge[0] + dx / len * step, edge[1] + dy / len * step]
            } else {
                edge
            };
            copy.center = if body_mask.covers(&point(nudged))? {
                nudged
            } else {
                edge
            };
        }
        out.push(copy);
    }
    Ok(out)
}

fn snap_destinations_to_body(
    k: &dyn SpatialKernel,
    s: &Settlement,
    body: &Geometry,
    destinations: &[&Destination],
) -> Result<Vec<Destination>, String> {
    let body_mask = k.prepare_area(body)?;
    let fallback = if body_mask.covers(&point(s.center))? {
        s.center
    } else {
        xy(k.interior_position(body)?)
    };
    let mut out = Vec::with_capacity(destinations.len());
    for d in destinations {
        let mut copy = (*d).clone();
        let inset = if copy.is_park() {
            ((copy.area_m2 / PI).sqrt() * 1.15).clamp(100., 480.)
        } else {
            45.
        };
        let near_edge = if copy.is_park() {
            k.boundary(body)?.is_some_and(|b| {
                k.distance(&b, &point(copy.center)).unwrap_or(inset) < inset * 0.85
            })
        } else {
            false
        };
        if !body_mask.covers(&point(copy.center))? || near_edge {
            let edge = xy(k.nearest_points(body, &point(copy.center))?[0]);
            let dx = fallback[0] - edge[0];
            let dy = fallback[1] - edge[1];
            let len = dx.hypot(dy);
            let nudged = if len > 1. {
                let step = inset.min(len * 0.55);
                [edge[0] + dx / len * step, edge[1] + dy / len * step]
            } else {
                edge
            };
            copy.center = if body_mask.covers(&point(nudged))? {
                nudged
            } else {
                edge
            };
        }
        out.push(copy);
    }
    Ok(out)
}
